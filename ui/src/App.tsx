import { listen } from '@tauri-apps/api/event';
import { CheckMenuItem, Menu, MenuItem, PredefinedMenuItem } from '@tauri-apps/api/menu';
import { getCurrentWebview } from '@tauri-apps/api/webview';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { ask, open as pickFile, save as pickTarget } from '@tauri-apps/plugin-dialog';
import {
  ChevronRight, CircleAlert, CircleCheck, FolderOpen, House, Redo2, Settings2, Undo2, X,
} from 'lucide-react';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { api, CANCELLED, clock, fileUrl, type AppInfo, type Exported, type Hearing, type Montage, type Project, type Recent, type Section, type Settings, type Word } from './api';
import { Cuts } from './components/Cuts';
import { Finish } from './components/Finish';
import { fileName, Join } from './components/Join';
import { Looks } from './components/Looks';
import { Preview } from './components/Preview';
import { isRemoved, Script, type ScriptWord } from './components/Script';
import { SectionBar } from './components/SectionBar';
import { Sounds } from './components/Sounds';
import { Splitter, usePanelSize } from './components/Splitter';
import { Start } from './components/Start';
import { Timeline } from './components/Timeline';
import { load } from './fonts';
import { useHistory } from './history';
import { EMPTY, Player } from './player';
import { chosen, edit, place, restore, toView, whole, wordSpan, type Span } from './sections';
import { bounds, type Range } from './words';

type Theme = 'system' | 'light' | 'dark';
interface Work { step: string; progress: number; stopping?: boolean }
interface Notice { kind: 'error' | 'done'; text: string; path?: string; video?: boolean; update?: boolean }

