//! Modelo de voz: descarga verificada y transcripción con tiempos por palabra.
use crate::{ffmpeg::{data_dir, CANCELLED}, fillers, gpu, model::*, repeats::RawWord, speech};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};
use whisper_rs::{
    DtwMode, DtwModelPreset, DtwParameters, FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters,
};

const MODEL_URL: &str = "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-large-v3-turbo-q5_0.bin";
const MODEL_SHA256: &str = "394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2";
pub const MODEL_SIZE: u64 = 574_041_195;

pub fn model_path() -> PathBuf {
    std::env::var_os("CORTEX_MODEL")
        .map(PathBuf::from)
        .unwrap_or_else(|| data_dir().join("models").join("whisper-large-v3-turbo-q5_0.bin"))
}

pub fn model_ready() -> bool {
    fs::metadata(model_path()).is_ok_and(|m| m.len() == MODEL_SIZE)
}

/// Descarga el modelo. Si se interrumpe, la próxima vez continúa donde quedó.
pub fn download(cancel: &AtomicBool, mut progress: impl FnMut(f64)) -> Result<()> {
    let path = model_path();
    let partial = path.with_extension("part");
    let disk = |e: std::io::Error| format!("No se pudo guardar el modelo: {e}. Comprueba que tienes 600 MB libres.");
    fs::create_dir_all(path.parent().unwrap()).map_err(disk)?;
    let mut done = fs::metadata(&partial).map_or(0, |m| m.len());
    if done > MODEL_SIZE {
        done = 0;
    }
    if done < MODEL_SIZE {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(15)))
            .timeout_recv_response(Some(Duration::from_secs(30)))
            .build()
            .into();
        let network = |e: &dyn std::fmt::Display| format!("No se pudo descargar el modelo de voz. Revisa tu conexión y reintenta. ({e})");
        let response = agent.get(MODEL_URL).header("Range", format!("bytes={done}-")).call().map_err(|e| network(&e))?;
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
            progress(done as f64 / MODEL_SIZE as f64);
        }
        file.flush().map_err(disk)?;
        if done < MODEL_SIZE {
            return Err("La descarga se cortó. Reintenta y continuará donde quedó.".into());
        }
    }
    let mut hash = Sha256::new();
    std::io::copy(&mut fs::File::open(&partial).map_err(disk)?, &mut hash).map_err(disk)?;
    if format!("{:x}", hash.finalize()) != MODEL_SHA256 {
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

struct Token {
    bytes: Vec<u8>,
    time: f64,
}

impl Transcriber {
    pub fn load(path: &Path) -> Result<Self> {
        whisper_rs::install_logging_hooks(); // sin salida propia de whisper.cpp
        let open = |device: Option<&gpu::Device>| {
            let mut params = WhisperContextParameters::default();
            params.use_gpu(device.is_some());
            params.gpu_device(device.map_or(0, |d| d.index));
            params.flash_attn(false); // incompatible con los tiempos por palabra (DTW)
            params.dtw_parameters(DtwParameters {
                mode: DtwMode::ModelPreset { model_preset: DtwModelPreset::LargeV3Turbo },
                ..Default::default()
            });
            let context = WhisperContext::new_with_params(path.to_string_lossy().as_ref(), params)?;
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

    /// Transcribe cada tramo por separado: Whisper omite frases repetidas si las oye juntas,
    /// y aquí justamente hay que verlas todas.
    pub fn transcribe(
        &self, pcm: &[f32], speech: &[Interval], spans: &[Interval], language: &str,
        cancel: &AtomicBool, mut progress: impl FnMut(f64),
    ) -> Result<Vec<RawWord>> {
        let mut state = self.context.create_state().map_err(|e| format!("No hay memoria suficiente para transcribir: {e}"))?;
        let rate = speech::RATE as f64;
        // Los núcleos físicos rinden más que los hilos lógicos.
        let threads = std::thread::available_parallelism().map_or(4, |n| (n.get() / 2).clamp(2, 12));
        let total: f64 = spans.iter().map(|s| s.end - s.start).sum();
        let mut done = 0.0;
        let mut words = vec![];
        for span in spans {
            if cancel.load(Ordering::Relaxed) {
                return Err(CANCELLED.into());
            }
            let from = (span.start - 0.15).max(0.0);
            let to = (span.end + 0.2).min(pcm.len() as f64 / rate);
            let mut audio = pcm[(from * rate) as usize..(to * rate) as usize].to_vec();
            audio.resize(audio.len().max(rate as usize * 11 / 10), 0.0); // whisper.cpp rechaza menos de 1 s

            let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
            params.set_language(Some(language));
            params.set_n_threads(threads as i32);
            params.set_no_context(true); // cada tramo, por su cuenta; solo recibe la guía
            params.set_initial_prompt(fillers::guide(language));
            params.set_single_segment(false);
            params.set_print_progress(false);
            params.set_print_realtime(false);
            params.set_print_special(false);
            params.set_print_timestamps(false);
            params.set_suppress_nst(true);
            params.set_token_timestamps(true);
            params.set_audio_ctx(audio_context(audio.len() as f64 / rate));
            state.full(params, &audio).map_err(|e| format!("Falló la transcripción: {e}"))?;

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
            words.extend(group_words(&tokens, span, speech));
            done += span.end - span.start;
            progress(done / total);
        }
        Ok(words)
    }
}

/// El codificador procesa siempre 30 s; en tramos cortos basta con una parte (1500 = 30 s).
fn audio_context(seconds: f64) -> i32 {
    if std::env::var_os("CORTEX_FULL_CONTEXT").is_some() {
        return 0;
    }
    let needed = ((seconds * 50.0).ceil() as u32 + 128).max(512).next_multiple_of(64) as i32;
    if needed >= 1500 { 0 } else { needed }
}

fn group_words(tokens: &[Token], span: &Interval, speech: &[Interval]) -> Vec<RawWord> {
    // Un token puede traer media letra acentuada: se unen los bytes antes de leerlos.
    let mut grouped: Vec<(Vec<u8>, f64)> = vec![];
    for t in tokens {
        match grouped.last_mut() {
            Some((bytes, _)) if !t.bytes.starts_with(b" ") => bytes.extend(&t.bytes),
            _ => grouped.push((t.bytes.clone(), t.time)),
        }
    }
    let texts: Vec<(String, f64)> = grouped
        .into_iter()
        .map(|(b, time)| (String::from_utf8_lossy(&b).trim().to_string(), time))
        .filter(|(t, _)| !t.is_empty())
        .collect();
    if is_hallucination(&texts.iter().map(|(t, _)| t.as_str()).collect::<Vec<_>>().join(" ")) {
        return vec![];
    }
    let mut words: Vec<RawWord> = vec![];
    let mut cursor = span.start;
    for (i, (text, time)) in texts.iter().enumerate() {
        let start = if i == 0 { span.start } else { time.clamp(cursor, span.end) };
        let next = texts.get(i + 1).map_or(span.end, |(_, t)| t.clamp(start, span.end));
        // La palabra termina donde empieza el silencio, si lo hay antes de la siguiente.
        let end = speech.iter().map(|s| s.end).find(|e| *e > start + 0.05 && *e < next).unwrap_or(next);
        words.push(RawWord { text: text.clone(), start, end: end.max(start) });
        cursor = start;
    }
    words
}
