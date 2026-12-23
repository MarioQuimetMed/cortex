//! Puente entre la ventana y el motor.
use crate::{capcut, deep, ffmpeg, fillers, fonts, gpu, join, model::*, render, repeats, sfx, speech, timeline, update, voice, whisper};
use serde::Serialize;
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::UNIX_EPOCH,
};
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow};

#[derive(Default)]
struct Shared {
    cancel: AtomicBool,
    busy: AtomicBool,
    current: Mutex<Option<Project>>,
    pending: Mutex<Vec<String>>,
}

type AppState<'a> = State<'a, Arc<Shared>>;

/// Impide dos trabajos pesados a la vez y libera el turno al terminar, pase lo que pase.
struct Turn(Arc<Shared>);
impl Turn {
    fn take(shared: &Arc<Shared>) -> Result<Self> {
        if shared.busy.swap(true, Ordering::SeqCst) {
            return Err("Ya hay un trabajo en marcha. Espera a que termine o cancélalo.".into());
        }
        shared.cancel.store(false, Ordering::SeqCst);
        Ok(Self(shared.clone()))
    }
}
impl Drop for Turn {
    fn drop(&mut self) {
        self.0.busy.store(false, Ordering::SeqCst);
    }
}

fn report(app: &AppHandle, step: &str, progress: f64) {
    let _ = app.emit("progress", json!({ "step": step, "progress": progress }));
}

/// Ejecuta un trabajo fuera del hilo de la ventana.
async fn background<T: Send + 'static>(work: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    tauri::async_runtime::spawn_blocking(work).await.map_err(|e| format!("Error interno: {e}"))?
}

// ---------- Proyectos en disco ----------

fn projects_dir() -> PathBuf {
    ffmpeg::data_dir().join("projects")
}
fn project_dir(id: &str) -> Result<PathBuf> {
    uuid::Uuid::parse_str(id).map_err(|_| "Proyecto no válido.".to_string())?;
    Ok(projects_dir().join(id))
}
fn save(project: &Project) -> Result<()> {
    let path = project_dir(&project.id)?.join("project.json");
    let partial = path.with_extension("part");
    let text = serde_json::to_string(project).map_err(|e| e.to_string())?;
    fs::write(&partial, text)
        .and_then(|_| fs::rename(&partial, &path))
        .map_err(|e| format!("No se pudo guardar el proyecto: {e}"))
}
fn load(id: &str) -> Result<Project> {
    let text = fs::read_to_string(project_dir(id)?.join("project.json")).map_err(|_| "Ese proyecto ya no existe.")?;
    serde_json::from_str(&text).map_err(|_| "El proyecto está dañado y no se puede abrir.".into())
}

