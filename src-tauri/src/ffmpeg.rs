//! FFmpeg incluido en el ejecutable: extracción, sondeo y ejecución con progreso.
use crate::{gpu, model::*};
use regex::Regex;
use std::{
    fs,
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
};

static PACKED: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/ffmpeg.zst"));
const SIZE: &str = env!("FFMPEG_SIZE");
pub const CANCELLED: &str = "cancelado";

/// Carpeta de datos de la app. `CORTEX_DATA` la cambia, útil para pruebas.
pub fn data_dir() -> PathBuf {
    std::env::var_os("CORTEX_DATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| dirs::data_local_dir().unwrap_or_else(std::env::temp_dir).join("Cortex"))
}

fn executable() -> Result<PathBuf> {
    static LOCK: Mutex<()> = Mutex::new(());
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let size: usize = SIZE.parse().unwrap();
    let path = data_dir().join("bin").join(format!("ffmpeg-{size}.exe"));
    if fs::metadata(&path).is_ok_and(|m| m.len() == size as u64) {
        return Ok(path);
    }
    let fail = |e: std::io::Error| format!("No se pudo preparar FFmpeg en {}: {e}", path.display());
    fs::create_dir_all(path.parent().unwrap()).map_err(fail)?;
    let bytes = zstd::bulk::decompress(PACKED, size).map_err(fail)?;
    // Se escribe aparte y se renombra: un cierre a medias no deja un ejecutable roto.
    let partial = path.with_extension("part");
    fs::write(&partial, bytes).map_err(fail)?;
    fs::rename(&partial, &path).map_err(fail)?;
    Ok(path)
}

pub fn command() -> Result<Command> {
    let mut command = Command::new(executable()?);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // sin ventana de consola
    }
    command.args(["-hide_banner", "-nostdin"]).stdin(Stdio::null());
    Ok(command)
}

/// Comando preparado para `run`: silencioso y con el avance por la salida estándar.
pub fn tracked() -> Result<Command> {
    let mut command = command()?;
    command.args(["-v", "error", "-progress", "pipe:1", "-nostats"]);
    Ok(command)
}

/// Ejecuta FFmpeg (creado con `tracked`) informando del avance (0 a 1). Se detiene si `cancel` se activa.
pub fn run(mut command: Command, duration: f64, cancel: &AtomicBool, mut progress: impl FnMut(f64)) -> Result<()> {
    let mut child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("No se pudo iniciar FFmpeg: {e}"))?;
    let mut stderr = child.stderr.take().unwrap();
    let errors = std::thread::spawn(move || {
        let mut bytes = vec![];
        let _ = stderr.read_to_end(&mut bytes);
        String::from_utf8_lossy(&bytes).into_owned()
    });
    for line in BufReader::new(child.stdout.take().unwrap()).lines().map_while(|l| l.ok()) {
        if cancel.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(CANCELLED.into());
        }
        if let Some(us) = line.strip_prefix("out_time_us=").and_then(|v| v.parse::<f64>().ok()) {
            progress((us / 1e6 / duration.max(0.1)).clamp(0.0, 1.0));
        }
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    let errors = errors.join().unwrap_or_default();
    if status.success() {
        Ok(())
    } else {
        Err(format!("FFmpeg no pudo terminar: {}", errors.lines().last().unwrap_or("error desconocido")))
    }
}

pub struct Probe {
    pub media: Media,
    /// La ventana (Chromium) no puede reproducirlo tal cual.
    pub needs_proxy: bool,
    /// Colores de definición estándar (BT.601), que hay que convertir para mezclarlo con otros.
    pub sd_color: bool,
    /// Duración sin perder los últimos fotogramas, que `media.duration` puede dejar fuera por unas centésimas.
    pub full: f64,
}

fn seconds(h: &str, m: &str, s: &str) -> f64 {
    h.parse::<f64>().unwrap_or(0.0) * 3600.0 + m.parse::<f64>().unwrap_or(0.0) * 60.0 + s.parse::<f64>().unwrap_or(0.0)
}

