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
const video = path.join(base, 'voz.mkv');
execFileSync('src-tauri/bin/ffmpeg.exe', ['-v', 'error', '-y', '-f', 'lavfi', '-i', 'color=gray:s=360x640:r=30', '-i', wav, '-c:a', 'pcm_s16le', '-shortest', '-pix_fmt', 'yuv420p', video]);

process.env.CORTEX_WARP = '1'; // aquí no hay tarjeta gráfica: la limpieza máxima va con el Direct3D por software de Windows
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
  // Limpieza: la misma voz con mucho ruido debe volver a parecerse a la original, y en el mismo instante.
  const read = (file) => new Float32Array(new Uint8Array(execFileSync('src-tauri/bin/ffmpeg.exe', ['-v', 'error', '-i', file, '-af', 'aresample=48000,highpass=f=120,highpass=f=120', '-ac', '1', '-f', 'f32le', '-'], { maxBuffer: 1 << 28 })).buffer);
  const noisy = path.join(base, 'ruido.mkv');
  execFileSync('src-tauri/bin/ffmpeg.exe', ['-v', 'error', '-y', '-f', 'lavfi', '-i', 'color=gray:s=360x640:r=30', '-i', wav, '-f', 'lavfi', '-i', 'anoisesrc=c=pink:a=0.25:r=48000',
    '-filter_complex', '[1:a]aresample=48000[v];[v][2:a]amix=inputs=2:duration=first:normalize=0[a]', '-map', '0:v', '-map', '[a]', '-c:a', 'pcm_s16le', '-shortest', '-pix_fmt', 'yuv420p', noisy]);
  /** Decibelios entre la voz original y todo lo demás. No cuenta los graves: la voz de Windows trae un zumbido que la limpieza quita. */
  const quality = (file) => {
    const [clean, found] = [read(wav), read(file)];
    const n = Math.min(clean.length, found.length);
    let [same, own, all] = [0, 0, 0];
    for (let i = 0; i < n; i++) { same += clean[i] * found[i]; own += clean[i] ** 2; all += found[i] ** 2; }
    const voice = same ** 2 / own;
    return 10 * Math.log10(voice / (all - voice));
  };
  await call('create_project', { paths: [noisy], language: 'en', model: 'fast', names: '' });
  const { defaults } = await call('app_info', {});
  const cleaned = await call('prepare_voice', { settings: { ...defaults, denoise: 'strong' } });
  const [was, now] = [quality(noisy), quality(cleaned.replace(/mp4$/, 'wav'))];
  console.log(`voz con ruido: ${was.toFixed(1)} dB; limpia: ${now.toFixed(1)} dB`);
  // Esta voz es sintética y el ruido, mucho: con voces de verdad mejora entre 11 y 15 dB.
  assert(now > was + 4, 'la voz sale más limpia');
  await call('prepare_voice', { settings: { ...defaults, denoise: 'strong', clarity: true, level: true } });
  const project = await call('create_project', { paths: [video], language: 'auto', model: 'fast', names: 'CapCut' });
  console.log(project.language, text(project.words));
  const same = quality((await call('prepare_voice', { settings: { ...defaults, denoise: 'strong' } })).replace(/mp4$/, 'wav'));
  console.log(`voz que ya estaba limpia: ${same.toFixed(1)} dB`);
  assert(same > 18, 'si no hay ruido, la voz no cambia');
  assert.equal(project.language, 'en', 'reconoce el idioma');
  assert.match(text(project.words), /Today we are going to edit this video with CapCut\./);
  // Limpieza máxima: sin tarjeta tarda más de cien veces lo que dura, así que solo se prueba con un segundo.
  const short = path.join(base, 'corto.mkv');
  execFileSync('src-tauri/bin/ffmpeg.exe', ['-v', 'error', '-y', '-ss', '0.3', '-i', noisy, '-t', '1', '-c:v', 'libx264', '-pix_fmt', 'yuv420p', '-c:a', 'pcm_s16le', short]);
  console.log(await call('voice_card', {}));
  await call('create_project', { paths: [short], language: 'en', model: 'fast', names: '' });
  const max = { ...defaults, denoise: 'max' };
  const deep = await call('prepare_voice', { settings: max });
  const folder = path.dirname(deep);
  assert(fs.existsSync(path.join(folder, 'maxima1.wav')), 'la limpieza máxima se guarda aparte');
  const [before, after] = [read(short), read(deep.replace(/mp4$/, 'wav'))];
  const power = (s) => s.reduce((sum, v) => sum + v * v, 0) / s.length;
  console.log(`máxima: ${(10 * Math.log10(power(after) / power(before))).toFixed(1)} dB respecto al original`);
  assert(Math.abs(after.length - before.length) < 2000 && power(after) > 0 && power(after) < power(before), 'quita algo y no lo quita todo');
  const from = Date.now();
  await call('prepare_voice', { settings: { ...max, clarity: true, level: true } });
  assert(Date.now() - from < 10000, 'cambiar lo demás no repite la limpieza máxima');
  await call('create_project', { paths: [video], language: 'auto', model: 'fast', names: 'CapCut' });
  const words = await call('transcribe_again', { language: 'en', model: 'fast', names: 'Cap-Cut Pro' });
  console.log(text(words));
  assert.match(text(words), /very easy/);
  assert(words.every((w, i) => w.end > w.start && (!i || w.start >= words[i - 1].start)), 'los tiempos van en orden');
} catch (e) { failure = e; } finally { app.kill(); }
if (failure) { console.error(failure); process.exit(1); }
process.exit(0);
