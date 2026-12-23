//! Fuentes: unas de base, las que hay en Windows y las que se importan. La vista previa, el MP4 y CapCut cargan el mismo archivo.
use crate::{capcut::safe_name, ffmpeg, model::Result};
use memmap2::Mmap;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fs::{self, File},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock},
};
use ttf_parser::{name_id::FULL_NAME, Face, PlatformId};

#[derive(Clone, Debug, Serialize)]
pub struct Font {
    /// Las de base tienen uno propio; las demás, su nombre completo.
    pub id: String,
    pub label: String,
    pub path: PathBuf,
    /// La importó la persona y se puede quitar.
    pub own: bool,
    /// Le faltan letras del español.
    pub partial: bool,
    /// Nombre completo dentro del archivo: con él la busca libass.
    #[serde(skip)]
    pub name: String,
}

const BASE: [(&str, &str, &str); 12] = [
    ("arial-black", "Arial Black", "ariblk.ttf"),
    ("impact", "Impact", "impact.ttf"),
    ("segoe-black", "Segoe UI Black", "seguibl.ttf"),
    ("verdana", "Verdana", "verdanab.ttf"),
    ("trebuchet", "Trebuchet", "trebucbd.ttf"),
    ("bahnschrift", "Bahnschrift", "bahnschrift.ttf"),
    ("georgia", "Georgia", "georgiab.ttf"),
    ("arial", "Arial", "arial.ttf"),
    ("arial-bold", "Arial negrita", "arialbd.ttf"),
    ("segoe", "Segoe UI", "segoeui.ttf"),
    ("segoe-bold", "Segoe UI negrita", "segoeuib.ttf"),
    ("comic", "Comic Sans", "comicbd.ttf"),
];
pub const EXTENSIONS: [&str; 3] = ["ttf", "otf", "ttc"];

fn windows() -> PathBuf {
    PathBuf::from(std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into())).join("Fonts")
}
fn own_folder() -> PathBuf {
    ffmpeg::data_dir().join("fonts")
}
/// Donde puede haber fuentes: las de Windows, las instaladas solo para esta persona y las importadas.
pub fn folders() -> Vec<PathBuf> {
    let user = dirs::data_local_dir().map(|d| d.join("Microsoft/Windows/Fonts"));
    [Some(windows()), user, Some(own_folder())].into_iter().flatten().collect()
}

/// Lee solo las tablas que hacen falta: hay fuentes de decenas de megas.
fn read(path: &Path) -> Option<Font> {
    let file = File::open(path).ok()?;
    // SAFETY: solo se lee, y nadie recorta un archivo de fuente mientras está abierto.
    let data = unsafe { Mmap::map(&file) }.ok()?;
    describe(&data, path)
}
fn describe(data: &[u8], path: &Path) -> Option<Font> {
    let face = Face::parse(data, 0).ok()?;
    let has = |text: &str| text.chars().all(|c| face.glyph_index(c).is_some());
    if !has("aAnN") {
        return None; // de símbolos
    }
    let names: Vec<_> = face.names().into_iter().filter(|n| n.name_id == FULL_NAME && n.is_unicode()).collect();
    let name = names.iter().find(|n| n.platform_id == PlatformId::Windows && n.language_id == 0x0409)
        .or_else(|| names.iter().find(|n| n.platform_id == PlatformId::Windows)).or(names.first())?.to_string()?;
    let name = name.trim().to_string();
    (!name.is_empty()).then(|| Font {
        id: name.clone(), label: name.clone(), path: path.into(), own: path.starts_with(own_folder()), partial: !has("áéíóúüñÁÉÍÓÚÑ¿¡"), name,
    })
}

/// Las de base que existen en esta computadora.
pub fn base() -> &'static [Arc<Font>] {
    static FOUND: OnceLock<Vec<Arc<Font>>> = OnceLock::new();
    FOUND.get_or_init(|| BASE.iter().filter_map(|(id, label, file)| {
        read(&windows().join(file)).map(|f| Arc::new(Font { id: id.to_string(), label: label.to_string(), ..f }))
    }).collect())
}

static ALL: Mutex<Option<Vec<Arc<Font>>>> = Mutex::new(None);

/// Todas, por orden alfabético. La primera vez recorre las carpetas; después ya lo sabe.
pub fn all() -> Vec<Arc<Font>> {
    ALL.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(scan).clone()
}
fn scan() -> Vec<Arc<Font>> {
    let mut fonts = base().to_vec();
    let known: HashSet<PathBuf> = fonts.iter().map(|f| f.path.clone()).collect();
    let mut seen = HashSet::new();
    // Si una importada también está instalada, manda la importada.
    for folder in folders().iter().rev() {
        for path in fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path()) {
            if known.contains(&path) || !supported(&path) {
                continue;
            }
            if let Some(font) = read(&path).filter(|f| seen.insert(f.id.to_lowercase())) {
                fonts.push(Arc::new(font));
            }
        }
    }
    fonts.sort_by_cached_key(|f| f.label.to_lowercase());
    fonts
}
pub fn supported(path: &Path) -> bool {
    path.extension().is_some_and(|e| EXTENSIONS.contains(&e.to_string_lossy().to_lowercase().as_str()))
}

/// La fuente pedida o, si ya no está, la primera de base.
pub fn find(id: &str) -> Option<Arc<Font>> {
    let base = base();
    base.iter().find(|f| f.id == id).cloned()
        .or_else(|| all().into_iter().find(|f| f.id == id))
        .or_else(|| base.first().cloned())
}

/// Copia un archivo de fuente a los datos de Cortex: sigue funcionando aunque se borre el original, y no hace falta instalarla.
pub fn import(file: &Path) -> Result<Arc<Font>> {
    let shown = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
    if !supported(file) {
        return Err(format!("{shown} no es una fuente compatible. Usa un archivo TTF, OTF o TTC."));
    }
    let data = fs::read(file).map_err(|e| format!("No se pudo leer {shown}: {e}"))?;
    let font = describe(&data, file).ok_or_else(|| format!("{shown} está dañado o no es una fuente de letras."))?;
    let folder = own_folder();
    // El nombre cambia con el contenido: así una versión nueva de la misma fuente no se confunde con la anterior.
    let mark: String = Sha256::digest(&data).iter().take(4).map(|b| format!("{b:02x}")).collect();
    let extension = file.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    let path = folder.join(format!("{}-{mark}.{extension}", safe_name(&font.name)));
    if !path.exists() {
        fs::create_dir_all(&folder).and_then(|_| fs::write(&path, &data)).map_err(|e| format!("No se pudo guardar la fuente: {e}"))?;
    }
    for old in all().iter().filter(|f| f.own && f.id == font.id && f.path != path) {
        let _ = fs::remove_file(&old.path);
    }
    let font = Arc::new(Font { path, own: true, ..font });
    let mut all = ALL.lock().unwrap_or_else(|e| e.into_inner());
    let list = all.get_or_insert_with(scan);
    list.retain(|f| f.id.to_lowercase() != font.id.to_lowercase());
    list.push(font.clone());
    list.sort_by_cached_key(|f| f.label.to_lowercase());
    Ok(font)
}

/// Quita una fuente importada. Si también estaba instalada en Windows, vuelve a salir esa.
pub fn remove(id: &str) -> Result<()> {
    if let Some(font) = all().iter().find(|f| f.own && f.id == id) {
        fs::remove_file(&font.path).map_err(|e| format!("No se pudo quitar la fuente: {e}"))?;
    }
    *ALL.lock().unwrap_or_else(|e| e.into_inner()) = None;
    Ok(())
}