/// La ventana solo puede leer los archivos que se autorizan aquí.
fn allow(app: &AppHandle, path: impl AsRef<Path>) {
    let _ = app.asset_protocol_scope().allow_file(path);
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Recent {
    id: String,
    name: String,
    duration: f64,
    source: String,
    available: bool,
    /// El video es una unión hecha por Cortex y vive en la carpeta del proyecto.
    joined: bool,
    thumbnail: Option<PathBuf>,
    modified: u64,
}

// ---------- Órdenes de la ventana ----------

#[tauri::command]
fn app_info(app: AppHandle, state: AppState) -> Result<Value> {
    for folder in fonts::folders() {
        let _ = app.asset_protocol_scope().allow_directory(folder, false);
    }
    Ok(json!({
        "version": env!("CARGO_PKG_VERSION"),
        "capcut": capcut::projects_folder().is_some(),
        "models": whisper::MODELS.iter().map(|m| json!({ "id": m.id, "size": m.size, "ready": m.ready() })).collect::<Vec<_>>(),
        // El resto llega con `list_fonts`: la primera vez hay que recorrer las carpetas.
        "fonts": fonts::base(),
        "sounds": sounds(&app)?,
        "accent": accent_color(),
        "defaults": default_settings(),
        "pending": std::mem::take(&mut *state.pending.lock().unwrap()),
    }))
}

/// Los de Cortex y los propios, cada uno con su archivo para escucharlo en la ventana.
fn sounds(app: &AppHandle) -> Result<Vec<Value>> {
    let folder = ffmpeg::data_dir().join("sfx");
    fs::create_dir_all(&folder).map_err(|e| format!("No se pudo crear la carpeta de datos: {e}"))?;
    let mut sounds = vec![];
    for s in &sfx::SOUNDS {
        let path = folder.join(format!("{}.wav", s.id));
        if !path.exists() {
            sfx::write_wav(&path, &sfx::samples(s), 1)?;
        }
        allow(app, &path);
        sounds.push(json!({ "id": s.id, "label": s.label, "path": path, "own": false }));
    }
    for id in sfx::own() {
        let Some(path) = sfx::own_file(&id) else { continue };
        allow(app, &path);
        sounds.push(json!({ "id": id, "label": sfx::label(&id), "path": path, "own": true }));
    }
    Ok(sounds)
}

/// Tarjeta con la que se haría la limpieza máxima, o `None` si no hay ninguna.
#[tauri::command]
async fn voice_card() -> Result<Option<&'static deep::Card>> {
    background(|| Ok(deep::card())).await
}

/// Todas las fuentes que se pueden usar.
#[tauri::command]
async fn list_fonts() -> Result<Vec<Arc<fonts::Font>>> {
    background(|| Ok(fonts::all())).await
}

/// Añade las que puede y devuelve sus nombres. Falla con la primera que no sirva, pero las demás quedan.
#[tauri::command]
async fn import_fonts(paths: Vec<PathBuf>) -> Result<Vec<String>> {
    background(move || each(&paths, |p| fonts::import(p).map(|f| f.id.clone()))).await
}

#[tauri::command]
fn remove_font(id: String) -> Result<()> {
    fonts::remove(&id)
}

#[tauri::command]
fn list_sounds(app: AppHandle) -> Result<Vec<Value>> {
    sounds(&app)
}

#[tauri::command]
async fn import_sounds(paths: Vec<PathBuf>) -> Result<Vec<String>> {
    background(move || each(&paths, |p| sfx::import(p))).await
}

#[tauri::command]
fn remove_sound(id: String) -> Result<()> {
    sfx::remove(&id)
}

/// Intenta con todos los archivos antes de avisar del primero que falló.
fn each(paths: &[PathBuf], work: impl Fn(&Path) -> Result<String>) -> Result<Vec<String>> {
    let done: Vec<_> = paths.iter().map(|p| work(p)).collect();
    done.into_iter().collect()
}

/// Color de énfasis elegido en Windows.
fn accent_color() -> Option<String> {
    #[cfg(windows)]
    {
        let key = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER).open_subkey("Software\\Microsoft\\Windows\\DWM").ok()?;
        let abgr: u32 = key.get_value("AccentColor").ok()?;
        let [r, g, b, _] = abgr.to_le_bytes();
        Some(format!("#{r:02x}{g:02x}{b:02x}"))
    }
    #[cfg(not(windows))]
    None
}

/// Los últimos ajustes usados sirven de punto de partida para el siguiente video.
fn default_settings() -> Settings {
    fs::read_to_string(ffmpeg::data_dir().join("settings.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        // La forma se decide en cada video.
        .map(|s| Settings { format: Format::Auto, ..s })
        .unwrap_or_default()
}

#[tauri::command]
fn show_window(window: WebviewWindow) {
    let _ = window.show();
    let _ = window.set_focus();
}

#[tauri::command]
fn list_projects(app: AppHandle) -> Vec<Recent> {
    let mut found: Vec<Recent> = fs::read_dir(projects_dir())
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let project = load(&entry.file_name().to_string_lossy()).ok()?;
            let modified = fs::metadata(entry.path().join("project.json")).ok()?.modified().ok()?;
            let thumbnail = Some(entry.path().join("miniatura.jpg")).filter(|p| p.exists());
            if let Some(t) = &thumbnail {
                allow(&app, t);
            }
            Some(Recent {
                available: Path::new(&project.source).exists(),
                joined: Path::new(&project.source).starts_with(entry.path()),
                id: project.id,
                name: project.name,
                duration: project.media.duration,
                source: project.source,
                thumbnail,
                modified: modified.duration_since(UNIX_EPOCH).ok()?.as_millis() as u64,
            })
        })
        .collect();
    found.sort_by_key(|r| std::cmp::Reverse(r.modified));
    found
}

