import { ChevronLeft, ChevronRight, RotateCcw, RotateCw, Trash2, Undo, UnfoldHorizontal } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { clock, type Section } from '../api';
import type { Player } from '../player';
import { chosen, edit, move, neighbour, place, split, toView, type Span } from '../sections';

interface Props {
  sections: Section[];
  /** Parte elegida en la línea de tiempo; las palabras elegidas en el guion no cuentan para girar ni mover. */
  span: Span | null; player: Player; duration: number;
  /** Si lo elegido, aquí o en el guion, ya está quitado. */
  removed: boolean;
  onSpan: (s: Span | null) => void; onEdit: (sections: Section[], key?: string) => void; onRemove: () => void; onReset: () => void;
}

/** Lo que se puede hacer con la parte elegida. Sin elegir nada, girar y ampliar valen para todo el video. */
export function SectionBar({ sections, span, player, duration, removed, onSpan, onEdit, onRemove, onReset }: Props) {
  const all = { from: 0, to: duration };
  const zoom = chosen(sections, span ?? all)[0]?.zoom ?? 1;
  const cut = () => {
    player.stop();
    const at = toView(place(sections), player.time);
    const next = split(sections, at);
    if (next.length === sections.length) return;
    onEdit(next);
    // Queda elegido el trozo más corto: casi siempre es el que sobra. Un clic en el otro lo cambia.
    const placed = place(next);
    const i = Math.max(1, placed.findIndex((p) => Math.abs(p.at - at) < 1e-6));
    const [a, b] = [placed[i - 1]!, placed[i]!];
    const short = a.end - a.start < b.end - b.start ? a : b;
    onSpan({ from: short.at, to: short.at + short.end - short.start });
  };
  const turn = (by: number) => onEdit(edit(sections, span ?? all, (s) => ({ ...s, turn: (s.turn + by + 360) % 360 })));
  const target = (direction: -1 | 1) => (span ? neighbour(sections, span, direction) : null);
  const shift = (direction: -1 | 1) => {
    const to = target(direction);
    if (!span || to === null) return;
    const moved = move(sections, span, to);
    onEdit(moved.sections);
    onSpan(moved.span);
  };
  const [open, setOpen] = useState(false);

  const keys = useRef<(e: KeyboardEvent) => void>(() => {});
  keys.current = (e) => {
    const target = e.target as HTMLElement;
    if (e.ctrlKey || e.altKey || target.matches('input:not([type=range],[type=checkbox],[type=radio],[type=color]), select')) return;
    const actions: Record<string, () => void> = {
      s: cut, r: () => turn(e.shiftKey ? -90 : 90), delete: onRemove, escape: () => onSpan(null),
    };
    const action = actions[e.key.toLowerCase()];
    if (action) { e.preventDefault(); action(); }
  };
  useEffect(() => {
    const down = (e: KeyboardEvent) => keys.current(e);
    addEventListener('keydown', down);
    return () => removeEventListener('keydown', down);
  }, []);

  const what = span ? 'la parte elegida' : 'todo el video';
  return (
    <div className="sections" role="toolbar" aria-label="Secciones del video">
      <button onClick={cut} title="Divide el video en el cursor (S)"><UnfoldHorizontal />Dividir</button>
      <button onClick={onRemove} title={removed ? 'Vuelve a incluir lo elegido (Supr)' : 'Quita del video lo elegido (Supr)'}>
        {removed ? <Undo /> : <Trash2 />}{removed ? 'Recuperar' : 'Quitar'}
      </button>
      <span className="gap" />
      <button className="icon" onClick={() => turn(-90)} aria-label="Girar a la izquierda" title={`Gira ${what} a la izquierda (Mayús+R)`}><RotateCcw /></button>
      <button className="icon" onClick={() => turn(90)} aria-label="Girar a la derecha" title={`Gira ${what} a la derecha (R)`}><RotateCw /></button>
      <button onClick={() => setOpen(!open)} aria-expanded={open} title={`Acerca la imagen de ${what}`}>{Math.round(zoom * 100)} %</button>
      {open && (
        <input
          type="range" min={0.5} max={4} step={0.05} value={zoom} aria-label="Ampliar la imagen"
          onChange={(e) => { const value = Number(e.target.value); onEdit(edit(sections, span ?? all, (s) => ({ ...s, zoom: value })), 'zoom'); }}
        />
      )}
      {span && (
        <>
          <span className="gap" />
          <button className="icon" onClick={() => shift(-1)} disabled={target(-1) === null} aria-label="Mover antes" title="Mover antes"><ChevronLeft /></button>
          <button className="icon" onClick={() => shift(1)} disabled={target(1) === null} aria-label="Mover después" title="Mover después"><ChevronRight /></button>
        </>
      )}
      <span className="fill" />
      <span className="soft digits">
        {span ? `Elegido: ${clock(span.from)} – ${clock(span.to)} · ${(span.to - span.from).toFixed(1)} s` : 'Arrastra sobre la onda para elegir una parte'}
      </span>
      {(sections.length > 1 || sections[0]!.turn > 0 || sections[0]!.zoom !== 1) && (
        <button onClick={onReset} title="Recupera todo, en el orden original y sin giros">Restablecer</button>
      )}
    </div>
  );
}
