import { AudioLines, RefreshCw } from 'lucide-react';
import { useEffect, useMemo, useRef, useState } from 'react';
import { api, clock, type Card, type Denoise, type Doc, type Hearing, type Montage, type Pace, type Project, type Settings, type Silence, type Take, type Word } from '../api';
import type { Player } from '../player';
import { Check, Group, Hear, Segmented, seconds, Slider } from './controls';
import { HearingFields } from './Start';

interface Props {
  project: Project; doc: Doc; montage: Montage; player: Player; busy: boolean; hearing: Hearing;
  onHearing: (h: Partial<Hearing>) => void; onTranscribe: () => void;
  onSettings: (s: Settings, key: string) => void; onWords: (edit: (words: Word[]) => Word[]) => void; onKeep: (keep: number[]) => void;
  onRepeats: () => void; onFillers: () => void;
}

const PACES: [Pace, string][] = [['off', 'No'], ['soft', 'Suave'], ['normal', 'Normal'], ['aggressive', 'Rápido']];
const DENOISE: [Denoise, string][] = [['off', 'No'], ['soft', 'Suave'], ['strong', 'Fuerte'], ['max', 'Máxima']];
/** Silencio mínimo y respiro de cada ritmo; los mismos que `rule` en src-tauri/src/timeline.rs. */
const RULES: Record<Exclude<Pace, 'off'>, [number, number]> = { soft: [0.7, 0.16], normal: [0.4, 0.1], aggressive: [0.22, 0.05] };
const count = (n: number, one: string, many: string) => `${n} ${n === 1 ? one : many}`;
/** Con décimas: hay silencios de menos de un segundo. */
const exact = (t: number) => `${clock(t)},${Math.floor((t + 1e-6) * 10) % 10}`;
const read = (words: Word[], [from, to]: Take) => words.slice(from, to + 1).map((w) => w.text).join(' ');