/// FFmpeg redondea las tasas NTSC al mostrarlas; aquí se recupera el valor exacto.
fn exact_fps(shown: f64) -> f64 {
    for base in [24.0, 30.0, 48.0, 60.0, 120.0] {
        let ntsc: f64 = base * 1000.0 / 1001.0;
        if (shown - ntsc).abs() < 0.006 {
            return ntsc;
        }
    }
    if (shown - shown.round()).abs() < 0.01 { shown.round() } else { shown }
}

pub fn parse_probe(info: &str) -> Result<Probe> {
    let video = Regex::new(r"Stream #0:\d+.*?: Video: (?P<rest>.*)").unwrap();
    let line = video
        .captures_iter(info)
        .map(|c| c["rest"].to_string())
        .find(|l| !l.contains("attached pic"))
        .ok_or("El archivo no contiene video.")?;
    let size = Regex::new(r", (\d{2,5})x(\d{2,5})").unwrap().captures(&line).ok_or("No se pudo leer el tamaño del video.")?;
    let (mut width, mut height): (u32, u32) = (size[1].parse().unwrap(), size[2].parse().unwrap());
    let rotation = Regex::new(r"rotation of (-?[\d.]+) degrees").unwrap();
    if let Some(r) = rotation.captures(info).and_then(|c| c[1].parse::<f64>().ok()) {
        if (r.abs() % 180.0 - 90.0).abs() < 1.0 {
            std::mem::swap(&mut width, &mut height);
        }
    }
    let shown = Regex::new(r"([\d.]+)(k?) (fps|tbr)").unwrap();
    let fps = shown.captures(&line).and_then(|c| c[1].parse::<f64>().ok()).filter(|f| *f > 0.0).unwrap_or(30.0);
    let duration = Regex::new(r"Duration: (\d+):(\d+):([\d.]+)").unwrap();
    let duration = duration.captures(info).map_or(0.0, |c| seconds(&c[1], &c[2], &c[3]));
    let container = info.lines().find(|l| l.starts_with("Input #0")).unwrap_or("");
    let hdr = line.contains("arib-std-b67") || line.contains("smpte2084");
    Ok(Probe {
        full: duration,
        // Si no lo indica, se supone por el tamaño, como hacen los reproductores.
        sd_color: line.contains("bt470bg") || line.contains("smpte170m")
            || (width.min(height) < 720 && !line.contains("bt709") && !line.contains("bt2020")),
        needs_proxy: !line.starts_with("h264")
            || !(line.contains("yuv420p,") || line.contains("yuv420p(") || line.contains("yuvj420p"))
            || !(container.contains("mp4") || container.contains("mov")),
        media: Media {
            width,
            height,
            duration,
            fps: exact_fps(fps.min(120.0)),
            has_audio: Regex::new(r"Stream #0:\d+.*?: Audio:").unwrap().is_match(info),
            hdr,
        },
    })
}

pub fn probe(file: &Path) -> Result<Probe> {
    let output = command()?.arg("-i").arg(file).output().map_err(|e| e.to_string())?;
    let info = String::from_utf8_lossy(&output.stderr);
    if info.contains("Invalid data found") {
        return Err("El archivo está dañado o no es un video.".into());
    }
    let mut probe = parse_probe(&info)?;
    // La pista de audio puede durar más que la imagen; manda la imagen.
    let output = command()?
        .args(["-v", "info", "-i"]).arg(file)
        .args(["-map", "0:v:0", "-c", "copy", "-f", "null", "-"])
        .output().map_err(|e| e.to_string())?;
    let log = String::from_utf8_lossy(&output.stderr);
    let time = Regex::new(r"time=(\d+):(\d+):([\d.]+)").unwrap();
    if let Some(c) = time.captures_iter(&log).last() {
        let video = seconds(&c[1], &c[2], &c[3]);
        // FFmpeg cuenta hasta el último paquete en orden de lectura, un poco antes del final de la imagen.
        if video > 0.0 && (probe.full == 0.0 || video < probe.full - 0.25) {
            probe.full = video;
        }
        if video > 0.0 && (probe.media.duration == 0.0 || video < probe.media.duration) {
            probe.media.duration = video;
        }
    }
    if probe.media.duration <= 0.0 {
        return Err("No se pudo leer la duración del video.".into());
    }
    Ok(probe)
}

