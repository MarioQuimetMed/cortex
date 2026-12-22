import { randomUUID } from 'node:crypto';
import { existsSync } from 'node:fs';
import { copyFile, mkdir, writeFile } from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import type { Caption, Clip, MediaInfo, Settings } from './shared/types.ts';

const us = (seconds: number) => Math.round(seconds * 1e6);
const id = () => randomUUID().toUpperCase();
const slashes = (p: string) => p.replaceAll('\\', '/');
const rgb = (hex: string) => [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255);

export function findCapcutFolder(): string | null {
  const candidates = process.platform === 'win32'
    ? [path.join(process.env.LOCALAPPDATA ?? '', 'CapCut/User Data/Projects/com.lveditor.draft')]
    : [path.join(os.homedir(), 'Movies/CapCut/User Data/Projects/com.lveditor.draft')];
  return candidates.find((p) => existsSync(p)) ?? null;
}

export interface DraftInput {
  name: string;
  media: MediaInfo;
  clips: Clip[];
  captions: Caption[];
  soundTimes: number[];
  settings: Settings;
  videoPath: string;
  soundPath: string | null;
  soundDuration: number;
  fontPath: string | null;
}

const MATERIAL_KEYS = ['ai_translates', 'audio_balances', 'audio_effects', 'audio_fades', 'audio_track_indexes', 'audios',
  'beats', 'canvases', 'chromas', 'color_curves', 'common_mask', 'digital_human_model_dressing', 'digital_humans', 'drafts',
  'effects', 'flowers', 'green_screens', 'handwrites', 'hsl', 'images', 'log_color_wheels', 'loudnesses', 'manual_beautys',
  'manual_deformations', 'material_animations', 'material_colors', 'multi_language_refs', 'placeholder_infos', 'placeholders',
  'plugin_effects', 'primary_color_wheels', 'realtime_denoises', 'shapes', 'smart_crops', 'smart_relights',
  'sound_channel_mappings', 'speeds', 'stickers', 'tail_leaders', 'text_templates', 'texts', 'time_marks', 'transitions',
  'video_effects', 'video_trackings', 'videos', 'vocal_beautifys', 'vocal_separations'];

