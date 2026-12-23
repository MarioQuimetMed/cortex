use cortex_lib::{capcut, captions, deep, ffmpeg, fillers, fonts, join, model::*, names, render, repeats::*, sfx, speech, timeline::*, update, voice};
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
fn una_pregunta_y_su_respuesta_no_son_tomas_repetidas() {
    for p in [
        &["Sería una vez al día.", "¿Una vez al día como máximo?"][..], &["¿Una vez al día?", "Una vez al día, como máximo."],
        &["It is once a day.", "Once a day at most?"],
    ] {
        assert_eq!(kept(p), p.join(" "));
    }
    // Dos veces la misma pregunta, o una frase a medias, sí son tomas.
    assert_eq!(kept(&["¿Una vez al día?", "¿Una vez al día como máximo?"]), "¿Una vez al día como máximo?");
    assert_eq!(kept(&["Una vez al día...", "¿Una vez al día como máximo?"]), "¿Una vez al día como máximo?");
    assert_eq!(kept(&["Una vez al", "¿Una vez al día como máximo?"]), "¿Una vez al día como máximo?");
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
    let montage = build_montage(&words, &speech, &media(duration, 30.0), &Settings::default(), &[], &[]);
    assert!(montage.clips.is_empty() && montage.captions.is_empty());
}
#[test]
fn traduce_tiempos_del_original_al_montaje() {
    let clip = |a, b, at| Clip { source: Interval { start: a, end: b }, at, ..Default::default() };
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
    let montage = build_montage(&words, &speech, &media, &settings, &[], &[]);
    let draft = capcut::build(&capcut::Draft {
        name: "x", media: &media, montage: &montage, settings: &settings, video: Path::new("C:\\a\\v.mp4"), voice: None,
        sounds: ["pop", "bubble"].iter().map(|id| capcut::Sound { id: id.to_string(), label: sfx::label(id), path: format!("C:\\a\\{id}.wav").into(), seconds: 0.14 }).collect(),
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
    let montage = build_montage(&words, &speech, &media, &Settings::default(), &[], &[]);
    let source = vec![0.5; (duration * 48_000.0) as usize * 2];
    let audio = render::mix_audio(&source, &montage, 0.0);
    let filter = render::video_filter(&media, &montage, &montage.clips, 0);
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
    let montage = build_montage(&words, &speech, &media, &Settings::default(), &[], &[]);
    let ass = render::subtitles(&montage, &Settings::default().style);
    assert!(ass.contains("(mundo)") && ass.contains("\\1c&H4AE1FF&"));
}
const ANIMATIONS: [Animation; 11] = [
    Animation::None, Animation::Pop, Animation::Left, Animation::Right, Animation::Alternate, Animation::Up, Animation::Down,
    Animation::Fade, Animation::Zoom, Animation::Grow, Animation::Tilt,
];
#[test]
fn las_animaciones_terminan_en_su_sitio_y_no_dejan_huecos() {
    let (mut words, speech, duration) = script(&["uno dos tres cuatro cinco seis", "siete ocho nueve"]);
    words[1].highlight = true;
    let media = media(duration, 30.0);
    let line = regex::Regex::new(r"Dialogue: 2,0:00:([\d.]+),0:00:([\d.]+),.*?\\(?:pos|move)\(([-\d.]+),([-\d.]+).*?\}(.*)").unwrap();
    for animation in ANIMATIONS {
        for (exit, reveal, easing, highlight_animation) in [
            (Animation::None, Reveal::All, Easing::Smooth, None),
            (Animation::Up, Reveal::Word, Easing::Bounce, Some(Animation::Up)),
        ] {
            let style = Style { animation, exit, reveal, easing, highlight_animation, blur: 0.5, glow: 1.0, layout: Layout::Stack, ..Default::default() };
            let settings = Settings { style, ..Default::default() };
            let montage = build_montage(&words, &speech, &media, &settings, &[], &[]);
            let ass = render::subtitles(&montage, &settings.style);
            let lines: Vec<(f64, f64, f64, f64, String)> = line.captures_iter(&ass)
                .map(|c| (c[1].parse().unwrap(), c[2].parse().unwrap(), c[3].parse().unwrap(), c[4].parse().unwrap(), c[5].to_string())).collect();
            for (index, c) in montage.captions.iter().enumerate() {
                for w in &c.words {
                    let own: Vec<_> = lines.iter().filter(|l| l.4 == w.text).collect();
                    let from = if reveal == Reveal::Word { w.start } else { c.start };
                    assert!((own[0].0 - from).abs() < 0.006 && (own[own.len() - 1].1 - c.end).abs() < 0.006, "{animation:?} {}", w.text);
                    assert!(own.windows(2).all(|w| w[0].1 == w[1].0), "{animation:?} deja huecos");
                    let t = captions::timing(&settings.style, c, w);
                    let middle = captions::pose(&settings.style, montage.canvas, c, index, w, (t.start + t.enter + t.leave) / 2.0);
                    assert_eq!((middle.x, middle.y, middle.scale, middle.alpha, middle.blur), (w.x, w.y, 1.0, 1.0, 0.0), "{animation:?}");
                    assert!(own.iter().any(|l| (l.2 - w.x).abs() < 0.06 && (l.3 - w.y).abs() < 0.06));
                }
            }
            let draft = capcut::build(&capcut::Draft {
                name: "x", media: &media, montage: &montage, settings: &settings, video: Path::new("C:\\a\\v.mp4"), voice: None, sounds: vec![],
            });
            for track in draft["tracks"].as_array().unwrap().iter().filter(|t| t["type"] == "text") {
                let mut end = 0;
                for s in track["segments"].as_array().unwrap() {
                    let (start, length) = (s["target_timerange"]["start"].as_i64().unwrap(), s["target_timerange"]["duration"].as_i64().unwrap());
                    assert!(start >= end && length > 0, "textos encimados en una pista");
                    end = start + length;
                    for k in s["common_keyframes"].as_array().unwrap() {
                        let times: Vec<i64> = k["keyframe_list"].as_array().unwrap().iter().map(|p| p["time_offset"].as_i64().unwrap()).collect();
                        assert!(times.is_sorted() && times[0] >= 0 && times[times.len() - 1] <= length);
                    }
                }
            }
        }
    }
}
#[test]
fn cada_entrada_viene_de_su_lado() {
    let (words, speech, duration) = script(&["uno dos tres", "cuatro cinco seis"]);
    let media = media(duration, 30.0);
    for (animation, dx, dy) in [
        (Animation::Left, [-194.4; 2], 0.0), (Animation::Right, [194.4; 2], 0.0), (Animation::Alternate, [-194.4, 194.4], 0.0),
        (Animation::Up, [0.0; 2], 134.4), (Animation::Down, [0.0; 2], -134.4),
    ] {
        let style = Style { animation, exit: animation, ..Default::default() };
        let montage = build_montage(&words, &speech, &media, &Settings { style: style.clone(), ..Default::default() }, &[], &[]);
        for (index, c) in montage.captions.iter().enumerate() {
            let w = &c.words[0];
            let start = captions::pose(&style, montage.canvas, c, index, w, c.start);
            assert!((start.x - w.x - dx[index]).abs() < 1e-6 && (start.y - w.y - dy).abs() < 1e-6 && start.alpha == 0.0, "{animation:?}");
            // La salida sigue de largo, en el sentido contrario.
            let end = captions::pose(&style, montage.canvas, c, index, w, c.end);
            assert!((end.x - w.x + dx[index]).abs() < 1e-6 && (end.y - w.y + dy).abs() < 1e-6 && end.alpha == 0.0, "{animation:?}");
        }
    }
}
#[test]
fn el_texto_cabe_y_la_palabra_clave_va_sola_en_su_linea() {
    let (mut words, speech, duration) = script(&["esta es la manera rapida siempre"]);
    words[3].highlight = true;
    for (size, x, y) in [(12.0, 0.0, -0.4), (24.0, 0.9, 0.9), (24.0, -1.0, -1.0)] {
        let style = Style { layout: Layout::Stack, max_words: 7, highlight_scale: 2.0, size, position_x: x, position_y: y, ..Default::default() };
        let montage = build_montage(&words, &speech, &media(duration, 30.0), &Settings { style, ..Default::default() }, &[], &[]);
        let words = &montage.captions[0].words;
        let line = words.iter().filter(|w| (w.y - words[3].y).abs() < words[3].size * 0.3).count();
        assert_eq!(line, 1, "la destacada comparte línea");
        assert!(words[..3].iter().all(|w| w.y < words[3].y) && words[4..].iter().all(|w| w.y > words[3].y));
        assert!(words.iter().all(|w| w.x > 0.0 && w.x < 1080.0 && w.y > 0.0 && w.y < 1920.0), "{words:?}");
        assert!(size > 20.0 || words[3].size > words[0].size);
    }
}
#[test]
fn karaoke_colorea_solo_lo_que_se_dice() {
    let (words, speech, duration) = script(&["uno dos tres"]);
    let settings = Settings { style: Style { karaoke: true, animation: Animation::None, ..Default::default() }, ..Default::default() };
    let montage = build_montage(&words, &speech, &media(duration, 30.0), &settings, &[], &[]);
    let ass = render::subtitles(&montage, &settings.style);
    let mut lit: Vec<(String, String, String)> = regex::Regex::new(r"Dialogue: 2,([\d:.]+),([\d:.]+),.*\\1c&H4AE1FF&.*\}(.*)").unwrap()
        .captures_iter(&ass).map(|c| (c[1].into(), c[2].into(), c[3].into())).collect();
    lit.sort();
    assert_eq!(lit.iter().map(|l| l.2.as_str()).collect::<Vec<_>>(), ["uno", "dos", "tres"]);
    assert!(lit.windows(2).all(|w| w[0].1 == w[1].0));
}

// ---------- Secciones ----------

fn section(start: f64, end: f64) -> Section {
    Section { start, end, ..Default::default() }
}
#[test]
fn quita_y_mueve_secciones_con_sus_palabras() {
    // Frases en 1,0-1,9 · 2,9-3,8 · 4,8-5,7.
    let (words, speech, duration) = script(&["uno dos tres", "cuatro cinco seis", "siete ocho nueve"]);
    let media = media(duration, 30.0);
    let said = |edits: &[Section], pace: Pace| {
        let montage = build_montage(&words, &speech, &media, &Settings { pace, ..Default::default() }, edits, &[]);
        let mut at = 0.0;
        for c in &montage.clips {
            assert!((c.at - at).abs() < 1e-6);
            at += c.source.end - c.source.start;
        }
        assert!((montage.duration - at).abs() < 1e-6);
        assert!(montage.captions.windows(2).all(|w| w[0].end <= w[1].start + 1e-9));
        assert!(montage.captions.iter().all(|c| c.words.windows(2).all(|w| w[0].start <= w[1].start && w[0].end == w[1].start)));
        montage.captions.iter().flat_map(|c| &c.words).map(|w| w.text.clone()).collect::<Vec<_>>().join(" ")
    };
    for pace in PACES {
        assert_eq!(said(&[], pace), "uno dos tres cuatro cinco seis siete ocho nueve");
        assert_eq!(said(&[section(4.3, duration), section(0.0, 2.4), section(2.4, 4.3)], pace), "siete ocho nueve uno dos tres cuatro cinco seis");
        assert_eq!(said(&[section(0.0, 2.4), Section { removed: true, ..section(2.4, 4.3) }, section(4.3, duration)], pace), "uno dos tres siete ocho nueve");
        // Partir en mitad de una frase sin mover nada no cambia lo que se lee.
        assert_eq!(said(&[section(0.0, 3.25), section(3.25, duration)], pace), "uno dos tres cuatro cinco seis siete ocho nueve");
        assert_eq!(said(&[Section { removed: true, ..section(0.0, duration) }], pace), "");
    }
}
#[test]
fn partir_sin_mover_no_toca_el_sonido() {
    let (words, speech, duration) = script(&["uno dos tres", "cuatro"]);
    let media = media(duration, 30.0);
    let source = vec![0.5; (duration * 48_000.0) as usize * 2];
    let mix = |edits: &[Section]| render::mix_audio(&source, &build_montage(&words, &speech, &media, &Settings::default(), edits, &[]), 0.0);
    assert_eq!(mix(&[]), mix(&[section(0.0, 1.5), section(1.5, duration)]));
}
#[test]
fn girarlo_todo_cambia_el_cuadro_y_girar_una_parte_no() {
    let (words, speech, duration) = script(&["uno dos tres", "cuatro cinco seis", "siete ocho nueve"]);
    let media = media(duration, 30.0);
    let turn = |s: Section| Section { turn: 90, ..s };
    let build = |edits: &[Section]| build_montage(&words, &speech, &media, &Settings::default(), edits, &[]);
    let whole = build(&[turn(section(0.0, duration))]);
    assert_eq!(whole.canvas, [1920, 1080]);
    assert!(whole.clips.iter().all(|c| c.scale == 1.0));
    let part = build(&[section(0.0, 4.3), turn(section(4.3, duration))]);
    assert_eq!(part.canvas, [1080, 1920]);
    assert_eq!(build(&[section(0.0, 2.4), turn(section(2.4, duration))]).canvas, [1080, 1920]);
    assert_eq!(part.clips.iter().map(|c| (c.scale * 1000.0).round()).collect::<Vec<_>>(), [1000.0, 1000.0, 563.0]);
    // Un video apaisado unido a uno vertical ocupa una franja; al girarlo llena el cuadro.
    let filled = build(&[section(0.0, 4.3), Section { area: [1.0, 607.5 / 1920.0], ..turn(section(4.3, duration)) }]);
    assert!((filled.clips[2].scale - 1080.0 / 607.5).abs() < 1e-6);
    let draft = capcut::build(&capcut::Draft {
        name: "x", media: &media, montage: &part, settings: &Settings::default(), video: Path::new("v.mp4"), voice: None, sounds: vec![],
    });
    let clip = &draft["tracks"][0]["segments"][2]["clip"];
    assert_eq!(clip["rotation"], 90.0);
    assert!((clip["scale"]["x"].as_f64().unwrap() - 0.5625).abs() < 1e-6);
}
#[test]
fn el_mp4_sale_en_el_orden_y_con_el_giro_pedidos() {
    let folder = std::env::temp_dir().join(format!("cortex-secciones-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let source = folder.join("original.mp4");
    // Rojo, verde y azul de 1 s. En el azul, la mitad izquierda es blanca, para ver hacia dónde gira.
    clip(&source, "color=red:s=640x360:r=30:d=1[a];color=lime:s=640x360:r=30:d=1[b];color=blue:s=640x360:r=30:d=1,drawbox=w=320:h=360:color=white:t=fill[c];[a][b][c]concat=n=3",
        Some("aevalsrc='0.5*sin(2764*t)*between(t,1,2)':s=48000:d=3"));
    let media = ffmpeg::probe(&source).unwrap().media;
    let edits = [Section { turn: 90, ..section(2.0, 3.0) }, Section { removed: true, ..section(0.0, 0.5) }, section(1.0, 2.0), section(0.5, 1.0)];
    let settings = Settings { pace: Pace::Off, sounds: vec![], ..Default::default() };
    let words = script(&["hola a todos"]).0;
    let montage = build_montage(&words, &[], &media, &settings, &edits, &[]);
    let output = folder.join("salida.mp4");
    let mut seen = vec![];
    let job = render::Job { source: &source, voice: None, media: &media, montage: &montage, settings: &settings, output: &output };
    render::export(&job, &folder.join("trabajo"), &false.into(), |p| seen.push(p)).unwrap();
    let made = ffmpeg::probe(&output).unwrap();
    assert_eq!((made.media.width, made.media.height), (640, 360));
    assert!((made.full - montage.duration).abs() < 0.05 && (montage.duration - 2.45).abs() < 0.07, "{} {}", made.full, montage.duration);
    // Girado a la derecha, lo que estaba a la izquierda queda arriba; a los lados, bandas.
    let near = |found: [u8; 3], expected: [u8; 3]| found.iter().zip(expected).all(|(a, b)| a.abs_diff(b) < 45);
    let area = |at: f64, x: u32, y: u32| {
        let out = ffmpeg::command().unwrap().args(["-v", "error", "-ss", &at.to_string(), "-i"]).arg(&output)
            .args(["-frames:v", "1", "-vf", &format!("crop=20:20:{x}:{y},scale=1:1"), "-f", "rawvideo", "-pix_fmt", "rgb24", "pipe:1"]).output().unwrap();
        <[u8; 3]>::try_from(&out.stdout[..3]).unwrap()
    };
    for (at, x, y, expected) in [
        (0.3, 310, 60, [255, 255, 255]), (0.3, 310, 300, [0, 0, 255]), (0.3, 60, 60, [0, 0, 0]), (1.7, 60, 60, [0, 255, 0]), (2.2, 60, 60, [255, 0, 0]),
    ] {
        let found = area(at, x, y);
        assert!(near(found, expected), "{at} s en {x},{y}: {found:?}");
    }
    // El tono acompaña a su sección: suena mientras se ve el verde.
    let pcm = ffmpeg::extract_pcm(&output, 16_000, 1, "").unwrap();
    let loud = |from: f64, to: f64| pcm[(from * 16_000.0) as usize..(to * 16_000.0) as usize].iter().fold(0.0f32, |m, s| m.max(s.abs())) > 0.2;
    assert!(loud(1.1, 1.8) && !loud(0.1, 0.85) && !loud(2.1, 2.3));
    assert!(seen.is_sorted() && seen[seen.len() - 1] <= 1.0);
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn abre_ajustes_guardados_antes_de_las_animaciones() {
    let read = |json: &str| serde_json::from_str::<Style>(json).unwrap().animation;
    assert_eq!(read(r#"{"animate":false}"#), Animation::None);
    assert_eq!(read(r#"{"animate":true}"#), Animation::Pop);
    assert_eq!(read(r#"{"animation":"left"}"#), Animation::Left);
    assert_eq!(read("{}"), Animation::Pop);
    assert!(serde_json::to_string(&Style::default()).unwrap().contains(r#""animation":"pop""#));
}

/// Tono con forma de frase: 2 s de sonido y 1 s de pausa con un poco de ruido.
fn phrases(volumes: &[f32]) -> Vec<f32> {
    let mut seed = 1u32;
    (0..volumes.len() * 144_000).flat_map(|i| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let noise = (seed as f32 / u32::MAX as f32 - 0.5) * 0.004;
        let tone = (i as f32 * 440.0 * std::f32::consts::TAU / 48_000.0).sin() * volumes[i / 144_000];
        let s = noise + if i % 144_000 < 96_000 { tone } else { 0.0 };
        [s, s]
    }).collect()
}
#[test]
fn volumen_parejo_acerca_las_frases_y_no_sube_las_pausas() {
    let settings = Settings { level: true, ..Default::default() };
    let mut samples = phrases(&[0.05, 0.12, 0.05, 0.12]);
    let before = samples.clone();
    voice::process(&mut samples, &settings, &Default::default(), &|_| {}).unwrap();
    assert_eq!(samples.len(), before.len());
    let rms = |s: &[f32], from: f64| {
        let part = &s[(from * 96_000.0) as usize..((from + 0.5) * 96_000.0) as usize];
        20.0 * (part.iter().map(|v| v * v).sum::<f32>() / part.len() as f32).sqrt().log10()
    };
    let gap = |s: &[f32]| rms(s, 3.8) - rms(s, 0.8);
    assert!(gap(&samples) < gap(&before) * 0.6, "{} {}", gap(&before), gap(&samples));
    assert!((voice::loudness(&samples).unwrap() + 14.0).abs() < 0.7, "{:?}", voice::loudness(&samples));
    assert!(rms(&samples, 0.8) - rms(&samples, 2.3) > rms(&before, 0.8) - rms(&before, 2.3) - 3.0, "sube el ruido de las pausas");
    assert!(samples.iter().all(|s| s.abs() <= 0.85));
}
#[test]
fn el_volumen_se_mide_como_en_la_norma() {
    // Un tono de 997 Hz a -23 dBFS en los dos canales mide -23 LUFS (EBU Tech 3341).
    let amplitude = 10f32.powf(-23.0 / 20.0);
    let tone: Vec<f32> = (0..480_000).flat_map(|i| [(i as f32 * 997.0 * std::f32::consts::TAU / 48_000.0).sin() * amplitude; 2]).collect();
    assert!((voice::loudness(&tone).unwrap() + 23.0).abs() < 0.1);
    assert!(voice::loudness(&[0.0; 96_000]).is_none());
}
#[test]
fn sin_voz_o_sin_ajustes_el_audio_no_cambia() {
    let mut silence = vec![0.0; 96_000];
    voice::process(&mut silence, &Settings { level: true, denoise: Denoise::Strong, ..Default::default() }, &Default::default(), &|_| {}).unwrap();
    assert!(silence.iter().all(|s| s.abs() < 1e-4));
    let mut samples = phrases(&[0.3]);
    let before = samples.clone();
    voice::process(&mut samples, &Settings::default(), &Default::default(), &|_| {}).unwrap();
    assert_eq!(samples, before);
}
#[test]
fn quitar_ruido_lo_quita_tambien_en_un_audio_largo_y_no_lo_mueve() {
    // Bastante largo para que se reparta entre varios hilos.
    let mut seed = 1u32;
    let mut samples: Vec<f32> = (0..40 * 48_000).flat_map(|_| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        [(seed as f32 / u32::MAX as f32 - 0.5) * 0.1; 2]
    }).collect();
    let before = samples.clone();
    let started = std::time::Instant::now();
    let last = std::sync::Mutex::new(0.0);
    let settings = Settings { denoise: Denoise::Strong, ..Default::default() };
    voice::process(&mut samples, &settings, &Default::default(), &|p| *last.lock().unwrap() = p).unwrap();
    println!("40 s limpios en {:.1} s", started.elapsed().as_secs_f64());
    assert_eq!(samples.len(), before.len());
    assert!(*last.lock().unwrap() > 0.8 && *last.lock().unwrap() <= 1.0);
    let power = |s: &[f32]| s.iter().map(|v| (v * v) as f64).sum::<f64>();
    let skip = 2 * 96_000;
    assert!(power(&samples[skip..]) < power(&before[skip..]) / 1000.0, "{} {}", power(&samples[skip..]), power(&before[skip..]));
    let cancelled = std::sync::atomic::AtomicBool::new(true);
    assert_eq!(voice::process(&mut samples, &settings, &cancelled, &|_| {}).unwrap_err(), ffmpeg::CANCELLED);
}
/// Algo parecido a una vocal con ruido, de un solo canal.
fn murmur(seconds: f32) -> Vec<f32> {
    let mut seed = 7u32;
    (0..(seconds * 48_000.0) as usize).map(|i| {
        let t = i as f32 / 48_000.0;
        let tone = |h: f32| (t * 140.0 * h * std::f32::consts::TAU).sin() * (-((h * 140.0 - 600.0) / 700.0).powi(2)).exp();
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (1..20).map(|h| tone(h as f32)).sum::<f32>() * 0.08 * (0.6 + 0.4 * (t * 20.0).sin()) + (seed as f32 / u32::MAX as f32 - 0.5) * 0.04
    }).collect()
}
#[test]
fn la_limpieza_maxima_da_lo_mismo_que_la_red_original() {
    // Sin tarjeta gráfica, con el Direct3D por software de Windows: por eso es tan corto.
    // Con la voz de Windows, porque lo que no parece una voz la red lo borra, y con algo de ruido.
    let file = std::env::temp_dir().join(format!("cortex-voz-{}.wav", std::process::id()));
    let speak = format!("Add-Type -AssemblyName System.Speech; $s = New-Object System.Speech.Synthesis.SpeechSynthesizer; $s.SetOutputToWaveFile('{}'); $s.Speak('Hello my friends'); $s.Dispose()", file.display());
    assert!(std::process::Command::new("powershell").args(["-NoProfile", "-Command", &speak]).status().unwrap().success());
    let voice = ffmpeg::extract_pcm(&file, 48_000, 1, "").unwrap();
    std::fs::remove_file(&file).unwrap();
    let begin = voice.iter().position(|s| s.abs() > 0.02).unwrap();
    let input: Vec<f32> = voice[begin..begin + 24_000].iter().zip(murmur(0.5)).map(|(v, m)| v + m * 0.1).collect();
    let options = deep::Options { software: true, ..Default::default() };
    let started = std::time::Instant::now();
    let last = std::cell::Cell::new(0.0);
    let found = deep::voice(&input, &options, &Default::default(), &|p| last.set(p)).unwrap();
    println!("0,5 s limpios en {:.1} s", started.elapsed().as_secs_f64());
    let network = reuse_rs::Offline::load(concat!(env!("CARGO_MANIFEST_DIR"), "/bin/maxima.safetensors")).unwrap();
    let expected = network.enhance(&input, 48_000).unwrap();
    assert_eq!((found.len(), expected.len()), (input.len(), input.len()));
    let power = |s: &mut dyn Iterator<Item = f32>| s.map(|v| (v * v) as f64).sum::<f64>();
    let (kept, wrong) = (power(&mut expected.iter().copied()), power(&mut expected.iter().zip(&found).map(|(a, b)| a - b)));
    println!("diferencia con la original: {:.0} dB; queda {:.4} de {:.4}", 10.0 * (kept / wrong).log10(), kept, power(&mut input.iter().copied()));
    assert!(kept > 1.0, "la red oye algo: {kept}");
    assert!(kept > wrong * 1e4, "{kept} {wrong}");
    assert!(last.get() > 0.9 && last.get() <= 1.0);
}
#[test]
fn la_limpieza_maxima_se_puede_cancelar_y_respeta_el_silencio() {
    let options = deep::Options { software: true, ..Default::default() };
    assert_eq!(deep::voice(&murmur(0.1), &options, &std::sync::atomic::AtomicBool::new(true), &|_| {}).unwrap_err(), ffmpeg::CANCELLED);
    assert_eq!(deep::voice(&[0.0; 5000], &options, &Default::default(), &|_| {}).unwrap(), [0.0; 5000]);
    assert!(deep::voice(&[], &options, &Default::default(), &|_| {}).unwrap().is_empty());
}
#[test]
fn los_trozos_se_unen_sin_que_se_note() {
    let input = murmur(3.0);
    for (length, piece) in [(144_000, 48_000), (144_000, 47_000), (50_000, 48_000), (48_001, 48_000), (48_000, 48_000), (100, 48_000), (90_000, 48_000)] {
        let (input, last) = (&input[..length], std::cell::Cell::new(0.0));
        let out = deep::pieces(input, piece, |part, from, to| {
            assert!(part.len() == piece.min(length) && from == last.replace(to) && to > from);
            Ok(part.to_vec())
        }).unwrap();
        assert_eq!((out.len(), last.get()), (length, 1.0));
        assert!(out.iter().zip(input).all(|(a, b)| (a - b).abs() < 1e-6), "{length} {piece}");
    }
}
#[test]
fn realzar_la_voz_cambia_el_color_y_no_el_volumen() {
    let gain = |frequency: f32| {
        let mut samples: Vec<f32> = (0..96_000).flat_map(|i| [(i as f32 * frequency * std::f32::consts::TAU / 48_000.0).sin() * 0.2; 2]).collect();
        voice::process(&mut samples, &Settings { clarity: true, ..Default::default() }, &Default::default(), &|_| {}).unwrap();
        let tail = &samples[96_000..];
        20.0 * ((tail.iter().map(|v| v * v).sum::<f32>() / tail.len() as f32).sqrt() / (0.2 / 2f32.sqrt())).log10()
    };
    assert!(gain(30.0) < -12.0, "golpes graves: {}", gain(30.0));
    assert!(gain(280.0) < -1.5 && gain(1000.0).abs() < 1.5 && gain(3500.0) > 2.0, "{} {} {}", gain(280.0), gain(1000.0), gain(3500.0));
}
#[test]
fn el_limitador_frena_sin_tocar_lo_que_cabe() {
    let mut samples = phrases(&[0.5]);
    samples[100_000] = 3.0;
    let before = samples.clone();
    voice::limit(&mut samples, 0.9);
    assert!(samples.iter().all(|s| s.abs() <= 0.9));
    assert_eq!(samples[..90_000], before[..90_000]);
}
#[test]
fn capcut_recibe_la_voz_en_su_pista_y_silencia_el_video() {
    let (words, speech, duration) = script(&["uno dos tres", "cuatro cinco"]);
    let (media, settings) = (media(duration, 30.0), Settings::default());
    let montage = build_montage(&words, &speech, &media, &settings, &[], &[]);
    let draft = capcut::build(&capcut::Draft {
        name: "x", media: &media, montage: &montage, settings: &settings, video: Path::new("v.mp4"),
        voice: Some(Path::new("C:\\a\\voz.wav")), sounds: vec![],
    });
    let segments = |name: &str| draft["tracks"].as_array().unwrap().iter().find(|t| t["name"] == name).unwrap()["segments"].as_array().unwrap().clone();
    let (video, voice) = (segments("Video"), segments("Voz"));
    assert!(!voice.is_empty() && video.len() == voice.len());
    for (v, a) in video.iter().zip(&voice) {
        assert_eq!((&v["target_timerange"], &v["source_timerange"]), (&a["target_timerange"], &a["source_timerange"]));
        assert_eq!((v["volume"].as_f64(), a["volume"].as_f64()), (Some(0.0), Some(1.0)));
    }
    assert_eq!(draft["materials"]["audios"][0]["path"], "C:/a/voz.wav");
}

/// Marca muletillas y repeticiones como la app y devuelve lo que se conserva.
fn clean(phrases: &[&str], language: &str) -> String {
    let mut words = script(phrases).0;
    words.iter_mut().for_each(|w| w.cut = None);
    fillers::mark_fillers(&mut words, language);
    mark_repeats(&mut words);
    words.iter().filter(|w| w.cut.is_none()).map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ")
}
#[test]
fn quita_muletillas_y_titubeos() {
    for (said, expected) in [
        ("Eh, hoy vamos a hablar", "hoy vamos a hablar"),
        ("La primera es, e, el precio", "La primera es, el precio"),
        ("Yo creo que, mmm, deberíamos empezar", "Yo creo que, deberíamos empezar"),
        ("una sugerencia o algún, este, como un promedio", "una sugerencia o algún, como un promedio"),
        ("Es fácil, o sea, cualquiera puede", "Es fácil, cualquiera puede"),
        ("Este, eh, no sé", "no sé"),
        ("existe un, un, una sugerencia", "existe un, una sugerencia"),
        ("Me gusta de de verdad", "Me gusta de verdad"),
        ("quiero que, eh, quiero que veas esto", "quiero que veas esto"),
    ] {
        assert_eq!(clean(&[said], "es"), expected);
    }
}
#[test]
fn respeta_las_palabras_con_significado() {
    for p in [
        "Este video es para ustedes", "Quiero este, el rojo", "o sea que no viene", "Está bueno, ¿eh?", "Es muy muy bueno",
        "No, no, espera", "Juan e Inés", "siete u ocho", "me gusta este", "Es, digamos que sí, fácil",
    ] {
        assert_eq!(clean(&[p], "es"), p);
    }
    assert_eq!(clean(&["¿Cuál quieres?", "Este.", "Perfecto"], "es"), "¿Cuál quieres? Este. Perfecto");
    assert_eq!(clean(&["um carro em casa, hum, novo"], "pt"), "um carro em casa, novo");
    assert_eq!(clean(&["I like it, um, you know, a lot"], "en"), "I like it, a lot");
}
#[test]
fn abre_proyectos_sin_idioma_guardado() {
    let old = r#"{"id":"x","name":"x","source":"x","preview":null,"media":{"width":1,"height":1,"duration":1,"fps":30,"hasAudio":true},"speech":[],"words":[],"peaks":[],"settings":{}}"#;
    assert_eq!(serde_json::from_str::<Project>(old).unwrap().language, "es");
}

/// Imita GitHub Releases: la última versión es la 0.10.0. `sum` es la suma publicada.
fn releases(content: &'static [u8], sum: String) -> String {
    use std::io::{BufRead, BufReader, Write};
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}/releases", server.local_addr().unwrap());
    let here = base.clone();
    std::thread::spawn(move || for stream in server.incoming() {
        let mut stream = stream.unwrap();
        let lines: Vec<String> = BufReader::new(&stream).lines().map_while(|l| l.ok().filter(|l| !l.is_empty())).collect();
        let (status, extra, body) = match lines[0].split(' ').nth(1).unwrap() {
            "/releases/latest" => ("302 Found", format!("Location: {here}/tag/v0.10.0\r\n"), vec![]),
            "/releases/download/v0.10.0/Cortex.exe" => ("302 Found", format!("Location: {here}/archivo\r\n"), vec![]),
            "/releases/archivo" => ("200 OK", String::new(), content.to_vec()),
            "/releases/download/v0.10.0/Cortex.exe.sha256" => ("200 OK", String::new(), format!("{sum}  Cortex.exe\n").into_bytes()),
            _ => ("404 Not Found", String::new(), vec![]),
        };
        let _ = stream.write_all(format!("HTTP/1.1 {status}\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n", body.len()).as_bytes());
        let _ = stream.write_all(&body);
    });
    base
}
const HELLO: &str = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";
#[test]
fn avisa_solo_de_versiones_posteriores() {
    let base = releases(b"", String::new());
    assert_eq!(update::available(&base, "0.9.9").unwrap().as_deref(), Some("0.10.0"));
    assert_eq!(update::available(&base, "0.10.0").unwrap(), None);
    assert_eq!(update::available(&base, "1.0.0").unwrap(), None);
}
#[test]
fn se_actualiza_aunque_el_programa_este_abierto() {
    let folder = std::env::temp_dir().join(format!("cortex-prueba-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let exe = folder.join("Cortex.exe");
    // Un programa de verdad en marcha: Windows bloquea su archivo como hará con Cortex.
    std::fs::copy("C:/Windows/System32/PING.EXE", &exe).unwrap();
    let mut running = std::process::Command::new(&exe).args(["-n", "30", "127.0.0.1"]).stdout(std::process::Stdio::null()).spawn().unwrap();
    assert!(std::fs::write(&exe, b"x").is_err(), "el archivo debería estar bloqueado");
    let original = std::fs::metadata(&exe).unwrap().len();
    let no = Default::default();

    // Una descarga dañada o cancelada no toca nada.
    assert!(update::install(&releases(b"hola", HELLO.into()), "0.10.0", &exe, &no, |_| {}).unwrap_err().contains("dañada"));
    assert_eq!(update::install(&releases(b"hello", HELLO.into()), "0.10.0", &exe, &true.into(), |_| {}).unwrap_err(), ffmpeg::CANCELLED);
    assert_eq!(std::fs::metadata(&exe).unwrap().len(), original);
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1);

    update::install(&releases(b"hello", HELLO.into()), "0.10.0", &exe, &no, |_| {}).unwrap();
    assert_eq!(std::fs::read(&exe).unwrap(), b"hello");
    running.kill().unwrap();
    running.wait().unwrap();
    update::clean(&exe);
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1, "queda la versión anterior");
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn whisper_oye_juntos_los_tramos_que_caben() {
    let spans: Vec<Interval> = [(0.0, 10.0), (11.0, 20.0), (21.0, 27.5), (28.5, 30.0), (60.0, 61.0)].map(|(start, end)| Interval { start, end }).into();
    let sizes: Vec<usize> = speech::windows(&spans).iter().map(|w| w.len()).collect();
    assert_eq!(sizes, [3, 1, 1]);
    assert!(speech::windows(&[]).is_empty());
}
#[test]
fn cada_palabra_vuelve_a_su_tramo() {
    let spans = [Interval { start: 1.0, end: 2.0 }, Interval { start: 4.0, end: 5.0 }, Interval { start: 7.0, end: 8.0 }];
    // «Hola» se oye un poco antes del tramo; «luego», un poco después de que empiece.
    let texts = [("Uno", 1.1), ("dos", 1.6), ("Hola", 3.8), ("ahí", 4.5), ("luego", 7.2)].map(|(t, s)| (t.to_string(), s)).to_vec();
    let found = by_span(texts, &spans);
    assert_eq!(found.iter().map(Vec::len).collect::<Vec<_>>(), [2, 2, 1]);
    let words = place(&found[1], &spans[1], &spans);
    assert_eq!((words[0].start, words[0].end, words[1].end), (4.0, 4.5, 5.0));
    assert_eq!(place(&found[2], &spans[2], &spans)[0].start, 7.0);
    // Las que Whisper oye tarde caben antes del final, en orden y sin quedar en cero.
    let late = [("como", 4.2), ("mínimo", 5.3), ("dos", 5.4)].map(|(t, s)| (t.to_string(), s));
    let words = place(&late, &spans[1], &spans);
    assert!(words.iter().all(|w| w.end - w.start > 0.07 && w.end <= 5.0), "{words:?}");
    assert!(words.windows(2).all(|w| w[0].end <= w[1].start + 1e-9), "{words:?}");
}

// ---------- Unión de varios videos ----------

fn clip(file: &Path, video: &str, audio: Option<&str>) {
    let mut c = ffmpeg::command().unwrap();
    c.args(["-v", "error", "-y", "-f", "lavfi", "-i", video]);
    if let Some(audio) = audio {
        c.args(["-f", "lavfi", "-i", audio]);
    }
    let output = c.args(["-c:v", "libx264", "-pix_fmt", "yuv420p"]).arg(file).output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
}
/// Color medio de una franja vertical del cuadro que se ve en ese segundo.
fn color(file: &Path, at: f64, x: u32) -> [u8; 3] {
    let output = ffmpeg::command().unwrap()
        .args(["-v", "error", "-ss", &at.to_string(), "-i"]).arg(file)
        .args(["-frames:v", "1", "-vf", &format!("crop=20:100:{x}:100,scale=1:1"), "-f", "rawvideo", "-pix_fmt", "rgb24", "pipe:1"])
        .output().unwrap();
    output.stdout[..3].try_into().unwrap()
}

#[test]
fn une_videos_distintos_sin_desfase() {
    let folder = std::env::temp_dir().join(format!("cortex-union-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let files = ["it's uno.mp4", "dos ñ.mkv", "tres.mov"].map(|n| folder.join(n));
    // Tamaño, orientación, velocidad y sonido distintos; el segundo no tiene audio.
    clip(&files[0], "color=red:s=640x360:r=30:d=1.5", Some("sine=f=440:r=44100:d=1.2"));
    clip(&files[1], "color=lime:s=360x640:r=25:d=1", None);
    clip(&files[2], "color=blue:s=320x180:r=30000/1001:d=2", Some("aevalsrc='0.5*sin(2764*t)*gte(t,1)':s=48000:d=2"));
    let output = folder.join("todo.mp4");
    let mut seen = vec![];
    let join::Joined { starts, areas } = join::join(&files, &folder.join("partes"), &output, &false.into(), |i, p| seen.push((i, p))).unwrap();
    for (found, expected) in starts.iter().zip([0.0, 1.5, 2.5]) {
        assert!((found - expected).abs() < 0.04, "{starts:?}");
    }
    assert!(areas[0] == [1.0, 1.0] && areas[1][1] == 1.0 && (areas[1][0] - 0.316).abs() < 0.001, "{areas:?}");
    let probe = ffmpeg::probe(&output).unwrap();
    assert_eq!((probe.media.width, probe.media.height, probe.media.fps, probe.media.has_audio), (640, 360, 30.0, true));
    assert!((probe.media.duration - 4.5).abs() < 0.07, "{}", probe.media.duration);
    assert!(!probe.needs_proxy, "la ventana debe poder reproducirlo tal cual");
    // Cada video está en su sitio, y el vertical lleva bandas negras.
    for (at, x, expected) in [(0.7, 310, [255, 0, 0]), (2.0, 310, [0, 255, 0]), (2.0, 20, [0, 0, 0]), (3.5, 310, [0, 0, 255])] {
        let found = color(&output, at, x);
        assert!(found.iter().zip(expected).all(|(a, b): (&u8, u8)| a.abs_diff(b) < 25), "{at} s: {found:?}");
    }
    // El tono del tercero empieza un segundo después que él, y el hueco del segundo es silencio.
    let pcm = ffmpeg::extract_pcm(&output, 16_000, 1, "").unwrap();
    let from = 16_000 * 13 / 10;
    let tone = pcm[from..].iter().position(|s| s.abs() > 0.05).unwrap() + from;
    assert!((tone as f64 / 16_000.0 - (starts[2] + 1.0)).abs() < 0.03, "{}", tone as f64 / 16_000.0);
    assert!(seen.windows(2).all(|w| w[0].1 <= w[1].1 + 1e-9) && seen.last().unwrap().1 <= 1.0, "el avance no retrocede");
    assert!(!folder.join("partes").exists());

    let missing = [files[0].clone(), folder.join("no está.mp4")];
    assert!(join::join(&missing, &folder.join("partes"), &output, &false.into(), |_, _| {}).err().unwrap().contains("no está.mp4"));
    assert_eq!(join::join(&files, &folder.join("partes"), &output, &true.into(), |_, _| {}).err().unwrap(), ffmpeg::CANCELLED);
    std::fs::remove_dir_all(&folder).unwrap();
}
#[test]
fn un_ruido_suelto_no_se_queda_con_la_primera_palabra() {
    // Ruido flojo en 0,3 s; voz de 1,6 a 4; un «sí» corto en 5 s, algo más bajo; otro ruido en 6,5 s.
    let parts = [(0.3, 0.5, 0.02), (1.6, 4.0, 0.3), (5.0, 5.3, 0.15), (6.5, 6.7, 0.03)];
    let pcm: Vec<f32> = (0..8 * 16_000)
        .map(|i| {
            let t = i as f64 / 16_000.0;
            let volume = parts.iter().find(|(a, b, _)| t >= *a && t < *b).map_or(0.0002, |p| p.2);
            (i as f32 * 0.3).sin() * volume
        })
        .collect();
    let found = speech::detect(&pcm);
    assert_eq!(found.len(), 4);
    let voice = speech::without_noise(&pcm, found, &[0.0]);
    assert_eq!(voice.iter().map(|s| (s.start * 10.0).round() / 10.0).collect::<Vec<_>>(), [1.6, 5.0]);
    // Sin voz con la que comparar no se descarta nada.
    let quiet = speech::detect(&pcm[..16_000]);
    assert_eq!(speech::without_noise(&pcm[..16_000], quiet.clone(), &[0.0]).len(), quiet.len());
}

#[test]
fn un_video_ruidoso_no_tapa_la_voz_de_otro() {
    // Primero voz baja con pausas; después otro video mucho más fuerte.
    let voice = |volume: f32| (0..64_000).map(move |i| if i / 16_000 % 2 == 1 { volume * (i as f32 * 0.3).sin() } else { 0.0 });
    let pcm: Vec<f32> = voice(0.004).chain(voice(0.9)).collect();
    let found = speech::detect_parts(&pcm, &[0.0, 4.0]);
    assert_eq!(found.iter().map(|s| s.start.round()).collect::<Vec<_>>(), [1.0, 3.0, 5.0, 7.0]);
    assert!(speech::detect_parts(&pcm, &[0.0]).len() < 4);
}

// ---------- Revisar los cortes ----------

#[test]
fn enumera_las_tomas_de_cada_repeticion() {
    let takes = |phrases: &[&str]| {
        let mut words = script(phrases).0;
        let read = |words: &[Word]| takes(words).iter()
            .map(|g| g.iter().map(|[a, b]| words[*a..=*b].iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ")).collect::<Vec<_>>())
            .collect::<Vec<_>>();
        let found = read(&words);
        // Elegir otra toma no cambia la lista.
        words.iter_mut().for_each(|w| w.cut = None);
        assert_eq!(read(&words), found);
        found
    };
    assert_eq!(takes(&["Hoy les voy a mos", "Hoy les voy a mostrar", "Hoy les voy a mostrar un truco"]),
        [["Hoy les voy a mos", "Hoy les voy a mostrar", "Hoy les voy a mostrar un truco"]]);
    assert_eq!(takes(&["Hoy les voy a mostrar", "cómo editar vid", "Hoy les voy a mostrar", "cómo editar videos", "Suscríbete ya"]),
        [["Hoy les voy a mostrar cómo editar vid", "Hoy les voy a mostrar cómo editar videos"]]);
    assert_eq!(takes(&["quiero que quiero que veas esto"]), [["quiero que", "quiero que"]]);
    assert!(takes(&["uno dos tres", "cuatro cinco"]).is_empty());
}
#[test]
fn un_silencio_se_puede_dejar() {
    let (mut words, speech, duration) = script(&["uno dos", "tres cuatro", "cinco seis"]);
    let media = media(duration, 30.0);
    let build = |words: &[Word], settings: &Settings, keep: &[f64]| build_montage(words, &speech, &media, settings, &[], keep);
    let normal = Settings::default();
    let all = build(&words, &normal, &[]);
    assert_eq!(all.silences.len(), 4, "principio, dos pausas y final");
    let lost: f64 = all.silences.iter().map(|s| s.end - s.start).sum();
    assert!((duration - lost - all.duration).abs() < 0.15);
    let second = all.silences[1];
    let one = build(&words, &normal, &[(second.start + second.end) / 2.0]);
    assert_eq!(one.silences.iter().map(|s| s.kept).collect::<Vec<_>>(), [false, true, false, false]);
    assert_eq!(one.clips.len(), all.clips.len() - 1);
    assert!((one.duration - all.duration - (second.end - second.start)).abs() < 0.07);
    // Con el ajuste a mano: las pausas de 1 s dejan de contar y el respiro alarga los clips.
    assert_eq!(build(&words, &Settings { silence: Some(1.5), ..normal.clone() }, &[]).silences.len(), 2);
    assert!(build(&words, &Settings { breath: Some(0.3), ..normal.clone() }, &[]).duration > all.duration + 0.5);
    // Al quitar todo lo de alrededor, sus silencios se van con ello.
    words.iter_mut().filter(|w| w.phrase > 0).for_each(|w| w.cut = Some(CutReason::Manual));
    assert!(build(&words, &normal, &[]).silences.len() < 4);
    assert!(build(&words, &Settings { pace: Pace::Off, ..normal }, &[]).silences.is_empty());
}
#[test]
fn los_sonidos_se_turnan_y_no_se_pisan() {
    let (mut words, speech, duration) = script(&["uno dos tres cuatro", "cinco seis siete", "ocho nueve diez"]);
    for i in [1, 5, 8] {
        words[i].highlight = true;
    }
    let media = media(duration, 30.0);
    let build = |settings: &Settings| build_montage(&words, &speech, &media, settings, &[], &[]);
    let mut settings = Settings { sounds: ["ding", "no-existe", "snap"].map(String::from).into(), ..Default::default() };
    assert_eq!(build(&settings).sounds.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["ding", "snap", "ding"]);
    settings.sfx_on = Moments::All;
    let more = build(&settings).sounds;
    assert!(more.len() > 3 && more.windows(2).all(|w| w[1].at - w[0].at >= 0.2), "{more:?}");
    settings.sounds.clear();
    assert!(build(&settings).sounds.is_empty());
    // Una palabra con su propio sonido suena aunque no haya otros y aunque no esté destacada; con `none`, nunca.
    let count = words.len();
    let with = |own: &[(usize, &str)], sounds: &[&str]| {
        let mut words = words.clone();
        for (i, id) in own {
            words[*i].sound = Some(id.to_string());
        }
        let settings = Settings { sounds: sounds.iter().map(|s| s.to_string()).collect(), ..Default::default() };
        build_montage(&words, &speech, &media, &settings, &[], &[]).sounds.into_iter().map(|s| s.id).collect::<Vec<_>>()
    };
    let plain = (0..count).find(|&i| !words[i].highlight).unwrap();
    let marked = (0..count).find(|&i| words[i].highlight).unwrap();
    assert_eq!(with(&[(plain, "whoosh")], &[]), ["whoosh"]);
    assert_eq!(with(&[(marked, "whoosh")], &["ding"]), ["whoosh", "ding", "ding"]);
    assert_eq!(with(&[(marked, "none")], &["ding", "snap"]), ["ding", "snap"]);
    assert_eq!(with(&[(marked, "propio:..\\fuera")], &[]), [""; 0]);
    for sound in &sfx::SOUNDS {
        let samples = sfx::samples(sound);
        let peak = samples.iter().fold(0.0f32, |m, s| m.max(s.abs()));
        assert!((0.1..=1.0).contains(&peak), "{}: {peak}", sound.id);
        assert!(samples[samples.len() - 1].abs() < 0.02, "{} termina de golpe", sound.id);
    }
}
#[test]
fn un_sonido_importado_empieza_a_sonar_ya_y_no_se_alarga() {
    let tone = |seconds: usize| (0..seconds * 48_000).map(|i| (i as f32 * 0.05).sin() * 0.1);
    let quiet = || std::iter::repeat_n(0.0001f32, 48_000);
    let short = sfx::trim(quiet().chain(tone(1)).chain(quiet()).collect()).unwrap();
    assert!((48_000..50_000).contains(&short.len()), "{}", short.len());
    let peak = |s: &[f32]| s.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    assert!((peak(&short) - 0.8).abs() < 0.01 && peak(&short[..480]) > 0.7 && short[short.len() - 1].abs() < 0.01);
    assert_eq!(sfx::trim(tone(20).collect()).unwrap().len(), 8 * 48_000);
    assert!(sfx::trim(vec![0.0; 1000]).is_none() && sfx::trim(vec![]).is_none());
}
#[test]
fn las_fuentes_de_windows_se_encuentran_por_su_nombre() {
    let all = fonts::all();
    assert!(all.len() > 20 && all.windows(2).all(|p| p[0].label.to_lowercase() <= p[1].label.to_lowercase()));
    let ids: std::collections::HashSet<_> = all.iter().map(|f| &f.id).collect();
    assert_eq!(ids.len(), all.len(), "cada una con su nombre");
    // Los proyectos guardados usan estos nombres.
    assert_eq!(fonts::find("arial-bold").unwrap().name, "Arial Bold");
    assert_eq!(fonts::find("Consolas").unwrap().path.file_name().unwrap().to_ascii_lowercase(), "consola.ttf");
    assert!(!fonts::find("Consolas").unwrap().partial && !ids.iter().any(|id| id.contains("Wingdings")));
    // Si ya no está, se usa la primera en vez de fallar.
    assert_eq!(fonts::find("Una que se quitó").unwrap().id, fonts::base()[0].id);
    assert!(fonts::import(Path::new("C:\\Windows\\notepad.exe")).is_err());
}
#[test]
fn abre_ajustes_con_un_solo_sonido() {
    let read = |json: &str| serde_json::from_str::<Settings>(json).unwrap();
    assert_eq!(read(r#"{"sfx":"ding"}"#).sounds, ["ding"]);
    assert!(read(r#"{"sfx":"none"}"#).sounds.is_empty());
    assert_eq!(read(r#"{"sounds":["pop","key"]}"#).sounds, ["pop", "key"]);
    let saved = serde_json::to_string(&Settings::default()).unwrap();
    assert_eq!(read(&saved).sounds, Settings::default().sounds);
}
#[test]
fn otra_forma_se_llena_entera() {
    let (words, speech, duration) = script(&["uno dos tres"]);
    let wide = Media { width: 1920, height: 1080, ..media(duration, 30.0) };
    let build = |format: Format| build_montage(&words, &speech, &wide, &Settings { format, ..Default::default() }, &[], &[]);
    assert_eq!([Format::Auto, Format::Vertical, Format::Square, Format::Wide].map(|f| build(f).canvas), [[1920, 1080], [1080, 1920], [1080, 1080], [1920, 1080]]);
    let tall = build(Format::Vertical);
    assert!((tall.clips[0].scale - 1920.0 / 1080.0).abs() < 1e-6);
    assert!(render::video_filter(&wide, &tall, &tall.clips, 0).contains("crop=608:1080,scale=1080:1920,setsar=1"));
    assert!(tall.captions.iter().flat_map(|c| &c.words).all(|w| w.x > 0.0 && w.x < 1080.0));
}
#[test]
fn subtitulos_en_un_archivo_srt() {
    let word = |text: &str| CaptionWord { text: text.into(), ..Default::default() };
    let captions = [
        Caption { start: 0.5, end: 1.25, x: 0.0, y: 0.0, words: vec![word("Hola"), word("a todos")] },
        Caption { start: 3_661.0, end: 3_662.0, x: 0.0, y: 0.0, words: vec![word("¿Qué tal?")] },
    ];
    assert_eq!(render::srt(&captions), "1\r\n00:00:00,500 --> 00:00:01,250\r\nHola a todos\r\n\r\n2\r\n01:01:01,000 --> 01:01:02,000\r\n¿Qué tal?\r\n\r\n");
}
#[test]
fn escribe_los_nombres_como_se_pidio() {
    let write = |said: &str, list: &str| {
        let words = said.split(' ').enumerate().map(|(i, t)| RawWord { text: t.into(), start: i as f64 * 0.3, end: i as f64 * 0.3 + 0.3 }).collect();
        names::apply(words, list).into_iter().map(|w| w.text).collect::<Vec<_>>().join(" ")
    };
    let list = "CapCut, Anthony Rodríguez; ProCap";
    assert_eq!(write("Edito en capcut, y también en ¿cap cut?", list), "Edito en CapCut, y también en ¿CapCut?");
    assert_eq!(write("Soy anthony rodriguez. Uso pro cap", list), "Soy Anthony Rodríguez. Uso ProCap");
    assert_eq!(write("Una gorra, cap. Cut es corte", list), "Una gorra, cap. Cut es corte");
    assert_eq!(write("Nada que cambiar", ""), "Nada que cambiar");
    assert_eq!(names::prompt(" CapCut ,, ProCap "), "CapCut, ProCap.");
    assert_eq!(names::prompt(""), "");
}
