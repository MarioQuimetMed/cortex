import { WandSparkles, X } from 'lucide-react';
import { useState, type CSSProperties } from 'react';
import type { Animation, AppInfo, Settings, Style, Word } from '../api';
import { PRESETS, presetOf } from '../captions';
import { Check, Group, percent, Slider } from './controls';

interface Props {
  info: AppInfo; settings: Settings; words: Word[]; onSettings: (s: Settings, key: string) => void;
  onHighlight: () => void; onClear: () => void;
}
interface Own { name: string; style: Style }

const ANIMATIONS: [Animation, string][] = [
  ['none', 'Ninguna'], ['pop', 'Rebote'], ['left', 'Desde la izquierda'], ['right', 'Desde la derecha'],
  ['alternate', 'Alternar lados'], ['up', 'Desde abajo'], ['down', 'Desde arriba'], ['fade', 'Aparecer'],
  ['zoom', 'Acercarse'], ['grow', 'Crecer'], ['tilt', 'Inclinarse'],
];
const EXITS: [Animation, string][] = [
  ['none', 'Ninguna'], ['fade', 'Desvanecerse'], ['up', 'Hacia arriba'], ['down', 'Hacia abajo'], ['left', 'Hacia la derecha'], ['right', 'Hacia la izquierda'],
  ['zoom', 'Agrandarse'], ['grow', 'Encogerse'],
];

/** Muestra de un estilo con sus propias letras y colores. */
function Sample({ info, look }: { info: AppInfo; look: Omit<Style, 'size' | 'positionX' | 'positionY'> }) {
  const face = (id: string) => info.fonts.find((f) => f.id === id) ?? info.fonts[0];
  const text = (highlight: boolean): CSSProperties => {
    const font = face(highlight && look.highlightFont ? look.highlightFont : look.font);
    const size = 13 * (highlight ? Math.min(1.8, look.highlightScale) : 1);
    return {
      fontFamily: `"${font?.css}"`, fontWeight: font?.weight, fontSize: size, color: highlight ? look.highlightColor : look.color,
      WebkitTextStroke: look.stroke ? `${size * 0.14 * look.stroke}px ${look.strokeColor}` : undefined,
      textShadow: highlight && look.glow ? `0 0 ${size * 0.4 * look.glow}px ${look.glowColor}, 0 0 ${size * look.glow}px ${look.glowColor}` : undefined,
    };
  };
  const lines = look.maxWords === 1 ? [['así']] : look.layout === 'stack' ? [['se verá'], ['así'], ['tu texto']] : [['se verá', 'así']];
  return (
    <span className={`sample ${look.uppercase ? 'upper' : ''}`} aria-hidden>
      {lines.map((line, i) => <span key={i}>{line.map((t) => <span key={t} style={text(t === 'así')}>{t}</span>)}</span>)}
    </span>
  );
}

const stored = (): Own[] => { try { return JSON.parse(localStorage.getItem('styles') ?? '[]') as Own[]; } catch { return []; } };

