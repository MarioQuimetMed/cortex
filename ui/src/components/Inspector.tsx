import { Volume2 } from 'lucide-react';
import { useId, type ReactNode } from 'react';
import type { Animation, AppInfo, Denoise, Pace, Settings, Style } from '../api';
import { PRESETS, presetOf } from '../captions';

interface Props { info: AppInfo; hasAudio: boolean; settings: Settings; onChange: (s: Settings, key: string) => void; onTrySound: () => void; fillers: number; onFillers: () => void }

const PACES: [Pace, string][] = [['off', 'No'], ['soft', 'Suave'], ['normal', 'Normal'], ['aggressive', 'Rápido']];
const DENOISE: [Denoise, string][] = [['off', 'No'], ['soft', 'Suave'], ['strong', 'Fuerte']];
const ANIMATIONS: [Animation, string][] = [
  ['none', 'Ninguna'], ['pop', 'Rebote'], ['left', 'Desde la izquierda'], ['right', 'Desde la derecha'],
  ['alternate', 'Alternar lados'], ['up', 'Desde abajo'], ['down', 'Desde arriba'], ['fade', 'Aparecer'],
  ['zoom', 'Acercarse'], ['grow', 'Crecer'], ['tilt', 'Inclinarse'],
];
const EXITS: [Animation, string][] = [
  ['none', 'Ninguna'], ['fade', 'Desvanecerse'], ['up', 'Hacia arriba'], ['down', 'Hacia abajo'], ['left', 'Hacia la derecha'], ['right', 'Hacia la izquierda'],
  ['zoom', 'Agrandarse'], ['grow', 'Encogerse'],
];
const percent = (v: number) => `${Math.round(v * 100)} %`;

