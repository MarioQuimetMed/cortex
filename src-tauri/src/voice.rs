//! Limpia y nivela la voz. El resultado se guarda una vez y lo comparten la vista previa, el MP4 y CapCut.
use crate::{ffmpeg, model::*, sfx};
use nnnoiseless::DenoiseState;
use std::{
    collections::VecDeque,
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    thread,
};

/// Volumen que usan como referencia YouTube, TikTok e Instagram.
const TARGET: f64 = -14.0;
/// Techo de los picos, con margen para la compresión a AAC.
const CEILING: f32 = 0.84;
/// Muestras por tramo de 100 ms.
const HOP: usize = sfx::RATE as usize / 10;
/// Cambia si cambia el procesado, para no reutilizar audios antiguos.
const VERSION: u32 = 1;

fn db(energy: f64) -> f64 {
    -0.691 + 10.0 * energy.max(1e-12).log10()
}

/// Quita el ruido con RNNoise, una red entrenada con voz. `keep` es la parte del original que se conserva.
fn denoise(samples: &mut [f32], keep: f32, cancel: &AtomicBool) {
    const FRAME: usize = DenoiseState::FRAME_SIZE;
    let clean = |channel: usize| {
        let input: Vec<f32> = samples.iter().skip(channel).step_by(2).copied().collect();
        let mut state = DenoiseState::new();
        let (mut frame, mut out) = ([0.0; FRAME], [0.0; FRAME]);
        let mut result = Vec::with_capacity(input.len() + FRAME);
        // La red entrega cada tramo con uno de retraso: se añade uno al final y se descarta el primero.
        for i in 0..=input.len().div_ceil(FRAME) {
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            for (n, s) in frame.iter_mut().enumerate() {
                *s = input.get(i * FRAME + n).map_or(0.0, |s| s * 32768.0);
            }
            state.process_frame(&mut out, &frame);
            if i > 0 {
                result.extend(out.iter().map(|s| s / 32768.0));
            }
        }
        result.resize(input.len(), 0.0);
        result
    };
    let (left, right) = thread::scope(|s| {
        let right = s.spawn(|| clean(1));
        (clean(0), right.join().unwrap_or_default())
    });
    for (pair, (l, r)) in samples.chunks_exact_mut(2).zip(left.iter().zip(&right)) {
        pair[0] = pair[0] * keep + l * (1.0 - keep);
        pair[1] = pair[1] * keep + r * (1.0 - keep);
    }
}

/// Energía cada 100 ms tal como la percibe el oído (ponderación K de la norma ITU BS.1770).
fn energies(samples: &[f32]) -> Vec<f64> {
    const FILTERS: [[f64; 5]; 2] = [
        [1.53512485958697, -2.69169618940638, 1.19839281085285, -1.69065929318241, 0.73248077421585],
        [1.0, -2.0, 1.0, -1.99004745483398, 0.99007225036621],
    ];
    let mut state = [[[0.0f64; 2]; 2]; 2];
    samples.chunks(HOP * 2).map(|hop| {
        let mut sum = 0.0;
        for (i, s) in hop.iter().enumerate() {
            let mut x = *s as f64;
            for (f, z) in FILTERS.iter().zip(&mut state[i % 2]) {
                let y = f[0] * x + z[0];
                z[0] = f[1] * x - f[3] * y + z[1];
                z[1] = f[2] * x - f[4] * y;
                x = y;
            }
            sum += x * x;
        }
        sum / HOP as f64
    }).collect()
}

/// Volumen percibido (LUFS), sin contar las pausas. `None` si no hay sonido.
pub fn loudness(samples: &[f32]) -> Option<f64> {
    integrated(&energies(samples))
}
fn integrated(energies: &[f64]) -> Option<f64> {
    let blocks: Vec<f64> = energies.windows(4).map(|w| w.iter().sum::<f64>() / 4.0).collect();
    let above = |gate: f64| {
        let loud: Vec<f64> = blocks.iter().copied().filter(|e| db(*e) > gate).collect();
        (!loud.is_empty()).then(|| db(loud.iter().sum::<f64>() / loud.len() as f64))
    };
    above(above(-70.0)? - 10.0)
}

/// Acerca las frases flojas y las fuertes entre sí y lleva el conjunto al volumen de referencia.
fn level(samples: &mut [f32]) {
    let energies = energies(samples);
    let Some(average) = integrated(&energies) else { return };
    let around = |i: usize, reach: usize| i.saturating_sub(reach)..(i + reach + 1).min(energies.len());
    let mut last = 0.0;
    let raw: Vec<f64> = (0..energies.len()).map(|i| {
        // Solo cuenta la voz cercana: en las pausas se mantiene la ganancia y el ruido no sube.
        let voice: Vec<f64> = energies[around(i, 15)].iter().copied().filter(|e| db(*e) > average - 12.0).collect();
        if voice.len() >= 4 {
            last = ((average - db(voice.iter().sum::<f64>() / voice.len() as f64)) * 0.7).clamp(-6.0, 6.0);
        }
        last
    }).collect();
    let gains: Vec<f32> = (0..raw.len()).map(|i| {
        let near = &raw[around(i, 5)];
        10f64.powf(near.iter().sum::<f64>() / near.len() as f64 / 20.0) as f32
    }).collect();
    for (i, s) in samples.iter_mut().enumerate() {
        let (hop, part) = (i / (HOP * 2), (i / 2 % HOP) as f32 / HOP as f32);
        *s *= gains[hop] + (gains[(hop + 1).min(gains.len() - 1)] - gains[hop]) * part;
    }
    // Al frenar los picos se pierde algo de volumen; la segunda vuelta lo recupera.
    for _ in 0..2 {
        let Some(now) = loudness(samples) else { return };
        let gain = 10f64.powf((TARGET - now).clamp(-20.0, 20.0) / 20.0) as f32;
        samples.iter_mut().for_each(|s| *s *= gain);
        limit(samples, CEILING);
    }
}

