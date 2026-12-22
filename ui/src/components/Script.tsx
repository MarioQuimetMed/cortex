import { Menu, MenuItem, PredefinedMenuItem } from '@tauri-apps/api/menu';
import { RotateCcw, Scissors, X } from 'lucide-react';
import { memo, useEffect, useMemo, useRef, useState } from 'react';
import { clock, type Word } from '../api';
import type { Player } from '../player';

export type Tool = 'cut' | 'highlight' | 'edit';
interface Range { anchor: number; focus: number }
interface Props {
  /** `gone`: está en una sección quitada. */
  words: (Word & { gone?: boolean })[]; tool: Tool; player: Player; finding: boolean;
  onEdit: (edit: (words: Word[]) => Word[]) => void; onCloseFind: () => void;
}

const inRange = (i: number, r: Range | null) => r !== null && i >= Math.min(r.anchor, r.focus) && i <= Math.max(r.anchor, r.focus);
const plain = (t: string) => t.normalize('NFD').replace(/\p{M}/gu, '').toLowerCase();

/** Corta el rango o, si ya estaba cortado entero, lo recupera. */
const toggleCut = (from: number, to: number) => (words: Word[]) => {
  const restore = words.slice(from, to + 1).every((w) => w.cut);
  return words.map((w, i) => (i < from || i > to ? w : { ...w, cut: restore ? null : w.cut ?? 'manual' as const }));
};
const toggleHighlight = (from: number, to: number) => (words: Word[]) => {
  const remove = words.slice(from, to + 1).every((w) => w.highlight);
  return words.map((w, i) => (i < from || i > to ? w : { ...w, highlight: !remove }));
};

