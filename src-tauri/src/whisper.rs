//! Modelo de voz: descarga verificada y transcripción con tiempos por palabra.
use crate::{ffmpeg::{data_dir, CANCELLED}, fillers, gpu, model::*, names, repeats::{self, RawWord}, speech};
use sha2::{Digest, Sha256};
use std::{
    ffi::c_void,
    fs::{self, OpenOptions},
    io::{Read, Write},
    path::PathBuf,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};
use whisper_rs::{
    DtwMode, DtwModelPreset, DtwParameters, FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters,
};

pub struct Model {
    pub id: &'static str,
    file: &'static str,
    url: &'static str,
    sha256: &'static str,
    pub size: u64,
}

/// El primero es el que se usa si no se elige otro.
pub static MODELS: [Model; 2] = [
    Model {
        id: "precise",
        file: "whisper-large-v3-q5_0.bin",
        url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-large-v3-q5_0.bin",
        sha256: "d75795ecff3f83b5faa89d1900604ad8c780abd5739fae406de19f23ecd98ad1",
        size: 1_081_140_203,
    },
    Model {
        id: "fast",
        file: "whisper-large-v3-turbo-q5_0.bin",
        url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-large-v3-turbo-q5_0.bin",
        sha256: "394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2",
        size: 574_041_195,
    },
];

impl Model {
    pub fn find(id: &str) -> &'static Self {
        MODELS.iter().find(|m| m.id == id).unwrap_or(&MODELS[0])
    }

    /// `CORTEX_MODELS` cambia la carpeta, útil para pruebas.
    pub fn path(&self) -> PathBuf {
        std::env::var_os("CORTEX_MODELS").map_or_else(|| data_dir().join("models"), PathBuf::from).join(self.file)
    }

    pub fn ready(&self) -> bool {
        fs::metadata(self.path()).is_ok_and(|m| m.len() == self.size)
    }
}

/// Descarga el modelo. Si se interrumpe, la próxima vez continúa donde quedó.
pub fn download(model: &Model, cancel: &AtomicBool, mut progress: impl FnMut(f64)) -> Result<()> {
    let path = model.path();
    let partial = path.with_extension("part");
    let disk = |e: std::io::Error| format!("No se pudo guardar el modelo: {e}. Comprueba que tienes {} MB libres.", model.size / 1_000_000 + 50);
    fs::create_dir_all(path.parent().unwrap()).map_err(disk)?;
    let mut done = fs::metadata(&partial).map_or(0, |m| m.len());
    if done > model.size {
        done = 0;
    }
    if done < model.size {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(15)))
            .timeout_recv_response(Some(Duration::from_secs(30)))
            .build()
            .into();
        let network = |e: &dyn std::fmt::Display| format!("No se pudo descargar el modelo de voz. Revisa tu conexión y reintenta. ({e})");
        let response = agent.get(model.url).header("Range", format!("bytes={done}-")).call().map_err(|e| network(&e))?;
        let resumed = response.status().as_u16() == 206;
        if !resumed {
            done = 0;
        }
        let mut file = OpenOptions::new().create(true).write(true).append(resumed).truncate(!resumed).open(&partial).map_err(disk)?;
        let mut reader = response.into_body().into_reader();
        let mut buffer = vec![0u8; 1 << 18];
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err(CANCELLED.into());
            }
            let n = reader.read(&mut buffer).map_err(|e| network(&e))?;
            if n == 0 {
                break;
            }
            file.write_all(&buffer[..n]).map_err(disk)?;
            done += n as u64;
            progress(done as f64 / model.size as f64);
        }
        file.flush().map_err(disk)?;
        if done < model.size {
            return Err("La descarga se cortó. Reintenta y continuará donde quedó.".into());
        }
    }
    let mut hash = Sha256::new();
    std::io::copy(&mut fs::File::open(&partial).map_err(disk)?, &mut hash).map_err(disk)?;
    if format!("{:x}", hash.finalize()) != model.sha256 {
        let _ = fs::remove_file(&partial);
        return Err("El modelo descargado llegó dañado. Vuelve a descargarlo.".into());
    }
    fs::rename(&partial, &path).map_err(disk)
}

