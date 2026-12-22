use cortex_lib::{capcut, ffmpeg, fonts, model::*, render, repeats::*, sfx, speech, timeline::*};
use std::path::Path;

/// Cada palabra dura 0,3 s y cada frase va seguida de 1 s de silencio.
fn script(phrases: &[&str]) -> (Vec<Word>, Vec<Interval>, f64) {
    let (mut t, mut speech, mut raw) = (1.0, vec![], vec![]);
    for p in phrases {
        let start = t;
        for text in p.split(' ') {
            raw.push(RawWord { text: text.into(), start: t, end: t + 0.3 });
            t += 0.3;
        }
        speech.push(Interval { start, end: t });
        t += 1.0;
    }
    let mut words = to_words(raw, &speech.iter().map(|s| s.start).collect::<Vec<_>>());
    mark_repeats(&mut words);
    (words, speech, t)
}
fn kept(phrases: &[&str]) -> String {
    script(phrases).0.iter().filter(|w| w.cut.is_none()).map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ")
}
fn media(duration: f64, fps: f64) -> Media {
    Media { width: 1080, height: 1920, duration, fps, has_audio: true, hdr: false }
}
const PACES: [Pace; 4] = [Pace::Off, Pace::Soft, Pace::Normal, Pace::Aggressive];

#[test]
fn conserva_solo_la_ultima_toma() {
    assert_eq!(kept(&["Hoy les voy a mos", "Hoy les voy a mostrar", "Hoy les voy a mostrar un truco"]), "Hoy les voy a mostrar un truco");
}
#[test]
fn quita_una_toma_partida_en_varias_frases() {
    assert_eq!(kept(&["Hoy les voy a mostrar", "cómo editar vid", "Hoy les voy a mostrar cómo editar videos"]), "Hoy les voy a mostrar cómo editar videos");
}
#[test]
fn quita_solo_el_final_si_solo_se_repitio_el_final() {
    assert_eq!(kept(&["Hoy veremos cómo editar rápido", "cómo editar rápido y bien"]), "Hoy veremos cómo editar rápido y bien");
}
#[test]
fn quita_tartamudeos() {
    assert_eq!(kept(&["quiero que quiero que veas esto"]), "quiero que veas esto");
}
#[test]
fn respeta_recursos_retoricos_y_enfasis() {
    for p in [&["No es caro.", "No es difícil."][..], &["Es muy muy bueno"], &["Vas a ganar tiempo", "Vas a ganar dinero"]] {
        assert_eq!(kept(p), p.join(" "));
    }
}

#[test]
fn clips_contiguos_en_fotogramas_exactos_y_sin_lo_cortado() {
    let (mut words, speech, duration) = script(&["uno dos tres cuatro", "cinco seis siete", "ocho nueve diez"]);
    words.iter_mut().filter(|w| w.phrase == 1).for_each(|w| w.cut = Some(CutReason::Manual));
    for pace in PACES {
        let clips = build_clips(&words, &speech, duration, 30.0, pace);
        let mut at = 0.0;
        for c in &clips {
            assert!((c.at - at).abs() < 1e-6);
            assert!((c.source.start * 30.0 - (c.source.start * 30.0).round()).abs() < 1e-6);
            assert!(c.source.end <= speech[1].start || c.source.start >= speech[1].end, "{pace:?} conserva voz cortada");
            at += c.source.end - c.source.start;
        }
        for i in [0, 2] {
            assert!(clips.iter().any(|c| c.source.start <= speech[i].start && c.source.end >= speech[i].end), "{pace:?} recorta voz");
        }
    }
}
#[test]
fn mas_ritmo_da_montajes_mas_cortos() {
    let (words, speech, duration) = script(&["uno dos", "tres cuatro", "cinco seis"]);
    let lengths = PACES.map(|p| total_duration(&build_clips(&words, &speech, duration, 30.0, p)));
    assert!(lengths.windows(2).all(|w| w[0] > w[1]), "{lengths:?}");
}
#[test]
fn cortarlo_todo_deja_el_montaje_vacio() {
    let (mut words, speech, duration) = script(&["uno dos", "tres"]);
    words.iter_mut().for_each(|w| w.cut = Some(CutReason::Manual));
    let montage = build_montage(&words, &speech, &media(duration, 30.0), &Settings::default());
    assert!(montage.clips.is_empty() && montage.captions.is_empty());
}
#[test]
fn traduce_tiempos_del_original_al_montaje() {
    let clip = |a, b, at| Clip { source: Interval { start: a, end: b }, at };
    let clips = [clip(1.0, 2.0, 0.0), clip(5.0, 6.0, 1.0)];
    assert_eq!(to_timeline(5.5, &clips), 1.5);
    assert_eq!(to_timeline(4.9, &clips), 1.0);
}

#[test]
fn detecta_voz_entre_silencio_con_ruido() {
    let pcm: Vec<f32> = (0..64_000)
        .map(|i| (i as f32 * 1.7).sin() * 0.001 + if (16_000..40_000).contains(&i) { (i as f32 * 0.1).sin() * 0.3 } else { 0.0 })
        .collect();
    let found = speech::detect(&pcm);
    assert_eq!(found.len(), 1);
    assert!((found[0].start - 1.0).abs() < 0.05 && (found[0].end - 2.5).abs() < 0.05);
    assert!(speech::detect(&vec![0.0; 32_000]).is_empty());
    assert!(speech::detect(&[]).is_empty());
}
#[test]
fn tramos_para_whisper_no_pasan_de_28_segundos() {
    let spans = speech::transcription_spans(&[Interval { start: 0.0, end: 70.0 }]);
    assert_eq!(spans.len(), 3);
    assert_eq!(spans[2].end, 70.0);
    assert!(spans.iter().all(|s| s.end - s.start <= 28.0));
}

