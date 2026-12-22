import { existsSync } from 'node:fs';
import path from 'node:path';

const FONTS = [
  { id: 'arial-black', label: 'Arial Black', css: '"Arial Black"', weight: 900, win: 'ariblk.ttf', mac: 'Arial Black.ttf' },
  { id: 'impact', label: 'Impact', css: 'Impact', weight: 400, win: 'impact.ttf', mac: 'Impact.ttf' },
  { id: 'verdana', label: 'Verdana', css: 'Verdana', weight: 700, win: 'verdanab.ttf', mac: 'Verdana Bold.ttf' },
  { id: 'trebuchet', label: 'Trebuchet', css: '"Trebuchet MS"', weight: 700, win: 'trebucbd.ttf', mac: 'Trebuchet MS Bold.ttf' },
  { id: 'georgia', label: 'Georgia', css: 'Georgia', weight: 700, win: 'georgiab.ttf', mac: 'Georgia Bold.ttf' },
  { id: 'comic', label: 'Comic Sans', css: '"Comic Sans MS"', weight: 700, win: 'comicbd.ttf', mac: 'Comic Sans MS Bold.ttf' },
];

/** Solo fuentes del sistema que existen de verdad: CapCut las carga por su ruta. */
export const fonts = FONTS.map((f) => ({
  id: f.id, label: f.label, css: f.css, weight: f.weight,
  file: process.platform === 'win32'
    ? path.join(process.env.WINDIR ?? 'C:\\Windows', 'Fonts', f.win)
    : path.join('/System/Library/Fonts/Supplemental', f.mac),
})).filter((f) => existsSync(f.file));
