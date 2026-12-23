import { Star } from 'lucide-react';
import { useState } from 'react';
import { favoriteColors } from '../favorites';

/** Colores de un grupo de ajustes. Al pulsar uno se abre su paleta, con los favoritos. */
export function Colors<K extends string>({ fields, values, onPick }: { fields: [K, string][]; values: Record<K, string>; onPick: (key: K, value: string) => void }) {
  const favorites = favoriteColors.use();
  const [open, setOpen] = useState<K | null>(null);
  const field = fields.find(([key]) => key === open);
  const value = field ? values[field[0]].toLowerCase() : '';
  const saved = favorites.includes(value);
  return (
    <>
      <div className="colors wide">
        {fields.map(([key, label]) => (
          <button key={key} className="color" aria-expanded={open === key} onClick={() => setOpen(open === key ? null : key)}>
            <span className="swatch" style={{ background: values[key] }} />{label}
          </button>
        ))}
      </div>
      {field && (
        <div className="palette wide" role="group" aria-label={`Color: ${field[1]}`} onKeyDown={(e) => { if (e.key === 'Escape') { e.stopPropagation(); setOpen(null); } }}>
          <div className="row">
            <input type="color" value={value} aria-label={`Elegir otro color: ${field[1]}`} title="Elegir otro color" onChange={(e) => onPick(field[0], e.target.value)} />
            <Code key={value} value={value} onDone={(hex) => onPick(field[0], hex)} />
            <button aria-pressed={saved} onClick={() => favoriteColors.toggle(value)}><Star className={saved ? 'on' : ''} />{saved ? 'Quitar de favoritos' : 'Guardar en favoritos'}</button>
          </div>
          {favorites.length ? (
            <div className="swatches">
              {favorites.map((c) => <button key={c} className="swatch" style={{ background: c }} aria-pressed={c === value} aria-label={`Usar ${c}`} title={c} onClick={() => onPick(field[0], c)} />)}
            </div>
          ) : <p className="soft">Aquí aparecerán los colores que guardes.</p>}
        </div>
      )}
    </>
  );
}

/** Para pegar el color exacto de una marca. */
function Code({ value, onDone }: { value: string; onDone: (hex: string) => void }) {
  const [text, setText] = useState(value);
  const done = () => {
    const [, hex] = /^#?([0-9a-f]{6}|[0-9a-f]{3})$/i.exec(text.trim()) ?? [];
    if (hex) onDone(`#${hex.length === 3 ? [...hex].map((c) => c + c).join('') : hex}`.toLowerCase());
    else setText(value);
  };
  return <input type="text" className="digits" value={text} maxLength={7} aria-label="Código del color" onChange={(e) => setText(e.target.value)} onBlur={done} onKeyDown={(e) => { if (e.key === 'Enter') done(); }} />;
}
