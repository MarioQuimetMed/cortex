import { ArrowDown, ArrowUp, Film, Plus, X } from 'lucide-react';

interface Props { files: string[]; dragging: boolean; onChange: (files: string[]) => void; onAdd: () => void; onStart: () => void; onCancel: () => void }

export const fileName = (path: string) => path.split(/[\\/]/).pop()!;

/** Orden de los videos que se van a unir en uno. */
export function Join({ files, dragging, onChange, onAdd, onStart, onCancel }: Props) {
  const move = (from: number, to: number) => {
    const next = [...files];
    next.splice(to, 0, ...next.splice(from, 1));
    onChange(next);
  };
  return (
    <main className={`join ${dragging ? 'over' : ''}`}>
      <h1>{files.length > 1 ? `Unir ${files.length} videos` : '1 video'}</h1>
      <p className="soft">Se unirán en este orden. Después Cortex quita los silencios y escribe los subtítulos del video completo. Tus archivos no se modifican.</p>
      <ol>
        {files.map((file, i) => (
          <li key={file}>
            <span className="digits soft">{i + 1}</span>
            <Film />
            <span className="name" title={file}>{fileName(file)}</span>
            <button className="icon" disabled={i === 0} onClick={() => move(i, i - 1)} aria-label={`Subir ${fileName(file)}`} title="Subir"><ArrowUp /></button>
            <button className="icon" disabled={i === files.length - 1} onClick={() => move(i, i + 1)} aria-label={`Bajar ${fileName(file)}`} title="Bajar"><ArrowDown /></button>
            <button className="icon" onClick={() => onChange(files.filter((f) => f !== file))} aria-label={`Quitar ${fileName(file)}`} title="Quitar"><X /></button>
          </li>
        ))}
      </ol>
      <div className="actions">
        <button className="primary" autoFocus onClick={onStart}>{files.length > 1 ? 'Unir y empezar' : 'Empezar'}</button>
        <button onClick={onAdd}><Plus />Añadir videos</button>
        <button onClick={onCancel}>Cancelar</button>
      </div>
    </main>
  );
}
