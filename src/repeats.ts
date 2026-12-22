import type { RawWord, Word } from './shared/types.ts';

const PHRASE_PAUSE = 0.45;
const MAX_RETAKE_WORDS = 60;
const MAX_GAP_SECONDS = 12;

const normalize = (t: string) =>
  t.normalize('NFD').replace(/\p{M}/gu, '').toLowerCase().replace(/[^\p{L}\p{N}]/gu, '');

/** Agrupa las palabras en frases, por pausas y por puntuación. */
export function toWords(raw: RawWord[], spanStarts: number[]): Word[] {
  let phrase = 0;
  return raw.map((w, id) => {
    const prev = raw[id - 1];
    if (prev) {
      const newSpan = spanStarts.some((s) => s > prev.start && s <= w.start);
      if (newSpan || w.start - prev.end >= PHRASE_PAUSE || /[.?!…]$/.test(prev.text)) phrase++;
    }
    return { ...w, id, phrase, cut: null, highlight: false };
  });
}

/** Palabras en común, en orden, entre dos tomas. La última puede haber quedado a medias. */
function commonWords(a: string[], b: string[]): number {
  let row = new Array<number>(b.length + 1).fill(0);
  a.forEach((word, i) => {
    const next = [0];
    b.forEach((other, j) => {
      const same = word === other
        || (i === a.length - 1 && word.length >= 2 && other.startsWith(word));
      next.push(same ? row[j]! + 1 : Math.max(row[j + 1]!, next[j]!));
    });
    row = next;
  });
  return row[b.length]!;
}

/**
 * Marca las tomas fallidas y conserva la última. En cada posible reinicio compara
 * las N palabras anteriores con las siguientes y elige el N que mejor encaja.
 */
export function markRepeats(words: Word[]): void {
  const tokens = words.map((w) => normalize(w.text));
  for (let k = 1; k < words.length; k++) {
    const atPhraseStart = words[k]!.phrase !== words[k - 1]!.phrase;
    let best = { score: 0, n: 0 };
    for (let n = 1; n <= Math.min(k, MAX_RETAKE_WORDS); n++) {
      const start = k - n;
      if (words[k]!.start - words[start]!.start > MAX_GAP_SECONDS + n * 0.6) break;
      if (!tokens[start] || tokens[start] !== tokens[k]) continue;
      const a = tokens.slice(start, k);
      const next = tokens.slice(k, k + n);
      const identical = next.length === n && a.every((t, i) => t === next[i]);
      let accepted: boolean;
      let matches: number;
      if (!atPhraseStart) {
        // Dentro de una frase solo cuenta un tartamudeo exacto de 2+ palabras.
        matches = n;
        accepted = n >= 2 && identical;
      } else {
        matches = commonWords(a, tokens.slice(k, k + n + 3));
        const ratio = matches / n;
        // "No es caro. No es difícil." es un recurso retórico, no una repetición.
        accepted = n === 1 ? false : n <= 5 ? ratio > 0.8 : ratio >= 0.7;
      }
      const score = matches - 2 * (n - matches);
      if (accepted && score > best.score) best = { score, n };
    }
    for (let i = k - best.n; i < k; i++) words[i]!.cut = 'repeat';
  }
}
