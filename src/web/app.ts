import {
  autoHighlight, buildCaptions, buildClips, DEFAULT_SETTINGS, highlightTimes, totalDuration,
} from '../shared/timeline.ts';
import type { Caption, Clip, Project, Settings, Word } from '../shared/types.ts';

interface Status {
  capcut: boolean; ffmpeg: boolean;
  fonts: { id: string; label: string; css: string; weight: number }[];
  sounds: { id: string; label: string }[];
}

const $ = <T extends HTMLElement = HTMLElement>(id: string) => document.getElementById(id) as T;
const video = $<HTMLVideoElement>('video');
const stage = $('stage');
const captionBox = $('caption');
const wave = $<HTMLCanvasElement>('wave');

let status: Status;
let project: Project | null = null;
let settings: Settings = structuredClone(DEFAULT_SETTINGS);
let clips: Clip[] = [];
let captions: Caption[] = [];
let sounds: number[] = [];
let shownCaption: Caption | null = null;
let lastTime = 0;
let effect: HTMLAudioElement | null = null;

async function api<T>(path: string, options?: RequestInit): Promise<T> {
  const response = await fetch(path, options).catch(() => { throw new Error('La app no responde. Comprueba que sigue abierta la ventana donde ejecutaste npm start.'); });
  const data = await response.json();
  if (!response.ok) throw new Error(data.error);
  return data;
}

function notice(text: string) {
  $('notice').textContent = text;
  $('notice').hidden = !text;
}

const view = (name: 'start' | 'working' | 'editor') => { document.body.dataset.view = name; };
const clock = (s: number) => `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, '0')}`;

// ---------- Abrir video ----------

async function open(file: File) {
  notice('');
  view('working');
  $('file-name').textContent = file.name;
  $('step').textContent = 'Copiando el video';
  $<HTMLProgressElement>('progress').value = 0;
  try {
    const query = new URLSearchParams({ name: file.name, lang: $<HTMLSelectElement>('language').value });
    const { id } = await api<{ id: string }>(`/projects?${query}`, { method: 'POST', body: file });
    location.hash = id;
    await follow(id);
  } catch (error) {
    view('start');
    history.replaceState(null, '', location.pathname);
    $('file-name').textContent = '';
    notice((error as Error).message);
  }
}

async function follow(id: string) {
  for (;;) {
    const job = await api<{ step: string; percent: number; error?: string; done?: boolean }>(`/projects/${id}/job`);
    if (job.error) throw new Error(job.error);
    if (job.done) break;
    view('working');
    $('step').textContent = job.step;
    $<HTMLProgressElement>('progress').value = job.percent;
    await new Promise((r) => setTimeout(r, 500));
  }
  project = await api<Project>(`/projects/${id}`);
  $('file-name').textContent = project.name;
  video.src = `/projects/${id}/video`;
  view('editor');
  renderScript();
  update();
  fitStage();
  if (!project.words.length) notice('No se reconoció voz en este video. Puedes exportar los cortes de silencios, sin subtítulos.');
}

// ---------- Estado derivado ----------

function update() {
  if (!project) return;
  const { words, speech, media } = project;
  clips = buildClips(words, speech, media.duration, media.fps, settings.pace);
  captions = settings.subtitles ? buildCaptions(words, clips, settings.style) : [];
  sounds = settings.sfx === 'none' ? [] : highlightTimes(buildCaptions(words, clips, settings.style));
  const total = totalDuration(clips);
  $('summary').textContent = `De ${clock(media.duration)} a ${clock(total)}: ${clips.length} ${clips.length === 1 ? 'clip' : 'clips'}, ${captions.length} subtítulos y ${sounds.length} efectos.`;
  $<HTMLButtonElement>('export').disabled = clips.length === 0;
  shownCaption = null;
  drawFrame();
}

let saving: ReturnType<typeof setTimeout> | undefined;
function wordsChanged() {
  update();
  clearTimeout(saving);
  const { id, words } = project!;
  saving = setTimeout(() => {
    api(`/projects/${id}/words`, { method: 'PUT', headers: { 'content-type': 'application/json' }, body: JSON.stringify(words) })
      .catch((e: Error) => notice(`No se guardaron los cambios. ${e.message}`));
  }, 600);
}

// ---------- Guion ----------

