//! Escribe una carpeta de proyecto que CapCut Desktop puede abrir y editar.
use crate::{captions, model::*, sfx};
use serde_json::{json, Map, Value};
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

fn us(seconds: f64) -> i64 {
    (seconds * 1e6).round() as i64
}
fn id() -> String {
    uuid::Uuid::new_v4().to_string().to_uppercase()
}
fn slashes(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}
pub fn rgb(hex: &str) -> [u8; 3] {
    let part = |i: usize| hex.get(i..i + 2).and_then(|h| u8::from_str_radix(h, 16).ok()).unwrap_or(255);
    [part(1), part(3), part(5)]
}
fn unit(hex: &str) -> Vec<f64> {
    rgb(hex).iter().map(|c| *c as f64 / 255.0).collect()
}

pub fn projects_folder() -> Option<PathBuf> {
    let base = dirs::data_local_dir()?;
    Some(base.join("CapCut/User Data/Projects/com.lveditor.draft")).filter(|p| p.exists())
}

const MATERIALS: &str = "ai_translates audio_balances audio_effects audio_fades audio_track_indexes audios beats canvases chromas \
color_curves common_mask digital_human_model_dressing digital_humans drafts effects flowers green_screens handwrites hsl images \
log_color_wheels loudnesses manual_beautys manual_deformations material_animations material_colors multi_language_refs \
placeholder_infos placeholders plugin_effects primary_color_wheels realtime_denoises shapes smart_crops smart_relights \
sound_channel_mappings speeds stickers tail_leaders text_templates texts time_marks transitions video_effects video_trackings \
videos vocal_beautifys vocal_separations";

struct Builder {
    materials: Map<String, Value>,
}

impl Builder {
    fn add(&mut self, kind: &str, material: Value) {
        self.materials[kind].as_array_mut().unwrap().push(material);
    }
    fn segment(&mut self, material: &str, start: i64, duration: i64, render_index: i64, extra: Value) -> Value {
        let speed = id();
        self.add("speeds", json!({ "curve_speed": null, "id": speed, "mode": 0, "speed": 1.0, "type": "speed" }));
        let mut segment = json!({
            "enable_adjust": true, "enable_color_correct_adjust": false, "enable_color_curves": true,
            "enable_color_match_adjust": false, "enable_color_wheels": true, "enable_lut": true,
            "enable_smart_color_adjust": false, "last_nonzero_volume": 1.0, "reverse": false, "track_attribute": 0,
            "track_render_index": 0, "visible": true, "id": id(), "material_id": material,
            "target_timerange": { "start": start, "duration": duration }, "common_keyframes": [], "keyframe_refs": [],
            "render_index": render_index, "speed": 1.0, "volume": 1.0, "extra_material_refs": [speed],
        });
        for (key, value) in extra.as_object().unwrap() {
            segment[key] = value.clone();
        }
        segment
    }
}

fn track(kind: &str, name: &str, segments: Vec<Value>) -> Value {
    json!({ "attribute": 0, "flag": 0, "id": id(), "is_default_name": false, "name": name, "segments": segments, "type": kind })
}
/// La posición va en mitades de pantalla, desde el centro y hacia arriba.
fn placement(x: f64, y: f64, scale: f64, rotation: f64) -> Value {
    json!({ "alpha": 1.0, "flip": { "horizontal": false, "vertical": false }, "rotation": rotation,
            "scale": { "x": scale, "y": scale }, "transform": { "x": x, "y": y } })
}

fn audio_material(id: &str, name: &str, path: &Path, duration: i64) -> Value {
    json!({
        "app_id": 0, "category_id": "", "category_name": "local", "check_flag": 3, "copyright_limit_type": "none",
        "duration": duration, "effect_id": "", "formula_id": "", "id": id, "local_material_id": id,
        "music_id": id, "name": name, "path": slashes(path), "source_platform": 0,
        "type": "extract_music", "wave_points": [],
    })
}

/// Efecto ya guardado en un archivo.
pub struct Sound {
    pub id: String,
    pub label: String,
    pub path: PathBuf,
    pub seconds: f64,
}

pub struct Draft<'a> {
    pub name: &'a str,
    pub media: &'a Media,
    pub montage: &'a Montage,
    pub settings: &'a Settings,
    pub video: &'a Path,
    /// Voz ya limpia: va en su propia pista y el sonido del video queda silenciado, no perdido.
    pub voice: Option<&'a Path>,
    /// Efectos que se usan, con el archivo de cada uno.
    pub sounds: Vec<Sound>,
}