/// Quita el proyecto de la lista, con el video unido si lo hay. Los videos originales no se tocan.
#[tauri::command]
fn delete_project(id: String) -> Result<()> {
    let folder = project_dir(&id)?;
    fs::remove_dir_all(folder).map_err(|e| format!("No se pudo quitar el proyecto: {e}"))
}

fn activate(app: &AppHandle, shared: &Shared, project: Project) -> Project {
    allow(app, project.preview.as_deref().unwrap_or(&project.source));
    *shared.current.lock().unwrap() = Some(project.clone());
    project
}

#[tauri::command]
fn open_project(app: AppHandle, state: AppState, id: String) -> Result<Project> {
    let project = load(&id)?;
    if !Path::new(&project.source).exists() {
        return Err(format!("No se encuentra el video original: {}. Si lo moviste, devuélvelo a esa carpeta.", project.source));
    }
    Ok(activate(&app, &state, project))
}

fn check_language(language: &str) -> Result<()> {
    if ["auto", "es", "en", "pt"].contains(&language) { Ok(()) } else { Err("Idioma no admitido.".into()) }
}

#[tauri::command]
async fn create_project(app: AppHandle, state: AppState<'_>, paths: Vec<PathBuf>, language: String, model: String, names: String) -> Result<Project> {
    if paths.is_empty() || paths.len() > join::MOST {
        return Err(format!("Elige entre 1 y {} videos.", join::MOST));
    }
    check_language(&language)?;
    let shared = state.inner().clone();
    let turn = Turn::take(&shared)?;
    background(move || {
        let _turn = turn;
        let id = uuid::Uuid::new_v4().to_string();
        let folder = project_dir(&id)?;
        fs::create_dir_all(&folder).map_err(|e| format!("No se pudo crear el proyecto: {e}"))?;
        analyze(&app, &shared, &id, &paths, &Voice { language: &language, names: &names, model: whisper::Model::find(&model) })
            .and_then(|project| save(&project).map(|_| activate(&app, &shared, project)))
            .inspect_err(|_| {
                let _ = fs::remove_dir_all(&folder);
            })
    })
    .await
}

/// Cómo hay que escuchar la voz.
struct Voice<'a> {
    /// «auto» para reconocerlo.
    language: &'a str,
    names: &'a str,
    model: &'a whisper::Model,
}

/// Escribe lo que se dice, con las muletillas y las tomas repetidas ya marcadas. Devuelve también el idioma.
fn listen(pcm: &[f32], speech: &[Interval], voice: &Voice, cancel: &AtomicBool, mut progress: impl FnMut(&str, f64)) -> Result<(Vec<Word>, String)> {
    let spans = speech::transcription_spans(speech);
    if spans.is_empty() {
        return Ok((vec![], if voice.language == "auto" { "es" } else { voice.language }.into()));
    }
    progress("Cargando el modelo de voz", 0.0);
    // No se conserva: ocuparía la memoria de la tarjeta que necesita la vista previa.
    let model = whisper::Transcriber::load(voice.model)?;
    let language = if voice.language == "auto" { model.language(pcm, &spans)? } else { voice.language };
    let step = format!("Transcribiendo con {}", model.device.as_deref().unwrap_or("el procesador"));
    progress(&step, 0.04);
    let raw = model.transcribe(pcm, speech, &spans, language, voice.names, cancel, |p| progress(&step, 0.04 + p * 0.96))?;
    let mut words = repeats::to_words(raw, &spans.iter().map(|s| s.start).collect::<Vec<_>>());
    fillers::mark_fillers(&mut words, language);
    repeats::mark_repeats(&mut words);
    timeline::auto_highlight(&mut words);
    Ok((words, language.into()))
}

