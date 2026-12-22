import { execFile } from 'node:child_process';
import { randomUUID } from 'node:crypto';
import { createReadStream, createWriteStream, existsSync } from 'node:fs';
import { mkdir, readFile, rm, stat, writeFile } from 'node:fs/promises';
import http, { type IncomingMessage, type ServerResponse } from 'node:http';
import { stripTypeScriptTypes } from 'node:module';
import path from 'node:path';
import { pipeline as pipe } from 'node:stream/promises';
import { promisify } from 'node:util';
import { detectSpeech, extractPcm, makeProxy, probe, transcriptionSpans, waveform } from './audio.ts';
import { findCapcutFolder, writeDraft } from './capcut.ts';
import { fonts } from './fonts.ts';
import { markRepeats, toWords } from './repeats.ts';
import { createSounds, soundFile, SOUNDS } from './sfx.ts';
import { autoHighlight, buildCaptions, buildClips, highlightTimes, totalDuration } from './shared/timeline.ts';
import type { Project, Settings, Word } from './shared/types.ts';
import { loadModel, transcribe } from './transcribe.ts';

const ROOT = path.resolve(import.meta.dirname, '..');
const PROJECTS = path.join(ROOT, 'workspace/projects');
const EXPORTS = path.join(ROOT, 'exports');
const PORT = Number(process.env.PORT ?? 4173);
const VIDEO_TYPES = new Set(['.mp4', '.mov', '.m4v', '.mkv', '.webm', '.avi']);
const MIME: Record<string, string> = {
  '.html': 'text/html; charset=utf-8', '.css': 'text/css; charset=utf-8', '.ts': 'text/javascript; charset=utf-8',
  '.mp4': 'video/mp4', '.mov': 'video/mp4', '.m4v': 'video/mp4', '.wav': 'audio/wav',
};

interface Job { step: string; percent: number; error?: string; done?: boolean }
interface Stored extends Project { file: string; preview: string }

const jobs = new Map<string, Job>();
let queue: Promise<unknown> = Promise.resolve(); // una transcripción a la vez

class HttpError extends Error {
  status: number;
  constructor(status: number, message: string) { super(message); this.status = status; }
}

const projectDir = (id: string) => {
  if (!/^[0-9a-f-]{36}$/.test(id)) throw new HttpError(404, 'Proyecto no encontrado.');
  return path.join(PROJECTS, id);
};

async function loadProject(id: string): Promise<Stored> {
  const file = path.join(projectDir(id), 'project.json');
  if (!existsSync(file)) throw new HttpError(404, 'Ese proyecto ya no existe. Abre el video de nuevo.');
  const project: Stored = JSON.parse(await readFile(file, 'utf8'));
  return { ...project, file: path.join(projectDir(id), project.file), preview: path.join(projectDir(id), project.preview) };
}

// Guarda solo los nombres de archivo, para que la carpeta de la app se pueda mover.
const saveProject = (p: Stored) => writeFile(
  path.join(projectDir(p.id), 'project.json'),
  JSON.stringify({ ...p, file: path.basename(p.file), preview: path.basename(p.preview) }),
);

async function analyze(id: string, name: string, file: string, language: string, job: Job): Promise<void> {
  job.step = 'Leyendo el video';
  const { needsProxy, ...media } = await probe(file);
  if (!media.hasAudio) throw new Error('El video no tiene audio, así que no hay voz que analizar.');
  const pcm = await extractPcm(file);
  const speech = detectSpeech(pcm);

  let preview = file;
  if (needsProxy) {
    job.step = 'Preparando la vista previa';
    job.percent = 5;
    preview = path.join(projectDir(id), 'preview.mp4');
    await makeProxy(file, preview);
  }

  job.step = 'Cargando Whisper';
  job.percent = 10;
  await loadModel((p) => { job.step = `Descargando Whisper (solo la primera vez): ${p} %`; });

  job.step = 'Transcribiendo';
  const spans = transcriptionSpans(speech);
  const raw = await transcribe(pcm, spans, language, (done, total) => {
    job.percent = 15 + Math.round((done / total) * 83);
  });
  const words = toWords(raw, spans.map((s) => s.start));
  markRepeats(words);
  autoHighlight(words);
  await saveProject({ id, name, media, speech, words, peaks: waveform(pcm), file, preview });
  job.percent = 100;
  job.done = true;
}