/// Construye el JSON del proyecto. Todos los tiempos van en microsegundos.
pub fn build(draft: &Draft) -> Value {
    let Draft { media, montage, settings, .. } = draft;
    let style = &settings.style;
    let mut b = Builder { materials: MATERIALS.split_whitespace().map(|k| (k.to_string(), json!([]))).collect() };

    let video_id = id();
    let video_duration = us(media.duration);
    b.add("videos", json!({
        "audio_fade": null, "category_id": "", "category_name": "local", "check_flag": 63487,
        "crop": { "upper_left_x": 0.0, "upper_left_y": 0.0, "upper_right_x": 1.0, "upper_right_y": 0.0,
                  "lower_left_x": 0.0, "lower_left_y": 1.0, "lower_right_x": 1.0, "lower_right_y": 1.0 },
        "crop_ratio": "free", "crop_scale": 1.0, "duration": video_duration, "height": media.height, "width": media.width,
        "id": video_id, "local_material_id": "", "material_id": video_id,
        "material_name": draft.video.file_name().unwrap_or_default().to_string_lossy(),
        "media_path": "", "path": slashes(draft.video), "type": "video",
    }));
    let voice_id = id();
    if let Some(path) = draft.voice {
        b.add("audios", audio_material(&voice_id, "Voz limpia", path, video_duration));
    }
    let [width, height] = montage.canvas;
    // Para CapCut, tamaño 1 es el video sin girar encajado en el lienzo.
    let natural = (width as f64 / media.width as f64).min(height as f64 / media.height as f64);
    let mut total = 0;
    let mut segments = vec![];
    let mut voice = vec![];
    for clip in &montage.clips {
        let start = us(clip.source.start);
        let duration = us(clip.source.end).min(video_duration) - start;
        segments.push(b.segment(&video_id, total, duration, 0, json!({
            "source_timerange": { "start": start, "duration": duration }, "clip": placement(0.0, 0.0, clip.scale / natural, clip.turn as f64),
            "uniform_scale": { "on": true, "value": 1.0 }, "hdr_settings": { "intensity": 1.0, "mode": 1, "nits": 1000 },
            "volume": if draft.voice.is_some() { 0.0 } else { 1.0 },
        })));
        if draft.voice.is_some() {
            voice.push(b.segment(&voice_id, total, duration, 0, json!({
                "source_timerange": { "start": start, "duration": duration }, "clip": null, "hdr_settings": null,
            })));
        }
        total += duration;
    }
    let mut tracks = vec![track("video", "Video", segments)];

    // Si las palabras van cada una por su cuenta, cada una es un texto; si no, el subtítulo entero es uno solo, más fácil de corregir.
    let apart = style.layout == Layout::Stack || style.reveal == Reveal::Word || style.highlight_animation.is_some();
    let em = captions::em(montage.canvas, style);
    let mut layers: Vec<(i64, Vec<Value>)> = vec![];
    for (index, caption) in montage.captions.iter().enumerate() {
        let whole = CaptionWord { start: caption.start, end: caption.end, x: caption.x, y: caption.y, size: em, ..Default::default() };
        let parts: Vec<(&CaptionWord, &[CaptionWord])> =
            if apart { caption.words.iter().map(|w| (w, std::slice::from_ref(w))).collect() } else { vec![(&whole, &caption.words[..])] };
        for (layer, (anchor, words)) in parts.into_iter().enumerate() {
            if layers.len() == layer {
                layers.push((0, vec![]));
            }
            let timing = captions::timing(style, caption, anchor);
            let start = us(timing.start).max(layers[layer].0);
            let duration = us(caption.end).min(total) - start;
            if duration <= 0 {
                continue;
            }
            layers[layer].0 = start + duration;
            let mut offset = 0;
            let mut styles = vec![];
            for (i, w) in words.iter().enumerate() {
                // CapCut cuenta en unidades UTF-16.
                let length = w.text.encode_utf16().count() + usize::from(i + 1 < words.len());
                let mut part = json!({
                    "range": [offset, offset + length],
                    "fill": { "alpha": 1.0, "content": { "render_type": "solid", "solid": {
                        "alpha": 1.0, "color": unit(if w.highlight { &style.highlight_color } else { &style.color }) } } },
                    "size": (style.size * w.size / em * 10.0).round() / 10.0,
                    "bold": false, "italic": false, "underline": false,
                    "strokes": [],
                });
                if style.stroke > 0.0 {
                    part["strokes"] = json!([{ "content": { "solid": { "alpha": 1.0, "color": unit(&style.stroke_color) } }, "width": 0.08 * style.stroke }]);
                }
                if let Some(font) = captions::font(style, w.highlight) {
                    part["font"] = json!({ "id": "", "path": slashes(&font.path) });
                }
                styles.push(part);
                offset += length;
            }
            let text: Vec<&str> = words.iter().map(|w| w.text.as_str()).collect();
            let text_id = id();
            b.add("texts", json!({
                "id": text_id, "type": "subtitle", "alignment": 1, "typesetting": 0, "check_flag": 15, "global_alpha": 1.0,
                "letter_spacing": 0.0, "line_spacing": 0.02, "line_feed": 1, "line_max_width": 0.82, "force_apply_line_max_width": false,
                "content": json!({ "styles": styles, "text": text.join(" ") }).to_string(),
            }));
            let across = |x: f64| x / width as f64 * 2.0 - 1.0;
            let up = |y: f64| 1.0 - y / height as f64 * 2.0;
            let mut segment = b.segment(&text_id, start, duration, 15000 + layer as i64, json!({
                "source_timerange": null, "clip": placement(across(anchor.x), up(anchor.y), 1.0, 0.0), "uniform_scale": { "on": true, "value": 1.0 },
            }));
            // Desde fuera, CapCut deja animar la posición, el tamaño y el giro de un texto, pero no su opacidad, el brillo ni el desenfoque.
            let poses: Vec<(i64, captions::Pose)> = captions::breakpoints(&timing).into_iter()
                .map(|t| ((us(t) - start).clamp(0, duration), captions::pose(style, montage.canvas, caption, index, anchor, t))).collect();
            let mut movements = vec![];
            let properties: [(&str, &dyn Fn(&captions::Pose) -> f64); 4] = [
                ("KFTypePositionX", &|p| across(p.x)),
                ("KFTypePositionY", &|p| up(p.y)),
                ("UNIFORM_SCALE", &|p| p.scale),
                ("KFTypeRotation", &|p| p.angle),
            ];
            for (property, value) in properties {
                let rest = value(&captions::Pose { x: anchor.x, y: anchor.y, scale: 1.0, angle: 0.0, alpha: 1.0, blur: 0.0 });
                if poses.iter().all(|(_, p)| (value(p) - rest).abs() < 1e-6) {
                    continue;
                }
                let points: Vec<Value> = poses.iter().map(|(time, p)| json!({
                    "curveType": "Line", "graphID": "", "left_control": { "x": 0.0, "y": 0.0 },
                    "right_control": { "x": 0.0, "y": 0.0 }, "id": id(), "time_offset": time, "values": [value(p)],
                })).collect();
                movements.push(json!({ "id": id(), "material_id": "", "property_type": property, "keyframe_list": points }));
            }
            segment["common_keyframes"] = json!(movements);
            layers[layer].1.push(segment);
        }
    }
    for (i, (_, segments)) in layers.into_iter().enumerate().filter(|(_, l)| !l.1.is_empty()) {
        tracks.push(track("text", &if i == 0 { "Subtítulos".to_string() } else { format!("Subtítulos {}", i + 1) }, segments));
    }

    if !voice.is_empty() {
        tracks.push(track("audio", "Voz", voice));
    }
    if !draft.sounds.is_empty() && !montage.sounds.is_empty() {
        let mut materials = vec![];
        for sound in &draft.sounds {
            let (sound_id, length) = (id(), us(sound.seconds));
            b.add("audios", audio_material(&sound_id, &sound.label, &sound.path, length));
            materials.push((&sound.id, sound_id, length));
        }
        let volume = settings.sfx_volume;
        let mut segments = vec![];
        for (i, effect) in montage.sounds.iter().enumerate() {
            let Some((_, sound_id, length)) = materials.iter().find(|m| *m.0 == effect.id) else { continue };
            let start = us(effect.at);
            let next = montage.sounds.get(i + 1).map_or(total, |s| us(s.at));
            let duration = (*length).min(next - start).min(total - start);
            if duration > 0 {
                segments.push(b.segment(sound_id, start, duration, 0, json!({
                    "source_timerange": { "start": 0, "duration": duration }, "volume": volume,
                    "last_nonzero_volume": if volume > 0.0 { volume } else { 1.0 }, "clip": null, "hdr_settings": null,
                })));
            }
        }
        tracks.push(track("audio", "Efectos", segments));
    }

    let platform = json!({ "app_id": 359289, "app_source": "cc", "app_version": "6.7.0", "os": "windows" });
    json!({
        "canvas_config": { "background": null, "height": height, "ratio": match settings.format {
            Format::Auto => "original", Format::Vertical => "9:16", Format::Square => "1:1", Format::Wide => "16:9" }, "width": width },
        "color_space": 0,
        "config": {
            "adjust_max_index": 1, "attachment_info": [], "combination_max_index": 1, "export_range": null,
            "extract_audio_last_index": 1, "lyrics_recognition_id": "", "lyrics_sync": true, "lyrics_taskinfo": [],
            "maintrack_adsorb": true, "material_save_mode": 0, "multi_language_current": "none", "multi_language_list": [],
            "multi_language_main": "none", "multi_language_mode": "none", "original_sound_last_index": 1,
            "record_audio_last_index": 1, "sticker_max_index": 1, "subtitle_keywords_config": null,
            "subtitle_recognition_id": "", "subtitle_sync": true, "subtitle_taskinfo": [], "system_font_list": [],
            "use_float_render": false, "video_mute": false, "zoom_info_params": null },
        "cover": null, "create_time": 0, "duration": total, "extra_info": null, "fps": media.fps,
        "free_render_index_mode_on": false, "group_container": null, "id": id(), "is_drop_frame_timecode": false,
        "keyframe_graph_list": [],
        "keyframes": { "adjusts": [], "audios": [], "effects": [], "filters": [], "handwrites": [], "stickers": [], "texts": [], "videos": [] },
        "last_modified_platform": platform, "lyrics_effects": [], "materials": b.materials, "mutable_config": null,
        "name": draft.name, "new_version": "140.0.0", "path": "", "platform": platform, "relationships": [],
        "render_index_track_mode_on": false, "retouch_cover": null, "source": "default", "static_cover_image_path": "",
        "time_marks": null, "tracks": tracks, "update_time": 0, "version": 360000,
    })
}