fn analyze(app: &AppHandle, shared: &Shared, id: &str, files: &[PathBuf], voice: &Voice) -> Result<Project> {
    let cancel = &shared.cancel;
    let folder = project_dir(id)?;
    report(app, if files.len() > 1 { "Leyendo los videos" } else { "Leyendo el video" }, 0.0);
    let (mut source, mut joined) = (files[0].clone(), join::Joined { starts: vec![0.0], areas: vec![[1.0, 1.0]] });
    if files.len() > 1 {
        let first: String = source.file_stem().unwrap_or_default().to_string_lossy().chars().take(60).collect();
        source = folder.join(format!("{first} (+{}).mp4", files.len() - 1));
        joined = join::join(files, &folder.join("partes"), &source, cancel, |i, p| {
            report(app, &format!("Uniendo los videos ({} de {})", i + 1, files.len()), p * 0.3);
        })?;
    }
    let source = source.as_path();
    let probe = ffmpeg::probe(source)?;
    let media = probe.media;
    let _ = ffmpeg::thumbnail(source, &media, &folder.join("miniatura.jpg")); // sin miniatura también se puede trabajar

    let preview = if probe.needs_proxy {
        let output = folder.join("vista.mp4");
        ffmpeg::make_proxy(source, &media, &output, cancel, |p| report(app, "Preparando la vista previa", p * 0.3))?;
        Some(output.to_string_lossy().into_owned())
    } else {
        None
    };
    // Cada video unido empieza siendo una sección, para moverlo, girarlo o quitarlo por separado.
    let edits: Vec<Section> = joined.starts.iter().zip(&joined.areas).enumerate().filter(|_| files.len() > 1).map(|(i, (start, area))| Section {
        start: *start, end: joined.starts.get(i + 1).copied().unwrap_or(media.duration), area: *area, ..Default::default()
    }).collect();
    let base = if preview.is_some() || files.len() > 1 { 0.3 } else { 0.02 };

    let (mut speech_found, mut words, mut peaks, mut language) = (vec![], vec![], vec![], voice.language.replace("auto", "es"));
    if media.has_audio {
        report(app, "Escuchando el audio", base);
        let pcm = ffmpeg::extract_pcm(source, speech::RATE, 1, ",highpass=f=80")?;
        speech_found = speech::without_noise(&pcm, speech::detect_parts(&pcm, &joined.starts), &joined.starts);
        peaks = speech::waveform(&pcm, 2400);
        (words, language) = listen(&pcm, &speech_found, voice, cancel, |step, p| report(app, step, base + 0.02 + p * (0.97 - base)))?;
    }
    Ok(Project {
        id: id.into(),
        name: source.file_stem().unwrap_or_default().to_string_lossy().into_owned(),
        source: source.to_string_lossy().into_owned(),
        folder: files[0].parent().filter(|_| files.len() > 1).map(|p| p.to_string_lossy().into_owned()),
        preview,
        media,
        language,
        names: voice.names.into(),
        speech: speech_found,
        words,
        peaks,
        settings: default_settings(),
        edits,
        keep: vec![],
    })
}

fn with_current<T>(shared: &Shared, work: impl FnOnce(&mut Project) -> Result<T>) -> Result<T> {
    let mut guard = shared.current.lock().unwrap();
    work(guard.as_mut().ok_or("No hay ningún proyecto abierto.")?)
}

#[tauri::command]
fn compute(state: AppState, doc: Doc) -> Result<Montage> {
    with_current(&state, |p| Ok(timeline::build_montage(&doc.words, &p.speech, &p.media, &doc.settings, &doc.edits, &doc.keep)))
}

