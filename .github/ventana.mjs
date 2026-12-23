// Abre Cortex.exe y maneja su ventana como lo haría una persona.
import { spawn } from 'node:child_process';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';

export const shots = path.resolve('capturas');
export const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

/** `base` guarda los datos de esta ejecución. */
export async function open(files, base) {
  fs.mkdirSync(shots, { recursive: true });
  const app = spawn(path.resolve('Cortex.exe'), files, {
    stdio: 'ignore',
    env: { ...process.env, CORTEX_DATA: path.join(base, 'datos'), WEBVIEW2_USER_DATA_FOLDER: path.join(base, 'web'), WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: '--remote-debugging-port=9333' },
  });
  let page;
  for (let i = 0; i < 60 && !page; i++) {
    await sleep(500);
    page = await fetch('http://127.0.0.1:9333/json').then((r) => r.json()).then((l) => l.find((t) => t.type === 'page'), () => undefined);
  }
  if (!page) app.kill();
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
    for (let i = 0; i < 60; i++) {
      if (await js(`Boolean(${expression})`).catch(() => false)) return; // la ventana puede estar recargándose
      await sleep(500);
    }
    throw new Error(`No ocurrió: ${what}. En pantalla: ${await js('document.body.innerText')}`);
  };
  await until('la ventana termina de cargar', `window.__TAURI_INTERNALS__ && document.querySelector('.app')`);
  const shot = async (name) => {
    const { result } = await send('Page.captureScreenshot');
    fs.writeFileSync(path.join(shots, `${name}.png`), Buffer.from(result.data, 'base64'));
  };
  return { app, send, js, until, shot };
}
