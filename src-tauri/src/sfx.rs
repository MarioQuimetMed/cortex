//! Sonidos sintetizados aquí mismo, que no dependen de bibliotecas con licencia, y los que añade la persona.
use crate::{capcut::safe_name, ffmpeg, model::Result};
use std::{f64::consts::{PI, TAU}, fs, path::{Path, PathBuf}};

pub const RATE: u32 = 48_000;

pub struct Sound {
    pub id: &'static str,
    pub label: &'static str,
    pub seconds: f64,
}

pub const SOUNDS: [Sound; 12] = [
    Sound { id: "pop", label: "Pop", seconds: 0.14 },
    Sound { id: "click", label: "Clic", seconds: 0.06 },
    Sound { id: "whoosh", label: "Barrido", seconds: 0.38 },
    Sound { id: "ding", label: "Campana", seconds: 0.7 },
    Sound { id: "bubble", label: "Burbuja", seconds: 0.16 },
    Sound { id: "snap", label: "Chasquido", seconds: 0.08 },
    Sound { id: "tick", label: "Tic", seconds: 0.04 },
    Sound { id: "key", label: "Tecla", seconds: 0.09 },
    Sound { id: "swipe", label: "Roce", seconds: 0.2 },
    Sound { id: "rise", label: "Subida", seconds: 0.32 },
    Sound { id: "boom", label: "Golpe grave", seconds: 0.5 },
    Sound { id: "chime", label: "Cristal", seconds: 0.8 },
];

/// Lo que lleva una palabra que no debe sonar.
pub const NONE: &str = "none";

pub fn find(id: &str) -> Option<&'static Sound> {
    SOUNDS.iter().find(|s| s.id == id)
}

// ---------- Sonidos propios ----------

/// Así empieza el `id` de los propios; sigue el nombre de su archivo.
const OWN: &str = "propio:";
/// Un efecto más largo taparía la voz.
const LONGEST: f64 = 8.0;

fn own_folder() -> PathBuf {
    ffmpeg::data_dir().join("sounds")
}
/// Archivo de un sonido propio, si existe. El `id` puede venir de un proyecto ajeno: no debe salir de la carpeta.
pub fn own_file(id: &str) -> Option<PathBuf> {
    let name = id.strip_prefix(OWN).filter(|n| safe_name(n) == *n)?;
    Some(own_folder().join(format!("{name}.wav"))).filter(|p| p.is_file())
}
/// `id` de los sonidos propios, por orden alfabético.
pub fn own() -> Vec<String> {
    let files = fs::read_dir(own_folder()).into_iter().flatten().flatten().map(|e| e.path());
    let mut ids: Vec<String> = files.filter(|p| p.extension().is_some_and(|e| e == "wav"))
        .map(|p| format!("{OWN}{}", p.file_stem().unwrap_or_default().to_string_lossy())).filter(|id| own_file(id).is_some()).collect();
    ids.sort_by_cached_key(|id| id.to_lowercase());
    ids
}
pub fn exists(id: &str) -> bool {
    find(id).is_some() || own_file(id).is_some()
}
pub fn label(id: &str) -> String {
    find(id).map_or_else(|| id.trim_start_matches(OWN).into(), |s| s.label.into())
}
/// Muestras de un sonido, propio o no; vacío si ya no está.
pub fn audio(id: &str) -> Vec<f32> {
    if let Some(sound) = find(id) {
        return samples(sound);
    }
    let bytes = own_file(id).and_then(|p| fs::read(p).ok()).unwrap_or_default();
    bytes.get(44..).unwrap_or_default().chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 / 32767.0).collect()
}

/// Deja un sonido listo para usarlo de efecto: empieza en cuanto suena, no se alarga y va al volumen de los demás.
pub fn trim(mut samples: Vec<f32>) -> Option<Vec<f32>> {
    let peak = samples.iter().fold(0.0f32, |m, s| m.max(s.abs()));
    if peak < 1e-3 {
        return None;
    }
    let loud = |s: &f32| s.abs() > peak * 0.02;
    let end = samples.iter().rposition(loud)? + 1;
    samples.truncate((end + RATE as usize / 50).min(samples.len()));
    samples.drain(..samples.iter().position(loud)?.saturating_sub(RATE as usize / 500));
    samples.truncate((LONGEST * RATE as f64) as usize);
    let (count, fade) = (samples.len(), (RATE as usize / 25).min(samples.len() / 4).max(1));
    for (i, s) in samples.iter_mut().enumerate() {
        *s *= 0.8 / peak * ((count - i) as f32 / fade as f32).min(1.0) * ((i + 1) as f32 / 48.0).min(1.0);
    }
    Some(samples)
}