#[tauri::command]
fn save_project(state: AppState, id: String, doc: Doc) -> Result<()> {
    with_current(&state, |p| {
        if p.id != id {
            return Ok(()); // guardado tardío de un proyecto ya cerrado
        }
        p.words = doc.words;
        p.settings = doc.settings;
        p.edits = doc.edits;
        p.keep = doc.keep;
        let _ = fs::write(ffmpeg::data_dir().join("settings.json"), serde_json::to_string(&p.settings).unwrap_or_default());
        save(p)
    })
}

const VOICE: &str = "Limpiando la voz";

/// Video para la vista previa con la voz limpia, o `None` si basta el original.
#[tauri::command]
async fn prepare_voice(app: AppHandle, state: AppState<'_>, settings: Settings) -> Result<Option<PathBuf>> {
    let shared = state.inner().clone();
    let turn = Turn::take(&shared)?;
    background(move || {
        let _turn = turn;
        let project = with_current(&shared, |p| Ok(p.clone()))?;
        let path = voice::preview(&project, &settings, &project_dir(&project.id)?, &shared.cancel, &|p| report(&app, VOICE, p))?;
        if let Some(path) = &path {
            allow(&app, path);
        }
        Ok(path)
    })
    .await
}

#[tauri::command]
fn mark_fillers(state: AppState, mut words: Vec<Word>) -> Result<Vec<Word>> {
    with_current(&state, |p| {
        fillers::mark_fillers(&mut words, &p.language);
        Ok(words)
    })
}

#[tauri::command]
fn mark_repeats(mut words: Vec<Word>) -> Vec<Word> {
    repeats::mark_repeats(&mut words);
    words
}

/// Tomas de cada repetición, como posiciones en el guion.
#[tauri::command]
fn find_takes(words: Vec<Word>) -> Vec<Vec<[usize; 2]>> {
    repeats::takes(&words)
}

/// Vuelve a escuchar el video abierto. Los cortes por partes, los ajustes y los silencios se conservan.
#[tauri::command]
async fn transcribe_again(app: AppHandle, state: AppState<'_>, language: String, model: String, names: String) -> Result<Vec<Word>> {
    check_language(&language)?;
    let shared = state.inner().clone();
    let turn = Turn::take(&shared)?;
    background(move || {
        let _turn = turn;
        let (id, source, speech) = with_current(&shared, |p| Ok((p.id.clone(), p.source.clone(), p.speech.clone())))?;
        report(&app, "Escuchando el audio", 0.0);
        let pcm = ffmpeg::extract_pcm(Path::new(&source), speech::RATE, 1, ",highpass=f=80")?;
        let voice = Voice { language: &language, names: &names, model: whisper::Model::find(&model) };
        let (words, language) = listen(&pcm, &speech, &voice, &shared.cancel, |step, p| report(&app, step, 0.03 + p * 0.97))?;
        with_current(&shared, |p| {
            if p.id == id {
                p.language = language;
                p.names = names.clone();
            }
            Ok(())
        })?;
        Ok(words)
    })
    .await
}

#[tauri::command]
fn rename_project(state: AppState, name: String) -> Result<String> {
    with_current(&state, |p| {
        p.name = capcut::safe_name(&name);
        save(p)?;
        Ok(p.name.clone())
    })
}

#[tauri::command]
fn auto_highlight(mut words: Vec<Word>) -> Vec<Word> {
    timeline::auto_highlight(&mut words);
    words
}

#[tauri::command]
async fn download_model(app: AppHandle, state: AppState<'_>, model: String) -> Result<()> {
    let shared = state.inner().clone();
    let turn = Turn::take(&shared)?;
    background(move || {
        let _turn = turn;
        let mut shown = -1.0;
        whisper::download(whisper::Model::find(&model), &shared.cancel, |p| {
            if p - shown >= 0.002 || p >= 1.0 {
                shown = p;
                report(&app, "Descargando el modelo de voz", p);
            }
        })
    })
    .await
}

