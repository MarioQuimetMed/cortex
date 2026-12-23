//! Sonidos sintetizados aquí mismo: no dependen de bibliotecas con licencia.
use crate::model::Result;
use std::{f64::consts::{PI, TAU}, fs, path::Path};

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