/** Construye el JSON del proyecto. Todos los tiempos van en microsegundos. */
export function buildDraft(input: DraftInput) {
  const { media, settings } = input;
  const { style } = settings;
  const materials: Record<string, object[]> = Object.fromEntries(MATERIAL_KEYS.map((k) => [k, []]));

  const segment = (materialId: string, start: number, duration: number, renderIndex: number, extra: object) => ({
    enable_adjust: true, enable_color_correct_adjust: false, enable_color_curves: true,
    enable_color_match_adjust: false, enable_color_wheels: true, enable_lut: true,
    enable_smart_color_adjust: false, last_nonzero_volume: 1, reverse: false, track_attribute: 0,
    track_render_index: 0, visible: true, id: id(), material_id: materialId,
    target_timerange: { start, duration }, common_keyframes: [] as object[], keyframe_refs: [],
    render_index: renderIndex, speed: 1, volume: 1, ...extra,
  });
  const track = (type: string, name: string, segments: object[]) => ({
    attribute: 0, flag: 0, id: id(), is_default_name: false, name, segments, type,
  });
  const speed = () => {
    const speedId = id();
    materials.speeds!.push({ curve_speed: null, id: speedId, mode: 0, speed: 1, type: 'speed' });
    return speedId;
  };
  const clipAt = (y: number) => ({
    alpha: 1, flip: { horizontal: false, vertical: false }, rotation: 0, scale: { x: 1, y: 1 }, transform: { x: 0, y },
  });

  // Video
  const videoId = id();
  const videoDuration = us(media.duration);
  materials.videos!.push({
    audio_fade: null, category_id: '', category_name: 'local', check_flag: 63487,
    crop: {
      upper_left_x: 0, upper_left_y: 0, upper_right_x: 1, upper_right_y: 0,
      lower_left_x: 0, lower_left_y: 1, lower_right_x: 1, lower_right_y: 1,
    },
    crop_ratio: 'free', crop_scale: 1, duration: videoDuration, height: media.height, width: media.width,
    id: videoId, local_material_id: '', material_id: videoId, material_name: path.basename(input.videoPath),
    media_path: '', path: slashes(input.videoPath), type: 'video',
  });
  let cursor = 0;
  const videoSegments = input.clips.map(({ source }) => {
    const start = us(source.start);
    const duration = Math.min(us(source.end), videoDuration) - start;
    const s = segment(videoId, cursor, duration, 0, {
      source_timerange: { start, duration }, extra_material_refs: [speed()],
      clip: clipAt(0), uniform_scale: { on: true, value: 1 }, hdr_settings: { intensity: 1, mode: 1, nits: 1000 },
    });
    cursor += duration;
    return s;
  });
  const total = cursor;
  const tracks = [track('video', 'Video', videoSegments)];

  // Subtítulos
  if (settings.subtitles && input.captions.length) {
    let previousEnd = 0;
    const segments: object[] = [];
    for (const caption of input.captions) {
      const start = Math.max(previousEnd, us(caption.start));
      const duration = Math.min(total, us(caption.end)) - start;
      if (duration <= 0) continue;
      previousEnd = start + duration;
      const textId = id();
      let offset = 0;
      const styles = caption.words.map((w, i) => {
        const length = w.text.length + (i < caption.words.length - 1 ? 1 : 0);
        const range = [offset, offset + length];
        offset += length;
        return {
          range,
          fill: { alpha: 1, content: { render_type: 'solid', solid: { alpha: 1, color: rgb(w.highlight ? style.highlightColor : style.color) } } },
          size: w.highlight ? Math.round(style.size * 1.15 * 10) / 10 : style.size,
          bold: false, italic: false, underline: false,
          strokes: [{ content: { solid: { alpha: 1, color: rgb(style.strokeColor) } }, width: 0.08 }],
          ...(input.fontPath ? { font: { id: '', path: slashes(input.fontPath) } } : {}),
        };
      });
      materials.texts!.push({
        id: textId, type: 'subtitle', alignment: 1, typesetting: 0, check_flag: 15, global_alpha: 1,
        letter_spacing: 0, line_spacing: 0.02, line_feed: 1, line_max_width: 0.82, force_apply_line_max_width: false,
        content: JSON.stringify({ styles, text: caption.words.map((w) => w.text).join(' ') }),
      });
      const s = segment(textId, start, duration, 15000, {
        source_timerange: null, extra_material_refs: [speed()],
        clip: clipAt(style.positionY), uniform_scale: { on: true, value: 1 },
      });
      if (style.animate && duration > 180_000) {
        s.common_keyframes.push({
          id: id(), material_id: '', property_type: 'UNIFORM_SCALE',
          keyframe_list: [[0, 0.8], [80_000, 1.07], [160_000, 1]].map(([time, value]) => ({
            curveType: 'Line', graphID: '', left_control: { x: 0, y: 0 }, right_control: { x: 0, y: 0 },
            id: id(), time_offset: time, values: [value],
          })),
        });
      }
      segments.push(s);
    }
    tracks.push(track('text', 'Subtítulos', segments));
  }

  // Efectos de sonido
  if (input.soundPath && input.soundTimes.length) {
    const soundId = id();
    const length = us(input.soundDuration);
    materials.audios!.push({
      app_id: 0, category_id: '', category_name: 'local', check_flag: 3, copyright_limit_type: 'none',
      duration: length, effect_id: '', formula_id: '', id: soundId, local_material_id: soundId, music_id: soundId,
      name: path.basename(input.soundPath), path: slashes(input.soundPath), source_platform: 0,
      type: 'extract_music', wave_points: [],
    });
    const segments = input.soundTimes.flatMap((time, i) => {
      const start = us(time);
      const duration = Math.min(length, us(input.soundTimes[i + 1] ?? Infinity) - start, total - start);
      if (duration <= 0) return [];
      return [segment(soundId, start, duration, 0, {
        source_timerange: { start: 0, duration }, extra_material_refs: [speed()],
        volume: settings.sfxVolume, last_nonzero_volume: settings.sfxVolume || 1, clip: null, hdr_settings: null,
      })];
    });
    tracks.push(track('audio', 'Efectos', segments));
  }

  const platform = { app_id: 359289, app_source: 'cc', app_version: '6.7.0', os: process.platform === 'darwin' ? 'mac' : 'windows' };
  return {
    canvas_config: { background: null, height: media.height, ratio: 'original', width: media.width },
    color_space: 0,
    config: {
      adjust_max_index: 1, attachment_info: [], combination_max_index: 1, export_range: null, extract_audio_last_index: 1,
      lyrics_recognition_id: '', lyrics_sync: true, lyrics_taskinfo: [], maintrack_adsorb: true, material_save_mode: 0,
      multi_language_current: 'none', multi_language_list: [], multi_language_main: 'none', multi_language_mode: 'none',
      original_sound_last_index: 1, record_audio_last_index: 1, sticker_max_index: 1, subtitle_keywords_config: null,
      subtitle_recognition_id: '', subtitle_sync: true, subtitle_taskinfo: [], system_font_list: [],
      use_float_render: false, video_mute: false, zoom_info_params: null,
    },
    cover: null, create_time: 0, duration: total, extra_info: null, fps: media.fps, free_render_index_mode_on: false,
    group_container: null, id: id(), is_drop_frame_timecode: false, keyframe_graph_list: [],
    keyframes: { adjusts: [], audios: [], effects: [], filters: [], handwrites: [], stickers: [], texts: [], videos: [] },
    last_modified_platform: platform, lyrics_effects: [], materials, mutable_config: null, name: input.name,
    new_version: '140.0.0', path: '', platform, relationships: [], render_index_track_mode_on: false,
    retouch_cover: null, source: 'default', static_cover_image_path: '', time_marks: null, tracks,
    update_time: 0, version: 360000,
  };
}