const HINTS: Record<string, string> = {
  cut: 'Haz clic en una palabra para quitarla o recuperarla.',
  highlight: 'Haz clic en una palabra para destacarla.',
  edit: 'Haz clic en una palabra para corregirla.',
};
const tool = () => document.querySelector<HTMLInputElement>('input[name=tool]:checked')!.value;
const wordButtons = new Map<number, HTMLElement>();
const phraseUpdaters: (() => void)[] = [];

function renderScript() {
  wordButtons.clear();
  phraseUpdaters.length = 0;
  const groups = Map.groupBy(project!.words, (w) => w.phrase);
  $('script').replaceChildren(...[...groups.values()].map(renderPhrase));
}

function renderPhrase(words: Word[]) {
  const row = document.createElement('div');
  row.className = 'phrase';
  const seek = document.createElement('button');
  seek.className = 'seek';
  seek.textContent = clock(words[0]!.start);
  seek.title = 'Ir a este momento';
  seek.onclick = () => { video.currentTime = words[0]!.start; };

  const text = document.createElement('div');
  text.className = 'text';
  const why = document.createElement('span');
  why.className = 'why';
  why.textContent = 'Repetida';
  const toggle = document.createElement('button');
  toggle.className = 'toggle quiet';

  const refresh = () => {
    for (const w of words) {
      const button = wordButtons.get(w.id)!;
      button.classList.toggle('cut', w.cut !== null);
      button.classList.toggle('highlight', w.highlight);
    }
    const allCut = words.every((w) => w.cut);
    why.hidden = !words.some((w) => w.cut === 'repeat');
    toggle.textContent = allCut ? 'Recuperar' : 'Quitar';
  };

  for (const w of words) {
    const button = document.createElement('button');
    button.className = 'word';
    button.textContent = w.text;
    button.onclick = () => {
      if (tool() === 'edit') return editWord(w, button);
      if (tool() === 'highlight') w.highlight = !w.highlight;
      else w.cut = w.cut ? null : 'manual';
      refresh();
      wordsChanged();
    };
    wordButtons.set(w.id, button);
    text.append(button, ' ');
  }
  text.append(why);
  toggle.onclick = () => {
    const cut = words.every((w) => w.cut) ? null : 'manual';
    for (const w of words) w.cut = cut;
    refresh();
    wordsChanged();
  };
  phraseUpdaters.push(refresh);
  refresh();
  row.append(seek, text, toggle);
  return row;
}

function editWord(w: Word, button: HTMLElement) {
  const holder = document.createElement('span');
  holder.className = 'word';
  const input = document.createElement('input');
  input.value = w.text;
  input.setAttribute('aria-label', `Corregir «${w.text}»`);
  holder.append(input);
  button.replaceWith(holder);
  input.select();
  let closed = false;
  const close = (save: boolean) => {
    if (closed) return;
    closed = true;
    const value = input.value.trim();
    if (save && value && value !== w.text) { w.text = value; button.textContent = value; wordsChanged(); }
    holder.replaceWith(button);
  };
  input.onblur = () => close(true);
  input.onkeydown = (e) => {
    if (e.key === 'Enter' || e.key === 'Escape') { close(e.key === 'Enter'); button.focus(); }
  };
}

// ---------- Vista previa ----------

function fitStage() {
  if (!project) return;
  const { width, height } = project.media;
  const panel = $('preview').getBoundingClientRect();
  const room = innerWidth <= 860 ? innerHeight * 0.55 : panel.height - 90;
  const scale = Math.min(panel.width / width, room / height);
  stage.style.width = `${width * scale}px`;
  stage.style.height = `${height * scale}px`;
  shownCaption = null;
  drawFrame();
}

function timelineTime(): number {
  const clip = clips.find((c) => video.currentTime < c.source.end);
  return clip ? clip.at + Math.max(0, video.currentTime - clip.source.start) : totalDuration(clips);
}

/** Salta los tramos cortados mientras se reproduce. */
function skipCuts() {
  if (video.paused || video.seeking) return;
  const next = clips.find((c) => video.currentTime < c.source.end - 0.01);
  if (!next) { video.pause(); return; }
  if (video.currentTime < next.source.start - 0.03) video.currentTime = next.source.start;
}

