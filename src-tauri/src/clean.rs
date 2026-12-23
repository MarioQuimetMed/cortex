//! Separa la voz de todo lo demás con DPDFNet, una red entrenada para eso, a 48 kHz y sin salir de la computadora.
use crate::{ffmpeg::CANCELLED, model::Result, sfx::RATE};
use realfft::{num_complex::Complex32, RealFftPlanner};
use std::{
    f32::consts::PI,
    sync::{atomic::{AtomicBool, AtomicUsize, Ordering}, Arc, OnceLock},
    thread,
};
use tract_onnx::prelude::*;

static NETWORK: &[u8] = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/bin/voz.onnx"));

/// Muestras de cada paso (10 ms); la red ve dos a la vez.
const HOP: usize = 480;
const WINDOW: usize = HOP * 2;
const BINS: usize = HOP + 1;
/// La red entrega cada paso con cuatro de retraso: necesita oír lo que viene.
const DELAY: usize = HOP * 4;
/// Lo que escucha antes de cada trozo para saber cómo es el ruido, y lo que se funde con el anterior.
const WARM: usize = HOP * 300;
const FADE: usize = HOP * 4;
/// Trozo más corto que merece otro hilo.
const SHORTEST: usize = RATE as usize * 15;

struct Network {
    plan: Arc<TypedRunnableModel>,
    /// Memoria de la red antes de oír nada.
    start: Vec<f32>,
}

fn load() -> TractResult<Network> {
    let onnx = tract_onnx::onnx();
    let file = onnx.proto_model_for_read(&mut &NETWORK[..])?;
    let value = |key: &str| file.metadata_props.iter().find(|p| p.key == key).map(|p| p.value.as_str()).unwrap_or_default();
    let numbers = |key: &str| value(key).split(',').filter_map(|v| v.trim().parse::<f32>().ok()).collect::<Vec<_>>();
    let mut start = numbers("erb_norm_init");
    start.extend(numbers("spec_norm_init"));
    start.resize(value("state_size").parse()?, 0.0);
    Ok(Network { plan: onnx.model_for_proto_model(&file)?.into_optimized()?.into_runnable()?, start })
}

fn network() -> Result<&'static Network> {
    static LOADED: OnceLock<std::result::Result<Network, String>> = OnceLock::new();
    LOADED.get_or_init(|| load().map_err(|e| format!("No se pudo preparar la limpieza de voz: {e:#}"))).as_ref().map_err(Clone::clone)
}

/// Limpia `input[from..to]`. Escucha también lo de antes y lo de después.
fn piece(network: &Network, input: &[f32], from: usize, to: usize, step: &dyn Fn() -> bool) -> TractResult<Vec<f32>> {
    let window: Vec<f32> = (0..WINDOW).map(|i| {
        let s = (PI * (i as f32 + 0.5) / WINDOW as f32).sin();
        (0.5 * PI * s * s).sin()
    }).collect();
    let mut planner = RealFftPlanner::<f32>::new();
    let (forward, inverse) = (planner.plan_fft_forward(WINDOW), planner.plan_fft_inverse(WINDOW));
    let (mut time, mut bins) = (vec![0.0f32; WINDOW], vec![Complex32::default(); BINS]);
    let mut spectrum = vec![0.0f32; BINS * 2];

    // `position` es dónde empieza la ventana, que puede ser antes del principio.
    let first = from.saturating_sub(WARM) as i64 - HOP as i64;
    let steps = (to as i64 + DELAY as i64 - first + HOP as i64 - 1) / HOP as i64;
    let mut out = vec![0.0f32; to - from];
    let mut state = Tensor::from_shape(&[network.start.len()], &network.start)?.into_tvalue();
    let mut seed = 1u32;
    for n in 0..steps {
        if n % 100 == 0 && !step() {
            break;
        }
        let position = first + n * HOP as i64;
        for (i, t) in time.iter_mut().enumerate() {
            // Un silencio absoluto frena mucho las cuentas: se le suma un ruido que nadie puede oír.
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let floor = (seed as f32 / u32::MAX as f32 - 0.5) * 2e-6;
            let sample = usize::try_from(position + i as i64).ok().and_then(|p| input.get(p)).copied().unwrap_or(0.0);
            *t = (sample + floor) * window[i];
        }
        forward.process(&mut time, &mut bins)?;
        for (pair, bin) in spectrum.chunks_exact_mut(2).zip(&bins) {
            pair.copy_from_slice(&[bin.re, bin.im]);
        }
        // Cada paso empieza de cero: la memoria ya va en `state`, y tract guardaría otra por su cuenta que da un resultado distinto.
        let mut found = network.plan.run(tvec![Tensor::from_shape(&[1, 1, BINS, 2], &spectrum)?.into(), state])?;
        state = found.remove(1);
        for (bin, pair) in bins.iter_mut().zip(found[0].try_as_plain_ram()?.as_slice::<f32>()?.chunks_exact(2)) {
            *bin = Complex32::new(pair[0], pair[1]);
        }
        // Estas dos frecuencias no tienen fase.
        bins[0].im = 0.0;
        bins[BINS - 1].im = 0.0;
        inverse.process(&mut bins, &mut time)?;
        for (i, t) in time.iter().enumerate() {
            let at = position + i as i64 - DELAY as i64 - from as i64;
            if let Some(o) = usize::try_from(at).ok().and_then(|a| out.get_mut(a)) {
                *o += t * window[i] / WINDOW as f32;
            }
        }
    }
    Ok(out)
}

/// Deja solo la voz de un sonido de un canal a 48 kHz. Lo reparte entre los núcleos del procesador.
pub fn voice(input: &[f32], cancel: &AtomicBool, progress: &(dyn Fn(f64) + Sync)) -> Result<Vec<f32>> {
    let network = network()?;
    // Uno queda libre para que la computadora siga respondiendo.
    let cores = thread::available_parallelism().map_or(1, |n| n.get()).saturating_sub(1).max(1);
    let count = (input.len() / SHORTEST).clamp(1, cores);
    let cut = |n: usize| input.len() * n / count;
    let total = (input.len() + (WARM + DELAY) * count) / HOP;
    let done = AtomicUsize::new(0);
    let step = || {
        progress((done.fetch_add(100, Ordering::Relaxed) as f64 / total as f64).min(1.0));
        !cancel.load(Ordering::Relaxed)
    };
    let pieces: Vec<TractResult<Vec<f32>>> = thread::scope(|s| {
        let step = &step;
        let work: Vec<_> = (0..count).map(|n| s.spawn(move || piece(network, input, cut(n).saturating_sub(FADE), cut(n + 1), step))).collect();
        work.into_iter().map(|w| w.join().unwrap_or_else(|_| Err(TractError::msg("se detuvo")))).collect()
    });
    if cancel.load(Ordering::Relaxed) {
        return Err(CANCELLED.into());
    }
    let mut out: Vec<f32> = Vec::with_capacity(input.len());
    for found in pieces {
        let found = found.map_err(|e| format!("No se pudo limpiar la voz: {e:#}"))?;
        // Cada trozo empieza un poco antes de que acabe el anterior: se funden para que no se note.
        let shared = if out.is_empty() { 0 } else { FADE };
        let from = out.len() - shared;
        for (i, s) in found[..shared].iter().enumerate() {
            let part = (i as f32 + 0.5) / FADE as f32;
            out[from + i] = out[from + i] * (1.0 - part) + s * part;
        }
        out.extend(&found[shared..]);
    }
    Ok(out)
}