const STEPS = [['cuts', 'Cortes'], ['style', 'Estilo'], ['export', 'Exportar']] as const;
type Step = (typeof STEPS)[number][0];
/** Desde este ancho, los ajustes tienen su propia columna. */
const WIDE = 980;
const EXTENSIONS = ['mp4', 'mov', 'm4v', 'mkv', 'webm', 'avi'];
const FONTS = ['ttf', 'otf', 'ttc'];
const AUDIO = ['mp3', 'wav', 'm4a', 'aac', 'ogg', 'opus', 'flac', 'wma'];
const kind = (path: string) => path.split('.').pop()!.toLowerCase();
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
  const [hearing, setHearing] = useState<Hearing>(() => ({
    language: localStorage.getItem('language') ?? 'es', model: localStorage.getItem('model') === 'fast' ? 'fast' : 'precise', names: localStorage.getItem('names') ?? '',
  }));
  const hearingRef = useRef(hearing);
  hearingRef.current = hearing;
  const hear = useCallback((patch: Partial<Hearing>) => {
    setHearing((h) => ({ ...h, ...patch }));
    for (const [key, value] of Object.entries(patch)) localStorage.setItem(key, value);
  }, []);
  const [step, setStep] = useState<Step>('cuts');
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
  const wide = innerWidth >= WIDE;
  const column = usePanelSize('ajustes', 340, 300, () => 520);
  const side = usePanelSize('side', 360, 260, () => innerWidth - (wide ? column.size + 350 : 420));
  const bottom = usePanelSize('bottom-2', 190, 140, () => innerHeight * 0.4);
  const settingsHeight = usePanelSize('settings', 330, 140, () => (innerHeight - bottom.size - 90) * 0.6);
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
    await api.downloadModel(hearingRef.current.model);
    const { models } = await api.info();
    setInfo((i) => i && { ...i, models });
    return true;
  }), [run]);

  const show = useCallback((p: Project) => {
    player.montage = EMPTY;
    setMontage(null);
    setProject(p);
    reset({ words: p.words, settings: p.settings, edits: p.edits, keep: p.keep });
    setStep('cuts');
    select(null);
    setFinding(false);
  }, [reset, select]);

  const docRef = useRef(doc);
  docRef.current = doc;
  const infoRef = useRef(info);
  infoRef.current = info;
  const create = useCallback(async (paths: string[]) => {
    if (!infoRef.current?.models.find((m) => m.id === hearingRef.current.model)?.ready && !(await downloadModel())) return;
    const p = await run('Leyendo el video', () => api.create(paths, hearingRef.current));
    if (p) { setQueue(null); show(p); }
  }, [run, show, downloadModel]);

  const addFonts = useCallback(async (paths: string[]): Promise<string[]> => {
    let added: string[] = [];
    try { added = await api.importFonts(paths); } catch (e) { fail(e); }
    const fonts = await api.fonts();
    setInfo((i) => i && { ...i, fonts });
    const unread = (await Promise.all(fonts.filter((f) => added.includes(f.id)).map(async (f) => ((await load(f)) ? null : f.label)))).filter(Boolean);
    if (unread.length) setNotice({ kind: 'error', text: `${unread.join(', ')}: la vista previa no puede dibujar esta fuente. En el MP4 puede verse distinta.` });
    return added;
  }, [fail]);
  const addSounds = useCallback(async (paths: string[]): Promise<string[]> => {
    let added: string[] = [];
    try { added = await api.importSounds(paths); } catch (e) { fail(e); }
    const sounds = await api.sounds();
    player.sounds = new Map(sounds.map((s) => [s.id, fileUrl(s.path)])); // para poder oírlo ya
    setInfo((i) => i && { ...i, sounds });
    return added;
  }, [fail]);
  const pickFonts = async () => {
    const paths = await pickFile({ title: 'Importar fuentes', multiple: true, filters: [{ name: 'Fuentes', extensions: FONTS }] });
    return paths ? (await addFonts(paths))[0] : undefined;
  };
  const pickSounds = async () => {
    const paths = await pickFile({ title: 'Añadir sonidos', multiple: true, filters: [{ name: 'Audio y video', extensions: [...AUDIO, ...EXTENSIONS] }] });
    return paths ? addSounds(paths) : [];
  };
  const removeFont = async (id: string) => {
    try { await api.removeFont(id); const fonts = await api.fonts(); setInfo((i) => i && { ...i, fonts }); } catch (e) { fail(e); }
  };
  const removeSound = async (id: string) => {
    try { await api.removeSound(id); const sounds = await api.sounds(); setInfo((i) => i && { ...i, sounds }); } catch (e) { fail(e); }
  };

  /** Un video se abre directamente; con varios, primero se elige el orden. Las fuentes y los sonidos se añaden a los de Cortex. */
  const receive = useCallback((all: string[]) => {
    const [fonts, sounds] = [FONTS, AUDIO].map((list) => all.filter((p) => list.includes(kind(p)))) as [string[], string[]];
    const count = (n: number, one: string, many: string) => (n === 1 ? one : `${n} ${many}`);
    if (fonts.length) void addFonts(fonts).then((a) => { if (a.length) setNotice({ kind: 'done', text: `${count(a.length, 'Fuente añadida', 'fuentes añadidas')}: ${a.join(', ')}. Elígela en el paso Estilo.` }); });
    if (sounds.length) void addSounds(sounds).then((a) => { if (a.length) setNotice({ kind: 'done', text: `${count(a.length, 'Sonido añadido', 'sonidos añadidos')}. Márcalo en el paso Estilo.` }); });
    const paths = all.filter((p) => !fonts.includes(p) && !sounds.includes(p));
    if (running.current || !paths.length) return;
    const videos = paths.filter((p) => EXTENSIONS.includes(kind(p)));
    if (videos.length < paths.length) {
      setNotice({ kind: 'error', text: `${videos.length ? 'Algunos archivos no son videos compatibles y no se añadieron.' : 'Ese archivo no es un video compatible.'} Usa MP4, MOV, MKV, WebM o AVI.` });
    } else setNotice(null);
    if (!videos.length) return;
    const before = queueRef.current;
    if (!before && videos.length === 1) return void create(videos);
    const order = new Intl.Collator('es', { numeric: true });
    const added = [...new Set(videos)].filter((v) => !before?.includes(v)).sort((a, b) => order.compare(fileName(a), fileName(b)));
    const ordered = [...(before ?? []), ...added];
    if (ordered.length > MOST) setNotice({ kind: 'error', text: `Se pueden unir hasta ${MOST} videos a la vez. Se quitaron los últimos.` });
    player.stop();
    setQueue(ordered.slice(0, MOST));
  }, [create, addFonts, addSounds]);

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
      // Recorrer todas las fuentes de la computadora puede tardar un par de segundos.
      api.fonts().then((fonts) => setInfo((now) => now && { ...now, fonts }), fail);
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
  const { denoise = 'off', clarity = false, level = false } = doc?.settings ?? {};
  const cleans = Boolean(project?.media.hasAudio) && (denoise !== 'off' || clarity || level);
  const voiceKey = cleans ? `${project!.id} ${denoise} ${clarity} ${level}` : '';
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

  useEffect(() => { player.sounds = new Map(info?.sounds.map((s) => [s.id, fileUrl(s.path)])); }, [info]);
  player.volume = doc?.settings.sfxVolume ?? 1;
  const font = useMemo(() => info?.fonts.find((f) => f.id === doc?.settings.style.font) ?? info?.fonts[0], [info, doc]);

  const highlightFont = useMemo(() => info?.fonts.find((f) => f.id === doc?.settings.style.highlightFont), [info, doc]);
  useEffect(() => { void load(font); void load(highlightFont); }, [font, highlightFont]);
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

  const moveCaption = useCallback((patch: Partial<Settings['style']>, key: string) => {
    change((d) => ({ ...d, settings: { ...d.settings, style: { ...d.settings.style, ...patch } } }), key);
  }, [change]);
  const editWords = useCallback((edit: (w: Word[]) => Word[]) => change((d) => ({ ...d, words: edit(d.words) })), [change]);
  const autoHighlight = async () => {
    if (doc) { const words = await api.autoHighlight(doc.words); editWords(() => words); }
  };

  const changeSettings = useCallback((settings: Settings, key: string) => change((d) => ({ ...d, settings }), key), [change]);
  const recover = (why: Word['cut']) => editWords((words) => words.map((w) => (w.cut === why ? { ...w, cut: null } : w)));
  const toggleRepeats = async () => {
    if (!doc) return;
    if (doc.words.some((w) => w.cut === 'repeat')) return recover('repeat');
    try { const words = await api.markRepeats(doc.words); editWords(() => words); } catch (e) { fail(e); }
  };
  const transcribeAgain = async () => {
    if (!project || (!info?.models.find((m) => m.id === hearing.model)?.ready && !(await downloadModel()))) return;
    const words = await run('Escuchando el audio', () => api.transcribeAgain(hearing));
    if (!words) return;
    select(null);
    editWords(() => words);
    setNotice({ kind: 'done', text: 'El guion es nuevo. Si prefieres el de antes, pulsa Deshacer.' });
  };
  const toggleFillers = async () => {
    if (!doc) return;
    if (doc.words.some((w) => w.cut === 'filler')) return recover('filler');
    try {
      const words = await api.markFillers(doc.words);
      if (words.some((w) => w.cut === 'filler')) editWords(() => words);
      else setNotice({ kind: 'done', text: 'No hay muletillas en el guion. Si este proyecto es de una versión anterior, abre de nuevo el video: ahora la transcripción también las escribe.' });
    } catch (e) { fail(e); }
  };

  // Exportar
  const finish = (r: Exported | undefined, done: string) => { if (r) setNotice({ kind: 'done', text: done.replace('%', r.name), path: r.path }); };
  /** Nombre que se propone, junto a los videos originales: uno unido vive en los datos de Cortex. */
  const near = (extension: string) => {
    const folder = project!.folder ?? project!.source.slice(0, -fileName(project!.source).length - 1);
    return `${folder}\\${project!.name} (editado).${extension}`;
  };
  const exportSrt = async () => {
    if (!project || !doc) return;
    const target = await pickTarget({ title: 'Guardar los subtítulos', defaultPath: near('srt'), filters: [{ name: 'Subtítulos SRT', extensions: ['srt'] }] });
    if (target) finish(await api.exportSrt(doc, target).catch((e) => { fail(e); return undefined; }), '%: subtítulos guardados.');
  };
  const rename = async (name: string) => {
    try { const clean = await api.rename(name); setProject((p) => p && { ...p, name: clean }); } catch (e) { fail(e); }
  };
  const exportMp4 = async () => {
    if (!project || !doc) return;
    const target = await pickTarget({ title: 'Exportar MP4', defaultPath: near('mp4'), filters: [{ name: 'Video MP4', extensions: ['mp4'] }] });
    if (target) finish(await run('Exportando el MP4', () => api.exportMp4(doc, target)), '%: video exportado.');
  };
  const exportCapcut = async () => {
    if (!doc || !montage) return;
    const { clips, captions, duration } = montage;
    finish(await run('Creando el proyecto de CapCut', () => api.exportCapcut(doc)),
      `«%» ya está en los proyectos de CapCut: ${clock(duration)}, ${clips.length} clips y ${captions.length} subtítulos editables. Si CapCut estaba abierto, reinícialo para verlo.`);
  };
  const canExport = Boolean(project && montage?.clips.length && !work);
  const about = async () => {
    const more = await ask(`Cortex ${info?.version}\n\n${await api.licenses()}`, { title: 'Acerca de Cortex', okLabel: 'Ver las licencias', cancelLabel: 'Cerrar' });
    if (more) await api.openLicenses();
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
        MenuItem.new({ text: 'Acerca de Cortex', action: () => void about().catch(fail) }),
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
      if (key === 'e') return run(() => setStep('export'));
      if (key === 'f') return run(() => setFinding(true));
      if (key === 'y' || (key === 'z' && e.shiftKey)) return run(redoAll);
      if (key === 'z') return run(undoAll);
      return;
    }
    if (e.key === 'Escape') { setNotice(null); return; }
    if (!project || queue || typing || e.altKey) return;
    if (e.key === ' ' && (byMouse.current || !target.matches('button, select, input, summary'))) return run(player.toggle);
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
          <span className="fill" />
          <div className="steps" role="tablist" aria-label="Pasos">
            {STEPS.map(([id, label], i) => <button key={id} role="tab" aria-selected={step === id} onClick={() => setStep(id)}><b>{i + 1}</b> {label}</button>)}
          </div>
          <span className="fill" />
          <button className="icon" onClick={() => void optionsMenu()} aria-label="Opciones" title="Opciones"><Settings2 /></button>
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
            info={info} recents={recents} hearing={hearing} dragging={dragging} onHearing={hear}
            onPick={() => void pick()} onOpen={(id) => { setNotice(null); api.open(id).then(show, fail); }} onChanged={refresh} onModel={() => void downloadModel()}
          />
          <button className="icon corner" onClick={() => void optionsMenu()} aria-label="Opciones" title="Opciones"><Settings2 /></button>
        </>
      ) : (
        <>
          <div className={`desk ${wide ? 'wide-desk' : ''}`}>
            <Script words={scriptWords} player={player} finding={finding} sounds={info.sounds} range={range} onRange={selectWords} onEdit={editWords} onRemove={removeWords} onCloseFind={() => setFinding(false)} />
            <Splitter panel={wide ? column : side} axis="x" label="Ancho del guion" />
            <div className="side" style={{ width: wide ? side.size + column.size + 5 : side.size }}>
              {montage ? (
                <Preview key={project.id} project={project} file={shownFile} settings={doc.settings} montage={montage} font={font} highlightFont={highlightFont} player={player} onError={videoFailed} onStyle={moveCaption} />
              ) : <section className="preview" />}
              {wide ? <Splitter panel={side} axis="x" label="Ancho del video" /> : <Splitter panel={settingsHeight} axis="y" label="Alto de los ajustes" />}
              <aside className="settings" aria-label="Ajustes" style={wide ? { width: column.size } : { height: settingsHeight.size }}>
                <div className="inspector" key={step}>
                  {step === 'cuts' && montage && (
                    <Cuts
                      project={project} doc={doc} montage={montage} player={player} busy={working} hearing={hearing} onHearing={hear} onTranscribe={() => void transcribeAgain()}
                      onSettings={changeSettings} onWords={editWords} onKeep={(keep) => change((d) => ({ ...d, keep }))}
                      onRepeats={() => void toggleRepeats()} onFillers={() => void toggleFillers()}
                    />
                  )}
                  {step === 'style' && (
                    <>
                    <Looks
                      info={info} settings={doc.settings} words={doc.words} onSettings={changeSettings} onHighlight={() => void autoHighlight()}
                      onClear={() => editWords((words) => words.map((w) => (w.highlight ? { ...w, highlight: false, sound: null } : w)))}
                      onImportFont={pickFonts} onRemoveFont={(f) => void removeFont(f.id)}
                    />
                    <Sounds info={info} settings={doc.settings} onSettings={changeSettings} onTry={player.playSound} onImport={pickSounds} onRemove={(id) => void removeSound(id)} />
                    </>
                  )}
                  {step === 'export' && (
                    <Finish
                      info={info} settings={doc.settings} name={project.name} ready={canExport} onSettings={changeSettings} onRename={(name) => void rename(name)}
                      onCapcut={() => void exportCapcut()} onMp4={() => void exportMp4()} onSrt={() => void exportSrt()}
                    />
                  )}
                </div>
                {step !== 'export' && (
                  <div className="next">
                    <button className="primary" onClick={() => setStep(step === 'cuts' ? 'style' : 'export')}>Siguiente: {step === 'cuts' ? 'Estilo' : 'Exportar'}<ChevronRight /></button>
                  </div>
                )}
              </aside>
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