/// Frases que Whisper inventa cuando oye ruido o música sin voz.
fn is_hallucination(text: &str) -> bool {
    let t = text.trim().trim_matches(|c: char| !c.is_alphanumeric() && c != '[' && c != '(').to_lowercase();
    t.is_empty()
        || t.contains("amara.org")
        || t.starts_with("subtítulos por")
        || t.starts_with("subtítulos realizados por")
        || t.starts_with("suscríbete al canal")
        || t.starts_with(['[', '('])
        || ["gracias por ver", "gracias por ver el video", "gracias por ver el vídeo", "muchas gracias por ver el video", "thanks for watching", "thank you for watching"]
            .contains(&t.as_str())
}

pub struct Transcriber {
    context: WhisperContext,
    /// Tarjeta gráfica en uso; `None` si transcribe el procesador.
    pub device: Option<String>,
}

unsafe extern "C" fn stopped(cancel: *mut c_void) -> bool {
    (*(cancel as *const AtomicBool)).load(Ordering::Relaxed)
}

struct Token {
    bytes: Vec<u8>,
    time: f64,
}

impl Transcriber {
    pub fn load(model: &Model) -> Result<Self> {
        whisper_rs::install_logging_hooks(); // sin salida propia de whisper.cpp
        let open = |device: Option<&gpu::Device>| {
            let mut params = WhisperContextParameters::default();
            params.use_gpu(device.is_some());
            params.gpu_device(device.map_or(0, |d| d.index));
            params.flash_attn(false); // incompatible con los tiempos por palabra (DTW)
            params.dtw_parameters(DtwParameters {
                mode: DtwMode::ModelPreset { model_preset: if model.id == "fast" { DtwModelPreset::LargeV3Turbo } else { DtwModelPreset::LargeV3 } },
                ..Default::default()
            });
            let context = WhisperContext::new_with_params(model.path().to_string_lossy().as_ref(), params)?;
            context.create_state()?; // reserva la memoria de trabajo: aquí falla una tarjeta con poca
            Ok::<_, whisper_rs::WhisperError>(context)
        };
        if let Some(device) = gpu::device() {
            if let Ok(context) = open(Some(&device)) {
                return Ok(Self { context, device: Some(device.name) });
            }
        }
        let context = open(None).map_err(|e| format!("No se pudo cargar el modelo de voz: {e}"))?;
        Ok(Self { context, device: None })
    }

