import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Trash2, Undo } from 'lucide-react';
import { clock, type Montage, type Project, type Section, type Word } from '../api';
import type { Player } from '../player';
import { move, place, snap, toSource, toView, type Span } from '../sections';

interface Props {
  project: Project; words: Word[]; sections: Section[]; span: Span | null; montage: Montage; player: Player; theme: string;
  /** Acción que se ofrece junto a la parte elegida; sin ella, no se muestra. */
  onRemove?: () => void; removed: boolean;
  onSpan: (s: Span | null) => void; onEdit: (sections: Section[]) => void;
}

const RULER = 20;
/** Franja con los nombres de las secciones, para elegirlas y arrastrarlas. */
const HEADS = 20;
/** Una parte más corta es un clic con la mano temblorosa. */
const SHORTEST = 0.15;

const STEPS = [0.5, 1, 2, 5, 10, 15, 30, 60, 120, 300, 600];

/** El video completo, en el orden de sus secciones: lo que se conserva, lo cortado (rayado en rojo) y lo destacado (amarillo). */
export function Timeline({ project, words, sections, span, montage, player, theme, removed, onRemove, onSpan, onEdit }: Props) {
  const scroller = useRef<HTMLDivElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const action = useRef<HTMLButtonElement>(null);
  const [pulling, setPulling] = useState(false);
  const [zoom, setZoom] = useState(1);
  const [size, setSize] = useState({ width: 0, height: 0 });
  const { duration } = project.media;
  const full = size.width * zoom;
  const placed = useMemo(() => place(sections), [sections]);
  /** Dónde caería lo que se está arrastrando. */
  const [drop, setDrop] = useState<number | null>(null);

  const draw = useCallback(() => {
    const el = canvas.current;
    const { width, height } = size;
    if (!el || !width) return;
    const ratio = devicePixelRatio;
    const w = Math.round(width * ratio);
    const h = Math.round(height * ratio);
    if (el.width !== w || el.height !== h) { el.width = w; el.height = h; }
    const g = el.getContext('2d')!;
    const css = getComputedStyle(el);
    const color = (name: string) => css.getPropertyValue(name).trim();
    const left = scroller.current!.scrollLeft;
    const x = (t: number) => (t / duration) * full - left;
    g.setTransform(ratio, 0, 0, ratio, 0, 0);
    g.clearRect(0, 0, width, height);

    const ruler = RULER + HEADS;
    const body = height - ruler;
    g.fillStyle = color('--kept');
    const cuts: [number, number][] = [];
    placed.forEach((s, i) => {
      let edge = s.at;
      for (const { section, source } of montage.clips) {
        if (section !== i) continue;
        const [a, b] = [s.at + source.start - s.start, s.at + source.end - s.start];
        g.fillRect(x(a), ruler, x(b) - x(a), body);
        if (a > edge + 0.02) cuts.push([edge, a]);
        edge = b;
      }
      const end = s.at + s.end - s.start;
      if (edge < end - 0.05) cuts.push([edge, end]);
    });
    g.strokeStyle = color('--pencil');
    g.lineWidth = 1;
    g.globalAlpha = 0.4;
    for (const [a, b] of cuts) {
      const from = Math.max(-body, x(a));
      const to = Math.min(width + body, x(b));
      if (to <= 0 || from >= width) continue;
      g.save();
      g.beginPath();
      g.rect(from, ruler, to - from, body);
      g.clip();
      g.beginPath();
      for (let p = Math.floor((from - body) / 7) * 7; p < to; p += 7) { g.moveTo(p, height); g.lineTo(p + body, ruler); }
      g.stroke();
      g.restore();
    }
    g.globalAlpha = 1;

    g.fillStyle = color('--wave');
    const { peaks } = project;
    for (let p = 0; p < width; p += 3) {
      const from = toSource(placed, ((p + left) / full) * duration) / duration;
      const a = Math.floor(from * peaks.length);
      const b = Math.max(a + 1, Math.floor((from + 3 / full) * peaks.length));
      let peak = 0;
      for (let i = a; i < b; i++) peak = Math.max(peak, peaks[i] ?? 0);
      const tall = Math.max(1, peak * (body - 18));
      g.fillRect(p, ruler + (body - tall) / 2, 2, tall);
    }
    g.fillStyle = color('--marker');
    for (const word of words) {
      if (word.highlight && !word.cut) g.fillRect(x(toView(placed, word.start)), height - 6, Math.max(3, ((word.end - word.start) / duration) * full), 6);
    }

    const accent = color('--accent');
    g.font = '11px "Segoe UI Variable Text", "Segoe UI"';
    placed.forEach((s, i) => {
      const [a, b] = [x(s.at), x(s.at + s.end - s.start)];
      if (b < 0 || a > width) return;
      const active = span && s.at >= span.from - 0.05 && s.at + s.end - s.start <= span.to + 0.05;
      g.fillStyle = active ? accent : color('--hover');
      g.globalAlpha = s.removed && !active ? 0.5 : 1;
      g.fillRect(a + 1, RULER + 1, Math.max(1, b - a - 2), HEADS - 3);
      g.save();
      g.beginPath();
      g.rect(a + 1, RULER, Math.max(0, b - a - 4), HEADS);
      g.clip();
      g.fillStyle = color(active ? '--on-accent' : '--ink');
      const extra = [s.removed && 'quitada', s.turn && `${s.turn}°`, s.zoom !== 1 && `${Math.round(s.zoom * 100)} %`].filter(Boolean).join(' · ');
      g.fillText(`${placed.length > 1 ? i + 1 : 'Todo el video'}${extra ? ` · ${extra}` : ''}`, Math.max(a, 0) + 6, RULER + 14);
      g.restore();
      g.globalAlpha = 1;
      if (i) { g.fillStyle = color('--ink'); g.fillRect(Math.round(a), RULER, 1, height - RULER); }
    });
    if (span) {
      const [a, b] = [x(span.from), x(span.to)];
      g.fillStyle = accent;
      g.globalAlpha = 0.25;
      g.fillRect(a, ruler, b - a, body);
      g.globalAlpha = 1;
      g.fillRect(a, ruler, 2, body);
      g.fillRect(b - 2, ruler, 2, body);
    }
    if (drop !== null) { g.fillStyle = accent; g.fillRect(x(drop) - 2, RULER, 4, height - RULER); }

    const step = STEPS.find((s) => (s / duration) * full >= 64) ?? 1200;
    g.fillStyle = color('--soft');
    for (let t = Math.floor(((left / full) * duration) / step) * step; t <= duration && x(t) < width; t += step) {
      g.fillRect(x(t), RULER - 5, 1, 5);
      g.fillText(step < 1 ? t.toFixed(1) : clock(t), x(t) + 4, 13);
    }
    g.fillStyle = color('--ink');
    const now = Math.round(x(toView(placed, player.time)));
    g.fillRect(now, 0, 2, height);
    g.beginPath();
    g.moveTo(now - 5, 0);
    g.lineTo(now + 7, 0);
    g.lineTo(now + 1, 9);
    g.fill();

    if (action.current && span) {
      const [a, b] = [Math.max(0, x(span.from)), Math.min(width, x(span.to))];
      const half = action.current.offsetWidth / 2;
      action.current.style.visibility = b < a ? 'hidden' : '';
      action.current.style.left = `${Math.max(4, Math.min(width - half * 2 - 4, (a + b) / 2 - half))}px`;
    }
  }, [size, full, duration, montage, words, project, player, placed, span, drop, pulling, removed, onRemove]);

  useEffect(() => {
    const observer = new ResizeObserver(() => {
      const { clientWidth: width, clientHeight: height } = scroller.current!;
      setSize({ width, height });
    });
    observer.observe(scroller.current!);
    return () => observer.disconnect();
  }, []);
  useEffect(() => { draw(); }, [draw, theme]);
  useEffect(() => player.subscribe(() => {
    const el = scroller.current;
    if (el && !player.paused && full > el.clientWidth) {
      const x = (toView(placed, player.time) / duration) * full;
      if (x < el.scrollLeft || x > el.scrollLeft + el.clientWidth - 40) el.scrollLeft = x - 40;
    }
    draw();
  }), [player, draw, duration, full, placed]);

  // React registra `wheel` como pasivo; hace falta uno propio para impedir el zoom de la página.
  const anchor = useRef<{ time: number; x: number } | null>(null);
  useEffect(() => {
    const el = scroller.current!;
    const wheel = (e: WheelEvent) => {
      e.preventDefault();
      if (!e.ctrlKey) { el.scrollLeft += e.deltaY + e.deltaX; return; }
      const x = e.clientX - el.getBoundingClientRect().left;
      anchor.current = { time: ((el.scrollLeft + x) / full) * duration, x };
      setZoom((z) => Math.max(1, Math.min(Math.max(1, duration / 4), z * (e.deltaY < 0 ? 1.25 : 0.8))));
    };
    el.addEventListener('wheel', wheel, { passive: false });
    return () => el.removeEventListener('wheel', wheel);
  }, [full, duration]);
  useEffect(() => {
    if (anchor.current) scroller.current!.scrollLeft = (anchor.current.time / duration) * full - anchor.current.x;
    anchor.current = null;
    draw();
  }, [full, duration, draw]);

  // Lo elegido en el guion puede estar fuera de la vista.
  useEffect(() => {
    const el = scroller.current!;
    if (!span || drag.current || full <= el.clientWidth) return;
    const x = (span.from / duration) * full;
    if (x < el.scrollLeft || x > el.scrollLeft + el.clientWidth - 40) el.scrollLeft = x - 40;
  }, [span, duration, full]);

  const at = (e: React.PointerEvent) => {
    const el = scroller.current!;
    return Math.max(0, Math.min(duration, ((e.clientX - el.getBoundingClientRect().left + el.scrollLeft) / full) * duration));
  };
  const seek = (view: number) => player.seek(toSource(placed, view));
  /** Los cortes atraen el puntero cuando está a pocos puntos. */
  const near = (view: number) => snap(placed, view, (8 / full) * duration);
  const drag = useRef<{ kind: 'seek' | 'mark' | 'edge' | 'head'; from: number; x: number; span: Span; moved: boolean } | null>(null);

  /** Qué hay bajo el puntero: la regla mueve el cursor, los bordes ajustan lo elegido y el resto elige. */
  const zone = (e: React.PointerEvent): 'seek' | 'mark' | 'from' | 'to' | 'head' => {
    const box = scroller.current!.getBoundingClientRect();
    const y = e.clientY - box.top;
    if (y < RULER) return 'seek';
    if (y < RULER + HEADS && placed.length > 1) return 'head';
    const away = (t: number) => Math.abs((t / duration) * full - scroller.current!.scrollLeft - (e.clientX - box.left));
    if (span && Math.min(away(span.from), away(span.to)) <= 6) return away(span.from) < away(span.to) ? 'from' : 'to';
    return 'mark';
  };
  const press = (e: React.PointerEvent<HTMLDivElement>) => {
    const el = e.currentTarget;
    if (e.button !== 0 || e.clientY - el.getBoundingClientRect().top > el.clientHeight) return;
    el.setPointerCapture(e.pointerId);
    const from = at(e);
    const s = placed.findLast((p) => from >= p.at)!;
    const own: Span = { from: s.at, to: s.at + s.end - s.start };
    const start = { from, x: e.clientX, span: own, moved: false };
    const over = zone(e);
    if (span && (over === 'from' || over === 'to')) drag.current = { ...start, kind: 'edge', from: over === 'from' ? span.to : span.from };
    // Si ya hay una parte elegida se arrastra entera, aunque sea un trozo de una sección.
    else if (over === 'head') drag.current = { ...start, kind: 'head', span: span && from >= span.from && from <= span.to ? span : own };
    else {
      drag.current = { ...start, kind: over === 'seek' ? 'seek' : 'mark' };
      seek(from);
    }
  };
  const pull = (e: React.PointerEvent<HTMLDivElement>) => {
    const d = drag.current;
    if (!d || !(e.buttons & 1)) {
      e.currentTarget.style.cursor = { seek: 'col-resize', from: 'col-resize', to: 'col-resize', head: 'grab', mark: 'text' }[zone(e)];
      return;
    }
    if (!d.moved && Math.abs(e.clientX - d.x) > 4) {
      d.moved = true;
      if (d.kind !== 'seek') player.stop();
      if (d.kind === 'mark') d.from = near(d.from);
      setPulling(true);
    }
    const el = e.currentTarget;
    const box = el.getBoundingClientRect();
    if (d.moved && e.clientX > box.right - 16) el.scrollLeft += 12;
    if (d.moved && e.clientX < box.left + 16) el.scrollLeft -= 12;
    const to = at(e);
    if (d.kind === 'seek') seek(to);
    else if (!d.moved) return;
    else if (d.kind === 'head') {
      const target = near(to);
      setDrop(target > d.span.from && target < d.span.to ? null : target);
    } else {
      const end = near(to);
      onSpan({ from: Math.min(d.from, end), to: Math.max(d.from, end) });
      seek(end);
    }
  };
  const release = () => {
    const d = drag.current;
    drag.current = null;
    setDrop(null);
    setPulling(false);
    if (!d || d.kind === 'seek') return;
    if (d.kind === 'head' && d.moved) {
      if (drop === null) return;
      const moved = move(sections, d.span, drop);
      onEdit(moved.sections);
      return onSpan(moved.span);
    }
    if (d.moved && span && span.to - span.from >= SHORTEST) return;
    if (!d.moved && d.kind === 'edge') return;
    // Un clic elige la sección; otro sobre la misma la suelta. Con el video sin dividir, solo mueve el cursor.
    const same = span && Math.abs(span.from - d.span.from) < 0.05 && Math.abs(span.to - d.span.to) < 0.05;
    onSpan(placed.length < 2 || same || d.moved ? null : d.span);
  };
  /** Desde dónde se elige con el teclado. */
  const pin = useRef<number | null>(null);
  const keys = (e: React.KeyboardEvent) => {
    const step = { ArrowLeft: -1, ArrowRight: 1, PageUp: -5, PageDown: 5 }[e.key];
    if (!step) return;
    e.preventDefault();
    e.stopPropagation();
    const now = toView(placed, player.time);
    const to = Math.max(0, Math.min(duration, now + step));
    if (e.shiftKey) {
      if (!span || pin.current === null) pin.current = now;
      onSpan({ from: Math.min(pin.current, to), to: Math.max(pin.current, to) });
    } else pin.current = null;
    seek(to);
  };
  return (
    <>
      <div
        className="timeline" ref={scroller} onScroll={draw} tabIndex={0} role="slider" aria-label="Línea de tiempo del video"
        aria-valuemin={0} aria-valuemax={Math.round(duration)} aria-valuenow={Math.round(toView(placed, player.time))}
        onPointerDown={press} onPointerMove={pull} onPointerUp={release} onKeyDown={keys}
        onPointerCancel={() => { drag.current = null; setDrop(null); setPulling(false); }}
      >
        <canvas ref={canvas} style={{ width: size.width, height: size.height }} />
        <div style={{ width: full, height: 1, marginTop: -1 }} />
      </div>
      {span && onRemove && !pulling && (
        <button ref={action} className="act" onClick={onRemove} title={`${removed ? 'Vuelve a incluir' : 'Quita del video'} esta parte (Supr)`}>
          {removed ? <Undo /> : <Trash2 />}{removed ? 'Recuperar' : 'Quitar'}
        </button>
      )}
    </>
  );
}