/// Copia un sonido desde un archivo de audio o de video. Devuelve su `id`.
pub fn import(file: &Path) -> Result<String> {
    let shown = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let audio = ffmpeg::extract_pcm(file, RATE, 1, "").map_err(|_| format!("{shown} no tiene un sonido que Cortex pueda leer."))?;
    let samples = trim(audio).ok_or_else(|| format!("{shown} no tiene sonido."))?;
    let folder = own_folder();
    fs::create_dir_all(&folder).map_err(|e| format!("No se pudo guardar el sonido: {e}"))?;
    let base: String = safe_name(&file.file_stem().unwrap_or_default().to_string_lossy()).chars().take(40).collect();
    let name = (1..).map(|n| safe_name(&if n == 1 { base.clone() } else { format!("{base} {n}") }))
        .find(|name| !folder.join(format!("{name}.wav")).exists()).unwrap_or_default();
    write_wav(&folder.join(format!("{name}.wav")), &samples, 1)?;
    Ok(format!("{OWN}{name}"))
}

pub fn remove(id: &str) -> Result<()> {
    own_file(id).map_or(Ok(()), |p| fs::remove_file(p).map_err(|e| format!("No se pudo quitar el sonido: {e}")))
}

// ---------- Síntesis ----------

pub fn samples(sound: &Sound) -> Vec<f32> {
    let rate = RATE as f64;
    let count = (sound.seconds * rate).round() as usize;
    let (mut phase, mut low, mut band, mut seed) = (0.0f64, 0.0f64, 0.0f64, 0x2545_F491u32);
    (0..count)
        .map(|i| {
            let t = i as f64 / rate;
            let x = t / sound.seconds;
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            let noise = seed as f64 / u32::MAX as f64 * 2.0 - 1.0;
            let tone = |hz: f64| (TAU * hz * t).sin();
            let value = match sound.id {
                "pop" => {
                    phase += TAU * (260.0 + 700.0 * (-t * 38.0).exp()) / rate;
                    phase.sin() * (-t * 32.0).exp()
                }
                "bubble" => {
                    phase += TAU * (380.0 + 900.0 * x) / rate;
                    phase.sin() * (-t * 14.0).exp()
                }
                "rise" => {
                    phase += TAU * (300.0 + 1500.0 * x * x) / rate;
                    phase.sin() * (PI * x).sin() * 0.6
                }
                "boom" => {
                    phase += TAU * (48.0 + 110.0 * (-t * 18.0).exp()) / rate;
                    phase.sin() * (-t * 7.0).exp()
                }
                "click" => (tone(2100.0) * 0.6 + tone(3300.0) * 0.4) * (-t * 130.0).exp(),
                "snap" => noise * 0.6 * (-t * 110.0).exp() + tone(1700.0) * 0.5 * (-t * 70.0).exp(),
                "tick" => tone(4200.0) * 0.8 * (-t * 200.0).exp(),
                "key" => noise * 0.4 * (-t * 160.0).exp() + tone(180.0) * 0.7 * (-t * 60.0).exp(),
                "whoosh" | "swipe" => {
                    let (low_end, range) = if sound.id == "whoosh" { (400.0, 3200.0) } else { (1500.0, 5000.0) };
                    let f = 2.0 * (PI * (low_end + range * (PI * x).sin()) / rate).sin();
                    low += f * band;
                    band += f * (noise - low - 0.7 * band);
                    band * (PI * x).sin().powi(2) * 0.9
                }
                "chime" => (tone(1760.0) * 0.45 + tone(2217.0) * 0.3 + tone(2637.0) * 0.2) * (-t * 6.0).exp(),
                _ => (tone(1318.0) * 0.6 + tone(2637.0) * 0.25 + tone(3951.0) * 0.1) * (-t * 7.0).exp(),
            };
            let edge = (i as f64 / 48.0).min((count - i) as f64 / 240.0).min(1.0); // evita chasquidos
            (value * edge * 0.8).clamp(-1.0, 1.0) as f32
        })
        .collect()
}

/// Escribe un WAV de 16 bits a 48 kHz.
pub fn write_wav(path: &Path, samples: &[f32], channels: u16) -> Result<()> {
    let bytes = samples.len() as u32 * 2;
    let mut wav = Vec::with_capacity(44 + bytes as usize);
    wav.extend(b"RIFF");
    wav.extend((36 + bytes).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16u32.to_le_bytes());
    wav.extend(1u16.to_le_bytes());
    wav.extend(channels.to_le_bytes());
    wav.extend(RATE.to_le_bytes());
    wav.extend((RATE * channels as u32 * 2).to_le_bytes());
    wav.extend((channels * 2).to_le_bytes());
    wav.extend(16u16.to_le_bytes());
    wav.extend(b"data");
    wav.extend(bytes.to_le_bytes());
    for s in samples {
        wav.extend(((s.clamp(-1.0, 1.0) * 32767.0).round() as i16).to_le_bytes());
    }
    fs::write(path, wav).map_err(|e| format!("No se pudo escribir el audio: {e}"))
}