#[test]
fn proyecto_de_capcut_coherente() {
    let (mut words, speech, duration) = script(&["Edita tus videos", "con «énfasis» y rapidez 🎬 total"]);
    words[2].highlight = true;
    words[6].highlight = true;
    let (media, settings) = (media(duration, 30000.0 / 1001.0), Settings::default());
    let montage = build_montage(&words, &speech, &media, &settings);
    let draft = capcut::build(&capcut::Draft {
        name: "x", media: &media, montage: &montage, settings: &settings, video: Path::new("C:\\a\\v.mp4"),
        sound: sfx::find("pop").map(|s| (Path::new("C:\\a\\pop.wav"), s)), font: fonts::find("arial-black"),
    });
    let tracks = draft["tracks"].as_array().unwrap();
    assert_eq!(tracks.iter().map(|t| t["type"].as_str().unwrap()).collect::<Vec<_>>(), ["video", "text", "audio"]);
    let ids: Vec<&str> = draft["materials"].as_object().unwrap().values().flat_map(|v| v.as_array().unwrap()).map(|m| m["id"].as_str().unwrap()).collect();
    let total = draft["duration"].as_i64().unwrap();
    for t in tracks {
        let mut end = 0;
        for s in t["segments"].as_array().unwrap() {
            let (start, d) = (s["target_timerange"]["start"].as_i64().unwrap(), s["target_timerange"]["duration"].as_i64().unwrap());
            assert!(d > 0 && start >= end && start + d <= total);
            assert!(t["type"] != "video" || start == end, "hueco en el video");
            end = start + d;
            assert!(ids.contains(&s["material_id"].as_str().unwrap()));
            assert!(s["extra_material_refs"].as_array().unwrap().iter().all(|r| ids.contains(&r.as_str().unwrap())));
        }
    }
    for text in draft["materials"]["texts"].as_array().unwrap() {
        let content: serde_json::Value = serde_json::from_str(text["content"].as_str().unwrap()).unwrap();
        let length = content["text"].as_str().unwrap().encode_utf16().count();
        assert_eq!(content["styles"].as_array().unwrap().last().unwrap()["range"][1], length);
    }
    assert_eq!(draft["materials"]["videos"][0]["path"], "C:/a/v.mp4");
}
#[test]
fn nombres_validos_en_windows() {
    assert_eq!(capcut::safe_name("a/b:c?. "), "a b c");
    assert_eq!(capcut::safe_name("???"), "Cortex");
}

#[test]
fn lee_un_video_de_iphone() {
    let p = ffmpeg::parse_probe("Input #0, mov,mp4,m4a,3gp,3g2,mj2, from 'a.mov':\n  Duration: 00:01:02.50, start: 0.000000, bitrate: 9 kb/s\n  \
        Stream #0:0[0x1](und): Video: hevc (Main 10) (hvc1 / 0x31637668), yuv420p10le(tv, bt2020nc/bt2020/arib-std-b67), 1920x1080, 7977 kb/s, 29.97 fps, 29.97 tbr, 600 tbn (default)\n    \
        Side data:\n      displaymatrix: rotation of -90.00 degrees\n  Stream #0:1[0x2](und): Audio: aac (LC), 44100 Hz, mono").unwrap();
    assert_eq!((p.media.width, p.media.height), (1080, 1920));
    assert!((p.media.fps - 30000.0 / 1001.0).abs() < 1e-9 && (p.media.duration - 62.5).abs() < 1e-9);
    assert!(p.media.hdr && p.media.has_audio && p.needs_proxy);
    assert!(ffmpeg::parse_probe("Stream #0:0: Audio: mp3").is_err());
}

#[test]
fn audio_y_video_del_mp4_duran_lo_mismo() {
    let (words, speech, duration) = script(&["uno dos tres", "cuatro cinco", "seis siete ocho"]);
    let media = media(duration, 30000.0 / 1001.0);
    let montage = build_montage(&words, &speech, &media, &Settings::default());
    let source = vec![0.5; (duration * 48_000.0) as usize * 2];
    let audio = render::mix_audio(&source, &montage, &[], 0.0);
    let filter = render::video_filter(&media, &montage);
    let frames: i64 = regex::Regex::new(r"between\(n,(\d+),(\d+)\)").unwrap().captures_iter(&filter)
        .map(|c| c[2].parse::<i64>().unwrap() - c[1].parse::<i64>().unwrap() + 1).sum();
    assert!((audio.len() as f64 / 96_000.0 - frames as f64 / media.fps).abs() < 0.001);
    assert!(audio.iter().filter(|s| **s > 0.49).count() as f64 > audio.len() as f64 * 0.98, "faltan tramos de audio");
}
#[test]
fn subtitulos_quemados_escapan_las_llaves() {
    let (mut words, speech, duration) = script(&["hola {mundo} feliz"]);
    words[1].highlight = true;
    let media = media(duration, 30.0);
    let montage = build_montage(&words, &speech, &media, &Settings::default());
    let ass = render::subtitles(&media, &montage, &Settings::default().style, None);
    assert!(ass.contains("(mundo)") && ass.contains("\\c&H4AE1FF&"));
    assert_eq!(ass.matches("Dialogue:").count(), 1);
}