async function upload(req: IncomingMessage, url: URL) {
  const original = path.basename(url.searchParams.get('name') ?? 'video.mp4');
  const ext = path.extname(original).toLowerCase();
  if (!VIDEO_TYPES.has(ext)) throw new HttpError(415, 'Formato no admitido. Usa MP4, MOV, MKV, WebM o AVI.');
  const language = url.searchParams.get('lang') ?? 'es';
  if (!['es', 'en', 'pt'].includes(language)) throw new HttpError(400, 'Idioma no admitido.');
  const id = randomUUID();
  const dir = projectDir(id);
  await mkdir(dir, { recursive: true });
  const file = path.join(dir, `source${ext}`);
  try {
    await pipe(req, createWriteStream(file));
  } catch (error) {
    await rm(dir, { recursive: true, force: true });
    throw error;
  }
  const job: Job = { step: 'En cola', percent: 0 };
  jobs.set(id, job);
  queue = queue
    .then(() => analyze(id, path.basename(original, path.extname(original)), file, language, job))
    .catch((error: Error) => {
      console.error(error);
      job.error = error.message.includes('Invalid data') ? 'El archivo está dañado o no es un video.' : error.message;
    });
  return { id };
}

async function readJson(req: IncomingMessage): Promise<any> {
  if (!req.headers['content-type']?.startsWith('application/json')) throw new HttpError(415, 'Se esperaba JSON.');
  const parts: Buffer[] = [];
  let size = 0;
  for await (const part of req) {
    size += part.length;
    if (size > 30e6) throw new HttpError(413, 'Petición demasiado grande.');
    parts.push(part);
  }
  return JSON.parse(Buffer.concat(parts).toString('utf8'));
}

async function exportProject(id: string, body: { words: Word[]; settings: Settings }) {
  const project = await loadProject(id);
  const { words, settings } = body;
  const { speech, media } = project;
  await saveProject({ ...project, words });
  const clips = buildClips(words, speech, media.duration, media.fps, settings.pace);
  if (!clips.length) throw new HttpError(400, 'No queda nada que exportar: restaura alguna frase.');
  const captions = buildCaptions(words, clips, settings.style);
  const sound = SOUNDS.find((s) => s.id === settings.sfx);
  const capcut = findCapcutFolder();
  const root = capcut ?? EXPORTS;
  await mkdir(root, { recursive: true });
  const folder = await writeDraft(root, {
    name: project.name, media, clips, captions, settings,
    soundTimes: sound ? highlightTimes(captions) : [],
    videoPath: project.file,
    soundPath: sound ? soundFile(sound.id) : null,
    soundDuration: sound?.seconds ?? 0,
    fontPath: fonts.find((f) => f.id === settings.style.font)?.file ?? null,
  });
  return { folder, name: path.basename(folder), inCapcut: capcut !== null, duration: totalDuration(clips) };
}

async function sendFile(req: IncomingMessage, res: ServerResponse, file: string) {
  const { size } = await stat(file).catch(() => { throw new HttpError(404, 'No encontrado.'); });
  const type = MIME[path.extname(file)] ?? 'application/octet-stream';
  const range = /^bytes=(\d*)-(\d*)$/.exec(req.headers.range ?? '');
  let start = 0;
  let end = size - 1;
  if (range && (range[1] || range[2])) {
    start = range[1] ? Number(range[1]) : Math.max(0, size - Number(range[2]));
    if (range[1] && range[2]) end = Math.min(end, Number(range[2]));
    if (start > end) { res.writeHead(416, { 'content-range': `bytes */${size}` }).end(); return; }
    res.writeHead(206, { 'content-type': type, 'accept-ranges': 'bytes', 'content-range': `bytes ${start}-${end}/${size}`, 'content-length': end - start + 1 });
  } else {
    res.writeHead(200, { 'content-type': type, 'accept-ranges': 'bytes', 'content-length': size, 'cache-control': 'no-cache' });
  }
  await pipe(createReadStream(file, { start, end }), res).catch(() => {}); // el navegador corta al buscar
}