fn meta(name: &str, folder: &Path, root: &Path, duration: &Value) -> Value {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_micros() as i64;
    let materials: Vec<Value> = [0, 1, 2, 3, 6, 7, 8].iter().map(|t| json!({ "type": t, "value": [] })).collect();
    json!({
        "cloud_draft_cover": false, "cloud_draft_sync": false, "cloud_package_completed_time": "",
        "draft_cloud_last_action_download": false, "draft_cover": "", "draft_deeplink_url": "",
        "draft_enterprise_info": { "draft_enterprise_extra": "", "draft_enterprise_id": "", "draft_enterprise_name": "", "enterprise_material": [] },
        "draft_fold_path": slashes(folder), "draft_id": id(), "draft_is_ae_produce": false, "draft_is_ai_shorts": false,
        "draft_is_article_video_draft": false, "draft_is_from_deeplink": "false", "draft_is_invisible": false,
        "draft_materials": materials, "draft_materials_copied_info": [], "draft_name": name, "draft_new_version": "",
        "draft_removable_storage_device": "", "draft_root_path": slashes(root), "draft_segment_extra_info": [],
        "draft_timeline_materials_size_": 0, "draft_type": "", "tm_draft_create": now, "tm_draft_modified": now,
        "tm_draft_removed": 0, "tm_duration": duration,
    })
}

