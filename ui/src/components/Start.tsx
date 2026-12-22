import { ask } from '@tauri-apps/plugin-dialog';
import { Film, FolderOpen, X } from 'lucide-react';
import { api, clock, fileUrl, type AppInfo, type Model, type Recent } from '../api';

interface Props {
  info: AppInfo; recents: Recent[]; language: string; model: Model; dragging: boolean;
  onLanguage: (l: string) => void; onSelectModel: (m: Model) => void; onPick: () => void; onOpen: (id: string) => void; onChanged: () => void; onModel: () => void;
}

const when = new Intl.DateTimeFormat('es', { day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit' });

export function Start({ info, recents, language, model, dragging, onLanguage, onSelectModel, onPick, onOpen, onChanged, onModel }: Props) {
  const missing = info.models.find((m) => m.id === model && !m.ready);
  const remove = async (r: Recent) => {
    const yes = await ask(r.joined
      ? `Se borrarán los cortes, las correcciones y el video unido de «${r.name}». Si lo exportaste a CapCut, allí dejará de verse. Tus archivos originales no se tocan.`
      : `Se quitarán los cortes y correcciones de «${r.name}». El video original no se toca.`, {
      title: 'Quitar proyecto', kind: 'warning', okLabel: 'Quitar', cancelLabel: 'Conservar',
    });
    if (yes) { await api.remove(r.id); onChanged(); }
  };
  return (
    <main className="start">
      <section className={`drop ${dragging ? 'over' : ''}`}>
        <h1>Suelta uno o varios videos para empezar</h1>
        <p>Cortex quita los silencios y las tomas repetidas, y escribe los subtítulos. Si sueltas varios, los une en uno solo. Nada sale de tu computadora.</p>
        <div className="row">
          <button className="primary" autoFocus onClick={onPick}><FolderOpen />Abrir videos</button>
          <label>Se habla en{' '}
            <select value={language} onChange={(e) => onLanguage(e.target.value)}>
              <option value="es">español</option><option value="en">inglés</option><option value="pt">portugués</option>
            </select>
          </label>
          <label title="La máxima precisión escribe mejor, pero tarda más.">Transcripción{' '}
            <select value={model} onChange={(e) => onSelectModel(e.target.value as Model)}>
              <option value="precise">máxima precisión</option><option value="fast">rápida</option>
            </select>
          </label>
        </div>
        {missing && (
          <div className="model">
            <p><b>Falta el modelo de voz.</b> Se descarga una sola vez ({Math.round(missing.size / 1e6)} MB) y después Cortex funciona sin internet.</p>
            <button onClick={onModel}>Descargar ahora</button>
          </div>
        )}
      </section>
      <section className="recents">
        <h2>Recientes</h2>
        {recents.length === 0 && <p className="soft">Aquí aparecerán los videos que abras.</p>}
        <ul>
          {recents.map((r) => (
            <li key={r.id}>
              <button className="recent" disabled={!r.available} onClick={() => onOpen(r.id)} title={r.source}>
                <span className="thumb">{r.thumbnail ? <img src={fileUrl(r.thumbnail)} alt="" /> : <Film />}</span>
                <span className="name">{r.name}</span>
                <span className="soft">{r.available ? `${clock(r.duration)} · ${when.format(r.modified)}` : 'No se encuentra el video'}</span>
              </button>
              <button className="icon" onClick={() => remove(r)} aria-label={`Quitar ${r.name}`} title="Quitar de la lista"><X /></button>
            </li>
          ))}
        </ul>
      </section>
    </main>
  );
}