export function Script({ words, tool, player, finding, onEdit, onCloseFind }: Props) {
  const list = useRef<HTMLDivElement>(null);
  const [range, setRange] = useState<Range | null>(null);
  const [editing, setEditing] = useState<number | null>(null);
  const [query, setQuery] = useState('');
  const pressed = useRef(false);

  const phrases = useMemo(() => {
    const groups: { from: number; words: Props['words'] }[] = [];
    words.forEach((w, i) => {
      const last = groups.at(-1);
      if (last && last.words[0]!.phrase === w.phrase) last.words.push(w);
      else groups.push({ from: i, words: [w] });
    });
    return groups;
  }, [words]);

  const matches = useMemo(() => {
    const needle = finding ? plain(query.trim()) : '';
    return needle ? words.flatMap((w, i) => (plain(w.text).includes(needle) ? [i] : [])) : [];
  }, [words, query, finding]);
  const matched = useMemo(() => new Set(matches), [matches]);

  const element = (i: number) => list.current?.querySelector<HTMLElement>(`[data-i="${i}"]`);
  const move = (focus: number, extend: boolean) => {
    const i = Math.max(0, Math.min(words.length - 1, focus));
    setRange((r) => ({ anchor: extend && r ? r.anchor : i, focus: i }));
    element(i)?.scrollIntoView({ block: 'nearest' });
  };

  const apply = (r: Range, action: Tool = tool) => {
    const from = Math.min(r.anchor, r.focus);
    const to = Math.max(r.anchor, r.focus);
    if (action === 'edit') setEditing(r.focus);
    else onEdit((action === 'cut' ? toggleCut : toggleHighlight)(from, to));
  };

  // La palabra que suena se marca sin pasar por React: cambia varias veces por segundo.
  useEffect(() => {
    let current: HTMLElement | null | undefined;
    const mark = () => {
      const t = player.time;
      const i = words.findIndex((w) => t >= w.start && t < w.end);
      const next = i < 0 ? null : element(i);
      if (next === current) return;
      current?.classList.remove('now');
      next?.classList.add('now');
      if (next && !player.paused) next.scrollIntoView({ block: 'nearest' });
      current = next;
    };
    mark();
    const stop = player.subscribe(mark);
    return () => { stop(); current?.classList.remove('now'); };
  }, [words, player, editing]);

  const keys = (e: React.KeyboardEvent) => {
    if (editing !== null || e.ctrlKey || e.altKey) return;
    const at = range?.focus ?? -1;
    const row = phrases.findIndex((p) => at >= p.from && at < p.from + p.words.length);
    const actions: Record<string, () => void> = {
      ArrowRight: () => move(at + 1, e.shiftKey),
      ArrowLeft: () => move(at - 1, e.shiftKey),
      ArrowDown: () => move(phrases[Math.min(phrases.length - 1, row + 1)]!.from, e.shiftKey),
      ArrowUp: () => move(phrases[Math.max(0, row - 1)]!.from, e.shiftKey),
      Home: () => move(0, e.shiftKey),
      End: () => move(words.length - 1, e.shiftKey),
      Enter: () => range && apply(range),
      F2: () => range && apply(range, 'edit'),
      Delete: () => range && apply(range, 'cut'),
      Escape: () => setRange(null),
    };
    if (actions[e.key] && words.length) { e.preventDefault(); actions[e.key]!(); }
  };

  const indexOf = (target: EventTarget) => {
    const i = (target as HTMLElement).closest<HTMLElement>('[data-i]')?.dataset.i;
    return i === undefined ? null : Number(i);
  };

  const context = async (e: React.MouseEvent) => {
    e.preventDefault();
    const i = indexOf(e.target);
    if (i === null) return;
    const r = inRange(i, range) ? range! : { anchor: i, focus: i };
    setRange(r);
    const chosen = words.slice(Math.min(r.anchor, r.focus), Math.max(r.anchor, r.focus) + 1);
    const phrase = phrases.find((p) => i >= p.from && i < p.from + p.words.length)!;
    const item = (text: string, action: () => void) => MenuItem.new({ text, action });
    const menu = await Menu.new({
      items: await Promise.all([
        item(chosen.every((w) => w.cut) ? 'Recuperar' : 'Cortar', () => apply(r, 'cut')),
        item(chosen.every((w) => w.highlight) ? 'Quitar destacado' : 'Destacar', () => apply(r, 'highlight')),
        item('Corregir…', () => setEditing(i)),
        PredefinedMenuItem.new({ item: 'Separator' }),
        item(phrase.words.every((w) => w.cut) ? 'Recuperar la frase' : 'Cortar la frase', () => apply({ anchor: phrase.from, focus: phrase.from + phrase.words.length - 1 }, 'cut')),
        item('Reproducir desde aquí', () => { player.seek(words[i]!.start); if (player.paused) player.toggle(); }),
      ]),
    });
    await menu.popup();
  };

  const nextMatch = (back: boolean) => {
    if (!matches.length) return;
    const at = range?.focus ?? -1;
    move(back ? matches.findLast((m) => m < at) ?? matches.at(-1)! : matches.find((m) => m > at) ?? matches[0]!, false);
  };

  const commit = (i: number, text: string | null) => {
    setEditing(null);
    const clean = text?.trim();
    if (clean && clean !== words[i]!.text) onEdit((all) => all.map((w, n) => (n === i ? { ...w, text: clean } : w)));
    requestAnimationFrame(() => list.current?.focus());
  };

  return (
    <section className="script" aria-label="Guion">
      {finding && (
        <div className="find">
          <input
            autoFocus type="search" value={query} placeholder="Buscar en el guion" aria-label="Buscar en el guion"
            onChange={(e) => setQuery(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Enter') nextMatch(e.shiftKey);
              if (e.key === 'Escape') { onCloseFind(); list.current?.focus(); }
            }}
          />
          <span className="soft digits">{query.trim() ? `${matches.length} ${matches.length === 1 ? 'resultado' : 'resultados'}` : ''}</span>
          <button className="icon" onClick={onCloseFind} aria-label="Cerrar búsqueda"><X /></button>
        </div>
      )}
      {words.length === 0 ? (
        <div className="empty">
          <h2>No se reconoció voz</h2>
          <p>Aun así puedes recortar los silencios y exportar el video, sin subtítulos.</p>
        </div>
      ) : (
        <div
          ref={list} className={`words tool-${tool}`} tabIndex={0} role="listbox" aria-multiselectable="true" aria-label="Palabras del guion"
          aria-activedescendant={range ? `w${range.focus}` : undefined}
          onKeyDown={keys} onContextMenu={context}
          onPointerDown={(e) => {
            const i = e.button === 0 ? indexOf(e.target) : null;
            if (i === null) return;
            pressed.current = true;
            setRange((r) => ({ anchor: e.shiftKey && r ? r.anchor : i, focus: i }));
          }}
          onPointerOver={(e) => {
            const i = pressed.current && e.buttons & 1 ? indexOf(e.target) : null;
            if (i !== null) setRange((r) => (r ? { ...r, focus: i } : r));
          }}
          onPointerUp={() => {
            if (pressed.current && range) apply(range);
            pressed.current = false;
          }}
          onPointerLeave={() => { pressed.current = false; }}
        >
          {phrases.map((p) => {
            const last = p.from + p.words.length - 1;
            const touches = (i: number | null | undefined) => i !== null && i !== undefined && i >= p.from && i <= last;
            const selected = range && Math.min(range.anchor, range.focus) <= last && Math.max(range.anchor, range.focus) >= p.from;
            return (
              <Phrase
                key={p.from} from={p.from} words={p.words} player={player} onEdit={onEdit}
                range={selected ? range : null} editing={touches(editing) ? editing : null} onCommit={commit}
                matched={matched.size ? matched : null}
              />
            );
          })}
        </div>
      )}
    </section>
  );
}

