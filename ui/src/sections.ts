import type { Section } from './api';

/** Tramo de la línea de tiempo, en el orden en que se ven las secciones. */
export interface Span { from: number; to: number }
export type Placed = Section & { at: number };

/** Más cerca que esto de un corte, se usa ese corte. */
const NEAR = 0.1;
const length = (s: Section) => s.end - s.start;

/** Sin cambios guardados, el video entero es una sola sección. */
export const whole = (duration: number): Section[] => [{ start: 0, end: duration, turn: 0, zoom: 1, removed: false, area: [1, 1] }];

export function place(sections: Section[]): Placed[] {
  let at = 0;
  return sections.map((s) => {
    const placed = { ...s, at };
    at += length(s);
    return placed;
  });
}

/** Vuelve a dejarlo todo, en el orden original. Los videos unidos de otro tamaño siguen siendo secciones: cada uno se ajusta al cuadro. */
export function restore(sections: Section[]): Section[] {
  const whole: Section[] = [];
  for (const s of [...sections].sort((a, b) => a.start - b.start)) {
    const last = whole.at(-1);
    if (last && last.area[0] === s.area[0] && last.area[1] === s.area[1]) last.end = s.end;
    else whole.push({ ...s, turn: 0, zoom: 1, removed: false });
  }
  return whole.length === 1 && whole[0]!.area.every((a) => a === 1) ? [] : whole;
}

/** De la línea de tiempo al video original. */
export function toSource(placed: Placed[], at: number): number {
  const s = placed.findLast((p) => at >= p.at) ?? placed[0]!;
  return Math.max(s.start, Math.min(s.end, s.start + at - s.at));
}
/** Del video original a la línea de tiempo. */
export function toView(placed: Placed[], time: number): number {
  const s = placed.find((p) => time >= p.start && time < p.end) ?? placed.reduce((a, b) => (b.end > a.end ? b : a));
  return s.at + Math.max(0, Math.min(length(s), time - s.start));
}

/** Corte más cercano a `at`, si lo hay. */
export function snap(placed: Placed[], at: number, near = NEAR): number {
  const end = placed.at(-1)!;
  const edges = [...placed.map((p) => p.at), end.at + length(end)];
  const best = edges.reduce((a, b) => (Math.abs(b - at) < Math.abs(a - at) ? b : a));
  return Math.abs(best - at) <= near ? best : at;
}

export function split(sections: Section[], at: number): Section[] {
  const placed = place(sections);
  const cut = snap(placed, at);
  return placed.flatMap(({ at: from, ...s }) => {
    if (cut <= from + 1e-6 || cut >= from + length(s) - 1e-6) return [s];
    const time = s.start + cut - from;
    return [{ ...s, end: time }, { ...s, start: time }];
  });
}

const inside = (p: Placed, span: Span) => p.at >= span.from - 1e-6 && p.at + length(p) <= span.to + 1e-6;
const snapped = (sections: Section[], span: Span): Span => {
  const placed = place(sections);
  return { from: snap(placed, span.from), to: snap(placed, span.to) };
};

/** Aplica un cambio solo al tramo elegido, separándolo del resto si hace falta. */
export function edit(sections: Section[], span: Span, change: (s: Section) => Section): Section[] {
  const exact = snapped(sections, span);
  return place(split(split(sections, exact.from), exact.to)).map((p) => {
    const { at: _, ...s } = p;
    return inside(p, exact) ? change(s) : s;
  });
}

/** Lleva el tramo a `target`, un punto de la línea de tiempo. Devuelve también dónde quedó. */
export function move(sections: Section[], span: Span, target: number): { sections: Section[]; span: Span } {
  const exact = snapped(sections, span);
  const to = snap(place(sections), target);
  if (to >= exact.from && to <= exact.to) return { sections, span };
  const parts = place(split(split(split(sections, exact.from), exact.to), to));
  const strip = ({ at: _, ...s }: Placed): Section => s;
  const block = parts.filter((p) => inside(p, exact));
  const rest = parts.filter((p) => !inside(p, exact));
  const index = rest.filter((p) => p.at + length(p) / 2 < to).length;
  const from = rest.slice(0, index).reduce((sum, p) => sum + length(p), 0);
  return {
    sections: [...rest.slice(0, index), ...block, ...rest.slice(index)].map(strip),
    span: { from, to: from + exact.to - exact.from },
  };
}

/** Punto al que saltar para adelantar o atrasar el tramo una sección, sin contar las quitadas; `null` si ya está en el borde. */
export function neighbour(sections: Section[], span: Span, direction: -1 | 1): number | null {
  const placed = place(sections);
  if (direction < 0) return placed.findLast((p) => !p.removed && p.at < span.from - NEAR)?.at ?? null;
  const next = placed.find((p) => !p.removed && p.at + length(p) > span.to + NEAR);
  return next ? next.at + length(next) : null;
}

/** Dónde quedan unas palabras seguidas; `null` si las secciones movidas las separaron. */
export function wordSpan(placed: Placed[], first: { start: number }, last: { end: number }): Span | null {
  const from = toView(placed, first.start);
  const to = toView(placed, Math.max(first.start, last.end - 0.01)) + 0.01;
  return Math.abs(to - from - (last.end - first.start)) < 0.05 ? { from, to } : null;
}

export const chosen = (sections: Section[], span: Span): Section[] =>
  place(sections).filter((p) => p.at < span.to - NEAR / 2 && p.at + length(p) > span.from + NEAR / 2);