function buildMeta(name: string, folder: string, root: string, duration: number) {
  const now = Date.now() * 1000;
  return {
    cloud_draft_cover: false, cloud_draft_sync: false, cloud_package_completed_time: '',
    draft_cloud_last_action_download: false, draft_cover: '', draft_deeplink_url: '',
    draft_enterprise_info: { draft_enterprise_extra: '', draft_enterprise_id: '', draft_enterprise_name: '', enterprise_material: [] },
    draft_fold_path: slashes(folder), draft_id: id(), draft_is_ae_produce: false, draft_is_ai_shorts: false,
    draft_is_article_video_draft: false, draft_is_from_deeplink: 'false', draft_is_invisible: false,
    draft_materials: [0, 1, 2, 3, 6, 7, 8].map((type) => ({ type, value: [] })), draft_materials_copied_info: [],
    draft_name: name, draft_new_version: '', draft_removable_storage_device: '', draft_root_path: slashes(root),
    draft_segment_extra_info: [], draft_timeline_materials_size_: 0, draft_type: '',
    tm_draft_create: now, tm_draft_modified: now, tm_draft_removed: 0, tm_duration: duration,
  };
}

/** Escribe una carpeta de proyecto autónoma: incluye el video original y el sonido. */
export async function writeDraft(root: string, input: DraftInput): Promise<string> {
  const base = input.name.replace(/[<>:"/\\|?*\x00-\x1f]/g, ' ').replace(/\s+/g, ' ').trim().replace(/\.+$/, '').slice(0, 80) || 'RitmoCut';
  let name = base;
  for (let n = 2; existsSync(path.join(root, name)); n++) name = `${base} ${n}`;
  const folder = path.join(root, name);
  const mediaFolder = path.join(folder, 'media');
  await mkdir(mediaFolder, { recursive: true });

  const videoPath = path.join(mediaFolder, `video${path.extname(input.videoPath)}`);
  await copyFile(input.videoPath, videoPath);
  let soundPath: string | null = null;
  if (input.soundPath) {
    soundPath = path.join(mediaFolder, path.basename(input.soundPath));
    await copyFile(input.soundPath, soundPath);
  }
  const draft = buildDraft({ ...input, name, videoPath, soundPath });
  await writeFile(path.join(folder, 'draft_meta_info.json'), JSON.stringify(buildMeta(name, folder, root, draft.duration)));
  await writeFile(path.join(folder, process.platform === 'darwin' ? 'draft_info.json' : 'draft_content.json'), JSON.stringify(draft));
  return folder;
}
