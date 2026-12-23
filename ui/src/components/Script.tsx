import { Menu, MenuItem, PredefinedMenuItem } from '@tauri-apps/api/menu';
import { Highlighter, Music2, PencilLine, Play, Plus, RotateCcw, Trash2, X } from 'lucide-react';
import { memo, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { clock, type Sound, type Word } from '../api';
import type { Player } from '../player';
import { bounds, retext, type Range } from '../words';

/** Lo que se está escribiendo: el texto de unas palabras o, con `add`, algo nuevo antes (-1) o después (1) de una. */
interface Editing { from: number; to: number; text: string; add?: -1 | 1 }
/** `gone`: está en una sección quitada. `picked`: está en la parte elegida en la línea de tiempo. */
export type ScriptWord = Word & { gone?: boolean; picked?: boolean };
interface Props {
  words: ScriptWord[]; player: Player; finding: boolean; sounds: Sound[];
  range: Range | null; onRange: (r: Range | null) => void;
  onEdit: (edit: (words: Word[]) => Word[]) => void; onRemove: (r: Range) => void; onCloseFind: () => void;
}

const inRange = (i: number, r: Range | null) => r !== null && i >= Math.min(r.anchor, r.focus) && i <= Math.max(r.anchor, r.focus);
const plain = (t: string) => t.normalize('NFD').replace(/\p{M}/gu, '').toLowerCase();

export const isRemoved = (words: Props['words']) => words.every((w) => w.cut || w.gone);
const toggleHighlight = (from: number, to: number) => (words: Word[]) => {
  const remove = words.slice(from, to + 1).every((w) => w.highlight);
  return words.map((w, i) => (i < from || i > to ? w : { ...w, highlight: !remove, sound: remove ? null : w.sound }));
};

export function Script({ words, player, finding, sounds, range, onRange, onEdit, onRemove, onCloseFind }: Props) {
  const list = useRef<HTMLDivElement>(null);
  const [editing, setEditing] = useState<Editing | null>(null);
  /** Última palabra elegida: las flechas siguen desde ahí aunque ya no haya nada elegido. */
  const last = useRef(-1);
  if (range) last.current = range.focus;
  const [query, setQuery] = useState('');
  const [pressing, setPressing] = useState(false);
  // Las frases no se vuelven a dibujar si no cambian: su botón necesita siempre la acción más reciente.
  const latest = useRef(onRemove);
  latest.current = onRemove;
  const removePhrase = useCallback((r: Range) => latest.current(r), []);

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
    onRange({ anchor: extend && range ? range.anchor : i, focus: i });
    element(i)?.scrollIntoView({ block: 'nearest' });
  };

  const highlight = (r: Range) => onEdit(toggleHighlight(...bounds(r)));
  const voice = (r: Range, sound: string) => {
    const [from, to] = bounds(r);
    if (sound && sound !== 'none') player.playSound(sound);
    onEdit((all) => all.map((w, i) => (i < from || i > to ? w : { ...w, sound: sound || null })));
  };
  const correct = (r: Range) => {
    const [from, end] = bounds(r);
    // Se escribe de una vez, pero sin salir de la frase.
    let to = from;
    while (to < end && words[to + 1]?.phrase === words[from]!.phrase) to++;
    setEditing({ from, to, text: words.slice(from, to + 1).map((w) => w.text).join(' ') });
  };
  const add = (r: Range, side: -1 | 1) => {
    const i = bounds(r)[side < 0 ? 0 : 1];
    setEditing({ from: i, to: i, text: '', add: side });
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
    if (editing !== null || e.ctrlKey || e.altKey || (e.target as HTMLElement).matches('button, select')) return;
    const at = Math.min(last.current, words.length - 1);
    const row = phrases.findIndex((p) => at >= p.from && at < p.from + p.words.length);
    const actions: Record<string, () => void> = {
      ArrowRight: () => move(at + 1, e.shiftKey),
      ArrowLeft: () => move(at - 1, e.shiftKey),
      ArrowDown: () => move(phrases[Math.min(phrases.length - 1, row + 1)]!.from, e.shiftKey),
      ArrowUp: () => move(phrases[Math.max(0, row - 1)]!.from, e.shiftKey),
      Home: () => move(0, e.shiftKey),
      End: () => move(words.length - 1, e.shiftKey),
      Enter: () => range && correct(range),
      F2: () => range && correct(range),
      Insert: () => range && add(range, 1),
      '+': () => range && add(range, 1),
      d: () => range && highlight(range),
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
    onRange(r);
    const [from, to] = bounds(r);
    const chosen = words.slice(from, to + 1);
    const phrase = phrases.find((p) => i >= p.from && i < p.from + p.words.length)!;
    const item = (text: string, action: () => void) => MenuItem.new({ text, action });
    const menu = await Menu.new({
      items: await Promise.all([
        item(isRemoved(chosen) ? 'Recuperar' : 'Quitar', () => onRemove(r)),
        item(chosen.every((w) => w.highlight) ? 'Quitar destacado' : 'Destacar', () => highlight(r)),
        item('Corregir…', () => correct(r)),
        item('Añadir palabra antes…', () => add(r, -1)),
        item('Añadir palabra después…', () => add(r, 1)),
        PredefinedMenuItem.new({ item: 'Separator' }),
        item(isRemoved(phrase.words) ? 'Recuperar la frase' : 'Quitar la frase', () => onRemove({ anchor: phrase.from, focus: phrase.from + phrase.words.length - 1 })),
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

  const commit = (value: string | null) => {
    setEditing(null);
    requestAnimationFrame(() => list.current?.focus());
    if (!editing || !value?.trim()) return;
    const { from, to, add } = editing;
    const beside = words[from]!.text;
    const text = add ? (add < 0 ? `${value} ${beside}` : `${beside} ${value}`) : value;
    onEdit((all) => retext(all, from, to, text));
    onRange(null); // las posiciones pueden haber cambiado
  };

  // El menú va encima de lo elegido o, si no cabe, debajo.
  const menu = useRef<HTMLDivElement>(null);
  const shown = range && !pressing && !editing && words[bounds(range)[1]] ? bounds(range) : null;
  const picked = shown && words.slice(shown[0], shown[1] + 1);
  useLayoutEffect(() => {
    const [el, box] = [menu.current, list.current];
    const first = shown && element(shown[0])?.getBoundingClientRect();
    const end = shown && element(shown[1])?.getBoundingClientRect();
    if (!el || !box || !first || !end) return;
    const area = box.getBoundingClientRect();
    const above = first.top - area.top - el.offsetHeight - 6;
    el.style.top = `${(above >= 4 ? above : end.bottom - area.top + 6) + box.scrollTop}px`;
    el.style.left = `${Math.max(8, Math.min(first.left - area.left, box.clientWidth - el.offsetWidth - 8))}px`;
  });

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
          ref={list} className="words" tabIndex={0} role="listbox" aria-multiselectable="true" aria-label="Palabras del guion"
          aria-activedescendant={range ? `w${range.focus}` : undefined}
          onKeyDown={keys} onContextMenu={context}
          onPointerDown={(e) => {
            if (e.button !== 0) return;
            const i = indexOf(e.target);
            if (i === null) return onRange(null);
            setPressing(true);
            onRange({ anchor: e.shiftKey && range ? range.anchor : i, focus: i });
          }}
          onPointerOver={(e) => {
            const i = pressing && e.buttons & 1 ? indexOf(e.target) : null;
            if (i !== null && range) onRange({ ...range, focus: i });
          }}
          onPointerUp={() => {
            setPressing(false);
            // Tocar una palabra lleva el video a ella: así se oye antes de decidir.
            if (pressing && range && range.anchor === range.focus) player.seek(words[range.focus]!.start);
          }}
          onPointerLeave={() => setPressing(false)}
          onDoubleClick={(e) => { const i = indexOf(e.target); if (i !== null) correct({ anchor: i, focus: i }); }}
        >
          {phrases.map((p) => {
            const end = p.from + p.words.length - 1;
            const selected = range && bounds(range)[0] <= end && bounds(range)[1] >= p.from;
            return (
              <Phrase
                key={p.from} from={p.from} words={p.words} player={player} onRemove={removePhrase}
                range={selected ? range : null} editing={editing && editing.from >= p.from && editing.from <= end ? editing : null} onCommit={commit}
                matched={matched.size ? matched : null}
              />
            );
          })}
          {picked && (
            <div ref={menu} className="act" role="toolbar" aria-label="Palabras elegidas" onClick={(e) => { if (!(e.target as HTMLElement).closest('label')) list.current?.focus(); }} onPointerDown={(e) => e.stopPropagation()} onDoubleClick={(e) => e.stopPropagation()}>
              <button onClick={() => onRemove(range!)} title="También con Supr">{isRemoved(picked) ? <RotateCcw /> : <Trash2 />}{isRemoved(picked) ? 'Recuperar' : 'Quitar'}</button>
              <button onClick={() => highlight(range!)} title="También con D"><Highlighter />{picked.every((w) => w.highlight) ? 'No destacar' : 'Destacar'}</button>
              <label title="Sonido de esta palabra">
                <Music2 />
                <select aria-label="Sonido de esta palabra" value={picked.every((w) => w.sound === picked[0]!.sound) ? picked[0]!.sound ?? '' : ''} onChange={(e) => voice(range!, e.target.value)}>
                  <option value="">Sonido: por turnos</option><option value="none">Sin sonido</option>
                  {sounds.map((s) => <option key={s.id} value={s.id}>{s.label}</option>)}
                </select>
              </label>
              <button onClick={() => correct(range!)} title="También con doble clic"><PencilLine />Corregir</button>
              <button onClick={() => add(range!, -1)} aria-label="Añadir palabra antes" title="Añadir palabra antes"><Plus />Añadir antes</button>
              <button onClick={() => add(range!, 1)} aria-label="Añadir palabra después" title="Añadir palabra después"><Plus />Añadir después</button>
            </div>
          )}
        </div>
      )}
    </section>
  );
}

interface PhraseProps {
  from: number; words: Props['words']; range: Range | null; editing: Editing | null; matched: Set<number> | null; player: Player;
  onRemove: Props['onRemove']; onCommit: (text: string | null) => void;
}

const same = (a: PhraseProps, b: PhraseProps) =>
  a.from === b.from && a.range === b.range && a.editing === b.editing && a.matched === b.matched
  && a.words.length === b.words.length && a.words.every((w, i) => w === b.words[i]);

/** Solo se vuelve a dibujar la frase que cambia; un guion largo tiene miles de palabras. */
const Phrase = memo(function Phrase({ from, words, range, editing, matched, player, onRemove, onCommit }: PhraseProps) {
  const cut = isRemoved(words);
  const why = [words.some((w) => w.cut === 'repeat') && 'Toma repetida', words.some((w) => w.cut === 'filler') && 'Muletilla', words.some((w) => w.gone) && 'Parte quitada'].filter(Boolean).join(' · ');
  return (
    <div className="phrase" role="presentation">
      <button className="time digits" tabIndex={-1} onClick={() => player.seek(words[0]!.start)} title="Ir a este momento">{clock(words[0]!.start)}</button>
      <p>
        {words.map((w, n) => {
          const i = from + n;
          if (editing && !editing.add && i > editing.from && i <= editing.to) return null;
          const here = editing && editing.from === i ? editing : null;
          const field = here && <Correction key={`campo-${w.id}`} text={here.text} onDone={onCommit} />;
          if (here && !here.add) return field;
          const names = ['word'];
          if (w.cut || w.gone) names.push('cut');
          if (w.highlight) names.push('highlight');
          if (w.sound && w.sound !== 'none') names.push('sounds');
          if (inRange(i, range) || w.picked) names.push('selected');
          if (matched?.has(i)) names.push('match');
          const state = [(w.cut || w.gone) && 'quitada', w.highlight && 'destacada'].filter(Boolean).join(', ');
          const word = (
            <span key={w.id} id={`w${i}`} data-i={i} className={names.join(' ')} role="option" aria-selected={inRange(i, range)} aria-label={state ? `${w.text}, ${state}` : undefined}>
              {w.text}
            </span>
          );
          return here ? (here.add === -1 ? [field, word] : [word, field]) : word;
        })}
        {why && <span className="why">{why}</span>}
      </p>
      <button
        className="icon hear" tabIndex={-1} onClick={() => player.listen(Math.max(0, words[0]!.start - 0.05), words.at(-1)!.end + 0.1)}
        aria-label="Escuchar la frase" title="Escuchar solo esta frase"
      ><Play /></button>
      <button
        className="icon toggle" tabIndex={-1} onClick={() => onRemove({ anchor: from, focus: from + words.length - 1 })}
        aria-label={cut ? 'Recuperar la frase' : 'Quitar la frase'} title={cut ? 'Recuperar la frase' : 'Quitar la frase'}
      >
        {cut ? <RotateCcw /> : <Trash2 />}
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
      className="correction" autoFocus value={value} size={Math.max(text ? 4 : 12, value.length + 1)} placeholder="Escribe aquí" aria-label={text ? `Corregir «${text}»` : 'Palabra nueva'} spellCheck={false}
      onFocus={(e) => e.target.select()} onChange={(e) => setValue(e.target.value)} onBlur={() => close(value)}
      onPointerDown={(e) => e.stopPropagation()} onDoubleClick={(e) => e.stopPropagation()}
      onKeyDown={(e) => {
        e.stopPropagation();
        if (e.key === 'Enter') close(value);
        if (e.key === 'Escape') close(null);
      }}
    />
  );
}
