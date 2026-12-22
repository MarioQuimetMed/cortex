export interface Interval { start: number; end: number }

export interface RawWord extends Interval { text: string }

/** Por qué una palabra está fuera del montaje. */
export type CutReason = 'repeat' | 'manual' | null;

export interface Word extends RawWord {
  id: number;
  phrase: number;
  cut: CutReason;
  highlight: boolean;
}

export type Pace = 'off' | 'soft' | 'normal' | 'aggressive';

export interface Style {
  font: string;
  size: number;          // en unidades de CapCut
  color: string;
  highlightColor: string;
  strokeColor: string;
  positionY: number;     // -1 (abajo) a 1 (arriba), igual que en CapCut
  uppercase: boolean;
  animate: boolean;
  maxWords: number;
}

export interface Settings {
  pace: Pace;
  subtitles: boolean;
  sfx: string;           // id del sonido o 'none'
  sfxVolume: number;     // 0..1
  style: Style;
}

export interface MediaInfo { width: number; height: number; duration: number; fps: number; hasAudio: boolean }

export interface Project {
  id: string;
  name: string;
  media: MediaInfo;
  speech: Interval[];
  words: Word[];
  peaks: number[];
}

/** Trozo del video original que se conserva, con su lugar en el montaje. */
export interface Clip { source: Interval; at: number }

export interface Caption extends Interval { words: { text: string; highlight: boolean; start: number }[] }
