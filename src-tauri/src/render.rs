//! Exporta un MP4 terminado: cortes, subtítulos y efectos de sonido.
use crate::{capcut::rgb, captions, ffmpeg, gpu, model::*, sfx, voice};
use std::{collections::HashMap, fs, path::{Path, PathBuf}, sync::atomic::AtomicBool};

fn color(hex: &str) -> String {
    let [r, g, b] = rgb(hex);
    format!("&H{b:02X}{g:02X}{r:02X}&")
}

/// `cs` va en centésimas de segundo, la precisión de ASS.
fn timestamp(cs: i64) -> String {
    format!("{}:{:02}:{:02}.{:02}", cs / 360_000, cs / 6000 % 60, cs / 100 % 60, cs % 100)
}

/// Capa de una palabra: el brillo va debajo de todo, luego los bordes y encima las letras.
struct Layer {
    order: u8,
    fill: String,
    stroke: String,
    outline: f64,
    blur: f64,
    alpha: f64,
}

pub fn subtitles(montage: &Montage, style: &Style) -> String {
    let [w, h] = montage.canvas;
    let mut ass = format!(
        "[Script Info]\nScriptType: v4.00+\nPlayResX: {w}\nPlayResY: {h}\nWrapStyle: 2\nScaledBorderAndShadow: yes\n\n\
         [V4+ Styles]\nFormat: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, \
         Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n\
         Style: T,Arial,20,&HFFFFFF&,&HFFFFFF&,&H0&,&H0&,0,0,0,0,100,100,0,0,1,0,0,5,0,0,0,1\n\n\
         [Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n",
    );
    let fonts = [false, true].map(|highlight| {
        let font = captions::font(style, highlight);
        let family = font.as_ref().map_or("Arial".into(), |f| f.name.replace(['{', '}', '\\'], ""));
        (family, captions::metrics(font.as_deref()).ratio())
    });
    let cs = |t: f64| (t * 100.0).round() as i64;
    for (index, c) in montage.captions.iter().enumerate() {
        for word in &c.words {
            let (family, ratio) = &fonts[usize::from(word.highlight)];
            // Las llaves y barras tienen significado en ASS.
            let text = word.text.replace('{', "(").replace('}', ")").replace('\\', "/").replace('\n', " ");
            let timing = captions::timing(style, c, word);
            // Los tiempos se redondean igual para todos: así no queda ni un fotograma vacío.
            let mut times: Vec<i64> = captions::breakpoints(&timing).into_iter().map(cs).collect();
            if style.karaoke {
                times.extend([word.start, word.end].map(cs).into_iter().filter(|t| *t > cs(timing.start) && *t < cs(timing.end)));
                times.sort_unstable();
            }
            times.dedup();
            for pair in times.windows(2) {
                let [a, b] = [pair[0], pair[1]].map(|t| captions::pose(style, montage.canvas, c, index, word, (t as f64 / 100.0).clamp(timing.start, timing.end)));
                let lit = captions::lit(style, word, (pair[0] + pair[1]) as f64 / 200.0);
                let fill = color(if lit { &style.highlight_color } else { &style.color });
                let stroke = color(&style.stroke_color);
                let outline = word.size * 0.07 * style.stroke.clamp(0.0, 3.0);
                let mut layers = vec![];
                if lit && style.glow > 0.0 {
                    let (glow, shine) = (style.glow.min(1.0), color(&style.glow_color));
                    for (width, blur, alpha) in [(0.10, 0.22, 0.6), (0.05, 0.08, 0.85)] {
                        layers.push(Layer {
                            order: 0, fill: shine.clone(), stroke: shine.clone(), alpha, outline: word.size * width * glow, blur: word.size * blur * glow,
                        });
                    }
                }
                if a.blur + b.blur > 0.0 && outline > 0.0 {
                    // Con borde, `blur` solo desenfoca el borde: las letras van aparte.
                    layers.push(Layer { order: 1, fill: stroke.clone(), stroke: stroke.clone(), outline, blur: 0.0, alpha: 1.0 });
                    layers.push(Layer { order: 2, fill, stroke, outline: 0.0, blur: 0.0, alpha: 1.0 });
                } else {
                    layers.push(Layer { order: 2, fill, stroke, outline, blur: 0.0, alpha: 1.0 });
                }
                for layer in layers {
                    let look = |p: &captions::Pose| format!(
                        "\\fscx{s:.1}\\fscy{s:.1}\\frz{:.2}\\blur{:.2}\\alpha&H{:02X}&",
                        -p.angle, (p.blur + layer.blur).min(100.0), (255.0 * (1.0 - p.alpha * layer.alpha)).round() as u8, s = p.scale * 100.0,
                    );
                    let place = if (a.x - b.x).abs() + (a.y - b.y).abs() < 0.05 {
                        format!("\\pos({:.1},{:.1})", a.x, a.y)
                    } else {
                        format!("\\move({:.1},{:.1},{:.1},{:.1})", a.x, a.y, b.x, b.y)
                    };
                    let (from, to) = (look(&a), look(&b));
                    let change = if from == to { String::new() } else { format!("\\t({to})") };
                    ass += &format!(
                        "Dialogue: {},{},{},T,,0,0,0,,{{{place}\\fn{family}\\b0\\fs{:.1}\\1c{}\\3c{}\\bord{:.1}{from}{change}}}{text}\n",
                        layer.order, timestamp(pair[0]), timestamp(pair[1]), word.size * ratio, layer.fill, layer.stroke, layer.outline,
                    );
                }
            }
        }
    }
    ass
}

