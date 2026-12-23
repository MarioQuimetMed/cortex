import { FilePlus2, X } from 'lucide-react';
import type { AppInfo, Settings } from '../api';
import { Group, Hear, percent, Slider } from './controls';

interface Props {
  info: AppInfo; settings: Settings; onSettings: (s: Settings, key: string) => void; onTry: (sound: string) => void;
  onImport: () => Promise<string[]>; onRemove: (id: string) => void;
}

/** Sonidos que acompañan a lo destacado: los de Cortex y los que añada la persona. */
export function Sounds({ info, settings, onSettings, onTry, onImport, onRemove }: Props) {
  const set = (patch: Partial<Settings>) => onSettings({ ...settings, ...patch }, Object.keys(patch)[0]!);
  const sounds = settings.sounds.filter((id) => info.sounds.some((s) => s.id === id));
  const add = async () => {
    const added = await onImport();
    if (!added.length) return;
    onTry(added[0]!);
    set({ sounds: [...sounds, ...added] });
  };
  return (
    <Group title="Sonidos">
      <p className="soft wide">Suenan por turnos. Para darle uno concreto a una palabra, elígela en el guion.</p>
      <div className="wide row">
        <span>{sounds.length ? `${sounds.length} de ${info.sounds.length} elegidos` : 'Sin sonidos'}</span>
        <span className="buttons">
          <button onClick={() => set({ sounds: info.sounds.map((s) => s.id) })}>Todos</button>
          <button onClick={() => set({ sounds: [] })}>Ninguno</button>
        </span>
      </div>
      <ul className="sounds wide">
        {info.sounds.map((s) => (
          <li key={s.id}>
            <label className="check" title={s.label}>
              <input
                type="checkbox" checked={sounds.includes(s.id)}
                onChange={(e) => { if (e.target.checked) onTry(s.id); set({ sounds: e.target.checked ? [...sounds, s.id] : sounds.filter((x) => x !== s.id) }); }}
              />
              <span className="said">{s.label}</span>
            </label>
            {s.own && <button className="icon" onClick={() => onRemove(s.id)} aria-label={`Quitar ${s.label}`} title="Quitar este sonido de Cortex"><X /></button>}
            <Hear what={s.label} onClick={() => onTry(s.id)} />
          </li>
        ))}
      </ul>
      <button className="wide" onClick={() => void add()} title="MP3, WAV, M4A, OGG, FLAC o el sonido de un video"><FilePlus2 />Añadir desde un archivo</button>
      <label htmlFor="sfx-on">Suenan</label>
      <select id="sfx-on" value={settings.sfxOn} onChange={(e) => set({ sfxOn: e.target.value as Settings['sfxOn'] })}>
        <option value="highlights">En las palabras destacadas</option><option value="all">También en cada subtítulo</option>
      </select>
      <Slider label="Volumen" value={settings.sfxVolume} min={0} max={1} step={0.05} show={percent(settings.sfxVolume)} onChange={(sfxVolume) => set({ sfxVolume })} />
    </Group>
  );
}