interface PhraseProps {
  from: number; words: Props['words']; range: Range | null; editing: number | null; matched: Set<number> | null; player: Player;
  onEdit: Props['onEdit']; onCommit: (i: number, text: string | null) => void;
}

const same = (a: PhraseProps, b: PhraseProps) =>
  a.from === b.from && a.range === b.range && a.editing === b.editing && a.matched === b.matched
  && a.words.length === b.words.length && a.words.every((w, i) => w === b.words[i]);

/** Solo se vuelve a dibujar la frase que cambia; un guion largo tiene miles de palabras. */
const Phrase = memo(function Phrase({ from, words, range, editing, matched, player, onEdit, onCommit }: PhraseProps) {
  const cut = words.every((w) => w.cut);
  const why = [words.some((w) => w.cut === 'repeat') && 'Toma repetida', words.some((w) => w.cut === 'filler') && 'Muletilla', words.some((w) => w.gone) && 'Sección quitada'].filter(Boolean).join(' · ');
  return (
    <div className="phrase" role="presentation">
      <button className="time digits" tabIndex={-1} onClick={() => player.seek(words[0]!.start)} title="Ir a este momento">{clock(words[0]!.start)}</button>
      <p>
        {words.map((w, n) => {
          const i = from + n;
          if (editing === i) return <Correction key={w.id} text={w.text} onDone={(t) => onCommit(i, t)} />;
          const names = ['word'];
          if (w.cut || w.gone) names.push('cut');
          if (w.highlight) names.push('highlight');
          if (inRange(i, range)) names.push('selected');
          if (matched?.has(i)) names.push('match');
          const state = [w.cut && 'cortada', w.highlight && 'destacada'].filter(Boolean).join(', ');
          return (
            <span key={w.id} id={`w${i}`} data-i={i} className={names.join(' ')} role="option" aria-selected={inRange(i, range)} aria-label={state ? `${w.text}, ${state}` : undefined}>
              {w.text}
            </span>
          );
        })}
        {why && <span className="why">{why}</span>}
      </p>
      <button
        className="icon toggle" tabIndex={-1} onClick={() => onEdit(toggleCut(from, from + words.length - 1))}
        aria-label={cut ? 'Recuperar la frase' : 'Cortar la frase'} title={cut ? 'Recuperar la frase' : 'Cortar la frase'}
      >
        {cut ? <RotateCcw /> : <Scissors />}
      </button>
    </div>
  );
}, same);

function Correction({ text, onDone }: { text: string; onDone: (t: string | null) => void }) {
  const [value, setValue] = useState(text);
  const done = useRef(false);
  const close = (t: string | null) => { if (!done.current) { done.current = true; onDone(t); } };
  return (
    <input
      className="correction" autoFocus value={value} size={Math.max(4, value.length + 1)} aria-label={`Corregir «${text}»`} spellCheck={false}
      onFocus={(e) => e.target.select()} onChange={(e) => setValue(e.target.value)} onBlur={() => close(value)}
      onPointerDown={(e) => e.stopPropagation()}
      onKeyDown={(e) => {
        e.stopPropagation();
        if (e.key === 'Enter') close(value);
        if (e.key === 'Escape') close(null);
      }}
    />
  );
}