/// Convierte HDR (iPhone, por ejemplo) a color estándar sin que quede lavado.
pub fn color_filter(media: &Media) -> &'static str {
    if media.hdr {
        "zscale=t=linear:npl=203,format=gbrpf32le,zscale=p=bt709,tonemap=hable:desat=0,zscale=t=bt709:m=bt709:r=tv,format=yuv420p"
    } else {
        "format=yuv420p"
    }
}

/// Copia ligera para lo que la ventana no reproduce (HEVC, 10 bits, MKV…).
pub fn make_proxy(file: &Path, media: &Media, output: &Path, cancel: &AtomicBool, mut progress: impl FnMut(f64)) -> Result<()> {
    match encode_proxy(file, media, output, gpu::encoder(), cancel, &mut progress) {
        Err(e) if e != CANCELLED && gpu::encoder().gpu => encode_proxy(file, media, output, &gpu::SOFTWARE, cancel, &mut progress),
        result => result,
    }
}

fn encode_proxy(
    file: &Path, media: &Media, output: &Path, encoder: &gpu::Encoder, cancel: &AtomicBool, progress: &mut impl FnMut(f64),
) -> Result<()> {
    let mut c = tracked()?;
    let scale = "scale='if(gt(iw,ih),-2,min(720,iw))':'if(gt(iw,ih),min(720,ih),-2)'";
    c.args(["-y", "-hwaccel", "auto", "-i"]).arg(file)
        .args(["-map", "0:v:0", "-map", "0:a:0?", "-vf", &format!("{scale},{}", color_filter(media))])
        .args(["-c:v", encoder.name]).args(encoder.quality).args(["-g", "15", "-c:a", "aac", "-ac", "2", "-movflags", "+faststart"])
        .arg(output);
    run(c, media.duration, cancel, progress)
}

/// Copia el video sin recomprimirlo y le pone otro audio.
pub fn replace_audio(video: &Path, audio: &Path, output: &Path, duration: f64, cancel: &AtomicBool, progress: impl FnMut(f64)) -> Result<()> {
    let partial = output.with_extension("parte.mp4");
    let mut c = tracked()?;
    c.args(["-y", "-i"]).arg(video).arg("-i").arg(audio)
        .args(["-map", "0:v:0", "-map", "1:a:0", "-c:v", "copy", "-c:a", "aac", "-b:a", "192k", "-movflags", "+faststart"])
        .arg(&partial);
    let result = run(c, duration, cancel, progress)
        .and_then(|_| fs::rename(&partial, output).map_err(|e| format!("No se pudo guardar la vista previa: {e}")));
    if result.is_err() {
        let _ = fs::remove_file(&partial);
    }
    result
}

pub fn thumbnail(file: &Path, media: &Media, output: &Path) -> Result<()> {
    let mut c = tracked()?;
    c.args(["-y", "-ss", &format!("{:.2}", (media.duration * 0.2).min(5.0)), "-i"]).arg(file)
        .args(["-frames:v", "1", "-vf", &format!("scale=-2:180,{}", color_filter(media)), "-q:v", "4"])
        .arg(output);
    run(c, 1.0, &AtomicBool::new(false), |_| {})
}

/// Audio crudo de 32 bits, alineado con el inicio del video.
pub fn extract_pcm(file: &Path, rate: u32, channels: u16, filter: &str) -> Result<Vec<f32>> {
    let output = command()?
        .args(["-v", "error", "-i"]).arg(file)
        .args(["-map", "0:a:0", "-ac", &channels.to_string(), "-ar", &rate.to_string()])
        .args(["-af", &format!("aresample=async=1:first_pts=0{filter}"), "-f", "f32le", "pipe:1"])
        .output().map_err(|e| e.to_string())?;
    if !output.status.success() {
        let text = String::from_utf8_lossy(&output.stderr).into_owned();
        return Err(format!("No se pudo leer el audio: {}", text.lines().last().unwrap_or("")));
    }
    Ok(output.stdout.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect())
}