/** Paso 2: cómo se ven los subtítulos. */
export function Looks({ info, settings, words, onSettings, onHighlight, onClear }: Props) {
  const { style } = settings;
  const setStyle = (patch: Partial<Style>) => onSettings({ ...settings, style: { ...style, ...patch } }, Object.keys(patch)[0]!);
  const use = (patch: Partial<Style>) => onSettings({ ...settings, subtitles: true, style: { ...style, ...patch } }, 'preset');
  const [own, setOwn] = useState(stored);
  const [name, setName] = useState('');
  const keep = (list: Own[]) => { setOwn(list); localStorage.setItem('styles', JSON.stringify(list)); };
  const save = () => {
    const clean = name.trim();
    if (!clean) return;
    keep([...own.filter((o) => o.name !== clean), { name: clean, style }]);
    setName('');
  };
  const mine = own.find((o) => Object.entries(o.style).every(([k, v]) => style[k as keyof Style] === v))?.name;
  const active = settings.subtitles && mine === undefined ? presetOf(style) : '';
  const highlighted = words.filter((w) => w.highlight && !w.cut).length;

  const color = (key: 'color' | 'highlightColor' | 'strokeColor' | 'glowColor', label: string) => (
    <label className="color"><input type="color" value={style[key]} onChange={(e) => setStyle({ [key]: e.target.value })} />{label}</label>
  );
  const choice = <K extends 'animation' | 'highlightAnimation' | 'exit' | 'easing' | 'layout' | 'reveal'>(key: K, label: string, options: [string, string][]) => (
    <>
      <label htmlFor={key}>{label}</label>
      <select id={key} value={style[key] ?? ''} onChange={(e) => setStyle({ [key]: e.target.value || null } as Partial<Style>)}>
        {options.map(([id, text]) => <option key={id} value={id}>{text}</option>)}
      </select>
    </>
  );
  return (
    <>
      <Group title="Estilo">
        <div className="cards wide" role="group" aria-label="Estilos">
          <button aria-pressed={!settings.subtitles} aria-label="Sin subtítulos" onClick={() => onSettings({ ...settings, subtitles: false }, 'preset')}>
            <span className="sample" aria-hidden><span className="none">sin texto</span></span>Sin subtítulos
          </button>
          {PRESETS.map((p) => (
            <button key={p.id} aria-pressed={active === p.id} aria-label={p.label} onClick={() => use(p.look)}><Sample info={info} look={p.look} />{p.label}</button>
          ))}
          {own.map((o) => (
            <div key={o.name} className="own">
              <button aria-pressed={settings.subtitles && mine === o.name} onClick={() => use(o.style)}><Sample info={info} look={o.style} />{o.name}</button>
              <button className="icon" onClick={() => keep(own.filter((x) => x !== o))} aria-label={`Borrar el estilo ${o.name}`} title="Borrar este estilo"><X /></button>
            </div>
          ))}
        </div>
        {settings.subtitles && (
          <form className="wide row" onSubmit={(e) => { e.preventDefault(); save(); }}>
            <input type="text" value={name} maxLength={24} placeholder="Nombre para guardar este estilo" aria-label="Nombre para guardar este estilo" onChange={(e) => setName(e.target.value)} />
            <button disabled={!name.trim()}>Guardar</button>
          </form>
        )}
      </Group>
      {settings.subtitles && (
        <>
          <Group title="Palabras destacadas">
            <p className="wide">{highlighted === 1 ? '1 palabra destacada' : `${highlighted} palabras destacadas`}. <span className="soft">Elige otra en el guion y pulsa «Destacar».</span></p>
            <div className="wide row">
              <button onClick={onHighlight} disabled={!words.length}><WandSparkles />Elegirlas por mí</button>
              <button onClick={onClear} disabled={!highlighted}>Quitar todas</button>
            </div>
            <div className="colors wide">{color('highlightColor', 'Color')}{color('glowColor', 'Brillo')}</div>
            <Slider label="Tamaño" value={style.highlightScale} min={0.8} max={3} step={0.05} show={percent(style.highlightScale)} onChange={(highlightScale) => setStyle({ highlightScale })} />
            <Slider label="Brillo" value={style.glow} min={0} max={1} step={0.05} show={percent(style.glow)} onChange={(glow) => setStyle({ glow })} />
            <label htmlFor="highlight-font">Fuente</label>
            <select id="highlight-font" value={style.highlightFont} onChange={(e) => setStyle({ highlightFont: e.target.value })}>
              <option value="">La misma</option>
              {info.fonts.map((f) => <option key={f.id} value={f.id}>{f.label}</option>)}
            </select>
            <Check label="Colorear cada palabra al decirla" value={style.karaoke} onChange={(karaoke) => setStyle({ karaoke })} />
          </Group>
          <Group title="Texto">
            <label htmlFor="font">Fuente</label>
            <select id="font" value={style.font} onChange={(e) => setStyle({ font: e.target.value })}>
              {info.fonts.map((f) => <option key={f.id} value={f.id}>{f.label}</option>)}
            </select>
            <div className="colors wide">{color('color', 'Texto')}{color('strokeColor', 'Borde')}</div>
            <Slider label="Tamaño" value={style.size} min={5} max={24} show={String(style.size)} onChange={(size) => setStyle({ size })} />
            <Slider label="Borde" value={style.stroke} min={0} max={2.5} step={0.1} show={percent(style.stroke)} onChange={(stroke) => setStyle({ stroke })} />
            <Slider label="Líneas" value={style.spacing} min={0.5} max={1.6} step={0.05} show={percent(style.spacing)} onChange={(spacing) => setStyle({ spacing })} />
            <Slider label="Palabras" value={style.maxWords} min={1} max={7} show={String(style.maxWords)} onChange={(maxWords) => setStyle({ maxWords })} />
            {choice('reveal', 'Aparecen', [['all', 'Todas a la vez'], ['word', 'Una a una, al decirlas']])}
            {choice('layout', 'Diseño', [['line', 'En línea'], ['stack', 'Destacada al centro']])}
            <Check label="Mayúsculas" value={style.uppercase} onChange={(uppercase) => setStyle({ uppercase })} />
          </Group>
          <Group title="Lugar">
            <p className="soft wide">Arrastra el subtítulo sobre el video o usa los deslizadores.</p>
            <Slider label="Altura" value={style.positionY} min={-0.9} max={0.9} step={0.01} show={percent((style.positionY + 1) / 2)} onChange={(positionY) => setStyle({ positionY })} />
            <Slider label="Lado" value={style.positionX} min={-0.9} max={0.9} step={0.01} show={percent((style.positionX + 1) / 2)} onChange={(positionX) => setStyle({ positionX })} />
          </Group>
          <Group title="Movimiento" folded>
            {choice('animation', 'Entrada', ANIMATIONS)}
            {choice('highlightAnimation', 'Destacada', [['', 'La misma'], ...ANIMATIONS])}
            {choice('exit', 'Salida', EXITS)}
            {choice('easing', 'Ritmo', [['smooth', 'Suave'], ['bounce', 'Con rebote'], ['linear', 'Constante']])}
            <Slider label="Duración" value={style.duration} min={0.1} max={1} step={0.05} show={`${style.duration.toFixed(2)} s`} onChange={(duration) => setStyle({ duration })} />
            <Slider label="Recorrido" value={style.distance} min={0} max={3} step={0.1} show={percent(style.distance)} onChange={(distance) => setStyle({ distance })} />
            <Slider label="Desenfoque" value={style.blur} min={0} max={1} step={0.05} show={percent(style.blur)} onChange={(blur) => setStyle({ blur })} />
          </Group>
        </>
      )}
    </>
  );
}
