import { ask } from '@tauri-apps/plugin-dialog';
import { Film, FolderOpen, X } from 'lucide-react';
import { api, clock, fileUrl, type AppInfo, type Hearing, type Model, type Recent } from '../api';

interface Props {
  info: AppInfo; recents: Recent[]; hearing: Hearing; dragging: boolean;
  onHearing: (h: Partial<Hearing>) => void; onPick: () => void; onOpen: (id: string) => void; onChanged: () => void; onModel: () => void;
}

const when = new Intl.DateTimeFormat('es', { day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit' });

/** Lo que ayuda a transcribir bien: el idioma, la precisión y los nombres que el modelo no conoce. */
export function HearingFields({ hearing, onHearing }: { hearing: Hearing; onHearing: (h: Partial<Hearing>) => void }) {
  return (
    <>
      <label htmlFor="language">Idioma</label>
      <select id="language" value={hearing.language} onChange={(e) => onHearing({ language: e.target.value })}>
        <option value="es">Español</option><option value="en">Inglés</option><option value="pt">Portugués</option><option value="auto">Reconocerlo solo</option>
      </select>
      <label htmlFor="model">Precisión</label>
      <select id="model" value={hearing.model} onChange={(e) => onHearing({ model: e.target.value as Model })}>
        <option value="precise">Máxima</option><option value="fast">Rápida, escribe algo peor</option>
      </select>
      <label htmlFor="names">Nombres</label>
      <input
        id="names" type="text" value={hearing.names} maxLength={400} placeholder="CapCut, Rodríguez, tu marca…" spellCheck={false}
        title="Nombres, marcas o palabras difíciles que dices en el video, separados por comas" onChange={(e) => onHearing({ names: e.target.value })}
      />
    </>
  );
}

export function Start({ info, recents, hearing, dragging, onHearing, onPick, onOpen, onChanged, onModel }: Props) {
  const missing = info.models.find((m) => m.id === hearing.model && !m.ready);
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
        </div>
        <div className="grid hearing">
          <HearingFields hearing={hearing} onHearing={onHearing} />
          <span /><p className="soft">Escribe aquí los nombres y marcas que dices, para que salgan bien en los subtítulos.</p>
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
