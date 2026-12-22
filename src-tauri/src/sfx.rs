//! Sonidos sintetizados aquí mismo: no dependen de bibliotecas con licencia.
use crate::model::Result;
use std::{f64::consts::{PI, TAU}, fs, path::Path};

pub const RATE: u32 = 48_000;

pub struct Sound {
    pub id: &'static str,
    pub label: &'static str,
    pub seconds: f64,
}

pub const SOUNDS: [Sound; 4] = [
    Sound { id: "pop", label: "Pop", seconds: 0.14 },
    Sound { id: "click", label: "Clic", seconds: 0.06 },
    Sound { id: "whoosh", label: "Barrido", seconds: 0.38 },
    Sound { id: "ding", label: "Campana", seconds: 0.7 },
];

pub fn find(id: &str) -> Option<&'static Sound> {
    SOUNDS.iter().find(|s| s.id == id)
}

pub fn samples(sound: &Sound) -> Vec<f32> {
    let rate = RATE as f64;
    let count = (sound.seconds * rate).round() as usize;
    let (mut phase, mut low, mut band, mut seed) = (0.0f64, 0.0f64, 0.0f64, 0x2545_F491u32);
    (0..count)
        .map(|i| {
            let t = i as f64 / rate;
            let value = match sound.id {
                "pop" => {
                    phase += TAU * (260.0 + 700.0 * (-t * 38.0).exp()) / rate;
                    phase.sin() * (-t * 32.0).exp()
                }
                "click" => ((TAU * 2100.0 * t).sin() * 0.6 + (TAU * 3300.0 * t).sin() * 0.4) * (-t * 130.0).exp(),
                "whoosh" => {
                    let x = t / sound.seconds;
                    seed ^= seed << 13;
                    seed ^= seed >> 17;
                    seed ^= seed << 5;
                    let noise = seed as f64 / u32::MAX as f64 * 2.0 - 1.0;
                    let f = 2.0 * (PI * (400.0 + 3200.0 * (PI * x).sin()) / rate).sin();
                    low += f * band;
                    band += f * (noise - low - 0.7 * band);
                    band * (PI * x).sin().powi(2) * 0.9
                }
                _ => {
                    let tone = |hz: f64| (TAU * hz * t).sin();
                    (tone(1318.0) * 0.6 + tone(2637.0) * 0.25 + tone(3951.0) * 0.1) * (-t * 7.0).exp()
                }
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
