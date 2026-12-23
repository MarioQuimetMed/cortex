//! Recorre el motor completo con un video real: cargo run --release --example medir -- video.mp4 [salida.mp4]
use cortex_lib::{ffmpeg, fillers, gpu, model::*, render, repeats, speech, timeline, whisper};
use std::{path::Path, sync::atomic::AtomicBool, time::Instant};

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let (file, go) = (Path::new(&args[1]), AtomicBool::new(false));
    let t = Instant::now();
    let probe = ffmpeg::probe(file)?;
    println!("{:?} copia={} ({:.1?})", probe.media, probe.needs_proxy, t.elapsed());
    let pcm = ffmpeg::extract_pcm(file, speech::RATE, 1, ",highpass=f=80")?;
    let found = speech::without_noise(&pcm, speech::detect(&pcm), &[0.0]);
    let spans = speech::transcription_spans(&found);
    let t = Instant::now();
    let model = whisper::Transcriber::load(whisper::Model::find(&std::env::var("MODELO").unwrap_or_default()))?;
    println!("modelo cargado en {:.1?}, dispositivo: {:?}", t.elapsed(), model.device);
    let t = Instant::now();
    let raw = model.transcribe(&pcm, &found, &spans, "es", &std::env::var("NOMBRES").unwrap_or_default(), &go, |_| {})?;
    println!("transcrito en {:.1?} para {:.1} s de video", t.elapsed(), probe.media.duration);
    let mut words = repeats::to_words(raw, &spans.iter().map(|s| s.start).collect::<Vec<_>>());
    fillers::mark_fillers(&mut words, "es");
    repeats::mark_repeats(&mut words);
    timeline::auto_highlight(&mut words);
    for w in &words {
        print!("{}{:.2}-{:.2} {}  ", if w.cut.is_some() { "~" } else { "" }, w.start, w.end, w.text);
    }
    let montage = timeline::build_montage(&words, &found, &probe.media, &Settings::default(), &[], &[]);
    println!("\nclips: {:?}", montage.clips.iter().map(|c| format!("{:.2}-{:.2}", c.source.start, c.source.end)).collect::<Vec<_>>());
    println!("montaje: {:.2} s", montage.duration);
    if let Some(output) = args.get(2) {
        let t = Instant::now();
        let job = render::Job { source: file, voice: None, media: &probe.media, montage: &montage, settings: &Settings::default(), output: Path::new(output) };
        render::export(&job, &std::env::temp_dir().join("cortex-medir"), &go, |_| {})?;
        println!("MP4 en {:.1?} con {}", t.elapsed(), gpu::encoder().name);
    }
    Ok(())
}
