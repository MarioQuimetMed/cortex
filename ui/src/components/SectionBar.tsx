import { ArrowLeftToLine, ArrowRightToLine, ChevronLeft, ChevronRight, RotateCcw, RotateCw, Trash2, Undo, UnfoldHorizontal } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { clock, type Section } from '../api';
import type { Player } from '../player';
import { chosen, edit, move, neighbour, place, split, toView, type Span } from '../sections';

interface Props {
  sections: Section[]; span: Span | null; player: Player; duration: number;
  onSpan: (s: Span | null) => void; onEdit: (sections: Section[], key?: string) => void; onReset: () => void;
}

/** Lo que se puede hacer con el tramo elegido en la línea de tiempo. Sin tramo, girar y ampliar valen para todo el video. */
export function SectionBar({ sections, span, player, duration, onSpan, onEdit, onReset }: Props) {
  const all = { from: 0, to: duration };
  const parts = chosen(sections, span ?? all);
  const removed = parts.length > 0 && parts.every((p) => p.removed);
  const zoom = parts[0]?.zoom ?? 1;
  const now = () => toView(place(sections), player.time);
  const cut = () => { player.stop(); onEdit(split(sections, now())); };
  const mark = (side: 'from' | 'to') => {
    const at = now();
    const next = { ...(span ?? all), [side]: at };
    if (next.to - next.from > 0.05) onSpan(next);
    else onSpan(side === 'from' ? { from: at, to: duration } : { from: 0, to: at });
  };
  const remove = () => { if (span) onEdit(edit(sections, span, (s) => ({ ...s, removed: !removed }))); };
  const turn = (by: number) => onEdit(edit(sections, span ?? all, (s) => ({ ...s, turn: (s.turn + by + 360) % 360 })));
  const shift = (direction: -1 | 1) => {
    const target = span && neighbour(sections, span, direction);
    if (target === null) return;
    const moved = move(sections, span!, target);
    onEdit(moved.sections);
    onSpan(moved.span);
  };
  const canShift = (direction: -1 | 1) => Boolean(span) && neighbour(sections, span!, direction) !== null;
  const [open, setOpen] = useState(false);

  const keys = useRef<(e: KeyboardEvent) => void>(() => {});
  keys.current = (e) => {
    const target = e.target as HTMLElement;
    if (e.ctrlKey || e.altKey || target.matches('input:not([type=range],[type=checkbox],[type=radio],[type=color]), select')) return;
    const actions: Record<string, (() => void) | false> = {
      s: cut, i: () => mark('from'), o: () => mark('to'), r: () => turn(e.shiftKey ? -90 : 90),
      // En el guion, Supr corta palabras y Esc suelta la selección de allí.
      delete: Boolean(span) && !target.closest('.script') && remove,
      escape: Boolean(span) && !target.closest('.script') && (() => onSpan(null)),
    };
    const action = actions[e.key.toLowerCase()];
    if (action) { e.preventDefault(); action(); }
  };
  useEffect(() => {
    const down = (e: KeyboardEvent) => keys.current(e);
    addEventListener('keydown', down);
    return () => removeEventListener('keydown', down);
  }, []);

  return (
    <div className="sections" role="toolbar" aria-label="Secciones del video">
      <button onClick={cut} title="Divide el video en el cursor (S)"><UnfoldHorizontal />Dividir</button>
      <span className="gap" />
      <button className="icon" onClick={() => mark('from')} aria-label="Marcar el inicio" title="El tramo empieza en el cursor (I)"><ArrowLeftToLine /></button>
      <button className="icon" onClick={() => mark('to')} aria-label="Marcar el final" title="El tramo termina en el cursor (O)"><ArrowRightToLine /></button>
      <button onClick={remove} disabled={!span} title={removed ? 'Vuelve a incluir el tramo (Supr)' : 'Quita el tramo del video (Supr)'}>
        {removed ? <Undo /> : <Trash2 />}{removed ? 'Recuperar' : 'Quitar'}
      </button>
      <button className="icon" onClick={() => shift(-1)} disabled={!canShift(-1)} aria-label="Mover antes" title="Mover antes"><ChevronLeft /></button>
      <button className="icon" onClick={() => shift(1)} disabled={!canShift(1)} aria-label="Mover después" title="Mover después"><ChevronRight /></button>
      <span className="gap" />
      <button className="icon" onClick={() => turn(-90)} aria-label="Girar a la izquierda" title={`Girar a la izquierda ${span ? 'el tramo' : 'todo el video'} (Mayús+R)`}><RotateCcw /></button>
      <button className="icon" onClick={() => turn(90)} aria-label="Girar a la derecha" title={`Girar a la derecha ${span ? 'el tramo' : 'todo el video'} (R)`}><RotateCw /></button>
      <button onClick={() => setOpen(!open)} aria-expanded={open} title="Acerca la imagen">{Math.round(zoom * 100)} %</button>
      {open && (
        <input
          type="range" min={0.5} max={4} step={0.05} value={zoom} aria-label="Ampliar la imagen"
          onChange={(e) => { const value = Number(e.target.value); onEdit(edit(sections, span ?? all, (s) => ({ ...s, zoom: value })), 'zoom'); }}
        />
      )}
      <span className="fill" />
      <span className="soft digits">
        {span ? `Tramo ${clock(span.from)} – ${clock(span.to)} · ${(span.to - span.from).toFixed(1)} s` : 'Arrastra con Mayús para elegir un tramo, o pulsa una sección'}
      </span>
      {sections.length > 1 && <button onClick={onReset} title="Une todo de nuevo, en el orden original y sin giros">Restablecer</button>}
    </div>
  );
}
