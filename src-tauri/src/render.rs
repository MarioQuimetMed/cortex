//! Exporta un MP4 terminado: cortes, subtítulos y efectos de sonido.
use crate::{capcut::rgb, ffmpeg, fonts::Font, gpu, model::*, sfx, voice};
use std::{fs, path::{Path, PathBuf}, sync::atomic::AtomicBool};

/// Altura del texto respecto a la del video. CapCut usa una unidad propia; esto la aproxima.
pub fn font_scale(media: &Media, style: &Style) -> f64 {
    style.size / if media.height > media.width { 190.0 } else { 110.0 }
}

fn color(hex: &str) -> String {
    let [r, g, b] = rgb(hex);
    format!("&H{b:02X}{g:02X}{r:02X}&")
}

fn timestamp(t: f64) -> String {
    let cs = (t * 100.0).round() as u64;
    format!("{}:{:02}:{:02}.{:02}", cs / 360_000, cs / 6000 % 60, cs / 100 % 60, cs % 100)
}

/// libass mide la fuente por su altura total; el diseño, por el cuadratín.
fn font_ratio(font: Option<&Font>) -> f64 {
    font.and_then(|f| fs::read(f.path()).ok())
        .and_then(|data| {
            let face = ttf_parser::Face::parse(&data, 0).ok()?;
            let os2 = face.tables().os2?;
            let height = os2.windows_ascender() as f64 - os2.windows_descender() as f64;
            Some(height / face.units_per_em() as f64)
        })
        .unwrap_or(1.2)
}

pub fn subtitles(media: &Media, montage: &Montage, style: &Style, font: Option<&Font>) -> String {
    let em = font_scale(media, style) * media.height as f64;
    let size = em * font_ratio(font);
    let margin = media.width as f64 * 0.09;
    let (family, bold) = font.map_or(("Arial", -1), |f| (f.css, if f.weight == 700 { -1 } else { 0 }));
    let mut ass = format!(
        "[Script Info]\nScriptType: v4.00+\nPlayResX: {w}\nPlayResY: {h}\nWrapStyle: 1\nScaledBorderAndShadow: yes\n\n\
         [V4+ Styles]\nFormat: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, \
         Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n\
         Style: T,{family},{size:.1},{fill},{fill},{stroke},&H0&,{bold},0,0,0,100,100,0,0,1,{outline:.1},0,5,{margin:.0},{margin:.0},0,1\n\n\
         [Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n",
        w = media.width, h = media.height, fill = color(&style.color), stroke = color(&style.stroke_color), outline = em * 0.07,
    );
    let x = media.width as f64 / 2.0;
    let y = (1.0 - style.position_y) / 2.0 * media.height as f64;
    for (index, c) in montage.captions.iter().enumerate() {
        let mut text = String::new();
        for (i, w) in c.words.iter().enumerate() {
            if i > 0 {
                text += " ";
            }
            // Las llaves y barras tienen significado en ASS.
            let clean = w.text.replace('{', "(").replace('}', ")").replace('\\', "/").replace('\n', " ");
            if w.highlight {
                text += &format!("{{\\c{}\\fs{:.1}}}{clean}{{\\c{}\\fs{size:.1}}}", color(&style.highlight_color), size * 1.15, color(&style.color));
            } else {
                text += &clean;
            }
        }
        let mut line = |start: f64, end: f64, tags: String| {
            ass += &format!("Dialogue: 0,{},{},T,,0,0,0,,{{{tags}}}{text}\n", timestamp(start), timestamp(end));
        };
        let still = format!("\\pos({x:.0},{y:.0})");
        let (dx, dy) = style.animation.offset(index);
        match style.animation {
            Animation::Pop if c.end - c.start > 0.18 => {
                line(c.start, c.end, still + "\\fscx80\\fscy80\\t(0,80,\\fscx107\\fscy107)\\t(80,160,\\fscx100\\fscy100)");
            }
            Animation::None | Animation::Pop => line(c.start, c.end, still),
            _ if c.end - c.start < 0.1 => line(c.start, c.end, still),
            _ => {
                // ASS solo mueve en línea recta y a velocidad fija: varios tramos seguidos imitan la curva.
                // Sus tiempos van en centésimas, así que los tramos también, para que no quede ni un fotograma vacío.
                let start = (c.start * 100.0).round() / 100.0;
                let step = (Animation::seconds(c.end - start) / Animation::STEPS as f64 * 100.0).floor().max(1.0) / 100.0;
                let point = |i: usize| {
                    let left = Animation::remaining(i as f64 / Animation::STEPS as f64);
                    format!("{:.1},{:.1}", x + dx * left * media.width as f64, y - dy * left * media.height as f64)
                };
                let alpha = |i: usize| (255.0 * (1.0 - 2.0 * i as f64 / Animation::STEPS as f64).max(0.0)).round() as u8;
                for i in 0..Animation::STEPS {
                    let from = start + step * i as f64;
                    line(from, from + step, format!(
                        "\\move({},{})\\alpha&H{:02X}&\\t(\\alpha&H{:02X}&)", point(i), point(i + 1), alpha(i), alpha(i + 1),
                    ));
                }
                line(start + step * Animation::STEPS as f64, c.end, still);
            }
        }
    }
    ass
}

