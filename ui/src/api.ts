import { convertFileSrc, invoke } from '@tauri-apps/api/core';

export interface Word {
  id: number; phrase: number; text: string; start: number; end: number;
  cut: 'repeat' | 'filler' | 'manual' | null; highlight: boolean;
}
export type Animation = 'none' | 'pop' | 'left' | 'right' | 'alternate' | 'up' | 'down' | 'fade';
export interface Style {
  font: string; size: number; color: string; highlightColor: string; strokeColor: string;
  positionY: number; uppercase: boolean; animation: Animation; maxWords: number;
}
export type Pace = 'off' | 'soft' | 'normal' | 'aggressive';
export type Denoise = 'off' | 'soft' | 'strong';
export interface Settings { pace: Pace; denoise: Denoise; level: boolean; subtitles: boolean; sfx: string; sfxVolume: number; style: Style }
export interface Project {
  id: string; name: string; folder: string | null; source: string; preview: string | null;
  media: { width: number; height: number; duration: number; fps: number; hasAudio: boolean };
  words: Word[]; peaks: number[]; settings: Settings;
}
export interface Clip { source: { start: number; end: number }; at: number }
export interface Caption { start: number; end: number; words: { text: string; highlight: boolean; start: number }[] }
export interface Montage { clips: Clip[]; captions: Caption[]; sounds: number[]; duration: number; fontScale: number }
export interface Font { id: string; label: string; css: string; weight: number }
/** Modelo de voz: large-v3 completo o su versión turbo. */
export type Model = 'precise' | 'fast';
export interface AppInfo {
  version: string; capcut: boolean; models: { id: Model; size: number; ready: boolean }[]; fonts: Font[];
  sounds: { id: string; label: string; path: string }[]; accent: string | null; defaults: Settings; pending: string[];
}
export interface Recent {
  id: string; name: string; duration: number; source: string; available: boolean; joined: boolean; thumbnail: string | null; modified: number;
}
export interface Exported { path: string; name: string }

export const CANCELLED = 'cancelado';
export const fileUrl = convertFileSrc;

export const api = {
  info: () => invoke<AppInfo>('app_info'),
  show: () => invoke('show_window'),
  recents: () => invoke<Recent[]>('list_projects'),
  remove: (id: string) => invoke('delete_project', { id }),
  open: (id: string) => invoke<Project>('open_project', { id }),
  create: (paths: string[], language: string, model: Model) => invoke<Project>('create_project', { paths, language, model }),
  compute: (words: Word[], settings: Settings) => invoke<Montage>('compute', { words, settings }),
  save: (id: string, words: Word[], settings: Settings) => invoke('save_project', { id, words, settings }),
  /** Video con la voz limpia para la vista previa; `null` si basta el original. */
  voice: (settings: Settings) => invoke<string | null>('prepare_voice', { settings }),
  markFillers: (words: Word[]) => invoke<Word[]>('mark_fillers', { words }),
  autoHighlight: (words: Word[]) => invoke<Word[]>('auto_highlight', { words }),
  downloadModel: (model: Model) => invoke('download_model', { model }),
  cancel: () => invoke('cancel'),
  exportCapcut: (words: Word[], settings: Settings) => invoke<Exported>('export_capcut', { words, settings }),
  exportMp4: (words: Word[], settings: Settings, output: string) => invoke<Exported>('export_mp4', { words, settings, output }),
  /** Número de la versión nueva o `null`. */
  checkUpdate: () => invoke<string | null>('check_update'),
  /** Si va bien no vuelve: Cortex se reinicia. */
  installUpdate: () => invoke('install_update'),
  reveal: (path: string) => invoke('reveal', { path }),
  licenses: () => invoke<string>('licenses'),
};

export const clock = (s: number) => {
  const total = Math.max(0, Math.floor(s + 1e-6));
  const h = Math.floor(total / 3600);
  const m = Math.floor(total / 60) % 60;
  const ss = String(total % 60).padStart(2, '0');
  return h ? `${h}:${String(m).padStart(2, '0')}:${ss}` : `${m}:${ss}`;
};
