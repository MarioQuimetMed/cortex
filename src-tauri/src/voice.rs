//! Limpia y nivela la voz. El resultado se guarda una vez y lo comparten la vista previa, el MP4 y CapCut.
use crate::{clean, deep, ffmpeg, model::*, sfx};
use std::{
    collections::VecDeque,
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

/// Volumen que usan como referencia YouTube, TikTok e Instagram.
const TARGET: f64 = -14.0;
/// Techo de los picos, con margen para la compresión a AAC.
const CEILING: f32 = 0.84;
/// Muestras por tramo de 100 ms.
const HOP: usize = sfx::RATE as usize / 10;
/// Cambia si cambia el procesado, para no reutilizar audios antiguos.
const VERSION: u32 = 2;
/// Lo que deja la limpieza máxima, sin realzar ni nivelar. Tarda minutos y por eso se guarda aparte.
const DEEP: &str = "maxima1.wav";

pub type Progress<'a> = &'a (dyn Fn(f64) + Sync);

fn db(energy: f64) -> f64 {
    -0.691 + 10.0 * energy.max(1e-12).log10()
}

/// Une los dos canales: una sola voz no gana nada en estéreo, y si el micrófono grabó solo por un lado se oirá por los dos.
fn center(samples: &[f32]) -> Vec<f32> {
    let power = |f: &dyn Fn(&[f32]) -> f32| samples.chunks_exact(2).map(|p| (f(p) as f64).powi(2)).sum::<f64>();
    let (left, right, middle) = (power(&|p| p[0]), power(&|p| p[1]), power(&|p| (p[0] + p[1]) / 2.0));
    // Hay micrófonos que graban un canal al revés y, al sumarlos, la voz desaparecería.
    let opposite = middle < (left + right) * 0.05;
    samples.chunks_exact(2).map(|p| if !opposite { (p[0] + p[1]) / 2.0 } else if left >= right { p[0] } else { p[1] }).collect()
}

/// Pone la voz limpia en los dos canales. `keep` es la parte del original que se conserva.
fn replace(samples: &mut [f32], voice: &[f32], keep: f32) {
    for (pair, v) in samples.chunks_exact_mut(2).zip(voice) {
        for s in pair {
            *s = *s * keep + v * (1.0 - keep);
        }
    }
}

/// Filtro de segundo orden (fórmulas de Robert Bristow-Johnson).
#[derive(Clone, Copy)]
struct Filter {
    by: [f32; 5],
    memory: [f32; 2],
}
impl Filter {
    fn new(b: [f64; 3], a: [f64; 3]) -> Self {
        Self { by: [b[0], b[1], b[2], a[1], a[2]].map(|v| (v / a[0]) as f32), memory: [0.0; 2] }
    }
    fn angle(frequency: f64, q: f64) -> (f64, f64) {
        let w = std::f64::consts::TAU * frequency / sfx::RATE as f64;
        (w.cos(), w.sin() / (2.0 * q))
    }
    fn above(frequency: f64) -> Self {
        let (c, alpha) = Self::angle(frequency, 0.707);
        Self::new([(1.0 + c) / 2.0, -1.0 - c, (1.0 + c) / 2.0], [1.0 + alpha, -2.0 * c, 1.0 - alpha])
    }
    fn bell(frequency: f64, q: f64, db: f64) -> Self {
        let ((c, alpha), a) = (Self::angle(frequency, q), 10f64.powf(db / 40.0));
        Self::new([1.0 + alpha * a, -2.0 * c, 1.0 - alpha * a], [1.0 + alpha / a, -2.0 * c, 1.0 - alpha / a])
    }
    fn shelf(frequency: f64, db: f64) -> Self {
        let ((c, alpha), a) = (Self::angle(frequency, 0.707), 10f64.powf(db / 40.0));
        let root = 2.0 * a.sqrt() * alpha;
        Self::new(
            [a * (a + 1.0 + (a - 1.0) * c + root), -2.0 * a * (a - 1.0 + (a + 1.0) * c), a * (a + 1.0 + (a - 1.0) * c - root)],
            [a + 1.0 - (a - 1.0) * c + root, 2.0 * (a - 1.0 - (a + 1.0) * c), a + 1.0 - (a - 1.0) * c - root],
        )
    }
    fn next(&mut self, x: f32) -> f32 {
        let y = self.by[0] * x + self.memory[0];
        self.memory[0] = self.by[1] * x - self.by[3] * y + self.memory[1];
        self.memory[1] = self.by[2] * x - self.by[4] * y;
        y
    }
}

/// Lo que haría un técnico con una voz: quita los golpes graves y lo que suena a caja, acerca las consonantes y frena las eses.
fn brighten(samples: &mut [f32]) {
    let chain = [Filter::above(75.0), Filter::bell(280.0, 0.9, -2.5), Filter::bell(3500.0, 0.8, 3.0), Filter::shelf(9000.0, 2.5)];
    let mut chains = [chain; 2];
    let mut hiss = [Filter::above(5500.0); 2];
    let speed = |seconds: f32| 1.0 - (-1.0 / (seconds * sfx::RATE as f32)).exp();
    let (attack, release, slow) = (speed(0.001), speed(0.05), speed(0.25));
    let (mut sharp, mut body) = (0.0f32, 0.0f32);
    for pair in samples.chunks_exact_mut(2) {
        let mut high = [0.0; 2];
        for (i, s) in pair.iter_mut().enumerate() {
            *s = chains[i].iter_mut().fold(*s, |x, f| f.next(x));
            high[i] = hiss[i].next(*s);
        }
        let now = high[0].abs().max(high[1].abs());
        sharp += (now - sharp) * if now > sharp { attack } else { release };
        body += (pair[0].abs().max(pair[1].abs()) - body) * slow;
        // Una ese pasa del nivel medio de la voz; el resto de los agudos no.
        let limit = body * 1.2;
        let gain = if sharp > limit.max(1e-4) { (limit / sharp).sqrt().max(0.4) } else { 1.0 };
        for (s, h) in pair.iter_mut().zip(high) {
            *s -= h * (1.0 - gain);
        }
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

pub fn process(samples: &mut [f32], settings: &Settings, cancel: &AtomicBool, progress: Progress) -> Result<()> {
    match settings.denoise {
        Denoise::Off => {}
        Denoise::Soft => replace(samples, &clean::voice(&center(samples), cancel, progress)?, 0.2),
        Denoise::Strong => replace(samples, &clean::voice(&center(samples), cancel, progress)?, 0.0),
        Denoise::Max => replace(samples, &deep::voice(&center(samples), &Default::default(), cancel, progress)?, 0.0),
    }
    if settings.clarity {
        brighten(samples);
        limit(samples, 0.98);
    }
    if settings.level {
        level(samples);
    }
    if cancel.load(Ordering::Relaxed) { Err(ffmpeg::CANCELLED.into()) } else { Ok(()) }
}

fn changes(settings: &Settings) -> bool {
    settings.denoise != Denoise::Off || settings.clarity || settings.level
}
fn name(settings: &Settings) -> String {
    format!("voz{VERSION}-{:?}-{}-{}", settings.denoise, settings.clarity, settings.level).to_lowercase()
}

/// Audio limpio del video completo. `None` si no hay nada que cambiar.
pub fn audio(project: &Project, settings: &Settings, folder: &Path, cancel: &AtomicBool, progress: Progress) -> Result<Option<PathBuf>> {
    if !project.media.has_audio || !changes(settings) {
        return Ok(None);
    }
    let path = folder.join(format!("{}.wav", name(settings)));
    if path.exists() {
        return Ok(Some(path));
    }
    let read = |file: &Path| ffmpeg::extract_pcm(file, sfx::RATE, 2, "");
    let source = Path::new(&project.source);
    let mut rest = settings.clone();
    let mut samples = if settings.denoise == Denoise::Max {
        rest.denoise = Denoise::Off;
        let deep = folder.join(DEEP);
        if deep.exists() {
            read(&deep)?
        } else {
            let mut samples = read(source)?;
            process(&mut samples, &Settings { denoise: Denoise::Max, clarity: false, level: false, ..rest.clone() }, cancel, progress)?;
            save(&deep, &samples)?;
            samples
        }
    } else {
        read(source)?
    };
    process(&mut samples, &rest, cancel, progress)?;
    save(&path, &samples)?;
    Ok(Some(path))
}
fn save(path: &Path, samples: &[f32]) -> Result<()> {
    let partial = path.with_extension("part");
    sfx::write_wav(&partial, samples, 2)?;
    fs::rename(&partial, path).map_err(|e| format!("No se pudo guardar la voz limpia: {e}"))
}

/// Copia para la vista previa: la misma imagen, sin recomprimir, con la voz limpia. Así no pueden desfasarse.
pub fn preview(project: &Project, settings: &Settings, folder: &Path, cancel: &AtomicBool, progress: Progress) -> Result<Option<PathBuf>> {
    let Some(audio) = audio(project, settings, folder, cancel, &|p| progress(p * 0.9))? else { return Ok(None) };
    let output = audio.with_extension("mp4");
    if !output.exists() {
        let video = project.preview.as_ref().unwrap_or(&project.source);
        ffmpeg::replace_audio(Path::new(video), &audio, &output, project.media.duration, cancel, |p| progress(0.9 + p * 0.1))?;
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
