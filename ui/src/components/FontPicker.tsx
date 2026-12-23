import { ChevronDown, FilePlus2, Star, X } from 'lucide-react';
import { useEffect, useMemo, useRef, useState } from 'react';
import type { Font } from '../api';
import { favoriteFonts } from '../favorites';
import { family, load } from '../fonts';

interface Props {
  id: string; label: string; fonts: Font[]; value: string;
  /** Texto de la opción de no elegir ninguna; sin él hay que elegir una. */
  none?: string;
  onChange: (id: string) => void; onImport: () => Promise<string | undefined>; onRemove: (font: Font) => void;
}
const plain = (t: string) => t.normalize('NFD').replace(/\p{M}/gu, '').toLowerCase();

export function FontPicker({ id, label, fonts, value, none, onChange, onImport, onRemove }: Props) {
  const favorites = favoriteFonts.use();
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState('');
  const button = useRef<HTMLButtonElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const current = fonts.find((f) => f.id === value);
  useEffect(() => { void load(current); }, [current]);

  const groups = useMemo(() => {
    const words = plain(query).split(/\s+/).filter(Boolean);
    const found = fonts.filter((f) => words.every((w) => plain(f.label).includes(w)));
    const favorite = found.filter((f) => favorites.includes(f.id));
    const own = found.filter((f) => f.own && !favorite.includes(f));
    const rest = found.filter((f) => !f.own && !favorite.includes(f));
    return ([['Favoritas', favorite], ['Importadas', own], ['En esta computadora', rest]] as [string, Font[]][]).filter(([, l]) => l.length);
  }, [fonts, favorites, query]);

  // Hay cientos: cada una se carga cuando está a punto de verse.
  useEffect(() => {
    if (!open || !list.current) return;
    const byId = new Map(fonts.map((f) => [f.id, f]));
    const watch = new IntersectionObserver((entries) => entries.forEach((e) => {
      if (e.isIntersecting) { void load(byId.get((e.target as HTMLElement).dataset.font!)); watch.unobserve(e.target); }
    }), { root: list.current, rootMargin: '150px' });
    list.current.querySelectorAll('[data-font]').forEach((el) => watch.observe(el));
    return () => watch.disconnect();
  }, [open, groups, fonts]);
  useEffect(() => { if (open) list.current?.querySelector('[aria-pressed=true]')?.scrollIntoView({ block: 'nearest' }); }, [open]);

  const close = () => { setOpen(false); setQuery(''); button.current?.focus(); };
  const choose = (font: string) => { onChange(font); close(); };
  return (
    <>
      <label htmlFor={id}>{label}</label>
      <button ref={button} id={id} className="pick" aria-expanded={open} aria-haspopup="true" onClick={() => (open ? close() : setOpen(true))}>
        <span style={{ fontFamily: value ? family(current) : undefined }}>{value ? current?.label ?? `${value} (no está)` : none}</span><ChevronDown />
      </button>
      {open && (
        <div className="fonts wide" onKeyDown={(e) => { if (e.key === 'Escape') { e.stopPropagation(); close(); } }}>
          <div className="row">
            <input
              autoFocus type="search" value={query} placeholder="Buscar fuente" aria-label="Buscar fuente" onChange={(e) => setQuery(e.target.value)}
              onKeyDown={(e) => { if (e.key === 'Enter' && groups[0]) choose(groups[0][1][0]!.id); }}
            />
            <button onClick={() => void onImport().then((added) => { if (added) choose(added); })} title="Archivos TTF, OTF o TTC"><FilePlus2 />Importar</button>
          </div>
          <div ref={list} className="faces" role="group" aria-label={label}>
            {none && !query && <button className="face" aria-pressed={!value} onClick={() => choose('')}>{none}</button>}
            {groups.map(([title, found]) => (
              <section key={title} aria-label={title}>
                <h3>{title}</h3>
                {found.map((f) => {
                  const favorite = favorites.includes(f.id);
                  return (
                    <div key={f.id} className="line" data-font={f.id}>
                      <button className="face" aria-pressed={f.id === value} aria-label={f.label} title={f.partial ? `${f.label}: no tiene tildes ni ñ` : f.label} onClick={() => choose(f.id)}>
                        <span style={{ fontFamily: family(f) }}>{f.label}</span>{f.partial && <small className="soft">sin tildes</small>}
                      </button>
                      {f.own && <button className="icon" onClick={() => onRemove(f)} aria-label={`Quitar ${f.label}`} title="Quitar esta fuente de Cortex"><X /></button>}
                      <button className="icon" aria-pressed={favorite} onClick={() => favoriteFonts.toggle(f.id)} aria-label={`Favorita: ${f.label}`} title={favorite ? 'Quitar de favoritas' : 'Añadir a favoritas'}><Star className={favorite ? 'on' : ''} /></button>
                    </div>
                  );
                })}
              </section>
            ))}
            {!groups.length && <p className="soft">Ninguna fuente se llama así. Puedes importar su archivo.</p>}
          </div>
        </div>
      )}
    </>
  );
}
