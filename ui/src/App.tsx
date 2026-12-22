import { listen } from '@tauri-apps/api/event';
import { CheckMenuItem, Menu, MenuItem, PredefinedMenuItem } from '@tauri-apps/api/menu';
import { getCurrentWebview } from '@tauri-apps/api/webview';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { message, open as pickFile, save as pickTarget } from '@tauri-apps/plugin-dialog';
import {
  CircleAlert, CircleCheck, FolderOpen, House, Redo2, Settings2, Share, Undo2, WandSparkles, X,
} from 'lucide-react';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { api, CANCELLED, clock, fileUrl, type AppInfo, type Exported, type Model, type Montage, type Project, type Recent, type Section, type Settings, type Word } from './api';
import { Inspector } from './components/Inspector';
import { fileName, Join } from './components/Join';
import { Preview } from './components/Preview';
import { isRemoved, Script, type ScriptWord } from './components/Script';
import { SectionBar } from './components/SectionBar';
import { Splitter, usePanelSize } from './components/Splitter';
import { Start } from './components/Start';
import { Timeline } from './components/Timeline';
import { useHistory } from './history';
import { EMPTY, Player } from './player';
import { chosen, edit, place, restore, toView, whole, wordSpan, type Span } from './sections';
import { bounds, type Range } from './words';

type Theme = 'system' | 'light' | 'dark';
interface Work { step: string; progress: number; stopping?: boolean }
interface Notice { kind: 'error' | 'done'; text: string; path?: string; video?: boolean; update?: boolean }

const EXTENSIONS = ['mp4', 'mov', 'm4v', 'mkv', 'webm', 'avi'];
const MOST = 100;
const player = new Player();
const text = (e: unknown) => (e instanceof Error ? e.message : String(e));

function useTheme() {
  const [theme, setTheme] = useState<Theme>(() => (localStorage.getItem('theme') as Theme) ?? 'system');
  const [dark, setDark] = useState(() => matchMedia('(prefers-color-scheme: dark)').matches);
  useEffect(() => {
    localStorage.setItem('theme', theme);
    void getCurrentWindow().setTheme(theme === 'system' ? null : theme);
    const query = matchMedia('(prefers-color-scheme: dark)');
    const update = () => setDark(theme === 'system' ? query.matches : theme === 'dark');
    update();
    query.addEventListener('change', update);
    return () => query.removeEventListener('change', update);
  }, [theme]);
  const shown = dark ? 'dark' : 'light';
  document.documentElement.dataset.theme = shown;
  return { theme, setTheme, shown };
}

/** Texto legible sobre el color de énfasis que haya elegido la persona. */
function applyAccent(hex: string | null) {
  if (!hex) return;
  const [r, g, b] = [1, 3, 5].map((i) => {
    const c = parseInt(hex.slice(i, i + 2), 16) / 255;
    return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  }) as [number, number, number];
  const root = document.documentElement.style;
  root.setProperty('--accent', hex);
  root.setProperty('--on-accent', 0.2126 * r + 0.7152 * g + 0.0722 * b > 0.18 ? '#101417' : '#ffffff');
}

