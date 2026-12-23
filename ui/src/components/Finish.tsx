import { Captions, Clapperboard, Film, RectangleHorizontal, RectangleVertical, Scan, Square } from 'lucide-react';
import { useEffect, useState } from 'react';
import type { AppInfo, Format, Settings } from '../api';
import { Group, Hear, percent, Slider } from './controls';

interface Props {
  info: AppInfo; settings: Settings; name: string; ready: boolean;
  onSettings: (s: Settings, key: string) => void; onTry: (sound: string) => void; onRename: (name: string) => void;
  onCapcut: () => void; onMp4: () => void; onSrt: () => void;
}

const FORMATS: [Format, string, string, typeof Scan][] = [
  ['auto', 'Original', 'Como el video', Scan], ['vertical', 'Vertical', '9:16', RectangleVertical],
  ['square', 'Cuadrado', '1:1', Square], ['wide', 'Horizontal', '16:9', RectangleHorizontal],
];

/** Paso 3: sonidos, forma y archivo final. */
export function Finish({ info, settings, name, ready, onSettings, onTry, onRename, onCapcut, onMp4, onSrt }: Props) {
  const set = (patch: Partial<Settings>) => onSettings({ ...settings, ...patch }, Object.keys(patch)[0]!);
  const { sounds } = settings;
  const [title, setTitle] = useState(name);
  useEffect(() => setTitle(name), [name]);
  const rename = () => { if (title.trim() && title.trim() !== name) onRename(title); else setTitle(name); };
  return (
    <>
      <Group title="Sonidos">
        <div className="wide row">
          <span>{sounds.length ? `${sounds.length} de ${info.sounds.length}, por turnos` : 'Sin sonidos'}</span>
          <span className="buttons">
            <button onClick={() => set({ sounds: info.sounds.map((s) => s.id) })}>Todos</button>
            <button onClick={() => set({ sounds: [] })}>Ninguno</button>
          </span>
        </div>
        <ul className="sounds wide">
          {info.sounds.map((s) => (
            <li key={s.id}>
              <label className="check">
                <input
                  type="checkbox" checked={sounds.includes(s.id)}
                  onChange={(e) => { if (e.target.checked) onTry(s.id); set({ sounds: e.target.checked ? [...sounds, s.id] : sounds.filter((x) => x !== s.id) }); }}
                />
                {s.label}
              </label>
              <Hear what={s.label} onClick={() => onTry(s.id)} />
            </li>
          ))}
        </ul>
        {sounds.length > 0 && (
          <>
            <label htmlFor="sfx-on">Suenan</label>
            <select id="sfx-on" value={settings.sfxOn} onChange={(e) => set({ sfxOn: e.target.value as Settings['sfxOn'] })}>
              <option value="highlights">En las palabras destacadas</option><option value="all">También en cada subtítulo</option>
            </select>
            <Slider label="Volumen" value={settings.sfxVolume} min={0} max={1} step={0.05} show={percent(settings.sfxVolume)} onChange={(sfxVolume) => set({ sfxVolume })} />
          </>
        )}
      </Group>
      <Group title="Forma del video">
        <div className="shapes wide" role="group" aria-label="Forma del video">
          {FORMATS.map(([id, label, detail, Icon]) => (
            <button key={id} aria-pressed={settings.format === id} aria-label={label} onClick={() => set({ format: id })}><Icon /><span>{label}</span><small>{detail}</small></button>
          ))}
        </div>
        {settings.format !== 'auto' && <p className="soft wide">La imagen llena el cuadro y se recorta lo que sobra. Con el zoom de la sección puedes acercarla o alejarla.</p>}
      </Group>
      <Group title="Exportar">
        <label htmlFor="name">Nombre</label>
        <input id="name" type="text" value={title} maxLength={80} onChange={(e) => setTitle(e.target.value)} onBlur={rename} onKeyDown={(e) => { if (e.key === 'Enter') e.currentTarget.blur(); }} />
        <div className="outputs wide">
          <button className="primary" onClick={onCapcut} disabled={!ready || !info.capcut} aria-label="Proyecto de CapCut">
            <Clapperboard /><span>Proyecto de CapCut<small>{info.capcut ? 'Para seguir editando, con todo separado en pistas' : 'No se encontró CapCut Desktop en esta computadora'}</small></span>
          </button>
          <button className="primary" onClick={onMp4} disabled={!ready} aria-label="Video MP4"><Film /><span>Video MP4<small>Terminado, listo para subir</small></span></button>
          <button onClick={onSrt} disabled={!ready} aria-label="Subtítulos SRT"><Captions /><span>Subtítulos SRT<small>Solo el texto con sus tiempos</small></span></button>
        </div>
      </Group>
    </>
  );
}