/// Monta el audio muestra a muestra, para que no se desfase de la imagen en cada corte.
pub fn mix_audio(source: &[f32], montage: &Montage, effect: &[f32], volume: f64) -> Vec<f32> {
    let rate = sfx::RATE as f64;
    let at = |t: f64| (t * rate).round() as usize;
    let fade = at(0.004);
    let total = at(montage.duration);
    let mut out = vec![0.0f32; total * 2];
    for c in &montage.clips {
        let (from, to) = (at(c.source.start), at(c.source.end));
        let base = at(c.at);
        let length = to - from;
        for i in 0..length {
            let (s, o) = ((from + i) * 2, (base + i) * 2);
            if s + 1 >= source.len() || o + 1 >= out.len() {
                break;
            }
            let gain = (i.min(length - 1 - i) as f32 / fade as f32).min(1.0);
            out[o] = source[s] * gain;
            out[o + 1] = source[s + 1] * gain;
        }
    }
    for (n, t) in montage.sounds.iter().enumerate() {
        let start = at(*t);
        let end = montage.sounds.get(n + 1).map_or(total, |t| at(*t)).min(total);
        for (i, s) in effect.iter().enumerate().take_while(|(i, _)| start + i < end) {
            let v = s * volume as f32;
            out[(start + i) * 2] += v;
            out[(start + i) * 2 + 1] += v;
        }
    }
    out
}

/// Suma balanceada: FFmpeg limita la profundidad de sus expresiones.
fn frames_expression(ranges: &[(i64, i64)]) -> String {
    match ranges {
        [] => "0".into(),
        [(a, b)] => format!("between(n,{a},{b})"),
        _ => {
            let (left, right) = ranges.split_at(ranges.len() / 2);
            format!("({}+{})", frames_expression(left), frames_expression(right))
        }
    }
}

pub fn video_filter(media: &Media, montage: &Montage) -> String {
    let fps = media.fps;
    let ranges: Vec<(i64, i64)> = montage.clips.iter()
        .map(|c| ((c.source.start * fps).round() as i64, (c.source.end * fps).round() as i64 - 1))
        .collect();
    // x264 en 4:2:0 necesita medidas pares.
    let mut filter = format!(
        "fps={fps:.6}:start_time=0,select='{}',setpts=N/({fps:.6}*TB),{},crop=trunc(iw/2)*2:trunc(ih/2)*2",
        frames_expression(&ranges), ffmpeg::color_filter(media),
    );
    if !montage.captions.is_empty() {
        filter += ",ass=subtitulos.ass";
    }
    filter
}

pub struct Job<'a> {
    pub source: &'a Path,
    /// Voz ya limpia; `None` para usar el audio del video.
    pub voice: Option<&'a Path>,
    pub media: &'a Media,
    pub montage: &'a Montage,
    pub settings: &'a Settings,
    pub font: Option<&'a Font>,
    pub output: &'a Path,
}

pub fn export(job: &Job, work: &Path, cancel: &AtomicBool, mut progress: impl FnMut(f64)) -> Result<()> {
    let fail = |e: std::io::Error| format!("No se pudo preparar la exportación: {e}");
    fs::create_dir_all(work).map_err(fail)?;
    fs::write(work.join("subtitulos.ass"), subtitles(job.media, job.montage, &job.settings.style, job.font)).map_err(fail)?;
    fs::write(work.join("filtro.txt"), video_filter(job.media, job.montage)).map_err(fail)?;
    if job.media.has_audio {
        let source = ffmpeg::extract_pcm(job.voice.unwrap_or(job.source), sfx::RATE, 2, "")?;
        let effect = sfx::find(&job.settings.sfx).map(sfx::samples).unwrap_or_default();
        let mut mix = mix_audio(&source, job.montage, &effect, job.settings.sfx_volume);
        voice::limit(&mut mix, 0.98); // la voz y un efecto juntos pueden saturar
        sfx::write_wav(&work.join("audio.wav"), &mix, 2)?;
    }
    progress(0.03);

    let result = match encode(job, work, gpu::encoder(), cancel, &mut progress) {
        // La tarjeta puede rechazar un tamaño concreto o quedarse sin memoria.
        Err(e) if e != ffmpeg::CANCELLED && gpu::encoder().gpu => encode(job, work, &gpu::SOFTWARE, cancel, &mut progress),
        result => result,
    };
    let partial = partial(job.output);
    let result = result.and_then(|_| fs::rename(&partial, job.output).map_err(|e| format!("No se pudo guardar el MP4: {e}")));
    if result.is_err() {
        let _ = fs::remove_file(&partial);
    }
    result
}

fn partial(output: &Path) -> PathBuf {
    output.with_extension("parte.mp4")
}

fn encode(job: &Job, work: &Path, encoder: &gpu::Encoder, cancel: &AtomicBool, progress: &mut impl FnMut(f64)) -> Result<()> {
    let mut c = ffmpeg::tracked()?;
    // Rutas relativas: el filtro `ass` no admite bien "C:\...".
    c.current_dir(work).args(["-y", "-hwaccel", "auto", "-i"]).arg(job.source);
    if job.media.has_audio {
        c.args(["-i", "audio.wav", "-map", "0:v:0", "-map", "1:a:0", "-c:a", "aac", "-b:a", "192k"]);
    } else {
        c.args(["-map", "0:v:0"]);
    }
    c.args(["-/filter:v", "filtro.txt", "-r", &format!("{:.6}", job.media.fps)])
        .args(["-c:v", encoder.name]).args(encoder.quality).args(["-movflags", "+faststart"])
        .args(if job.media.hdr { &["-color_primaries", "bt709", "-color_trc", "bt709", "-colorspace", "bt709"][..] } else { &[] })
        .arg(partial(job.output));
    ffmpeg::run(c, job.montage.duration, cancel, |p| progress(0.03 + p * 0.97))
}
