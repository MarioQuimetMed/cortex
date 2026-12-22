import type { Caption, Clip, Interval, Pace, Settings, Style, Word } from './types.ts';

/** Segundos: silencio mínimo que se corta y aire que se deja antes y después de la voz. */
export const PACES: Record<Exclude<Pace, 'off'>, { minSilence: number; before: number; after: number }> = {
  soft: { minSilence: 0.7, before: 0.16, after: 0.24 },
  normal: { minSilence: 0.4, before: 0.1, after: 0.15 },
  aggressive: { minSilence: 0.22, before: 0.05, after: 0.08 },
};

export const DEFAULT_SETTINGS: Settings = {
  pace: 'normal',
  subtitles: true,
  sfx: 'pop',
  sfxVolume: 0.6,
  style: {
    font: '', size: 12, color: '#ffffff', highlightColor: '#ffe14a', strokeColor: '#000000',
    positionY: -0.4, uppercase: false, animate: true, maxWords: 3,
  },
};

/** Punto de corte entre dos palabras: el centro de la pausa más larga que haya entre ellas. */
function boundary(a: Word, b: Word, speech: Interval[]): number {
  const from = (a.start + a.end) / 2;
  const to = (b.start + b.end) / 2;
  let best = { length: 0, at: (a.end + b.start) / 2 };
  for (let i = 0; i + 1 < speech.length; i++) {
    const start = Math.max(from, speech[i]!.end);
    const end = Math.min(to, speech[i + 1]!.start);
    if (end - start > best.length) best = { length: end - start, at: (start + end) / 2 };
  }
  return best.at;
}

function removedSpans(words: Word[], speech: Interval[], duration: number): Interval[] {
  const spans: Interval[] = [];
  for (let i = 0; i < words.length; i++) {
    if (!words[i]!.cut) continue;
    let j = i;
    while (j + 1 < words.length && words[j + 1]!.cut) j++;
    spans.push({
      start: i === 0 ? 0 : boundary(words[i - 1]!, words[i]!, speech),
      end: j === words.length - 1 ? duration : boundary(words[j]!, words[j + 1]!, speech),
    });
    i = j;
  }
  return spans;
}

export function buildClips(
  words: Word[], speech: Interval[], duration: number, fps: number, pace: Pace,
): Clip[] {
  let ranges: Interval[] = [];
  if (pace === 'off' || speech.length === 0) {
    ranges = [{ start: 0, end: duration }];
  } else {
    const p = PACES[pace];
    for (const s of speech) {
      const last = ranges.at(-1);
      const start = Math.max(0, s.start - p.before);
      const end = Math.min(duration, s.end + p.after);
      // last.end ya lleva el margen; se descuenta para medir el silencio real.
      if (last && (s.start - (last.end - p.after) < p.minSilence || start <= last.end)) last.end = end;
      else ranges.push({ start, end });
    }
  }
  for (const cut of removedSpans(words, speech, duration)) {
    ranges = ranges.flatMap((r) => {
      if (cut.end <= r.start || cut.start >= r.end) return [r];
      return [{ start: r.start, end: cut.start }, { start: cut.end, end: r.end }].filter((x) => x.end > x.start);
    });
  }
  // Los cortes caen en fotogramas exactos para que CapCut no deje huecos.
  const lastFrame = Math.floor(duration * fps + 1e-6);
  const clips: Clip[] = [];
  let frames = 0;
  for (const r of ranges) {
    const a = Math.round(r.start * fps);
    const b = Math.min(lastFrame, Math.round(r.end * fps));
    if (b - a < 3) continue;
    clips.push({ source: { start: a / fps, end: b / fps }, at: frames / fps });
    frames += b - a;
  }
  return clips;
}

export const totalDuration = (clips: Clip[]): number => {
  const last = clips.at(-1);
  return last ? last.at + last.source.end - last.source.start : 0;
};

/** Pasa un instante del video original al montaje; si cayó en un corte, usa el borde más cercano. */
export function toTimeline(time: number, clips: Clip[]): number {
  let best = 0;
  let distance = Infinity;
  for (const { source, at } of clips) {
    const inside = Math.min(source.end, Math.max(source.start, time));
    const d = Math.abs(inside - time);
    if (d < distance) { distance = d; best = at + inside - source.start; }
  }
  return best;
}

export function buildCaptions(words: Word[], clips: Clip[], style: Style): Caption[] {
  const total = totalDuration(clips);
  const active = words.filter((w) => !w.cut && w.text.trim());
  const captions: Caption[] = [];
  let group: Word[] = [];
  let cursor = 0;

  const flush = () => {
    if (!group.length) return;
    const mapped = group.map((w) => {
      const start = Math.max(cursor, toTimeline(w.start, clips));
      cursor = start;
      return {
        text: style.uppercase ? w.text.toLocaleUpperCase() : w.text,
        highlight: w.highlight,
        start,
      };
    });
    const end = Math.max(cursor, toTimeline(group.at(-1)!.end, clips));
    captions.push({ start: mapped[0]!.start, end, words: mapped });
    group = [];
  };

  for (const w of active) {
    const prev = group.at(-1);
    if (prev && (group.length >= style.maxWords || prev.phrase !== w.phrase || /[.?!…]$/.test(prev.text))) flush();
    group.push(w);
  }
  flush();

  captions.forEach((c, i) => {
    const limit = captions[i + 1]?.start ?? total;
    c.end = Math.min(limit, Math.max(c.end + 0.25, c.start + 0.3));
  });
  return captions.filter((c) => c.end - c.start > 0.03);
}

/** Momentos del montaje en los que aparece una palabra destacada. */
export function highlightTimes(captions: Caption[]): number[] {
  const times: number[] = [];
  for (const w of captions.flatMap((c) => c.words)) {
    if (w.highlight && w.start - (times.at(-1) ?? -1) >= 0.2) times.push(w.start);
  }
  return times;
}

const STOPWORDS = new Set(('para como cuando donde porque sobre desde hasta entre también tambien pero esta este estos estas '
  + 'todo todos toda todas mucho mucha muchos muchas después despues antes ahora cada tiene tienes tengo puede puedes voy vamos '
  + 'hacer haces está están estan ustedes nosotros ellos ellas cual quien aquí aqui solo sólo más mas muy '
  + 'about there their which would could should because really going thing things with that this from have your '
  + 'você voce isso então muito quando porque').split(' '));

/** Destaca la palabra con más peso de cada grupo de unas cinco palabras. */
export function autoHighlight(words: Word[]): void {
  for (const w of words) w.highlight = false;
  const active = words.filter((w) => !w.cut);
  for (let i = 0; i < active.length; i += 5) {
    let best: Word | undefined;
    let bestScore = 4;
    for (const w of active.slice(i, i + 5)) {
      const clean = w.text.toLocaleLowerCase().replace(/[^\p{L}\p{N}]/gu, '');
      if (STOPWORDS.has(clean)) continue;
      const score = /\d/.test(clean) ? 20 : clean.length;
      if (score > bestScore) { bestScore = score; best = w; }
    }
    if (best) best.highlight = true;
  }
}