export function App() {
  const { theme, setTheme, shown } = useTheme();
  const [info, setInfo] = useState<AppInfo | null>(null);
  const [recents, setRecents] = useState<Recent[]>([]);
  const [project, setProject] = useState<Project | null>(null);
  const [montage, setMontage] = useState<Montage | null>(null);
  const [work, setWork] = useState<Work | null>(null);
  const [notice, setNotice] = useState<Notice | null>(null);
  const [language, setLanguage] = useState(() => localStorage.getItem('language') ?? 'es');
  const [model, setModel] = useState<Model>(() => (localStorage.getItem('model') === 'fast' ? 'fast' : 'precise'));
  const modelRef = useRef(model);
  modelRef.current = model;
  const [finding, setFinding] = useState(false);
  /** Lo elegido, en la línea de tiempo o en el guion: elegir en un sitio suelta el otro. */
  const [span, setSpan] = useState<Span | null>(null);
  const [range, setRange] = useState<Range | null>(null);
  const select = useCallback((s: Span | null) => { setRange(null); setSpan(s); }, []);
  const selectWords = useCallback((r: Range | null) => { setSpan(null); setRange(r); }, []);
  /** Videos por unir, en orden; `null` si no se está preparando una unión. */
  const [queue, setQueue] = useState<string[] | null>(null);
  const queueRef = useRef(queue);
  queueRef.current = queue;
  const [dragging, setDragging] = useState(false);
  const { doc, canUndo, canRedo, reset, change, undo, redo } = useHistory();
  const side = usePanelSize('side', 360, 260, () => innerWidth - 420);
  const bottom = usePanelSize('bottom-2', 190, 140, () => innerHeight * 0.4);
  const settingsHeight = usePanelSize('settings', 330, 140, () => innerHeight - 380);
  const [, resized] = useState(0);

  const refresh = useCallback(() => { api.recents().then(setRecents, (e) => setNotice({ kind: 'error', text: text(e) })); }, []);
  const fail = useCallback((e: unknown) => { if (text(e) !== CANCELLED) setNotice({ kind: 'error', text: text(e) }); }, []);

  /** Ejecuta un trabajo largo con su avance en pantalla. */
  const running = useRef(false);
  const run = useCallback(async <T,>(step: string, job: () => Promise<T>): Promise<T | undefined> => {
    if (running.current) return undefined;
    running.current = true;
    setNotice(null);
    setWork({ step, progress: 0 });
    try { return await job(); } catch (e) { fail(e); return undefined; } finally { running.current = false; setWork(null); }
  }, [fail]);

  const downloadModel = useCallback(() => run('Descargando el modelo de voz', async () => {
    await api.downloadModel(modelRef.current);
    setInfo(await api.info());
    return true;
  }), [run]);

  const show = useCallback((p: Project) => {
    player.montage = EMPTY;
    setMontage(null);
    setProject(p);
    reset({ words: p.words, settings: p.settings, edits: p.edits });
    select(null);
    setFinding(false);
  }, [reset, select]);

  const docRef = useRef(doc);
  docRef.current = doc;
  const infoRef = useRef(info);
  infoRef.current = info;
  const create = useCallback(async (paths: string[]) => {
    if (!infoRef.current?.models.find((m) => m.id === modelRef.current)?.ready && !(await downloadModel())) return;
    const p = await run('Leyendo el video', () => api.create(paths, localStorage.getItem('language') ?? 'es', modelRef.current));
    if (p) { setQueue(null); show(p); }
  }, [run, show, downloadModel]);

  /** Un video se abre directamente; con varios, primero se elige el orden. */
  const receive = useCallback((paths: string[]) => {
    if (running.current || !paths.length) return;
    const videos = paths.filter((p) => EXTENSIONS.includes(p.split('.').pop()!.toLowerCase()));
    if (videos.length < paths.length) {
      setNotice({ kind: 'error', text: `${videos.length ? 'Algunos archivos no son videos compatibles y no se añadieron.' : 'Ese archivo no es un video compatible.'} Usa MP4, MOV, MKV, WebM o AVI.` });
    } else setNotice(null);
    if (!videos.length) return;
    const before = queueRef.current;
    if (!before && videos.length === 1) return void create(videos);
    const order = new Intl.Collator('es', { numeric: true });
    const added = [...new Set(videos)].filter((v) => !before?.includes(v)).sort((a, b) => order.compare(fileName(a), fileName(b)));
    const all = [...(before ?? []), ...added];
    if (all.length > MOST) setNotice({ kind: 'error', text: `Se pueden unir hasta ${MOST} videos a la vez. Se quitaron los últimos.` });
    player.stop();
    setQueue(all.slice(0, MOST));
  }, [create]);

  const pick = useCallback(async () => {
    const paths = await pickFile({ title: 'Abrir uno o varios videos', multiple: true, filters: [{ name: 'Videos', extensions: EXTENSIONS }] });
    if (paths) receive(paths);
  }, [receive]);

  const home = useCallback(() => {
    setProject(null);
    reset(null);
    setNotice(null);
    refresh();
  }, [reset, refresh]);

  // Actualizaciones
  const [update, setUpdate] = useState<string | null>(null);
  const offer = (version: string): Notice => ({ kind: 'done', text: `Ya está disponible Cortex ${version}.`, update: true });
  const findUpdate = async () => {
    try {
      const found = await api.checkUpdate();
      setUpdate(found);
      setNotice(found ? offer(found) : { kind: 'done', text: `Tienes la última versión, la ${info?.version}.` });
    } catch (e) { fail(e); }
  };
  const installUpdate = async () => {
    // Lo último que se editó puede no haberse guardado todavía.
    if (project && doc) { try { await api.save(project.id, doc); } catch (e) { return fail(e); } }
    await run('Descargando la actualización', () => api.installUpdate());
  };

  // Arranque
  useEffect(() => {
    api.info().then((i) => {
      applyAccent(i.accent);
      setInfo(i);
      infoRef.current = i;
      const before = localStorage.getItem('version');
      localStorage.setItem('version', i.version);
      if (before && before !== i.version) setNotice({ kind: 'done', text: `Cortex se actualizó a la versión ${i.version}.` });
      receive(i.pending);
      // En segundo plano y sin quejarse: sin internet Cortex funciona igual.
      api.checkUpdate().then((found) => {
        setUpdate(found);
        if (found) setNotice((n) => n ?? offer(found));
      }, () => {});
    }, fail).finally(() => requestAnimationFrame(() => void api.show()));
    refresh();
    const stops = [
      listen<Work>('progress', (e) => setWork((w) => (w ? { ...w, ...e.payload } : w))),
      listen<string[]>('open-files', (e) => receive(e.payload)),
      getCurrentWebview().onDragDropEvent((e) => {
        setDragging(e.payload.type === 'enter' || e.payload.type === 'over');
        if (e.payload.type === 'drop') receive(e.payload.paths);
      }),
    ];
    const onResize = () => resized((n) => n + 1);
    addEventListener('resize', onResize);
    return () => { stops.forEach((s) => void s.then((f) => f())); removeEventListener('resize', onResize); };
  }, [receive, fail, refresh]);

  useEffect(() => { void getCurrentWindow().setTitle(project ? `${project.name} - Cortex` : 'Cortex'); }, [project]);

  // Montaje: lo calcula el motor en cada cambio; solo vale la última respuesta.
  const request = useRef(0);
  useEffect(() => {
    if (!project || !doc) return;
    const n = ++request.current;
    api.compute(doc).then((m) => {
      if (n !== request.current) return;
      player.montage = m;
      setMontage(m);
    }, fail);
  }, [project, doc, fail]);
  useEffect(() => {
    if (!project || !doc) return;
    const timer = setTimeout(() => api.save(project.id, doc).catch(fail), 700);
    return () => clearTimeout(timer);
  }, [project, doc, fail]);

  // Voz limpia: el motor prepara otra copia del video y la vista previa cambia a ella sin perder el punto.
  const [voice, setVoice] = useState<{ key: string; file: string | null }>({ key: '', file: null });
  const { denoise = 'off', level = false } = doc?.settings ?? {};
  const cleans = Boolean(project?.media.hasAudio) && (denoise !== 'off' || level);
  const voiceKey = cleans ? `${project!.id} ${denoise} ${level}` : '';
  const wantedVoice = useRef(voiceKey);
  wantedVoice.current = voiceKey;
  const cleaning = useRef<string | null>(null);
  const working = Boolean(work);
  const shownFile = project ? (voice.file && voice.key.startsWith(project.id) ? voice.file : project.preview ?? project.source) : '';
  const shownRef = useRef(shownFile);
  shownRef.current = shownFile;
  useEffect(() => {
    if (voice.key === voiceKey) return;
    const use = (file: string | null) => {
      if (project && (file ?? project.preview ?? project.source) !== shownRef.current) player.keep();
      setVoice({ key: voiceKey, file });
    };
    if (!voiceKey) return use(null);
    if (working) return;
    // El resultado se aplica antes de soltar el turno, para que nadie lo pida dos veces. Si los ajustes
    // cambiaron mientras tanto, la clave ya no coincide y este efecto prepara la versión nueva.
    cleaning.current = voiceKey;
    void run('Limpiando la voz', async () => {
      try { use(await api.voice(docRef.current!.settings)); } catch (e) {
        if (wantedVoice.current !== voiceKey) throw e;
        use(null); // no se reintenta hasta que cambien los ajustes
        throw text(e) === CANCELLED ? 'La vista previa suena sin limpiar. Al exportar sí se limpiará la voz.' : e;
      } finally { cleaning.current = null; }
    });
  }, [voice, voiceKey, working, run, project]);
  // Si se elige otra cosa a mitad del trabajo, el que está en marcha ya no sirve.
  useEffect(() => { if (work && cleaning.current !== null && cleaning.current !== voiceKey) void api.cancel(); }, [work, voiceKey]);

  const sound = info?.sounds.find((s) => s.id === doc?.settings.sfx);
  player.sound = sound && doc ? { url: fileUrl(sound.path), volume: doc.settings.sfxVolume } : null;
  const font = useMemo(() => info?.fonts.find((f) => f.id === doc?.settings.style.font) ?? info?.fonts[0], [info, doc]);

  const highlightFont = useMemo(() => info?.fonts.find((f) => f.id === doc?.settings.style.highlightFont), [info, doc]);
  const duration = project?.media.duration ?? 0;
  const sections = useMemo(() => (doc?.edits.length ? doc.edits : whole(duration)), [doc?.edits, duration]);
  const editSections = useCallback((edits: Section[], key?: string) => change((d) => ({ ...d, edits }), key), [change]);
  // Al deshacer, lo elegido puede no corresponder ya a nada.
  const undoAll = () => { select(null); undo(); };
  const redoAll = () => { select(null); redo(); };
  const placed = useMemo(() => place(sections), [sections]);
  const scriptWords = useMemo((): ScriptWord[] => {
    const removed = sections.filter((s) => s.removed);
    if (!doc || !(removed.length || span)) return doc?.words ?? [];
    return doc.words.map((w) => {
      const middle = (w.start + w.end) / 2;
      const gone = removed.some((s) => middle >= s.start && middle < s.end);
      const at = span ? toView(placed, middle) : 0;
      const picked = span !== null && at >= span.from && at <= span.to;
      return gone || picked ? { ...w, gone, picked } : w;
    });
  }, [doc?.words, sections, placed, span]);

  // Lo elegido en el guion también se ve en la línea de tiempo.
  const [first, end] = range ? bounds(range) : [0, -1];
  const chosenWords = scriptWords.slice(first, end + 1);
  const shownSpan = useMemo(() => {
    const [a, b] = [doc?.words[first], doc?.words[end]];
    return span ?? (a && b ? wordSpan(placed, a, b) : null);
  }, [span, doc?.words, first, end, placed]);
  const removed = range ? chosenWords.length > 0 && isRemoved(chosenWords) : span !== null && chosen(sections, span).every((s) => s.removed);

  /** Quita unas palabras o, si ya lo estaban, las recupera; también las que se fueron con una parte del video. */
  const removeWords = (r: Range) => {
    if (!doc) return;
    const [from, to] = bounds(r);
    const words = scriptWords.slice(from, to + 1);
    const back = isRemoved(words);
    let edits = sections;
    if (back) {
      for (const w of words.filter((w) => w.gone)) {
        const start = toView(place(edits), (w.start + w.end) / 2) - (w.end - w.start) / 2;
        const more = Math.max(0, 0.25 - (w.end - w.start)) / 2;
        edits = edit(edits, { from: Math.max(0, start - more), to: Math.min(duration, start + w.end - w.start + more) }, (s) => ({ ...s, removed: false }));
      }
    }
    change((d) => ({
      ...d, edits: edits === sections ? d.edits : edits,
      words: d.words.map((w, i) => (i < from || i > to ? w : { ...w, cut: back ? null : w.cut ?? 'manual' as const })),
    }));
    select(null);
  };
  const remove = () => {
    if (range) return removeWords(range);
    if (!span) return setNotice({ kind: 'done', text: 'Primero elige qué quitar: arrastra sobre la onda o sobre las palabras.' });
    const next = edit(sections, span, (s) => ({ ...s, removed: !removed }));
    if (next.every((s) => s.removed)) return setNotice({ kind: 'error', text: 'No se puede quitar el video entero. Arrastra sobre la onda para elegir solo una parte.' });
    setNotice((n) => (n?.path || n?.update ? n : null));
    editSections(next);
    select(null);
  };

  const editWords = useCallback((edit: (w: Word[]) => Word[]) => change((d) => ({ ...d, words: edit(d.words) })), [change]);
  const autoHighlight = async () => {
    if (doc) { const words = await api.autoHighlight(doc.words); editWords(() => words); }
  };

  const fillers = useMemo(() => doc?.words.filter((w) => w.cut === 'filler').length ?? 0, [doc?.words]);
  const toggleFillers = async () => {
    if (!doc) return;
    if (fillers) return editWords((words) => words.map((w) => (w.cut === 'filler' ? { ...w, cut: null } : w)));
    try {
      const words = await api.markFillers(doc.words);
      if (words.some((w) => w.cut === 'filler')) editWords(() => words);
      else setNotice({ kind: 'done', text: 'No hay muletillas en el guion. Si este proyecto es de una versión anterior, abre de nuevo el video: ahora la transcripción también las escribe.' });
    } catch (e) { fail(e); }
  };

  // Exportar
  const finish = (r: Exported | undefined, done: string) => { if (r) setNotice({ kind: 'done', text: done.replace('%', r.name), path: r.path }); };
  const exportMp4 = async () => {
    if (!project || !doc) return;
    // Un video unido vive en los datos de Cortex: el resultado se propone junto a los originales.
    const near = project.folder ? `${project.folder}\\${fileName(project.source)}` : project.source;
    const target = await pickTarget({
      title: 'Exportar MP4', defaultPath: near.replace(/\.[^.\\/]+$/, ' (editado).mp4'), filters: [{ name: 'Video MP4', extensions: ['mp4'] }],
    });
    if (target) finish(await run('Exportando el MP4', () => api.exportMp4(doc, target)), '%: video exportado.');
  };
  const exportCapcut = async () => {
    if (doc) finish(await run('Creando el proyecto de CapCut', () => api.exportCapcut(doc)), '«%» ya está en los proyectos de CapCut. Si CapCut estaba abierto, reinícialo para verlo.');
  };
  const canExport = Boolean(project && montage?.clips.length && !work);
  const exportMenu = async () => {
    if (!canExport) return;
    const menu = await Menu.new({
      items: [
        await MenuItem.new({ text: 'Video MP4…', action: () => void exportMp4() }),
        await MenuItem.new({ text: 'Proyecto editable de CapCut', action: () => void exportCapcut() }),
      ],
    });
    await menu.popup();
  };
  const optionsMenu = async () => {
    const choice = (id: Theme, label: string) => CheckMenuItem.new({ text: label, checked: theme === id, action: () => setTheme(id) });
    const menu = await Menu.new({
      items: await Promise.all([
        choice('system', 'Tema de Windows'), choice('light', 'Tema claro'), choice('dark', 'Tema oscuro'),
        PredefinedMenuItem.new({ item: 'Separator' }),
        update
          ? MenuItem.new({ text: `Actualizar a Cortex ${update}`, enabled: !work, action: () => void installUpdate() })
          : MenuItem.new({ text: 'Buscar actualizaciones', action: () => void findUpdate() }),
        MenuItem.new({ text: 'Acerca de Cortex', action: async () => { await message(`Cortex ${info?.version}\n\n${await api.licenses()}`, { title: 'Acerca de Cortex' }); } }),
      ]),
    });
    await menu.popup();
  };
  const stop = () => { setWork((w) => w && { ...w, stopping: true }); void api.cancel(); };

  // Atajos. La referencia evita volver a registrar el evento en cada cambio.
  /** `null`: el video volvió a funcionar y su aviso ya no hace falta. */
  const videoFailed = useCallback((text: string | null) => {
    setNotice((n) => (text ? { kind: 'error', text, video: true } : n?.video ? null : n));
  }, []);

  const keys = useRef<(e: KeyboardEvent) => void>(() => {});
  // Tras pulsar un botón con el ratón, Espacio reproduce; si se llegó a él con Tab, lo activa.
  const byMouse = useRef(true);
  keys.current = (e) => {
    if (e.key === 'Tab') byMouse.current = false;
    const target = e.target as HTMLElement;
    const typing = target.matches('input:not([type=range],[type=checkbox],[type=radio],[type=color])');
    const run = (action: () => void) => { e.preventDefault(); action(); };
    if (e.ctrlKey && !e.altKey) {
      const key = e.key.toLowerCase();
      if (key === 'o') return run(() => void pick());
      if (!project || queue || typing) return;
      if (key === 'e') return run(() => void exportMenu());
      if (key === 'f') return run(() => setFinding(true));
      if (key === 'y' || (key === 'z' && e.shiftKey)) return run(redoAll);
      if (key === 'z') return run(undoAll);
      return;
    }
    if (e.key === 'Escape') { setNotice(null); return; }
    if (!project || queue || typing || e.altKey) return;
    if (e.key === ' ' && (byMouse.current || !target.matches('button, select, input'))) return run(player.toggle);
  };
  useEffect(() => {
    const down = (e: KeyboardEvent) => keys.current(e);
    const menu = (e: MouseEvent) => { if (!(e.target as HTMLElement).matches('input')) e.preventDefault(); };
    const pointer = () => { byMouse.current = true; };
    addEventListener('keydown', down);
    addEventListener('pointerdown', pointer, true);
    addEventListener('contextmenu', menu);
    return () => { removeEventListener('keydown', down); removeEventListener('pointerdown', pointer, true); removeEventListener('contextmenu', menu); };
  }, []);

  if (!info) return notice ? <NoticeBar notice={notice} onClose={() => setNotice(null)} /> : null;

  const editor = !queue && project && doc;
  const busyScreen = work && !editor;
  return (
    <div className="app">
      {editor && (
        <header className="toolbar">
          <button className="icon" onClick={home} disabled={Boolean(work)} aria-label="Inicio" title="Inicio"><House /></button>
          <button className="icon" onClick={() => void pick()} disabled={Boolean(work)} aria-label="Abrir videos" title="Abrir uno o varios videos (Ctrl+O)"><FolderOpen /></button>
          <span className="gap" />
          <button className="icon" onClick={undoAll} disabled={!canUndo} aria-label="Deshacer" title="Deshacer (Ctrl+Z)"><Undo2 /></button>
          <button className="icon" onClick={redoAll} disabled={!canRedo} aria-label="Rehacer" title="Rehacer (Ctrl+Y)"><Redo2 /></button>
          <span className="gap" />
          <button onClick={() => void autoHighlight()} disabled={!doc.words.length} title="Vuelve a elegir las palabras destacadas"><WandSparkles /><span className="wide-only">Destacar solo</span></button>
          <span className="fill" />
          <button className="icon" onClick={() => void optionsMenu()} aria-label="Opciones" title="Opciones"><Settings2 /></button>
          <button className="primary" onClick={() => void exportMenu()} disabled={!canExport} title="Exportar (Ctrl+E)"><Share />Exportar</button>
        </header>
      )}

      {notice && <NoticeBar notice={notice} onClose={() => setNotice(null)} onUpdate={work ? undefined : () => void installUpdate()} />}

      {busyScreen ? (
        <main className="busy" aria-live="polite">
          <h1>{work.stopping ? 'Cancelando' : work.step}</h1>
          <progress max={1} value={work.progress} aria-label={work.step} />
          <p className="digits soft">{Math.round(work.progress * 100)} %</p>
          <button onClick={stop} disabled={work.stopping}>Cancelar</button>
        </main>
      ) : queue ? (
        <Join files={queue} dragging={dragging} onChange={(files) => setQueue(files.length ? files : null)} onAdd={() => void pick()} onStart={() => void create(queue)} onCancel={() => { setQueue(null); setNotice(null); }} />
      ) : !editor ? (
        <>
          <Start
            info={info} recents={recents} language={language} model={model} dragging={dragging}
            onLanguage={(l) => { setLanguage(l); localStorage.setItem('language', l); }}
            onSelectModel={(m) => { setModel(m); localStorage.setItem('model', m); }}
            onPick={() => void pick()} onOpen={(id) => { setNotice(null); api.open(id).then(show, fail); }} onChanged={refresh} onModel={() => void downloadModel()}
          />
          <button className="icon corner" onClick={() => void optionsMenu()} aria-label="Opciones" title="Opciones"><Settings2 /></button>
        </>
      ) : (
        <>
          <div className="desk">
            <Script words={scriptWords} player={player} finding={finding} range={range} onRange={selectWords} onEdit={editWords} onRemove={removeWords} onCloseFind={() => setFinding(false)} />
            <Splitter panel={side} axis="x" label="Ancho del guion" />
            <div className="side" style={{ width: side.size }}>
              {montage ? (
                <Preview key={project.id} project={project} file={shownFile} settings={doc.settings} montage={montage} font={font} highlightFont={highlightFont} player={player} onError={videoFailed} />
              ) : <section className="preview" />}
              <Splitter panel={settingsHeight} axis="y" label="Alto de los ajustes" />
              <div className="settings" style={{ height: settingsHeight.size }}>
                <Inspector info={info} hasAudio={project.media.hasAudio} fillers={fillers} onFillers={() => void toggleFillers()} settings={doc.settings} onTrySound={player.playSound} onChange={(settings: Settings, key) => change((d) => ({ ...d, settings }), key)} />
              </div>
            </div>
          </div>
          <Splitter panel={bottom} axis="y" label="Alto de la línea de tiempo" />
          <div className="bottom" style={{ height: bottom.size }}>
            {montage && (
              <>
                <SectionBar
                  sections={sections} span={span} player={player} duration={duration} removed={removed} onSpan={select} onEdit={editSections}
                  onRemove={remove} onReset={() => { select(null); editSections(restore(sections)); }}
                />
                <div className="track">
                  <Timeline
                    project={project} words={doc.words} sections={sections} span={shownSpan} montage={montage} player={player} theme={shown}
                    removed={removed} onRemove={span ? remove : undefined} onSpan={select} onEdit={editSections}
                  />
                </div>
              </>
            )}
          </div>
          <footer className="status">
            {montage && (
              <span className="digits">
                {clock(project.media.duration)} → <b>{clock(montage.duration)}</b>
                <span className="soft">{` · ${montage.clips.length} clips · ${montage.captions.length} subtítulos · ${montage.sounds.length} sonidos`}</span>
              </span>
            )}
            <span className="fill" />
            {work && (
              <>
                <span aria-live="polite">{work.stopping ? 'Cancelando' : work.step}</span>
                <progress max={1} value={work.progress} aria-label={work.step} />
                <span className="digits">{Math.round(work.progress * 100)} %</span>
                <button onClick={stop} disabled={work.stopping}>Cancelar</button>
              </>
            )}
          </footer>
        </>
      )}
    </div>
  );
}

function NoticeBar({ notice, onClose, onUpdate }: { notice: Notice; onClose: () => void; onUpdate?: () => void }) {
  return (
    <div className="notice" role={notice.kind === 'error' ? 'alert' : 'status'}>
      {notice.kind === 'error' ? <CircleAlert /> : <CircleCheck />}
      <span>{notice.text}</span>
      {notice.path && <button onClick={() => void api.reveal(notice.path!)}>Mostrar en la carpeta</button>}
      {notice.update && onUpdate && <button onClick={onUpdate}>Actualizar y reiniciar</button>}
      <button className="icon" onClick={onClose} aria-label="Cerrar aviso" title="Cerrar"><X /></button>
    </div>
  );
}