#[tauri::command]
fn cancel(state: AppState) {
    state.cancel.store(true, Ordering::SeqCst);
}

fn prepare(shared: &Shared, doc: &Doc) -> Result<(Project, Montage)> {
    let project = with_current(shared, |p| Ok(p.clone()))?;
    let montage = timeline::build_montage(&doc.words, &project.speech, &project.media, &doc.settings, &doc.edits, &doc.keep);
    if montage.clips.is_empty() {
        return Err("No queda nada que exportar. Recupera alguna frase o sección.".into());
    }
    if !Path::new(&project.source).exists() {
        return Err(format!("No se encuentra el video original: {}", project.source));
    }
    Ok((project, montage))
}

#[tauri::command]
async fn export_capcut(app: AppHandle, state: AppState<'_>, doc: Doc) -> Result<Value> {
    let shared = state.inner().clone();
    let turn = Turn::take(&shared)?;
    background(move || {
        let _turn = turn;
        let root = capcut::projects_folder().ok_or("No se encontró CapCut Desktop. Instálalo, ábrelo una vez y vuelve a exportar.")?;
        let (project, montage) = prepare(&shared, &doc)?;
        let settings = doc.settings;
        let voice = voice::audio(&project, &settings, &project_dir(&project.id)?, &shared.cancel, &|p| report(&app, VOICE, p))?;
        let folder = capcut::write(
            &root,
            capcut::Draft {
                name: &project.name,
                media: &project.media,
                montage: &montage,
                settings: &settings,
                video: Path::new(&project.source),
                voice: voice.as_deref(),
                sounds: vec![],
            },
        )?;
        Ok(json!({ "path": folder, "name": folder.file_name().unwrap_or_default().to_string_lossy() }))
    })
    .await
}

#[tauri::command]
async fn export_mp4(app: AppHandle, state: AppState<'_>, doc: Doc, output: PathBuf) -> Result<Value> {
    let shared = state.inner().clone();
    let turn = Turn::take(&shared)?;
    background(move || {
        let _turn = turn;
        let (project, montage) = prepare(&shared, &doc)?;
        let settings = doc.settings;
        if Path::new(&project.source) == output {
            return Err("Elige otro nombre: ese es el video original.".into());
        }
        let folder = project_dir(&project.id)?;
        let voice = voice::audio(&project, &settings, &folder, &shared.cancel, &|p| report(&app, VOICE, p))?;
        let work = folder.join("exportacion");
        let job = render::Job {
            source: Path::new(&project.source),
            voice: voice.as_deref(),
            media: &project.media,
            montage: &montage,
            settings: &settings,
            output: &output,
        };
        let step = if gpu::encoder().gpu { "Exportando con la tarjeta gráfica" } else { "Exportando con el procesador" };
        let result = render::export(&job, &work, &shared.cancel, |p| report(&app, step, p));
        let _ = fs::remove_dir_all(&work);
        result.map(|_| json!({ "path": output, "name": output.file_name().unwrap_or_default().to_string_lossy() }))
    })
    .await
}

#[tauri::command]
fn export_srt(state: AppState, mut doc: Doc, output: PathBuf) -> Result<Value> {
    doc.settings.subtitles = true;
    let (_, montage) = prepare(&state, &doc)?;
    if montage.captions.is_empty() {
        return Err("No hay palabras para subtitular.".into());
    }
    fs::write(&output, render::srt(&montage.captions)).map_err(|e| format!("No se pudo guardar el archivo de subtítulos: {e}"))?;
    Ok(json!({ "path": output, "name": output.file_name().unwrap_or_default().to_string_lossy() }))
}

/// Número de la versión nueva, si la hay.
#[tauri::command]
async fn check_update() -> Result<Option<String>> {
    if cfg!(debug_assertions) {
        return Ok(None); // en desarrollo no hay ejecutable que sustituir
    }
    background(|| update::available(update::RELEASES, env!("CARGO_PKG_VERSION"))).await
}