function Slider({ label, value, min, max, step = 1, show, onChange }: {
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

function Check({ label, value, onChange }: { label: string; value: boolean; onChange: (v: boolean) => void }) {
  return <label className="check"><input type="checkbox" checked={value} onChange={(e) => onChange(e.target.checked)} />{label}</label>;
}

function Group({ title, children }: { title: string; children: ReactNode }) {
  return <section className="group" aria-label={title}><h2>{title}</h2><div className="grid">{children}</div></section>;
}

export function Inspector({ info, hasAudio, settings, onChange, onTrySound, fillers, onFillers }: Props) {
  const { style } = settings;
  const set = (patch: Partial<Settings>) => onChange({ ...settings, ...patch }, Object.keys(patch)[0]!);
  const setStyle = (patch: Partial<Style>) => onChange({ ...settings, style: { ...style, ...patch } }, Object.keys(patch)[0]!);
  const color = (key: 'color' | 'highlightColor' | 'strokeColor' | 'glowColor', label: string) => (
    <label className="color"><input type="color" value={style[key]} onChange={(e) => setStyle({ [key]: e.target.value })} />{label}</label>
  );
  const choice = <K extends 'animation' | 'highlightAnimation' | 'exit' | 'easing' | 'layout' | 'reveal'>(key: K, label: string, options: [string, string][]) => (
    <>
      <label htmlFor={key}>{label}</label>
      <select id={key} value={style[key] ?? ''} onChange={(e) => setStyle({ [key]: e.target.value || null } as Partial<Style>)}>
        {options.map(([id, name]) => <option key={id} value={id}>{name}</option>)}
      </select>
    </>
  );
  const active = presetOf(style);
  return (
    <aside className="inspector" aria-label="Ajustes">
      <Group title="Silencios">
        <div className="segmented wide" role="radiogroup" aria-label="Cuánto se recortan los silencios">
          {PACES.map(([id, label]) => (
            <label key={id}><input type="radio" name="pace" checked={settings.pace === id} onChange={() => set({ pace: id })} />{label}</label>
          ))}
        </div>
      </Group>
      <Group title="Muletillas">
        <div className="wide row">
          <span>{fillers === 0 ? 'Ninguna cortada' : fillers === 1 ? '1 palabra cortada' : `${fillers} palabras cortadas`}</span>
          <button onClick={onFillers} title="«eh», «mmm», «este», «o sea»… y titubeos como «de de»">{fillers ? 'Recuperar' : 'Buscar y cortar'}</button>
        </div>
      </Group>
      {hasAudio && (
        <Group title="Voz">
          <span title="Quita el ruido de fondo de la voz">Ruido</span>
          <div className="segmented" role="radiogroup" aria-label="Cuánto ruido de fondo se quita">
            {DENOISE.map(([id, label]) => (
              <label key={id}><input type="radio" name="denoise" checked={settings.denoise === id} onChange={() => set({ denoise: id })} />{label}</label>
            ))}
          </div>
          <Check label="Volumen parejo" value={settings.level} onChange={(level) => set({ level })} />
        </Group>
      )}
      <Group title="Subtítulos">
        <Check label="Incluir subtítulos" value={settings.subtitles} onChange={(subtitles) => set({ subtitles })} />
        {settings.subtitles && (
          <>
            <div className="presets wide" role="group" aria-label="Estilos">
              {PRESETS.map((p) => (
                <button key={p.id} aria-pressed={active === p.id} onClick={() => setStyle({ ...p.look })}>{p.label}</button>
              ))}
            </div>
            <label htmlFor="font">Fuente</label>
            <select id="font" value={style.font} onChange={(e) => setStyle({ font: e.target.value })}>
              {info.fonts.map((f) => <option key={f.id} value={f.id}>{f.label}</option>)}
            </select>
            <Slider label="Tamaño" value={style.size} min={5} max={24} show={String(style.size)} onChange={(size) => setStyle({ size })} />
            <Slider label="Altura" value={style.positionY} min={-0.9} max={0.9} step={0.05} show={percent((style.positionY + 1) / 2)} onChange={(positionY) => setStyle({ positionY })} />
            <Slider label="Lado" value={style.positionX} min={-0.9} max={0.9} step={0.05} show={percent((style.positionX + 1) / 2)} onChange={(positionX) => setStyle({ positionX })} />
            <Slider label="Palabras" value={style.maxWords} min={1} max={7} show={String(style.maxWords)} onChange={(maxWords) => setStyle({ maxWords })} />
            {choice('reveal', 'Aparecen', [['all', 'Todas a la vez'], ['word', 'Una a una, al decirlas']])}
            {choice('layout', 'Diseño', [['line', 'En línea'], ['stack', 'Destacada al centro']])}
            <div className="colors wide">{color('color', 'Texto')}{color('strokeColor', 'Borde')}</div>
            <Slider label="Borde" value={style.stroke} min={0} max={2.5} step={0.1} show={percent(style.stroke)} onChange={(stroke) => setStyle({ stroke })} />
            <Slider label="Líneas" value={style.spacing} min={0.5} max={1.6} step={0.05} show={percent(style.spacing)} onChange={(spacing) => setStyle({ spacing })} />
            <Check label="Mayúsculas" value={style.uppercase} onChange={(uppercase) => setStyle({ uppercase })} />
          </>
        )}
      </Group>
      {settings.subtitles && (
        <Group title="Palabra destacada">
          <label htmlFor="highlight-font">Fuente</label>
          <select id="highlight-font" value={style.highlightFont} onChange={(e) => setStyle({ highlightFont: e.target.value })}>
            <option value="">La misma</option>
            {info.fonts.map((f) => <option key={f.id} value={f.id}>{f.label}</option>)}
          </select>
          <Slider label="Tamaño" value={style.highlightScale} min={0.8} max={3} step={0.05} show={percent(style.highlightScale)} onChange={(highlightScale) => setStyle({ highlightScale })} />
          <Slider label="Brillo" value={style.glow} min={0} max={1} step={0.05} show={percent(style.glow)} onChange={(glow) => setStyle({ glow })} />
          <div className="colors wide">{color('highlightColor', 'Color')}{color('glowColor', 'Brillo')}</div>
          <Check label="Colorear cada palabra al decirla" value={style.karaoke} onChange={(karaoke) => setStyle({ karaoke })} />
        </Group>
      )}
      {settings.subtitles && (
        <Group title="Movimiento">
          {choice('animation', 'Entrada', ANIMATIONS)}
          {choice('highlightAnimation', 'Destacada', [['', 'La misma'], ...ANIMATIONS])}
          {choice('exit', 'Salida', EXITS)}
          {choice('easing', 'Ritmo', [['smooth', 'Suave'], ['bounce', 'Con rebote'], ['linear', 'Constante']])}
          <Slider label="Duración" value={style.duration} min={0.1} max={1} step={0.05} show={`${style.duration.toFixed(2)} s`} onChange={(duration) => setStyle({ duration })} />
          <Slider label="Recorrido" value={style.distance} min={0} max={3} step={0.1} show={percent(style.distance)} onChange={(distance) => setStyle({ distance })} />
          <Slider label="Desenfoque" value={style.blur} min={0} max={1} step={0.05} show={percent(style.blur)} onChange={(blur) => setStyle({ blur })} />
        </Group>
      )}
      <Group title="Sonido al destacar">
        <label htmlFor="sfx">Efecto</label>
        <span className="slider">
          <select id="sfx" value={settings.sfx} onChange={(e) => set({ sfx: e.target.value })}>
            <option value="none">Ninguno</option>
            {info.sounds.map((s) => <option key={s.id} value={s.id}>{s.label}</option>)}
          </select>
          <button className="icon" onClick={onTrySound} disabled={settings.sfx === 'none'} aria-label="Escuchar" title="Escuchar"><Volume2 /></button>
        </span>
        <Slider label="Volumen" value={settings.sfxVolume} min={0} max={1} step={0.05} show={`${Math.round(settings.sfxVolume * 100)} %`} onChange={(sfxVolume) => set({ sfxVolume })} />
      </Group>
    </aside>
  );
}
