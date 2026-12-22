//! Une varios videos en uno solo, aunque sean de cámaras, tamaños o velocidades distintas.
use crate::{
    ffmpeg::{self, Probe, CANCELLED},
    gpu,
    model::*,
};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};

pub const MOST: usize = 100;

/// En qué segundo empieza cada video y qué parte del ancho y del alto del cuadro ocupa.
pub struct Joined {
    pub starts: Vec<f64>,
    pub areas: Vec<[f64; 2]>,
}

/// Formato común: el tamaño mayor entre los que tienen la orientación del primero, y la velocidad más alta hasta 60.
struct Frame {
    width: u32,
    height: u32,
    fps: f64,
    audio: bool,
}

fn common(clips: &[Probe]) -> Frame {
    let first = &clips[0].media;
    let tall = first.height > first.width;
    let largest = clips
        .iter()
        .map(|c| &c.media)
        .filter(|m| (m.height > m.width) == tall)
        .max_by_key(|m| m.width as u64 * m.height as u64)
        .unwrap_or(first);
    Frame {
        width: largest.width & !1,
        height: largest.height & !1,
        fps: clips.iter().map(|c| c.media.fps).fold(1.0, f64::max).min(60.0),
        audio: clips.iter().any(|c| c.media.has_audio),
    }
}

/// Las velocidades NTSC (29,97 y parecidas) necesitan la fracción exacta para no desfasarse.
fn rate(fps: f64) -> String {
    let base = fps.round();
    if (fps - base * 1000.0 / 1001.0).abs() < 0.001 { format!("{base}*1000/1001") } else { format!("{fps}") }
}

/// Une `files` en `output`. `work` es una carpeta para archivos temporales.
/// El avance llega como número de video (desde 0) y avance total de 0 a 1.
pub fn join(
    files: &[PathBuf], work: &Path, output: &Path, cancel: &AtomicBool, mut progress: impl FnMut(usize, f64),
) -> Result<Joined> {
    let clips = files
        .iter()
        .map(|f| ffmpeg::probe(f).map_err(|e| format!("No se pudo leer «{}»: {e}", name(f))))
        .collect::<Result<Vec<_>>>()?;
    fs::create_dir_all(work).map_err(|e| format!("No se pudo crear la carpeta temporal: {e}"))?;
    let result = match encode(files, &clips, work, output, gpu::encoder(), cancel, &mut progress) {
        // Todos con el mismo codificador: mezclarlos daría un video que algunos programas no leen.
        Err(e) if e != CANCELLED && gpu::encoder().gpu => encode(files, &clips, work, output, &gpu::SOFTWARE, cancel, &mut progress),
        result => result,
    };
    let _ = fs::remove_dir_all(work);
    result
}

fn name(file: &Path) -> String {
    file.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

fn encode(
    files: &[PathBuf], clips: &[Probe], work: &Path, output: &Path, encoder: &gpu::Encoder, cancel: &AtomicBool,
    progress: &mut impl FnMut(usize, f64),
) -> Result<Joined> {
    let frame = common(clips);
    let total: f64 = clips.iter().map(|c| c.full).sum();
    let (mut starts, mut at, mut list) = (vec![], 0.0, String::new());
    for (i, (file, clip)) in files.iter().zip(clips).enumerate() {
        // Imagen y sonido duran exactamente lo mismo; si no, el desfase crecería con cada video.
        let frames = (clip.full * frame.fps).round().max(1.0);
        let duration = frames / frame.fps;
        let part = format!("{i}.mov");
        let before = at / total;
        normalize(file, clip, &frame, frames as u64, &work.join(&part), encoder, cancel, |p| {
            progress(i, 0.95 * (before + p * duration / total).min(1.0));
        })
        .map_err(|e| if e == CANCELLED { e } else { format!("No se pudo unir «{}»: {e}", name(file)) })?;
        list += &format!("file '{part}'\n");
        starts.push(at);
        at += duration;
    }
    let index = work.join("lista.txt");
    fs::write(&index, list).map_err(|e| format!("No se pudo guardar la lista de videos: {e}"))?;
    let mut c = ffmpeg::tracked()?;
    c.args(["-y", "-f", "concat", "-safe", "0", "-i"]).arg(&index).args(["-map", "0:v:0", "-c:v", "copy"]);
    if frame.audio {
        c.args(["-map", "0:a:0", "-af", "aresample=async=1:first_pts=0", "-c:a", "aac", "-b:a", "256k"]);
    }
    c.args(["-movflags", "+faststart"]).arg(output);
    ffmpeg::run(c, at, cancel, |p| progress(files.len() - 1, 0.95 + 0.05 * p))?;
    let areas = clips.iter().map(|c| {
        let across = c.media.width as f64 / frame.width as f64;
        let down = c.media.height as f64 / frame.height as f64;
        [across, down].map(|v| v / across.max(down))
    }).collect();
    Ok(Joined { starts, areas })
}

/// Pasa un video al formato común. Lo que no llena el cuadro lleva bandas negras: no se recorta nada.
#[allow(clippy::too_many_arguments)]
fn normalize(
    file: &Path, clip: &Probe, frame: &Frame, frames: u64, output: &Path, encoder: &gpu::Encoder, cancel: &AtomicBool,
    progress: impl FnMut(f64),
) -> Result<()> {
    let (w, h, fps, media) = (frame.width, frame.height, rate(frame.fps), &clip.media);
    let color = match (media.hdr, clip.sd_color) {
        (true, _) => "",
        (_, true) => ":in_color_matrix=bt601:out_color_matrix=bt709:out_range=tv",
        _ => ":out_range=tv",
    };
    let video = format!(
        "scale=w='trunc(iw*sar/2)*2':h=ih{color},setsar=1,\
         scale={w}:{h}:force_original_aspect_ratio=decrease:force_divisible_by=2,{},\
         pad={w}:{h}:(ow-iw)/2:(oh-ih)/2,setsar=1,fps=fps={fps}:start_time=0,tpad=stop_mode=clone:stop_duration=1,\
         setparams=range=tv:color_primaries=bt709:color_trc=bt709:colorspace=bt709",
        ffmpeg::color_filter(media)
    );
    let duration = frames as f64 / frame.fps;
    let mut c = ffmpeg::tracked()?;
    c.args(["-y", "-hwaccel", "auto", "-i"]).arg(file);
    if !media.has_audio {
        c.args(["-f", "lavfi", "-i", "anullsrc=r=48000:cl=stereo"]);
    }
    c.args(["-map", "0:v:0", "-vf", &video, "-frames:v", &frames.to_string(), "-c:v", encoder.name]).args(encoder.quality).args(["-bf", "0"]);
    if frame.audio {
        c.args(["-map", if media.has_audio { "0:a:0" } else { "1:a:0" }, "-c:a", "pcm_s16le", "-af"]).arg(format!(
            "aresample=48000:async=1:first_pts=0,aformat=sample_fmts=s16:channel_layouts=stereo,apad,atrim=end={duration:.6}"
        ));
    }
    c.arg(output);
    ffmpeg::run(c, duration, cancel, progress)
}
