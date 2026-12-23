// Transcribe una voz de verdad (la de Windows, en inglés): modelo, idioma automático y nombres. Descarga 574 MB, así que solo se pide a mano.
import { execFileSync } from 'node:child_process';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { open } from './ventana.mjs';

const base = path.join(process.env.RUNNER_TEMP, 'voz');
fs.mkdirSync(base, { recursive: true });
const wav = path.join(base, 'voz.wav');
const said = 'Hello friends. Today we are going to edit this video with cap cut. It is very easy and it is free.';
execFileSync('powershell', ['-NoProfile', '-Command', `Add-Type -AssemblyName System.Speech; $s = New-Object System.Speech.Synthesis.SpeechSynthesizer; $s.SetOutputToWaveFile('${wav}'); $s.Speak('${said}'); $s.Dispose()`]);
const video = path.join(base, 'voz.mp4');
execFileSync('src-tauri/bin/ffmpeg.exe', ['-v', 'error', '-y', '-f', 'lavfi', '-i', 'color=gray:s=360x640:r=30', '-i', wav, '-shortest', '-pix_fmt', 'yuv420p', video]);

const { app, js } = await open([], base);
let failure;
try {
  const call = async (name, args) => {
    const from = Date.now();
    const result = await js(`window.__TAURI_INTERNALS__.invoke('${name}', ${JSON.stringify(args)})`);
    console.log(name, `${Math.round((Date.now() - from) / 1000)} s`);
    return result;
  };
  const text = (words) => words.map((w) => w.text).join(' ');
  await call('download_model', { model: 'fast' });
  const project = await call('create_project', { paths: [video], language: 'auto', model: 'fast', names: 'CapCut' });
  console.log(project.language, text(project.words));
  assert.equal(project.language, 'en', 'reconoce el idioma');
  assert.match(text(project.words), /Today we are going to edit this video with CapCut\./);
  const words = await call('transcribe_again', { language: 'en', model: 'fast', names: 'Cap-Cut Pro' });
  console.log(text(words));
  assert.match(text(words), /very easy/);
  assert(words.every((w, i) => w.end > w.start && (!i || w.start >= words[i - 1].start)), 'los tiempos van en orden');
} catch (e) { failure = e; } finally { app.kill(); }
if (failure) { console.error(failure); process.exit(1); }
process.exit(0);