/** Paso 1: lo que Cortex decidió quitar, para oírlo y cambiar de idea. */
export function Cuts({ project, doc, montage, player, busy, hearing, onHearing, onTranscribe, onSettings, onWords, onKeep, onRepeats, onFillers }: Props) {
  const { words, settings, keep } = doc;
  const { duration, hasAudio } = project.media;
  const set = (patch: Partial<Settings>) => onSettings({ ...settings, ...patch }, Object.keys(patch)[0]!);
  const saved = Math.max(0, duration - montage.duration);

  // Las tomas dependen solo del guion; las calcula el motor.
  const [found, setFound] = useState<{ size: number; takes: Take[][] }>({ size: 0, takes: [] });
  const request = useRef(0);
  useEffect(() => {
    const n = ++request.current;
    api.findTakes(words).then((takes) => { if (n === request.current) setFound({ size: words.length, takes }); }, () => {});
  }, [words]);
  const takes = found.size === words.length ? found.takes : [];
  const repeated = words.some((w) => w.cut === 'repeat');

  /** Deja solo esa toma o, sin ninguna, todas. */
  const choose = (group: Take[], kept: number | null) => onWords((all) => all.map((w, i) => {
    const at = group.findIndex(([from, to]) => i >= from && i <= to);
    if (at < 0 || w.cut === 'filler') return w;
    return { ...w, cut: kept === null || kept === at ? null : w.cut ?? 'repeat' };
  }));

  const pauses = montage.silences.filter((s) => s.end - s.start >= 0.05);
  const cutting = pauses.filter((s) => !s.kept).length;
  const toggle = (s: Silence) => onKeep(s.kept ? keep.filter((k) => k < s.start || k > s.end) : [...keep, (s.start + s.end) / 2]);

  /** Muletillas seguidas, con las palabras de al lado para reconocerlas. */
  const fillers = useMemo(() => {
    const groups: Take[] = [];
    words.forEach((w, i) => {
      if (w.cut !== 'filler') return;
      const last = groups.at(-1);
      if (last && last[1] === i - 1) last[1] = i;
      else groups.push([i, i]);
    });
    return groups;
  }, [words]);

  const deep = settings.denoise === 'max';
  const studio = (settings.denoise === 'strong' || deep) && settings.clarity && settings.level;
  const [card, setCard] = useState<Card | null | undefined>();
  useEffect(() => { api.card().then(setCard, () => setCard(null)); }, []);
  const rule = settings.pace === 'off' ? null : RULES[settings.pace];
  return (
    <>
      <dl className="summary">
        <div><dt>Original</dt><dd className="digits">{clock(duration)}</dd></div>
        <div><dt>Queda en</dt><dd className="digits">{clock(montage.duration)}</dd></div>
        <div><dt>Quitado</dt><dd className="digits">{clock(saved)} <small>{duration ? Math.round((saved / duration) * 100) : 0} %</small></dd></div>
      </dl>
      <Group title="Silencios">
        <Segmented name="pace" label="Cuánto se recortan los silencios" wide options={PACES} value={settings.pace} onChange={(pace) => onSettings({ ...settings, pace, silence: null, breath: null }, 'pace')} />
        {rule && (
          <details className="wide">
            <summary>{count(cutting, 'silencio cortado', 'silencios cortados')}</summary>
            <ul className="cuts">
              {pauses.map((s) => (
                <li key={s.start}>
                  <label className={s.kept ? '' : 'out'}>
                    <input type="checkbox" checked={!s.kept} onChange={() => toggle(s)} />
                    <span className="digits">{exact(s.start)} – {exact(s.end)}</span>
                    <span className="soft digits">{seconds(s.end - s.start)}</span>
                  </label>
                  <Hear what={`el silencio de ${exact(s.start)}`} onClick={() => player.listen(Math.max(0, s.start - 0.6), Math.min(duration, s.end + 0.6))} />
                </li>
              ))}
            </ul>
          </details>
        )}
        {rule && (
          <details className="wide">
            <summary>Ajuste fino</summary>
            <div className="grid">
              <Slider label="Pausa" value={settings.silence ?? rule[0]} min={0.1} max={2} step={0.02} show={seconds(settings.silence ?? rule[0], 2)} onChange={(silence) => set({ silence })} />
              <Slider label="Respiro" value={settings.breath ?? rule[1]} min={0} max={0.5} step={0.01} show={seconds(settings.breath ?? rule[1], 2)} onChange={(breath) => set({ breath })} />
              <p className="soft wide">Se cortan las pausas más largas que «Pausa». «Respiro» es el aire que se deja alrededor de cada frase.</p>
            </div>
          </details>
        )}
      </Group>
      <Group title="Tomas repetidas">
        <div className="wide row">
          <span>{takes.length ? count(takes.length, 'repetición', 'repeticiones') : 'No hay repeticiones'}</span>
          {(takes.length > 0 || repeated) && <button onClick={onRepeats}>{repeated ? 'Recuperar todas' : 'Cortar repetidas'}</button>}
        </div>
        {takes.map((group, n) => {
          const gone = group.map(([from, to]) => words.slice(from, to + 1).every((w) => w.cut));
          const all = !gone.includes(true);
          return (
            <fieldset key={n} className="takes wide">
              <legend className="soft">Repetición {n + 1}: ¿qué toma se queda?</legend>
              <ul className="cuts">
                {group.map((take, i) => (
                  <li key={i}>
                    <label className={gone[i] ? 'out' : ''} title={read(words, take)}>
                      <input type="radio" name={`toma-${n}`} checked={!all && !gone[i]} onChange={() => choose(group, i)} />
                      <span className="digits soft">{clock(words[take[0]]!.start)}</span>
                      <span className="said">{read(words, take)}</span>
                    </label>
                    <Hear what={`la toma ${i + 1}`} onClick={() => player.listen(words[take[0]]!.start - 0.05, words[take[1]]!.end + 0.1)} />
                  </li>
                ))}
                <li><label><input type="radio" name={`toma-${n}`} checked={all} onChange={() => choose(group, null)} />Todas</label></li>
              </ul>
            </fieldset>
          );
        })}
      </Group>
      <Group title="Muletillas">
        <div className="wide row">
          <span>{fillers.length ? count(fillers.length, 'muletilla cortada', 'muletillas cortadas') : 'Ninguna cortada'}</span>
          <button onClick={onFillers} title="«eh», «mmm», «este», «o sea»… y titubeos como «de de»">{fillers.length ? 'Recuperar todas' : 'Buscar y cortar'}</button>
        </div>
        {fillers.length > 0 && (
          <details className="wide">
            <summary>Revisarlas</summary>
            <ul className="cuts">
              {fillers.map((take) => {
                const [from, to] = take;
                return (
                  <li key={words[from]!.id}>
                    <label>
                      <input type="checkbox" checked onChange={() => onWords((all) => all.map((w, i) => (i >= from && i <= to ? { ...w, cut: null } : w)))} />
                      <span className="said"><span className="soft">{read(words, [Math.max(0, from - 2), from - 1])}</span> <s>{read(words, take)}</s> <span className="soft">{read(words, [to + 1, to + 2])}</span></span>
                    </label>
                    <Hear what="la muletilla" onClick={() => player.listen(Math.max(0, words[from]!.start - 0.6), words[to]!.end + 0.6)} />
                  </li>
                );
              })}
            </ul>
          </details>
        )}
      </Group>
      {hasAudio && (
        <Group title="Voz">
          <button
            className="wide" aria-pressed={studio} title="Quita el ruido de fondo, realza la voz y deja el volumen parejo"
            onClick={() => onSettings({ ...settings, denoise: studio ? 'off' : deep ? 'max' : 'strong', clarity: !studio, level: !studio }, 'studio')}
          ><AudioLines />Voz de estudio</button>
          <span className="wide" title="Quita el ruido de fondo de la voz">Quitar ruido</span>
          <Segmented
            name="denoise" label="Cuánto ruido de fondo se quita" wide options={DENOISE} value={settings.denoise} onChange={(denoise) => set({ denoise })}
            blocked={card === null ? { max: 'Necesita una tarjeta gráfica' } : undefined}
          />
          {deep && card && (
            <p className="soft wide">
              Quita también el eco. Tarda más, pero solo la primera vez en cada video.
              {!card.dedicated && ' Esta computadora no tiene una tarjeta gráfica con memoria propia y puede tardar mucho.'}
            </p>
          )}
          {deep && card === null && <p className="wide">Esta computadora no tiene una tarjeta gráfica para la limpieza máxima. Elige «Fuerte».</p>}
          <Check label="Realzar la voz" value={settings.clarity} onChange={(clarity) => set({ clarity })} />
          <Check label="Volumen parejo" value={settings.level} onChange={(level) => set({ level })} />
        </Group>
      )}
      {hasAudio && (
        <Group title="Volver a transcribir" folded>
          <p className="soft wide">Si el texto salió mal, cambia el idioma o escribe los nombres difíciles. Reemplaza el guion; los silencios y las partes que quitaste se conservan.</p>
          <HearingFields hearing={hearing} onHearing={onHearing} />
          <button className="wide" onClick={onTranscribe} disabled={busy}><RefreshCw />Transcribir de nuevo</button>
        </Group>
      )}
    </>
  );
}
