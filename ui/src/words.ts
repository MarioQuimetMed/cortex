import type { Word } from './api';

/** Palabras elegidas en el guion, por su posición. */
export interface Range { anchor: number; focus: number }
export const bounds = (r: Range): [number, number] => [Math.min(r.anchor, r.focus), Math.max(r.anchor, r.focus)];

/**
 * Cambia el texto de unas palabras seguidas. Puede tener más o menos que antes: las que no cambian conservan su tiempo,
 * y las nuevas se reparten el de las que sustituyen o, si solo se añade, el de la palabra de al lado.
 */
export function retext(words: Word[], from: number, to: number, text: string): Word[] {
  const tokens = text.trim().split(/\s+/).filter(Boolean);
  const before = words.slice(from, to + 1);
  if (!tokens.length || !before.length || tokens.join(' ') === before.map((w) => w.text).join(' ')) return words;
  const least = Math.min(tokens.length, before.length);
  let head = 0;
  while (head < least && tokens[head] === before[head]!.text) head++;
  let tail = 0;
  while (tail < least - head && tokens.at(-1 - tail) === before.at(-1 - tail)!.text) tail++;
  if (head + tail === before.length) { if (head) head--; else tail--; }

  const old = before.slice(head, before.length - tail);
  const fresh = tokens.slice(head, tokens.length - tail);
  let made: Word[] = [];
  if (old.length === fresh.length) made = old.map((w, i) => ({ ...w, text: fresh[i]! }));
  else if (fresh.length) {
    const { start } = old[0]!;
    const length = old.at(-1)!.end - start;
    const total = fresh.reduce((sum, t) => sum + t.length + 1, 0);
    const highlight = old.every((w) => w.highlight && !fresh.includes(w.text));
    const left = [...old];
    let id = words.reduce((most, w) => Math.max(most, w.id), 0);
    let passed = 0;
    made = fresh.map((t) => {
      const same = left.findIndex((w) => w.text === t);
      const word = same < 0 ? { ...old[0]!, id: ++id, highlight, text: t } : left.splice(same, 1)[0]!;
      const at = start + (length * passed) / total;
      passed += t.length + 1;
      return { ...word, start: at, end: start + (length * passed) / total };
    });
  }
  return [...words.slice(0, from + head), ...made, ...words.slice(to + 1 - tail)];
}