/** El navegador recibe el TypeScript con los tipos quitados; no hay paso de compilación. */
async function sendScript(res: ServerResponse, file: string) {
  const source = await readFile(file, 'utf8').catch(() => { throw new HttpError(404, 'No encontrado.'); });
  res.writeHead(200, { 'content-type': MIME['.ts'], 'cache-control': 'no-cache' }).end(stripTypeScriptTypes(source));
}

async function handle(req: IncomingMessage, res: ServerResponse) {
  // Solo este equipo y esta misma página pueden usar la app.
  const allowed = [`localhost:${PORT}`, `127.0.0.1:${PORT}`];
  const { host, origin } = req.headers;
  if (!host || !allowed.includes(host) || (origin && !allowed.some((h) => origin === `http://${h}`))) {
    throw new HttpError(403, 'Acceso no permitido.');
  }
  const url = new URL(req.url ?? '/', `http://${host}`);
  const [, area, second, third] = url.pathname.split('/');
  const json = (data: unknown) => res.writeHead(200, { 'content-type': 'application/json' }).end(JSON.stringify(data));
  const route = `${req.method} ${area ?? ''}`;

  if (route === 'GET ') return sendFile(req, res, path.join(ROOT, 'src/web/index.html'));
  if (route === 'GET web' && second === 'style.css') return sendFile(req, res, path.join(ROOT, 'src/web/style.css'));
  if (route === 'GET web' && second === 'app.ts') return sendScript(res, path.join(ROOT, 'src/web/app.ts'));
  if (route === 'GET shared' && (second === 'timeline.ts' || second === 'types.ts')) return sendScript(res, path.join(ROOT, 'src/shared', second));
  if (route === 'GET sfx' && SOUNDS.some((s) => s.id === second)) return sendFile(req, res, soundFile(second!));
  if (route === 'GET status') {
    return json({
      capcut: findCapcutFolder() !== null, ffmpeg,
      fonts: fonts.map(({ file, ...f }) => f), sounds: SOUNDS.map(({ id, label }) => ({ id, label })),
    });
  }
  if (route === 'POST projects' && !second) return json(await upload(req, url));
  if (area === 'projects' && second) {
    if (req.method === 'GET' && third === 'job') {
      const job = jobs.get(second) ?? (await loadProject(second), { step: '', percent: 100, done: true });
      return json(job);
    }
    if (req.method === 'GET' && third === 'video') return sendFile(req, res, (await loadProject(second)).preview);
    if (req.method === 'GET' && !third) {
      const { file, preview, ...project } = await loadProject(second);
      return json(project);
    }
    if (req.method === 'PUT' && third === 'words') {
      const words = await readJson(req);
      await saveProject({ ...(await loadProject(second)), words });
      return json({ ok: true });
    }
    if (req.method === 'POST' && third === 'export') return json(await exportProject(second, await readJson(req)));
  }
  throw new HttpError(404, 'No encontrado.');
}

const ffmpeg = await promisify(execFile)('ffmpeg', ['-version']).then(() => true, () => false);
await mkdir(PROJECTS, { recursive: true });
await createSounds();

http.createServer((req, res) => {
  handle(req, res).catch((error: Error) => {
    const status = error instanceof HttpError ? error.status : 500;
    if (status === 500) console.error(error);
    if (res.headersSent) return res.destroy();
    res.writeHead(status, { 'content-type': 'application/json' }).end(JSON.stringify({ error: error.message }));
  });
}).listen(PORT, '127.0.0.1', () => {
  console.log(`RitmoCut listo en http://localhost:${PORT}`);
  if (!ffmpeg) console.log('Falta FFmpeg. Instálalo con: winget install Gyan.FFmpeg');
});