function showCaption(caption: Caption | null) {
  if (caption === shownCaption && caption !== null) return;
  shownCaption = caption;
  captionBox.replaceChildren();
  if (!caption) return;
  const { style } = settings;
  const font = status.fonts.find((f) => f.id === style.font);
  // CapCut mide el texto con una unidad propia; este factor es una aproximación visual.
  const px = (style.size * stage.clientHeight) / (project!.media.height > project!.media.width ? 190 : 110);
  Object.assign(captionBox.style, {
    top: `${(1 - style.positionY) * 50}%`, fontSize: `${px}px`, color: style.color,
    fontFamily: font?.css ?? 'sans-serif', fontWeight: String(font?.weight ?? 700),
    webkitTextStroke: `${px * 0.14}px ${style.strokeColor}`,
  });
  for (const w of caption.words) {
    const span = document.createElement('span');
    span.textContent = w.text;
    if (w.highlight) { span.style.color = style.highlightColor; span.style.fontSize = '1.15em'; }
    captionBox.append(span, ' ');
  }
  captionBox.classList.remove('pop');
  if (style.animate && !video.paused) { void captionBox.offsetWidth; captionBox.classList.add('pop'); }
}

function drawFrame() {
  if (!project) return;
  const now = timelineTime();
  showCaption(captions.find((c) => now >= c.start && now < c.end) ?? null);
  $('time').textContent = `${clock(now)} de ${clock(totalDuration(clips))}`;
  if (!video.paused && now > lastTime && now - lastTime < 0.4 && sounds.some((t) => t > lastTime && t <= now)) playSound();
  lastTime = now;
  for (const w of project.words) {
    wordButtons.get(w.id)?.classList.toggle('now', video.currentTime >= w.start && video.currentTime < w.end);
  }
  drawWave();
}

function drawWave() {
  const { clientWidth: width, clientHeight: height } = wave;
  if (!project || !width) return;
  const ratio = devicePixelRatio;
  if (wave.width !== Math.round(width * ratio)) { wave.width = Math.round(width * ratio); wave.height = Math.round(height * ratio); }
  const g = wave.getContext('2d')!;
  g.setTransform(ratio, 0, 0, ratio, 0, 0);
  g.clearRect(0, 0, width, height);
  const x = (t: number) => (t / project!.media.duration) * width;
  g.fillStyle = '#2b4a58';
  for (const c of clips) g.fillRect(x(c.source.start), 0, Math.max(1, x(c.source.end) - x(c.source.start)), height);
  const { peaks } = project;
  g.fillStyle = '#b9d3dc';
  for (let px = 0; px < width; px += 3) {
    const h = Math.max(1, (peaks[Math.floor((px / width) * peaks.length)] ?? 0) * (height - 22));
    g.fillRect(px, (height - h) / 2, 2, h);
  }
  g.fillStyle = '#ffe14a';
  for (const w of project.words) if (w.highlight && !w.cut) g.fillRect(x(w.start), height - 6, Math.max(3, x(w.end) - x(w.start)), 4);
  g.fillStyle = '#ffffff';
  g.fillRect(x(video.currentTime), 0, 2, height);
}

function playSound() {
  if (settings.sfx === 'none') return;
  if (!effect?.src.endsWith(`/${settings.sfx}`)) effect = new Audio(`/sfx/${settings.sfx}`);
  effect.volume = settings.sfxVolume;
  effect.currentTime = 0;
  effect.play().catch(() => {});
}

function loop() {
  if (project && !video.paused) { skipCuts(); drawFrame(); }
  requestAnimationFrame(loop);
}

// ---------- Ajustes ----------

const STORAGE = 'ritmocut-settings';
type StyleKey = keyof Settings['style'];

function bindSettings() {
  try {
    const saved = JSON.parse(localStorage.getItem(STORAGE) ?? '{}');
    settings = { ...settings, ...saved, style: { ...settings.style, ...saved.style } };
  } catch { /* ajustes dañados: se usan los predeterminados */ }

  $('font').append(...status.fonts.map((f) => new Option(f.label, f.id)));
  $('sfx').append(...status.sounds.map((s) => new Option(s.label, s.id)));
  if (!status.fonts.some((f) => f.id === settings.style.font)) settings.style.font = status.fonts[0]?.id ?? '';

  const changed = () => { localStorage.setItem(STORAGE, JSON.stringify(settings)); update(); };
  const bind = (id: string, get: () => unknown, set: (v: any) => void) => {
    const input = $<HTMLInputElement>(id);
    const output = input.parentElement!.querySelector('output');
    if (input.type === 'checkbox') input.checked = Boolean(get()); else input.value = String(get());
    if (output) output.textContent = input.value;
    input.oninput = () => {
      set(input.type === 'checkbox' ? input.checked : input.type === 'range' ? Number(input.value) : input.value);
      if (output) output.textContent = input.value;
      changed();
    };
  };
  for (const key of ['font', 'maxWords', 'size', 'positionY', 'color', 'highlightColor', 'strokeColor', 'uppercase', 'animate'] as StyleKey[]) {
    bind(key, () => settings.style[key], (v) => { (settings.style as any)[key] = v; });
  }
  bind('subtitles', () => settings.subtitles, (v) => { settings.subtitles = v; });
  bind('sfx', () => settings.sfx, (v) => { settings.sfx = v; });
  bind('sfxVolume', () => settings.sfxVolume, (v) => { settings.sfxVolume = v; });
  for (const radio of document.querySelectorAll<HTMLInputElement>('input[name=pace]')) {
    radio.checked = radio.value === settings.pace;
    radio.onchange = () => { settings.pace = radio.value as Settings['pace']; changed(); };
  }
}