/// Nombre válido en Windows.
pub fn safe_name(name: &str) -> String {
    let clean: String = name.chars().map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { ' ' } else { c }).collect();
    let clean: String = clean.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(80).collect();
    let clean = clean.trim_end_matches(['.', ' ']);
    if clean.is_empty() { "Cortex".into() } else { clean.into() }
}

/// Crea la carpeta del proyecto. Incluye el video y los sonidos para que siga abriendo aunque se mueva el original.
pub fn write(root: &Path, draft: Draft) -> Result<PathBuf> {
    let base = safe_name(draft.name);
    let mut name = base.clone();
    let mut n = 2;
    while root.join(&name).exists() {
        name = format!("{base} {n}");
        n += 1;
    }
    let folder = root.join(&name);
    let result = (|| -> Result<()> {
        let fail = |e: std::io::Error| format!("No se pudo escribir el proyecto en {}: {e}", folder.display());
        let media = folder.join("media");
        fs::create_dir_all(&media).map_err(fail)?;
        let video = media.join(format!("video.{}", draft.video.extension().unwrap_or_default().to_string_lossy()));
        fs::copy(draft.video, &video).map_err(fail)?;
        let voice_path = media.join("voz.wav");
        if let Some(voice) = draft.voice {
            fs::copy(voice, &voice_path).map_err(fail)?;
        }
        let mut sounds = vec![];
        for id in draft.montage.sounds.iter().map(|e| &e.id).collect::<BTreeSet<_>>() {
            let samples = sfx::audio(id);
            let label = sfx::label(id);
            let path = media.join(format!("efecto-{}.wav", safe_name(id)));
            sfx::write_wav(&path, &samples, 1)?;
            sounds.push(Sound { id: id.clone(), label, path, seconds: samples.len() as f64 / sfx::RATE as f64 });
        }
        let content = build(&Draft {
            name: &name, video: &video, voice: draft.voice.map(|_| voice_path.as_path()), sounds, ..draft
        });
        fs::write(folder.join("draft_meta_info.json"), meta(&name, &folder, root, &content["duration"]).to_string()).map_err(fail)?;
        fs::write(folder.join("draft_content.json"), content.to_string()).map_err(fail)
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(&folder); // la acabamos de crear: no dejar un proyecto a medias
    }
    result.map(|_| folder)
}
