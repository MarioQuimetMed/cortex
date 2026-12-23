import { fileUrl, type Font } from './api';

const loaded = new Map<string, Promise<boolean>>();
/** Nombre con el que la ventana conoce cada archivo de fuente. No es el de la fuente, para no confundirla con otra instalada. */
export const family = (font: Font | undefined) => (font ? `"cortex ${font.path.replace(/["\\]/g, '/')}", "Segoe UI"` : '"Segoe UI"');

/** Carga el mismo archivo que usará el MP4. Devuelve `false` si la ventana no lo entiende. */
export function load(font: Font | undefined): Promise<boolean> {
  if (!font) return Promise.resolve(false);
  let ready = loaded.get(font.path);
  if (!ready) {
    const face = new FontFace(`cortex ${font.path.replace(/["\\]/g, '/')}`, `url("${fileUrl(font.path)}")`);
    document.fonts.add(face);
    ready = face.load().then(() => true, () => false);
    loaded.set(font.path, ready);
  }
  return ready;
}
