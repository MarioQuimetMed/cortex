// Abre el Cortex.exe recién compilado con dos videos y comprueba la unión de principio a fin.
import { execFileSync, spawn } from 'node:child_process';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';

const base = path.join(process.env.RUNNER_TEMP, 'union');
const shots = path.resolve('capturas');
for (const d of [base, shots]) fs.mkdirSync(d, { recursive: true });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

// Audio mudo: así no hace falta descargar el modelo de voz.
const clip = (name, color, size, rate) => {
  const file = path.join(base, name);
  execFileSync('src-tauri/bin/ffmpeg.exe', ['-v', 'error', '-y', '-f', 'lavfi', '-i', `color=${color}:s=${size}:r=${rate}:d=2`,
    '-f', 'lavfi', '-i', 'anullsrc=r=44100:cl=mono', '-shortest', '-pix_fmt', 'yuv420p', file]);
  return file;
};
const files = [clip('toma 10.mp4', 'blue', '640x360', 30), clip('toma 2.mp4', 'red', '360x640', 25)];

const app = spawn(path.resolve('Cortex.exe'), files, {
  stdio: 'ignore',
  env: { ...process.env, CORTEX_DATA: path.join(base, 'datos'), WEBVIEW2_USER_DATA_FOLDER: path.join(base, 'web'), WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: '--remote-debugging-port=9333' },
});
let failure;
try {
  let page;
  for (let i = 0; i < 60 && !page; i++) {
    await sleep(500);
    page = await fetch('http://127.0.0.1:9333/json').then((r) => r.json()).then((l) => l.find((t) => t.type === 'page'), () => undefined);
  }
  assert(page, 'la ventana no abrió');
  const socket = new WebSocket(page.webSocketDebuggerUrl);
  await new Promise((ok, no) => { socket.onopen = ok; socket.onerror = no; });
  let id = 0;
  const waiting = new Map();
  socket.onmessage = (e) => { const m = JSON.parse(e.data); waiting.get(m.id)?.(m); waiting.delete(m.id); };
  const send = (method, params = {}) => new Promise((ok) => { waiting.set(++id, ok); socket.send(JSON.stringify({ id, method, params })); });
  const js = async (expression) => {
    const { result, error } = await send('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true });
    if (error) throw new Error(error.message);
    if (result.exceptionDetails) throw new Error(result.exceptionDetails.exception?.description ?? JSON.stringify(result.exceptionDetails.exception));
    return result.result.value;
  };
  const until = async (what, expression) => {
    for (let i = 0; i < 60; i++) { if (await js(`Boolean(${expression})`).catch(() => false)) return; // la ventana puede estar recargándose
      await sleep(500); }
    throw new Error(`No ocurrió: ${what}. En pantalla: ${await js('document.body.innerText')}`);
  };
  const shot = async (name) => {
    const { result } = await send('Page.captureScreenshot');
    fs.writeFileSync(path.join(shots, `${name}.png`), Buffer.from(result.data, 'base64'));
  };
  const names = () => js(`[...document.querySelectorAll('.join .name')].map((n) => n.textContent)`);

  await until('se ve la lista para unir', `document.querySelectorAll('.join li').length === 2`);
  assert.deepEqual(await names(), ['toma 2.mp4', 'toma 10.mp4'], 'orden natural por nombre');
  await shot('unir');
  await js(`document.querySelector('[aria-label="Bajar toma 2.mp4"]').click()`);
  await until('cambia el orden', `document.querySelector('.join .name').textContent === 'toma 10.mp4'`);

  const project = await js(`window.__TAURI_INTERNALS__.invoke('create_project', ${JSON.stringify({ paths: files, language: 'es', model: 'precise' })})`);
  assert.equal(project.name, 'toma 10 (+1)');
  assert.equal(project.folder, base);
  assert.deepEqual([project.media.width, project.media.height, project.media.fps, project.media.hasAudio, project.preview], [640, 360, 30, true, null]);
  assert(Math.abs(project.media.duration - 4) < 0.1, `dura ${project.media.duration}`);
  assert(!fs.existsSync(path.join(path.dirname(project.source), 'partes')), 'no quedan archivos temporales');

  await js('location.reload()');
  await sleep(1000);
  await until('aparece en Recientes', `document.querySelector('.recent:not(:disabled)')`);
  await shot('inicio');
  await js(`document.querySelector('.recent').click()`);
  await until('el video unido se reproduce', `document.querySelector('video')?.readyState >= 2 && Math.abs(document.querySelector('video').duration - 4) < 0.1`);
  await shot('editor');
  console.log('Unión correcta');
} catch (e) { failure = e; } finally { app.kill(); }
if (failure) { console.error(failure); process.exit(1); }
process.exit(0);
