import type { Animation, Caption, CaptionWord, Montage, Style } from './api';

/** Las mismas cuentas que `timing` y `pose` en src-tauri/src/captions.rs: así la vista previa es igual al video exportado. */
const OFFSETS: Partial<Record<Animation, [number, number]>> = { left: [-0.18, 0], right: [0.18, 0], up: [0, -0.07], down: [0, 0.07] };
const FROM: Partial<Record<Animation, number>> = { pop: 0.7, zoom: 1.8, grow: 0.3 };
const clamp = (v: number, low: number, high: number) => Math.max(low, Math.min(high, v));

export interface Pose { x: number; y: number; scale: number; angle: number; alpha: number; blur: number }

const remaining = (easing: Style['easing'], p: number) => {
  const q = 1 - p;
  return easing === 'linear' ? q : easing === 'bounce' ? q * q * (2.70158 * q - 1.70158) : q ** 3;
};

export function pose(style: Style, canvas: Montage['canvas'], c: Caption, index: number, word: CaptionWord, at: number): Pose {
  const own = word.highlight ? style.highlightAnimation : null;
  const entrance = own ?? style.animation;
  const start = style.reveal === 'word' ? clamp(word.start, c.start, c.end) : c.start;
  const seconds = (part: number) => Math.min(clamp(style.duration, 0.05, 2), (c.end - start) * part);
  const enter = entrance === 'none' ? 0 : seconds(0.4);
  const leave = c.end - (style.exit === 'none' ? 0 : seconds(0.3));
  const still = { x: word.x, y: word.y, scale: 1, angle: 0, alpha: at < start ? 0 : 1, blur: 0 };
  if (at < start) return still;

  let animation: Animation, left: number, shown: number, sign: number, grouped: boolean;
  if (at < start + enter) {
    shown = clamp((at - start) / enter, 0, 1);
    [animation, sign, grouped] = [entrance, 1, style.reveal === 'all' && own === null];
    left = remaining(entrance === 'pop' ? 'bounce' : style.easing, shown);
  } else if (at > leave && c.end > leave) {
    shown = clamp((c.end - at) / (c.end - leave), 0, 1);
    [animation, sign, grouped] = [style.exit, -1, true];
    left = remaining('smooth', shown);
  } else return still;

  const travel = clamp(style.distance, 0, 4) * left;
  const [dx, dy] = animation === 'alternate' ? OFFSETS[index % 2 ? 'right' : 'left']! : OFFSETS[animation] ?? [0, 0];
  const scale = Math.max(0.05, 1 + ((FROM[animation] ?? 1) - 1) * travel);
  const angle = animation === 'tilt' ? -12 * travel : 0;
  const [px, py] = grouped ? [c.x, c.y] : [word.x, word.y];
  const [rx, ry] = [(word.x - px) * scale, (word.y - py) * scale];
  const [sin, cos] = [Math.sin((angle * Math.PI) / 180), Math.cos((angle * Math.PI) / 180)];
  return {
    x: px + rx * cos - ry * sin + sign * dx * travel * canvas[0],
    y: py + rx * sin + ry * cos - sign * dy * travel * canvas[1],
    scale, angle,
    alpha: animation === 'pop' && sign > 0 ? 1 : Math.min(1, shown * 2),
    blur: clamp(style.blur, 0, 1) * word.size * 0.3 * clamp(left, 0, 1),
  };
}

export const lit = (style: Style, word: CaptionWord, at: number) => (style.karaoke ? at >= word.start && at < word.end : word.highlight);

type Look = Omit<Style, 'size' | 'positionX' | 'positionY'>;
const base: Look = {
  font: 'arial-black', highlightFont: '', color: '#ffffff', highlightColor: '#ffe14a', strokeColor: '#000000', glowColor: '#1e7bff',
  maxWords: 3, layout: 'line', reveal: 'all', highlightScale: 1.15, animation: 'pop', highlightAnimation: null, exit: 'none', easing: 'smooth',
  duration: 0.28, distance: 1, blur: 0, glow: 0, stroke: 1, spacing: 1, karaoke: false, uppercase: false,
};
/** Puntos de partida completos: después se puede cambiar todo. No tocan el tamaño ni el lugar. */
export const PRESETS: { id: string; label: string; look: Look }[] = [
  {
    id: 'neon', label: 'Neón', look: {
      ...base, font: 'arial', highlightFont: 'arial-bold', highlightColor: '#6cc4ff', layout: 'stack', reveal: 'word', maxWords: 4, highlightScale: 1.9,
      animation: 'none', highlightAnimation: 'up', duration: 0.35, distance: 1.5, blur: 0.8, glow: 0.8, stroke: 0.5, spacing: 0.8,
    },
  },
  {
    id: 'fire', label: 'Fuego', look: {
      ...base, font: 'arial-bold', highlightFont: 'arial-black', highlightColor: '#ff9a3d', glowColor: '#ff5a00', layout: 'stack', reveal: 'word', maxWords: 5,
      highlightScale: 1.75, animation: 'fade', highlightAnimation: 'up', duration: 0.3, blur: 0.5, glow: 0.7, stroke: 0.5, spacing: 0.85,
    },
  },
  { id: 'pop', label: 'Rebote', look: base },
  {
    id: 'viral', label: 'Viral', look: { ...base, font: 'segoe-black', highlightColor: '#35e06f', highlightScale: 1.1, stroke: 1.5, uppercase: true, duration: 0.2 },
  },
  { id: 'karaoke', label: 'Karaoke', look: { ...base, font: 'segoe-black', highlightColor: '#4ade80', maxWords: 5, highlightScale: 1, animation: 'fade', karaoke: true } },
  {
    id: 'impact', label: 'Impacto', look: {
      ...base, font: 'impact', highlightColor: '#ff4d4d', layout: 'stack', reveal: 'word', maxWords: 4, highlightScale: 2, animation: 'grow', highlightAnimation: 'zoom',
      easing: 'bounce', duration: 0.3, blur: 0.4, stroke: 1.2, spacing: 0.9,
    },
  },
  {
    id: 'clean', label: 'Limpio', look: {
      ...base, font: 'segoe-bold', highlightColor: '#ffffff', maxWords: 5, highlightScale: 1, animation: 'up', exit: 'up', duration: 0.35, distance: 0.6, blur: 0.4, stroke: 0.4,
    },
  },
  {
    id: 'one', label: 'De a una', look: { ...base, font: 'impact', highlightColor: '#ffe14a', maxWords: 1, highlightScale: 1.25, stroke: 1.3, uppercase: true, duration: 0.2 },
  },
  {
    id: 'editorial', label: 'Editorial', look: {
      ...base, font: 'georgia', highlightColor: '#c9a2ff', layout: 'stack', maxWords: 5, highlightScale: 1.7, animation: 'fade', exit: 'fade', duration: 0.4, stroke: 0.4, spacing: 0.9,
    },
  },
  {
    id: 'sides', label: 'Laterales', look: { ...base, font: 'bahnschrift', highlightColor: '#5ad1ff', maxWords: 4, animation: 'alternate', exit: 'fade', duration: 0.35, blur: 0.3, stroke: 0.8 },
  },
];
export const presetOf = (style: Style) => PRESETS.find((p) => Object.entries(p.look).every(([k, v]) => style[k as keyof Style] === v))?.id ?? '';
