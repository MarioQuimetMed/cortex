import { Play } from 'lucide-react';
import { useId, type ReactNode } from 'react';

export const percent = (v: number) => `${Math.round(v * 100)} %`;
export const seconds = (v: number, digits = 1) => `${v.toFixed(digits).replace('.', ',')} s`;

export function Slider({ label, value, min, max, step = 1, show, onChange }: {
  label: string; value: number; min: number; max: number; step?: number; show: string; onChange: (v: number) => void;
}) {
  const id = useId();
  return (
    <>
      <label htmlFor={id}>{label}</label>
      <span className="slider">
        <input id={id} type="range" min={min} max={max} step={step} value={value} onChange={(e) => onChange(Number(e.target.value))} />
        <output htmlFor={id} className="digits">{show}</output>
      </span>
    </>
  );
}

export function Check({ label, value, onChange }: { label: string; value: boolean; onChange: (v: boolean) => void }) {
  return <label className="check"><input type="checkbox" checked={value} onChange={(e) => onChange(e.target.checked)} />{label}</label>;
}

/** Con `folded` empieza cerrado: es para lo que casi nadie necesita tocar. */
export function Group({ title, folded, children }: { title: string; folded?: boolean; children: ReactNode }) {
  if (folded) return <details className="group"><summary><h2>{title}</h2></summary><div className="grid">{children}</div></details>;
  return <section className="group" aria-label={title}><h2>{title}</h2><div className="grid">{children}</div></section>;
}

export function Segmented<T extends string>({ name, label, options, value, wide, blocked, onChange }: {
  name: string; label: string; options: [T, string][]; value: T; wide?: boolean;
  /** Opciones que no se pueden elegir, con el motivo. */
  blocked?: Partial<Record<T, string>>; onChange: (v: T) => void;
}) {
  return (
    <div className={`segmented ${wide ? 'wide' : ''}`} role="radiogroup" aria-label={label}>
      {options.map(([id, text]) => (
        <label key={id} title={blocked?.[id]}><input type="radio" name={name} value={id} checked={value === id} disabled={Boolean(blocked?.[id])} onChange={() => onChange(id)} />{text}</label>
      ))}
    </div>
  );
}

export function Hear({ what, onClick }: { what: string; onClick: () => void }) {
  return <button className="icon hear" onClick={onClick} aria-label={`Escuchar ${what}`} title="Escuchar"><Play /></button>;
}
