import { useCallback, useEffect, useRef, useState } from 'react';
import { clock, type Montage, type Project, type Word } from '../api';
import type { Player } from '../player';

interface Props { project: Project; words: Word[]; montage: Montage; player: Player; theme: string }

const STEPS = [0.5, 1, 2, 5, 10, 15, 30, 60, 120, 300, 600];

/** El original completo: lo que se conserva, lo cortado (rayado en rojo) y lo destacado (amarillo). */
export function Timeline({ project, words, montage, player, theme }: Props) {
  const scroller = useRef<HTMLDivElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const [zoom, setZoom] = useState(1);
  const [size, setSize] = useState({ width: 0, height: 0 });
  const { duration } = project.media;
  const full = size.width * zoom;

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

    const ruler = 20;
    const body = height - ruler;
    g.fillStyle = color('--kept');
    let edge = 0;
    const cuts: [number, number][] = [];
    for (const { source } of montage.clips) {
      g.fillRect(x(source.start), ruler, x(source.end) - x(source.start), body);
      if (source.start > edge) cuts.push([edge, source.start]);
      edge = source.end;
    }
    if (edge < duration - 0.05) cuts.push([edge, duration]);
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
      const a = Math.floor(((p + left) / full) * peaks.length);
      const b = Math.max(a + 1, Math.floor(((p + 3 + left) / full) * peaks.length));
      let peak = 0;
      for (let i = a; i < b; i++) peak = Math.max(peak, peaks[i] ?? 0);
      const tall = Math.max(1, peak * (body - 18));
      g.fillRect(p, ruler + (body - tall) / 2, 2, tall);
    }
    g.fillStyle = color('--marker');
    for (const word of words) if (word.highlight && !word.cut) g.fillRect(x(word.start), height - 6, Math.max(3, x(word.end) - x(word.start)), 6);

    const step = STEPS.find((s) => (s / duration) * full >= 64) ?? 1200;
    g.fillStyle = color('--soft');
    g.font = '11px "Segoe UI Variable Text", "Segoe UI"';
    for (let t = Math.floor(((left / full) * duration) / step) * step; t <= duration && x(t) < width; t += step) {
      g.fillRect(x(t), ruler - 5, 1, 5);
      g.fillText(step < 1 ? t.toFixed(1) : clock(t), x(t) + 4, 13);
    }
    g.fillStyle = color('--ink');
    g.fillRect(Math.round(x(player.time)), 0, 2, height);
  }, [size, full, duration, montage, words, project, player]);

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
      const x = (player.time / duration) * full;
      if (x < el.scrollLeft || x > el.scrollLeft + el.clientWidth - 40) el.scrollLeft = x - 40;
    }
    draw();
  }), [player, draw, duration, full]);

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

  const scrub = (e: React.PointerEvent) => {
    const el = scroller.current!;
    player.seek(((e.clientX - el.getBoundingClientRect().left + el.scrollLeft) / full) * duration);
  };
  return (
    <div
      className="timeline" ref={scroller} onScroll={draw} tabIndex={0} role="slider" aria-label="Línea de tiempo del video original"
      aria-valuemin={0} aria-valuemax={Math.round(duration)} aria-valuenow={Math.round(player.time)}
      onPointerDown={(e) => { if (e.button === 0) { e.currentTarget.setPointerCapture(e.pointerId); scrub(e); } }}
      onPointerMove={(e) => { if (e.buttons & 1) scrub(e); }}
      onKeyDown={(e) => {
        const step = { ArrowLeft: -1, ArrowRight: 1 }[e.key];
        if (step) { e.preventDefault(); e.stopPropagation(); player.seek(player.time + step * (e.shiftKey ? 5 : 1)); }
      }}
    >
      <canvas ref={canvas} style={{ width: size.width, height: size.height }} />
      <div style={{ width: full, height: 1, marginTop: -1 }} />
    </div>
  );
}