// ---------- Exportar ----------

async function exportDraft() {
  const button = $<HTMLButtonElement>('export');
  button.disabled = true;
  button.textContent = 'Exportando…';
  notice('');
  try {
    const result = await api<{ folder: string; name: string; inCapcut: boolean }>(`/projects/${project!.id}/export`, {
      method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ words: project!.words, settings }),
    });
    $('exported-title').textContent = result.inCapcut ? 'Proyecto listo en CapCut' : 'Proyecto creado';
    $('exported-text').textContent = result.inCapcut
      ? `Abre CapCut y busca «${result.name}» en tus proyectos. Si ya estaba abierto, ciérralo y vuelve a abrirlo.`
      : 'No se encontró CapCut Desktop en este equipo. Instálalo, ábrelo una vez y vuelve a exportar: el proyecto aparecerá en su lista. Esta copia quedó en:';
    $('exported-path').textContent = result.folder;
    $<HTMLDialogElement>('exported').showModal();
  } catch (error) {
    notice(`No se pudo exportar. ${(error as Error).message}`);
  } finally {
    button.disabled = false;
    button.textContent = 'Exportar a CapCut';
  }
}

// ---------- Inicio ----------

function bindEvents() {
  const input = $<HTMLInputElement>('file');
  const drop = $('drop');
  input.onchange = () => { const file = input.files?.[0]; input.value = ''; if (file) void open(file); };
  addEventListener('dragover', (e) => { e.preventDefault(); drop.classList.add('over'); });
  addEventListener('dragleave', () => drop.classList.remove('over'));
  addEventListener('drop', (e) => {
    e.preventDefault();
    drop.classList.remove('over');
    const file = e.dataTransfer?.files[0];
    if (file && document.body.dataset.view === 'start') void open(file);
  });
  $('new-video').onclick = () => {
    video.pause();
    project = null;
    history.replaceState(null, '', location.pathname);
    $('file-name').textContent = '';
    notice('');
    view('start');
  };
  $('export').onclick = exportDraft;
  $('try-sound').onclick = playSound;
  $('auto-highlight').onclick = () => { autoHighlight(project!.words); phraseUpdaters.forEach((f) => f()); wordsChanged(); };
  $('tool').onchange = () => { $('tool-hint').textContent = HINTS[tool()]!; };
  $('tool-hint').textContent = HINTS.cut!;
  $('play').onclick = () => {
    if (!video.paused) return video.pause();
    if (!clips.some((c) => video.currentTime < c.source.end - 0.05)) video.currentTime = clips[0]?.source.start ?? 0;
    void video.play();
  };
  video.onplay = () => { $('play').textContent = 'Pausar'; };
  video.onpause = () => { $('play').textContent = 'Reproducir'; };
  video.onseeked = drawFrame;
  video.onerror = () => { if (project) notice('El navegador no puede reproducir este video, pero sí puedes exportarlo.'); };
  wave.onclick = (e) => { video.currentTime = (e.offsetX / wave.clientWidth) * project!.media.duration; };
  addEventListener('resize', fitStage);
  addEventListener('keydown', (e) => {
    if (e.code === 'Space' && project && (e.target === document.body || e.target === video)) { e.preventDefault(); $('play').click(); }
  });
}

try {
  status = await api<Status>('/status');
  bindSettings();
  bindEvents();
  loop();
  if (!status.ffmpeg) notice('Falta FFmpeg. Instálalo con «winget install Gyan.FFmpeg» y reinicia la app.');
  const id = location.hash.slice(1);
  if (id) await follow(id).catch((e: Error) => { view('start'); history.replaceState(null, '', location.pathname); notice(e.message); });
} catch (error) {
  notice((error as Error).message);
}