/// Los mismos subtítulos en un archivo aparte, para subirlo a YouTube o a otro editor.
pub fn srt(captions: &[Caption]) -> String {
    let time = |t: f64| {
        let ms = (t * 1000.0).round() as i64;
        format!("{:02}:{:02}:{:02},{:03}", ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000)
    };
    let text = |c: &Caption| c.words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ");
    captions.iter().enumerate().map(|(i, c)| format!("{}\r\n{} --> {}\r\n{}\r\n\r\n", i + 1, time(c.start), time(c.end), text(c))).collect()
}

/// Monta el audio muestra a muestra, para que no se desfase de la imagen en cada corte.
pub fn mix_audio(source: &[f32], montage: &Montage, volume: f64) -> Vec<f32> {
    let rate = sfx::RATE as f64;
    let at = |t: f64| (t * rate).round() as usize;
    let fade = at(0.004);
    let total = at(montage.duration);
    let mut out = vec![0.0f32; total * 2];
    // Donde el original sigue sin cortes no hay nada que suavizar.
    let joined = |a: Option<&Clip>, b: Option<&Clip>| matches!((a, b), (Some(a), Some(b)) if (a.source.end - b.source.start).abs() < 1e-6);
    for (n, c) in montage.clips.iter().enumerate() {
        let before = joined(n.checked_sub(1).and_then(|p| montage.clips.get(p)), Some(c));
        let after = joined(Some(c), montage.clips.get(n + 1));
        let (from, to) = (at(c.source.start), at(c.source.end));
        let base = at(c.at);
        let length = to - from;
        for i in 0..length {
            let (s, o) = ((from + i) * 2, (base + i) * 2);
            if s + 1 >= source.len() || o + 1 >= out.len() {
                break;
            }
            let edge = (if before { fade } else { i }).min(if after { fade } else { length - 1 - i });
            let gain = (edge as f32 / fade as f32).min(1.0);
            out[o] = source[s] * gain;
            out[o + 1] = source[s + 1] * gain;
        }
    }
    let mut made: HashMap<&str, Vec<f32>> = HashMap::new();
    for (n, sound) in montage.sounds.iter().enumerate() {
        let start = at(sound.at);
        let end = montage.sounds.get(n + 1).map_or(total, |s| at(s.at)).min(total);
        let effect = made.entry(&sound.id).or_insert_with(|| sfx::audio(&sound.id));
        for (i, s) in effect.iter().enumerate().take_while(|(i, _)| start + i < end) {
            // Uno largo se corta cuando empieza el siguiente: se apaga antes para que no chasquee.
            let left = (end - start - i) as f32 / fade as f32;
            let v = s * volume as f32 * left.min(1.0);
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

/// Clips seguidos que FFmpeg puede sacar en una sola pasada: van hacia delante y con el mismo giro y tamaño.
pub fn runs(clips: &[Clip]) -> Vec<&[Clip]> {
    clips.chunk_by(|a, b| b.source.start > a.source.end - 1e-6 && a.turn == b.turn && (a.scale - b.scale).abs() < 1e-9).collect()
}

/// Gira y encaja la imagen en el cuadro final, con bandas negras donde no llega.
fn transform(media: &Media, canvas: [u32; 2], clip: &Clip) -> String {
    let (w, h) = (media.width & !1, media.height & !1);
    if clip.turn == 0 && (clip.scale - 1.0).abs() < 1e-6 && canvas == [w, h] {
        return "crop=trunc(iw/2)*2:trunc(ih/2)*2".into(); // x264 en 4:2:0 necesita medidas pares
    }
    let turn = match clip.turn {
        90 => "transpose=1,",
        180 => "hflip,vflip,",
        270 => "transpose=2,",
        _ => "",
    };
    let even = |v: f64| ((v / 2.0).round() as u32 * 2).max(2);
    let (across, down) = if clip.turn % 180 == 90 { (h, w) } else { (w, h) };
    // Se recorta antes de ampliar: así no se calculan puntos que no se van a ver.
    // Al redondear a medidas pares, `scale` marcaría puntos no cuadrados: `setsar` lo evita.
    let seen = |size: u32, room: u32| even((room as f64 / clip.scale).min(size as f64)).min(size);
    let (x, y) = (seen(across, canvas[0]), seen(down, canvas[1]));
    let (sx, sy) = (even(x as f64 * clip.scale).min(canvas[0]), even(y as f64 * clip.scale).min(canvas[1]));
    format!("{turn}crop={x}:{y},scale={sx}:{sy},setsar=1,pad={}:{}:(ow-iw)/2:(oh-ih)/2", canvas[0], canvas[1])
}

/// Fotogramas del original, del primero (incluido) al último (excluido).
fn frames(clip: &Clip, fps: f64) -> (i64, i64) {
    ((clip.source.start * fps).round() as i64, (clip.source.end * fps).round() as i64)
}

/// La carpeta lleva las fuentes que se usan: así no hace falta que estén instaladas.
const SUBTITLES: &str = "ass=subtitulos.ass:fontsdir=fuentes";

/// `first` es el fotograma del original en el que empieza a leerse.
pub fn video_filter(media: &Media, montage: &Montage, run: &[Clip], first: i64) -> String {
    let fps = media.fps;
    let ranges: Vec<(i64, i64)> = run.iter().map(|c| frames(c, fps)).map(|(a, b)| (a - first, b - 1 - first)).collect();
    let whole = run.len() == montage.clips.len();
    // Si a un video le falta el último fotograma, se repite: las partes deben durar lo exacto para unirlas sin desfase.
    let spare = if whole { "" } else { ",tpad=stop_mode=clone:stop_duration=1" };
    let mut filter = format!(
        "fps={fps:.6}:start_time=0{spare},select='{}',setpts=N/({fps:.6}*TB),{},{}",
        frames_expression(&ranges), ffmpeg::color_filter(media), transform(media, montage.canvas, &run[0]),
    );
    if !whole {
        filter += ",setsar=1";
    }
    if !montage.captions.is_empty() {
        filter += &if whole {
            format!(",{SUBTITLES}")
        } else {
            let at = (run[0].at * fps).round() as i64;
            format!(",setpts=(N+{at})/({fps:.6}*TB),{SUBTITLES},setpts=N/({fps:.6}*TB)")
        };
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
    pub output: &'a Path,
}

pub fn export(job: &Job, work: &Path, cancel: &AtomicBool, mut progress: impl FnMut(f64)) -> Result<()> {
    let fail = |e: std::io::Error| format!("No se pudo preparar la exportación: {e}");
    fs::create_dir_all(work).map_err(fail)?;
    fs::write(work.join("subtitulos.ass"), subtitles(job.montage, &job.settings.style)).map_err(fail)?;
    let fonts = work.join("fuentes");
    fs::create_dir_all(&fonts).map_err(fail)?;
    for font in [false, true].into_iter().filter_map(|highlight| captions::font(&job.settings.style, highlight)) {
        fs::copy(&font.path, fonts.join(font.path.file_name().unwrap_or_default())).map_err(|e| format!("No se pudo leer la fuente {}: {e}", font.label))?;
    }
    if job.media.has_audio {
        let source = ffmpeg::extract_pcm(job.voice.unwrap_or(job.source), sfx::RATE, 2, "")?;
        let mut mix = mix_audio(&source, job.montage, job.settings.sfx_volume);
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
    let fps = job.media.fps;
    let runs = runs(&job.montage.clips);
    let write = |name: &str, text: String| fs::write(work.join(name), text).map_err(|e| format!("No se pudo preparar la exportación: {e}"));
    // Rutas relativas: el filtro `ass` no admite bien "C:\...".
    let start = || ffmpeg::tracked().map(|mut c| { c.current_dir(work).arg("-y"); c });
    let video = |c: &mut std::process::Command| {
        c.args(["-/filter:v", "filtro.txt", "-r", &format!("{fps:.6}")]).args(["-c:v", encoder.name]).args(encoder.quality)
            .args(if job.media.hdr { &["-color_primaries", "bt709", "-color_trc", "bt709", "-colorspace", "bt709"][..] } else { &[] });
    };
    let audio = |c: &mut std::process::Command| {
        if job.media.has_audio {
            c.args(["-i", "audio.wav", "-map", "0:v:0", "-map", "1:a:0", "-c:a", "aac", "-b:a", "192k"]);
        } else {
            c.args(["-map", "0:v:0"]);
        }
    };
    if let [run] = runs[..] {
        write("filtro.txt", video_filter(job.media, job.montage, run, 0))?;
        let mut c = start()?;
        c.args(["-hwaccel", "auto", "-i"]).arg(job.source);
        audio(&mut c);
        video(&mut c);
        c.args(["-movflags", "+faststart"]).arg(partial(job.output));
        return ffmpeg::run(c, job.montage.duration, cancel, |p| progress(0.03 + p * 0.97));
    }
    // Con trozos movidos o girados, cada uno se saca por separado y luego se unen sin recomprimir.
    let mut list = String::new();
    for (i, run) in runs.iter().enumerate() {
        let first = frames(&run[0], fps).0;
        let last = frames(&run[run.len() - 1], fps).1;
        let count: i64 = run.iter().map(|c| frames(c, fps)).map(|(a, b)| b - a).sum();
        write("filtro.txt", video_filter(job.media, job.montage, run, first))?;
        let mut c = start()?;
        if first > 0 {
            // Un poco antes del fotograma, para que el redondeo no se lo salte.
            c.args(["-ss", &format!("{:.6}", (first as f64 - 0.25) / fps)]);
        }
        c.args(["-t", &format!("{:.6}", (last - first) as f64 / fps + 1.0), "-hwaccel", "auto", "-i"]).arg(job.source).args(["-map", "0:v:0"]);
        video(&mut c);
        c.args(["-frames:v", &count.to_string(), "-bf", "0"]).arg(format!("parte{i}.mov"));
        let (at, length) = (run[0].at, count as f64 / fps);
        ffmpeg::run(c, length, cancel, |p| progress(0.03 + 0.92 * (at + p * length) / job.montage.duration))?;
        list += &format!("file 'parte{i}.mov'\n");
    }
    write("partes.txt", list)?;
    let mut c = start()?;
    c.args(["-f", "concat", "-safe", "0", "-i", "partes.txt"]);
    audio(&mut c);
    c.args(["-c:v", "copy", "-movflags", "+faststart"]).arg(partial(job.output));
    ffmpeg::run(c, job.montage.duration, cancel, |p| progress(0.95 + p * 0.05))
}