/// Frena los picos que pasan del techo, anticipándose 5 ms para que no se note.
pub fn limit(samples: &mut [f32], ceiling: f32) {
    if samples.iter().all(|s| s.abs() <= ceiling) {
        return;
    }
    const AHEAD: usize = sfx::RATE as usize / 200;
    let needed: Vec<f32> = samples.chunks_exact(2).map(|p| (ceiling / p[0].abs().max(p[1].abs()).max(1e-9)).min(1.0)).collect();
    let count = needed.len();
    let (mut lowest, mut recent) = (VecDeque::<usize>::new(), VecDeque::from(vec![1.0f32; AHEAD]));
    let (mut sum, mut gain) = (AHEAD as f64, 1.0f32);
    let release = 1.0 / (0.08 * sfx::RATE as f32);
    let mut incoming = 0;
    for i in 0..count {
        while incoming < (i + AHEAD).min(count) {
            while lowest.back().is_some_and(|b| needed[*b] >= needed[incoming]) {
                lowest.pop_back();
            }
            lowest.push_back(incoming);
            incoming += 1;
        }
        while lowest.front().is_some_and(|f| *f < i) {
            lowest.pop_front();
        }
        gain = (gain + (1.0 - gain) * release).min(needed[lowest[0]]);
        recent.push_back(gain);
        sum += gain as f64 - recent.pop_front().unwrap() as f64;
        let smooth = (sum / AHEAD as f64) as f32;
        for s in &mut samples[i * 2..i * 2 + 2] {
            *s = (*s * smooth).clamp(-ceiling, ceiling);
        }
    }
}

pub fn process(samples: &mut [f32], settings: &Settings, cancel: &AtomicBool) {
    match settings.denoise {
        Denoise::Off => {}
        Denoise::Soft => denoise(samples, 0.25, cancel),
        Denoise::Strong => denoise(samples, 0.0, cancel),
    }
    if settings.level && !cancel.load(Ordering::Relaxed) {
        level(samples);
    }
}

fn name(settings: &Settings) -> String {
    format!("voz{VERSION}-{:?}-{}", settings.denoise, settings.level).to_lowercase()
}

/// Audio limpio del video completo. `None` si no hay nada que cambiar.
pub fn audio(project: &Project, settings: &Settings, folder: &Path, cancel: &AtomicBool) -> Result<Option<PathBuf>> {
    if !project.media.has_audio || (settings.denoise == Denoise::Off && !settings.level) {
        return Ok(None);
    }
    let path = folder.join(format!("{}.wav", name(settings)));
    if path.exists() {
        return Ok(Some(path));
    }
    let mut samples = ffmpeg::extract_pcm(Path::new(&project.source), sfx::RATE, 2, "")?;
    process(&mut samples, settings, cancel);
    if cancel.load(Ordering::Relaxed) {
        return Err(ffmpeg::CANCELLED.into());
    }
    let partial = path.with_extension("part");
    sfx::write_wav(&partial, &samples, 2)?;
    fs::rename(&partial, &path).map_err(|e| format!("No se pudo guardar la voz limpia: {e}"))?;
    Ok(Some(path))
}

/// Copia para la vista previa: la misma imagen, sin recomprimir, con la voz limpia. Así no pueden desfasarse.
pub fn preview(project: &Project, settings: &Settings, folder: &Path, cancel: &AtomicBool, progress: impl FnMut(f64)) -> Result<Option<PathBuf>> {
    let Some(audio) = audio(project, settings, folder, cancel)? else { return Ok(None) };
    let output = audio.with_extension("mp4");
    if !output.exists() {
        let video = project.preview.as_ref().unwrap_or(&project.source);
        ffmpeg::replace_audio(Path::new(video), &audio, &output, project.media.duration, cancel, progress)?;
    }
    // Ocupan mucho: solo se guarda la última versión, y las demás se borran cuando esta ya está lista.
    for old in fs::read_dir(folder).into_iter().flatten().flatten() {
        let file = old.file_name().to_string_lossy().into_owned();
        if file.starts_with("voz") && !file.starts_with(&format!("{}.", name(settings))) {
            let _ = fs::remove_file(old.path());
        }
    }
    Ok(Some(output))
}