/// Instala la versión nueva y reinicia Cortex.
#[tauri::command]
async fn install_update(app: AppHandle, state: AppState<'_>) -> Result<()> {
    let shared = state.inner().clone();
    let turn = Turn::take(&shared)?;
    background(move || {
        let _turn = turn;
        let latest = update::available(update::RELEASES, env!("CARGO_PKG_VERSION"))?.ok_or("Ya tienes la última versión.")?;
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let mut shown = -1.0;
        update::install(update::RELEASES, &latest, &exe, &shared.cancel, |p| {
            if p - shown >= 0.005 || p >= 1.0 {
                shown = p;
                report(&app, "Descargando la actualización", p);
            }
        })?;
        app.request_restart();
        Ok(())
    })
    .await
}

/// Muestra un archivo o carpeta en el Explorador.
#[tauri::command]
fn reveal(path: PathBuf) -> Result<()> {
    if !path.exists() {
        return Err("Ese archivo ya no existe.".into());
    }
    let mut command = std::process::Command::new("explorer.exe");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.raw_arg(format!("/select,\"{}\"", path.display()));
    }
    command.spawn().map(|_| ()).map_err(|e| format!("No se pudo abrir el Explorador: {e}"))
}

const LICENSES: &str = include_str!("../licencias.txt");

/// Lo que incluye Cortex y de quién es, sin los textos completos: no caben en un aviso.
#[tauri::command]
fn licenses() -> &'static str {
    LICENSES.split("\n----------").next().unwrap_or(LICENSES).trim_end()
}

/// Abre los textos completos en el editor de Windows.
#[tauri::command]
fn open_licenses() -> Result<()> {
    let path = ffmpeg::data_dir().join("licencias.txt");
    let failed = |e: std::io::Error| format!("No se pudieron abrir las licencias: {e}");
    fs::write(&path, LICENSES).map_err(failed)?;
    std::process::Command::new("notepad.exe").arg(path).spawn().map(|_| ()).map_err(failed)
}

fn video_arguments(args: impl Iterator<Item = String>) -> Vec<String> {
    args.skip(1).filter(|a| Path::new(a).is_file()).collect()
}

pub fn run() {
    if tauri::webview_version().is_err() {
        rfd::MessageDialog::new()
            .set_title("Cortex")
            .set_level(rfd::MessageLevel::Error)
            .set_description("Falta Microsoft Edge WebView2, un componente gratuito de Windows.\n\nDescárgalo en https://go.microsoft.com/fwlink/p/?LinkId=2124703 y vuelve a abrir Cortex.")
            .show();
        return;
    }
    let shared = Arc::new(Shared::default());
    *shared.pending.lock().unwrap() = video_arguments(std::env::args());
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, args, _| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
            let paths = video_arguments(args.into_iter());
            if !paths.is_empty() {
                let _ = app.emit("open-files", paths);
            }
        }))
        .plugin(
            tauri_plugin_window_state::Builder::default()
                .with_state_flags(tauri_plugin_window_state::StateFlags::all() - tauri_plugin_window_state::StateFlags::VISIBLE)
                .build(),
        )
        .plugin(tauri_plugin_dialog::init())
        .manage(shared)
        .setup(|_| {
            std::thread::spawn(fonts::all); // para que la lista ya esté cuando se abra
            std::thread::spawn(|| std::env::current_exe().map(|exe| update::clean(&exe)));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            app_info, list_fonts, import_fonts, remove_font, list_sounds, import_sounds, remove_sound, show_window, list_projects, delete_project, open_project, create_project, compute, save_project,
            voice_card, prepare_voice, mark_fillers, mark_repeats, find_takes, transcribe_again, rename_project, auto_highlight, download_model, cancel,
            export_capcut, export_mp4, export_srt, check_update, install_update, reveal, licenses, open_licenses
        ])
        .run(tauri::generate_context!())
        .expect("no se pudo iniciar Cortex");
}
