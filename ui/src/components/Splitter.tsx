import { useState } from 'react';

/** Tamaño de panel arrastrable, que se recuerda entre sesiones. */
export function usePanelSize(name: string, initial: number, min: number, max: () => number) {
  const [size, set] = useState(() => Number(localStorage.getItem(`panel-${name}`)) || initial);
  const clamp = (v: number) => Math.round(Math.max(min, Math.min(max(), v)));
  const resize = (v: number) => {
    set(clamp(v));
    localStorage.setItem(`panel-${name}`, String(clamp(v)));
  };
  return { size: clamp(size), resize, min, max };
}

export function Splitter({ panel, axis, label }: { panel: ReturnType<typeof usePanelSize>; axis: 'x' | 'y'; label: string }) {
  // Los paneles que se ajustan están a la derecha o abajo: crecen al arrastrar hacia atrás.
  const drag = (e: React.PointerEvent<HTMLDivElement>) => {
    const from = axis === 'x' ? e.clientX : e.clientY;
    const { size } = panel;
    const target = e.currentTarget;
    target.setPointerCapture(e.pointerId);
    target.onpointermove = (m) => panel.resize(size + from - (axis === 'x' ? m.clientX : m.clientY));
    target.onpointerup = () => { target.onpointermove = null; };
  };
  return (
    <div
      className={`splitter ${axis}`} role="separator" tabIndex={0} aria-label={label}
      aria-orientation={axis === 'x' ? 'vertical' : 'horizontal'}
      aria-valuenow={panel.size} aria-valuemin={panel.min} aria-valuemax={panel.max()}
      onPointerDown={drag}
      onKeyDown={(e) => {
        const step = { ArrowLeft: 16, ArrowUp: 16, ArrowRight: -16, ArrowDown: -16 }[e.key];
        if (step) { e.preventDefault(); e.stopPropagation(); panel.resize(panel.size + step); }
      }}
    />
  );
}