    /// Whisper oye juntos los tramos que caben en su ventana: con frases sueltas le falta contexto y se inventa palabras.
    pub fn transcribe(
        &self, pcm: &[f32], speech: &[Interval], spans: &[Interval], language: &str, names: &str,
        cancel: &AtomicBool, mut progress: impl FnMut(f64),
    ) -> Result<Vec<RawWord>> {
        let mut state = self.context.create_state().map_err(|e| format!("No hay memoria suficiente para transcribir: {e}"))?;
        let rate = speech::RATE as f64;
        // Los núcleos físicos rinden más que los hilos lógicos.
        let threads = std::thread::available_parallelism().map_or(4, |n| (n.get() / 2).clamp(2, 12));
        let prompt = format!("{} {}", fillers::guide(language), names::prompt(names)).trim().to_string();
        let total: f64 = spans.iter().map(|s| s.end - s.start).sum();
        let mut done = 0.0;
        let mut words = vec![];
        for group in speech::windows(spans) {
            let span = Interval { start: group[0].start, end: group[group.len() - 1].end };
            if cancel.load(Ordering::Relaxed) {
                return Err(CANCELLED.into());
            }
            let from = (span.start - 0.15).max(0.0);
            let to = (span.end + 0.2).min(pcm.len() as f64 / rate);
            let mut audio = pcm[(from * rate) as usize..(to * rate) as usize].to_vec();
            audio.resize(audio.len().max(rate as usize * 11 / 10), 0.0); // whisper.cpp rechaza menos de 1 s

            let mut params = FullParams::new(SamplingStrategy::BeamSearch { beam_size: 5, patience: -1.0 });
            params.set_language(Some(language));
            params.set_n_threads(threads as i32);
            params.set_no_context(true); // cada ventana, por su cuenta; solo recibe la guía
            params.set_initial_prompt(&prompt);
            params.set_single_segment(false);
            params.set_print_progress(false);
            params.set_print_realtime(false);
            params.set_print_special(false);
            params.set_print_timestamps(false);
            params.set_suppress_nst(true);
            params.set_token_timestamps(true);
            // SAFETY: `cancel` vive más que `state.full`, lo único que usa la función.
            unsafe {
                params.set_abort_callback(Some(stopped));
                params.set_abort_callback_user_data(cancel as *const AtomicBool as *mut c_void);
            }
            let result = state.full(params, &audio);
            if cancel.load(Ordering::Relaxed) {
                return Err(CANCELLED.into());
            }
            result.map_err(|e| format!("Falló la transcripción: {e}"))?;

            let mut tokens = vec![];
            for segment in state.as_iter() {
                for i in 0..segment.n_tokens() {
                    let Some(token) = segment.get_token(i) else { continue };
                    if token.token_id() >= self.context.token_eot() {
                        continue;
                    }
                    let data = token.token_data();
                    let cs = if data.t_dtw >= 0 { data.t_dtw } else { data.t0 };
                    tokens.push(Token { bytes: token.to_bytes().unwrap_or_default().to_vec(), time: from + cs as f64 / 100.0 });
                }
            }
            for (span, texts) in group.iter().zip(repeats::by_span(join(&tokens), group)) {
                if !is_hallucination(&texts.iter().map(|(t, _)| t.as_str()).collect::<Vec<_>>().join(" ")) {
                    words.extend(repeats::place(&texts, span, speech));
                }
            }
            done += span.end - span.start;
            progress(done / total);
        }
        Ok(names::apply(words, names))
    }

    /// Idioma que se habla, según la primera ventana con voz.
    pub fn language(&self, pcm: &[f32], spans: &[Interval]) -> Result<&'static str> {
        let fail = |e: whisper_rs::WhisperError| format!("No se pudo reconocer el idioma: {e}. Elígelo en la lista.");
        let Some(group) = speech::windows(spans).into_iter().next() else { return Ok("es") };
        let sample = |t: f64| ((t * speech::RATE as f64) as usize).min(pcm.len());
        let mut audio = pcm[sample(group[0].start)..sample(group[group.len() - 1].end)].to_vec();
        audio.resize(audio.len().max(speech::RATE as usize * 11 / 10), 0.0);
        let mut state = self.context.create_state().map_err(fail)?;
        state.pcm_to_mel(&audio, 4).map_err(fail)?;
        let (id, _) = state.lang_detect(0, 4).map_err(fail)?;
        Ok(whisper_rs::get_lang_str(id).unwrap_or("es"))
    }
}

/// Une las piezas en palabras con el momento en que empieza cada una.
fn join(tokens: &[Token]) -> Vec<(String, f64)> {
    // Un token puede traer media letra acentuada: se unen los bytes antes de leerlos.
    let mut grouped: Vec<(Vec<u8>, f64)> = vec![];
    for t in tokens {
        match grouped.last_mut() {
            Some((bytes, _)) if !t.bytes.starts_with(b" ") => bytes.extend(&t.bytes),
            _ => grouped.push((t.bytes.clone(), t.time)),
        }
    }
    grouped
        .into_iter()
        .map(|(b, time)| (String::from_utf8_lossy(&b).trim().to_string(), time))
        .filter(|(t, _)| !t.is_empty())
        .collect()
}
