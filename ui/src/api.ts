import { convertFileSrc, invoke } from '@tauri-apps/api/core';

export interface Word {
  id: number; phrase: number; text: string; start: number; end: number;
  cut: 'repeat' | 'filler' | 'manual' | null; highlight: boolean;
  /** Sonido propio, o `none` para que no suene; sin él le toca el del turno. */
  sound?: string | null;
}
export type Animation = 'none' | 'pop' | 'left' | 'right' | 'alternate' | 'up' | 'down' | 'fade' | 'zoom' | 'grow' | 'tilt';
export interface Style {
  font: string; size: number; color: string; highlightColor: string; strokeColor: string;
  positionY: number; uppercase: boolean; animation: Animation; maxWords: number;
  positionX: number; layout: 'line' | 'stack'; reveal: 'all' | 'word'; highlightFont: string; highlightScale: number;
  /** `null`: la misma que las demás. */
  highlightAnimation: Animation | null; exit: Animation; easing: 'smooth' | 'bounce' | 'linear'; duration: number; distance: number;
  blur: number; glow: number; glowColor: string; stroke: number; spacing: number; karaoke: boolean;
}
export type Pace = 'off' | 'soft' | 'normal' | 'aggressive';
export type Denoise = 'off' | 'soft' | 'strong' | 'max';
export type Format = 'auto' | 'vertical' | 'square' | 'wide';
export interface Settings {
  pace: Pace;
  /** Segundos; `null` para usar los del ritmo. */
  silence: number | null; breath: number | null;
  denoise: Denoise; clarity: boolean; level: boolean; subtitles: boolean;
  sounds: string[]; sfxOn: 'highlights' | 'all'; sfxVolume: number; format: Format; style: Style;
}
/** Parte del video que se trata por separado; van en el orden en que se verán. */
export interface Section { start: number; end: number; turn: number; zoom: number; removed: boolean; area: [number, number] }
export interface Project {
  id: string; name: string; folder: string | null; source: string; preview: string | null;
  media: { width: number; height: number; duration: number; fps: number; hasAudio: boolean };
  words: Word[]; peaks: number[]; settings: Settings; edits: Section[]; keep: number[]; language: string; names: string;
}
export interface Clip { source: { start: number; end: number }; at: number; section: number; turn: number; scale: number }
/** Centro y tamaño en puntos del cuadro final. */
export interface CaptionWord { text: string; highlight: boolean; start: number; end: number; x: number; y: number; size: number }
export interface Caption { start: number; end: number; x: number; y: number; words: CaptionWord[] }
/** Pausa que se corta, en tiempo del original. `kept`: se pidió dejarla. */
export interface Silence { start: number; end: number; kept: boolean }
/** Primera y última palabra de una toma. */
export type Take = [number, number];
export interface Montage {
  canvas: [number, number]; clips: Clip[]; captions: Caption[]; sounds: { at: number; id: string }[]; silences: Silence[]; duration: number;
}
/** `own`: importada. `partial`: le faltan letras del español. */
export interface Font { id: string; label: string; path: string; own: boolean; partial: boolean }
/** Tarjeta gráfica para la limpieza máxima. `dedicated`: con memoria propia. */
export interface Card { name: string; dedicated: boolean }
export interface Sound { id: string; label: string; path: string; own: boolean }
/** Modelo de voz: large-v3 completo o su versión turbo. */
export type Model = 'precise' | 'fast';
export interface AppInfo {
  version: string; capcut: boolean; models: { id: Model; size: number; ready: boolean }[]; fonts: Font[];
  sounds: Sound[]; accent: string | null; defaults: Settings; pending: string[];
}
export interface Recent {
  id: string; name: string; duration: number; source: string; available: boolean; joined: boolean; thumbnail: string | null; modified: number;
}
export interface Exported { path: string; name: string }

/** Todo lo que se edita y se puede deshacer. `keep`: un instante dentro de cada silencio que no se corta. */
export interface Doc { words: Word[]; settings: Settings; edits: Section[]; keep: number[] }
/** Cómo hay que escuchar la voz. */
export interface Hearing { language: string; model: Model; names: string }

export const CANCELLED = 'cancelado';
export const fileUrl = convertFileSrc;

export const api = {
  info: () => invoke<AppInfo>('app_info'),
  fonts: () => invoke<Font[]>('list_fonts'),
  /** Devuelve el `id` de cada una. */
  importFonts: (paths: string[]) => invoke<string[]>('import_fonts', { paths }),
  removeFont: (id: string) => invoke('remove_font', { id }),
  sounds: () => invoke<Sound[]>('list_sounds'),
  importSounds: (paths: string[]) => invoke<string[]>('import_sounds', { paths }),
  removeSound: (id: string) => invoke('remove_sound', { id }),
  show: () => invoke('show_window'),
  recents: () => invoke<Recent[]>('list_projects'),
  remove: (id: string) => invoke('delete_project', { id }),
  open: (id: string) => invoke<Project>('open_project', { id }),
  create: (paths: string[], hearing: Hearing) => invoke<Project>('create_project', { paths, ...hearing }),
  transcribeAgain: (hearing: Hearing) => invoke<Word[]>('transcribe_again', { ...hearing }),
  /** Devuelve el nombre sin lo que Windows no admite. */
  rename: (name: string) => invoke<string>('rename_project', { name }),
  compute: (doc: Doc) => invoke<Montage>('compute', { doc }),
  save: (id: string, doc: Doc) => invoke('save_project', { id, doc }),
  /** Video con la voz limpia para la vista previa; `null` si basta el original. */
  card: () => invoke<Card | null>('voice_card'),
  voice: (settings: Settings) => invoke<string | null>('prepare_voice', { settings }),
  markRepeats: (words: Word[]) => invoke<Word[]>('mark_repeats', { words }),
  findTakes: (words: Word[]) => invoke<Take[][]>('find_takes', { words }),
  markFillers: (words: Word[]) => invoke<Word[]>('mark_fillers', { words }),
  autoHighlight: (words: Word[]) => invoke<Word[]>('auto_highlight', { words }),
  downloadModel: (model: Model) => invoke('download_model', { model }),
  cancel: () => invoke('cancel'),
  exportCapcut: (doc: Doc) => invoke<Exported>('export_capcut', { doc }),
  exportMp4: (doc: Doc, output: string) => invoke<Exported>('export_mp4', { doc, output }),
  exportSrt: (doc: Doc, output: string) => invoke<Exported>('export_srt', { doc, output }),
  /** Número de la versión nueva o `null`. */
  checkUpdate: () => invoke<string | null>('check_update'),
  /** Si va bien no vuelve: Cortex se reinicia. */
  installUpdate: () => invoke('install_update'),
  reveal: (path: string) => invoke('reveal', { path }),
  licenses: () => invoke<string>('licenses'),
  openLicenses: () => invoke('open_licenses'),
};

export const clock = (s: number) => {
  const total = Math.max(0, Math.floor(s + 1e-6));
  const h = Math.floor(total / 3600);
  const m = Math.floor(total / 60) % 60;
  const ss = String(total % 60).padStart(2, '0');
  return h ? `${h}:${String(m).padStart(2, '0')}:${ss}` : `${m}:${ss}`;
};
