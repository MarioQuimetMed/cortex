// Abre el Cortex.exe recién compilado con dos videos y comprueba la unión de principio a fin.
import { execFileSync, spawnSync } from 'node:child_process';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { open, shots, sleep } from './ventana.mjs';

const base = path.join(process.env.RUNNER_TEMP, 'union');
fs.mkdirSync(base, { recursive: true });

// Audio mudo: así no hace falta descargar el modelo de voz.
const clip = (name, color, size, rate) => {
  const file = path.join(base, name);
  execFileSync('src-tauri/bin/ffmpeg.exe', ['-v', 'error', '-y', '-f', 'lavfi', '-i', `color=${color}:s=${size}:r=${rate}:d=2`,
    '-f', 'lavfi', '-i', 'anullsrc=r=44100:cl=mono', '-shortest', '-pix_fmt', 'yuv420p', file]);
  return file;
};
const files = [clip('toma 10.mp4', 'blue', '640x360', 30), clip('toma 2.mp4', 'red', '360x640', 25)];

const { app, js, until, shot, send } = await open(files, base);
let failure;
try {
  const names = () => js(`[...document.querySelectorAll('.join .name')].map((n) => n.textContent)`);

  await until('se ve la lista para unir', `document.querySelectorAll('.join li').length === 2`);
  assert.deepEqual(await names(), ['toma 2.mp4', 'toma 10.mp4'], 'orden natural por nombre');
  await shot('unir');
  await js(`document.querySelector('[aria-label="Bajar toma 2.mp4"]').click()`);
  await until('cambia el orden', `document.querySelector('.join .name').textContent === 'toma 10.mp4'`);

  const project = await js(`window.__TAURI_INTERNALS__.invoke('create_project', ${JSON.stringify({ paths: files, language: 'es', model: 'precise', names: 'CapCut, Cortex' })})`);
  assert.equal(project.name, 'toma 10 (+1)');
  assert.equal(project.folder, base);
  assert.deepEqual([project.media.width, project.media.height, project.media.fps, project.media.hasAudio, project.preview], [640, 360, 30, true, null]);
  assert(Math.abs(project.media.duration - 4) < 0.1, `dura ${project.media.duration}`);
  assert(!fs.existsSync(path.join(path.dirname(project.source), 'partes')), 'no quedan archivos temporales');

  assert.deepEqual(project.edits.map((s) => [Math.round(s.start), Math.round(s.end), +s.area[0].toFixed(3), s.area[1]]), [[0, 2, 1, 1], [2, 4, 0.316, 1]], 'una sección por video');

  // El video de prueba no tiene voz: se escribe un guion para ver los subtítulos.
  const saved = path.join(path.dirname(project.source), 'project.json');
  const written = JSON.parse(fs.readFileSync(saved, 'utf8'));
  const said = [['Esta', 0.2], ['es', 0.4], ['la', 0.6], ['manera', 0.8, true], ['más', 1.2], ['rápida', 1.5], ['de', 2.2], ['editar', 2.4, true], ['en', 2.9], ['CapCut', 3.2]];
  written.words = said.map(([text, start, highlight = false], id) => ({ id, phrase: id < 2 ? 0 : id < 6 ? 1 : 2, text, start, end: said[id + 1]?.[1] ?? 3.7, cut: null, highlight }));
  fs.writeFileSync(saved, JSON.stringify(written));

  await js('location.reload()');
  await sleep(1000);
  await until('aparece en Recientes', `document.querySelector('.recent:not(:disabled)')`);
  await shot('inicio');
  await js(`document.querySelector('.recent').click()`);
  await until('el video unido se reproduce', `document.querySelector('video')?.readyState >= 2 && Math.abs(document.querySelector('video').duration - 4) < 0.1`);
  const click = async (selector, x, y, modifiers = 0, to = x) => {
    const r = await js(`(() => { const r = document.querySelector('${selector}').getBoundingClientRect(); return { x: r.x, y: r.y, width: r.width }; })()`);
    const at = (f) => ({ x: r.x + r.width * f, y: r.y + y, button: 'left', buttons: 1, clickCount: 1, modifiers });
    await send('Input.dispatchMouseEvent', { type: 'mousePressed', ...at(x) });
    if (to !== x) for (const part of [0.5, 1]) await send('Input.dispatchMouseEvent', { type: 'mouseMoved', ...at(x + (to - x) * part) });
    await send('Input.dispatchMouseEvent', { type: 'mouseReleased', ...at(to) });
    await sleep(400);
  };
  const press = (label) => js(`[...document.querySelectorAll('button')].find((b) => (b.getAttribute('aria-label') ?? b.textContent) === ${JSON.stringify(label)}).click()`);
  const edits = async () => { await sleep(1200); return JSON.parse(fs.readFileSync(saved, 'utf8')).edits.map((s) => [+s.start.toFixed(1), +s.end.toFixed(1), s.turn, s.removed]); };
  const HEAD = 30, BODY = 80; // alturas dentro de la línea de tiempo: nombres de las secciones y onda

  await shot('paso-1');
  await press('2 Estilo');
  await press('Neón');
  await sleep(300);
  await click('.timeline', 0.23, BODY);
  assert.equal(await js(`document.querySelectorAll('.caption span').length`), 4, 'el subtítulo se ve palabra a palabra');
  await shot('neon-entrando');
  await click('.timeline', 0.45, BODY);
  await shot('neon');

  // Gira el segundo video, lo pone primero y quita un trozo del otro.
  await click('.timeline', 0.7, HEAD);
  if (await js(`!document.querySelector('.sections [aria-label="Mover antes"]')`)) await click('.timeline', 0.7, HEAD);
  await press('Girar a la derecha');
  await press('Mover antes');
  assert.deepEqual(await edits(), [[2, 4, 90, false], [0, 2, 0, false]]);
  await click('.timeline', 0.2, BODY);
  assert.match(await js(`document.querySelector('video').style.transform`), /rotate\(90deg\)/);
  await shot('girado');
  await click('.timeline', 0.875, BODY, 0, 0.995);
  assert.equal(await js(`document.querySelector('.track .act').textContent`), 'Quitar', 'la acción aparece junto a lo elegido');
  await shot('elegido');
  await js(`document.querySelector('.track .act').click()`);
  const final = await edits();
  assert.equal(final.length, 3);
  assert.equal(final[2][3], true, 'el trozo quitado');
  const { width, height } = await js(`(({ width, height }) => ({ width, height }))(document.querySelector('.stage').getBoundingClientRect())`);
  assert(width > height, 'quitar un trozo no cambia el formato');
  await shot('secciones');

  // Se reproduce entero en el orden nuevo y se detiene solo.
  await click('.timeline', 0.005, BODY);
  await press('Reproducir');
  await sleep(1000);
  assert(await js(`document.querySelector('video').currentTime > 2`), 'empieza por el segundo video');
  await until('termina en el primero', `document.querySelector('video').paused && document.querySelector('video').currentTime < 2`);

  const doc = JSON.parse(fs.readFileSync(saved, 'utf8'));
  const output = path.join(base, 'salida.mp4');
  await js(`window.__TAURI_INTERNALS__.invoke('export_mp4', ${JSON.stringify({ doc, output })})`);
  execFileSync('src-tauri/bin/ffmpeg.exe', ['-v', 'error', '-y', '-i', output, '-vf', 'fps=10,scale=320:-2,tile=6x6', '-frames:v', '1', path.join(shots, 'exportado.png')]);

  // Los gestos de quien edita por primera vez, sobre el video sin dividir.
  const texts = () => js(`[...document.querySelectorAll('.word')].map((w) => (w.classList.contains('cut') ? '-' : '') + w.textContent)`);
  const key = async (key, code = key) => { for (const type of ['keyDown', 'keyUp']) await send('Input.dispatchKeyEvent', { type, key, code, windowsVirtualKeyCode: { Enter: 13, Delete: 46, Escape: 27 }[key] ?? key.toUpperCase().charCodeAt(0), ...(type === 'keyDown' && key.length === 1 ? { text: key } : {}) }); await sleep(300); };
  const word = async (i, count = 1, to = i) => {
    const box = (n) => js(`(() => { const r = document.querySelector('[data-i="${n}"]').getBoundingClientRect(); return { x: r.x + r.width / 2, y: r.y + r.height / 2 }; })()`);
    const [a, b] = [await box(i), await box(to)];
    for (let n = 1; n <= count; n++) {
      await send('Input.dispatchMouseEvent', { type: 'mousePressed', ...a, button: 'left', buttons: 1, clickCount: n });
      if (to !== i) await send('Input.dispatchMouseEvent', { type: 'mouseMoved', ...b, button: 'left', buttons: 1 });
      await send('Input.dispatchMouseEvent', { type: 'mouseReleased', ...b, button: 'left', buttons: 0, clickCount: n });
    }
    await sleep(300);
  };
  const menu = (label) => js(`[...document.querySelectorAll('.words .act button')].find((b) => (b.getAttribute('aria-label') ?? b.textContent) === ${JSON.stringify(label)}).click()`);

  await press('Restablecer');
  assert.deepEqual(await edits(), [[0, 2, 0, false], [2, 4, 0, false]], 'cada video conserva su ajuste');
  await key('Escape');

  // Dividir y quitar: se va el trozo corto, no el resto del video.
  await click('.timeline', 0.1, 10);
  await press('Dividir');
  await shot('dividido');
  await press('Quitar');
  assert.deepEqual((await edits()).map((s) => s[3]), [true, false, false], 'dividir y quitar');
  assert.deepEqual((await texts()).slice(0, 3), ['-Esta', 'es', 'la']);

  // La palabra que se fue con el ruido se recupera desde el guion.
  await word(0);
  await menu('Recuperar');
  assert.equal((await texts())[0], 'Esta', 'recuperar una palabra quitada con su parte');

  // Un clic no corta; el menú ofrece qué hacer.
  await word(3);
  assert(!(await texts()).some((t) => t.startsWith('-')), 'un clic no quita nada');
  await shot('menu');
  await menu('Añadir palabra antes');
  await send('Input.insertText', { text: 'mejor' });
  await key('Enter');
  assert.deepEqual((await texts()).slice(2, 5), ['la', 'mejor', 'manera']);
  await word(0, 2);
  await send('Input.insertText', { text: 'Hola, esta' });
  await key('Enter');
  assert.deepEqual((await texts()).slice(0, 4), ['Hola,', 'esta', 'es', 'la'], 'corregir con doble clic y añadir a la vez');

  // Arrastrar sobre palabras y Supr.
  await word(1, 1, 2);
  assert.equal(await js(`document.querySelectorAll('.word.selected').length`), 2);
  await key('Delete');
  assert.deepEqual((await texts()).slice(0, 4), ['Hola,', '-esta', '-es', 'la'], 'quitar palabras');
  await sleep(1000);
  const { words } = JSON.parse(fs.readFileSync(saved, 'utf8'));
  assert.equal(new Set(words.map((w) => w.id)).size, 12, 'cada palabra con su número');
  assert(words.every((w, i) => w.end > w.start && (!i || w.start >= words[i - 1].start)), 'los tiempos siguen en orden');
  // El botón de cada frase, después de haber cambiado otras cosas.
  const last = `[...document.querySelectorAll('.phrase .toggle')].at(-1).click()`;
  await js(last);
  await sleep(300);
  assert((await texts()).slice(-4).every((t) => t.startsWith('-')), 'quitar la frase');
  assert.equal((await texts())[1], '-esta', 'lo demás sigue igual');
  await js(last);
  await sleep(300);
  assert(!(await texts()).slice(-4).some((t) => t.startsWith('-')), 'recuperar la frase');
  await press('Quitar');
  assert.match(await js(`document.querySelector('.notice').textContent`), /Primero elige/);

  // Cada estilo, tal como se exporta.
  for (const label of ['Fuego', 'Viral', 'Editorial', 'Rebote', 'Karaoke', 'Impacto', 'Limpio']) {
    await press(label);
    await sleep(1200);
    const { settings } = JSON.parse(fs.readFileSync(saved, 'utf8'));
    await js(`window.__TAURI_INTERNALS__.invoke('export_mp4', ${JSON.stringify({ doc: { words: doc.words, settings, edits: [] }, output })})`);
    execFileSync('src-tauri/bin/ffmpeg.exe', ['-v', 'error', '-y', '-ss', '0.6', '-i', output, '-vf', 'fps=15,scale=320:-2,tile=6x3', '-frames:v', '1', path.join(shots, `estilo-${label}.png`)]);
  }
  await shot('editor');

  // Los tres pasos, con un guion que tiene de todo: una toma repetida, una muletilla y silencios.
  const again = JSON.parse(fs.readFileSync(saved, 'utf8'));
  const talk = [[0, 'Hoy', 0.3, 'repeat'], [0, 'les', 0.4, 'repeat'], [0, 'muestro', 0.5, 'repeat'], [1, 'Hoy', 1.6], [1, 'les', 1.7], [1, 'muestro', 1.8, null, true], [1, 'eh,', 2.1, 'filler'], [1, 'algo', 2.3], [2, 'Listo', 3.3, null, true]];
  again.words = talk.map(([phrase, text, start, cut = null, highlight = false], id) => ({ id, phrase, text, start, cut, highlight, end: Math.min(start + 0.3, talk[id + 1]?.[2] ?? 9) }));
  Object.assign(again, { speech: [{ start: 0.3, end: 0.8 }, { start: 1.6, end: 2.6 }, { start: 3.3, end: 3.6 }], edits: [] });
  await sleep(1000); // lo último que se editó ya está guardado
  await press('Inicio');
  fs.writeFileSync(saved, JSON.stringify(again));
  await until('vuelve al inicio', `document.querySelector('.recent:not(:disabled)')`);
  await js(`document.querySelector('.recent').click()`);
  await until('se abre en el paso 1', `document.querySelector('[role=tab][aria-selected=true]')?.textContent === '1 Cortes' && document.querySelectorAll('.takes').length === 1`);
  const state = async () => { await sleep(1200); return JSON.parse(fs.readFileSync(saved, 'utf8')); };
  const montage = async () => js(`window.__TAURI_INTERNALS__.invoke('compute', ${JSON.stringify({ doc: await state() })})`);
  await js(`document.querySelectorAll('.settings details').forEach((d) => { d.open = true; })`);
  await js(`[...document.querySelectorAll('.settings button')].find((b) => b.textContent === 'Voz de estudio').click()`);
  await until('la vista previa suena limpia', `/voz2-strong-true-true/.test(decodeURIComponent(document.querySelector('video').src)) && document.querySelector('video').readyState >= 2`);
  await shot('revisar');
  await js(`[...document.querySelectorAll('.settings button')].find((b) => b.textContent === 'Voz de estudio').scrollIntoView({ block: 'center' })`);
  await shot('voz');
  console.log('tarjeta para la limpieza máxima:', await js(`window.__TAURI_INTERNALS__.invoke('voice_card')`));
  await until('sin tarjeta gráfica no se ofrece la limpieza máxima', `document.querySelector('input[name=denoise][value=max]').disabled`);
  const first = await montage();
  const boxes = `[...document.querySelectorAll('.settings details .cuts input[type=checkbox]')]`;
  assert.equal(first.silences.length, await js(`document.querySelector('.settings details').querySelectorAll('li').length`), 'cada silencio en su fila');
  await js(`${boxes}[1].click()`);
  const second = await montage();
  assert.deepEqual(second.silences.map((s) => s.kept), first.silences.map((_, i) => i === 1), 'dejar un silencio');
  assert(second.duration > first.duration + 0.2);
  await js(`document.querySelectorAll('.takes input')[0].click()`);
  assert.deepEqual((await state()).words.map((w) => w.cut).slice(0, 8), [null, null, null, 'repeat', 'repeat', 'repeat', 'filler', 'repeat'], 'elegir la primera toma');
  await js(`document.querySelectorAll('.takes input')[2].click()`);
  assert.deepEqual((await state()).words.map((w) => w.cut).filter(Boolean), ['filler'], 'dejar todas las tomas');
  await press('Cortar repetidas');
  assert.deepEqual((await state()).words.map((w) => w.cut).slice(0, 4), ['repeat', 'repeat', 'repeat', null]);
  // Se oye un trozo cortado y el video vuelve a donde estaba.
  const now = () => js(`document.querySelector('video').currentTime`);
  const from = await now();
  await press('Escuchar la toma 1');
  await sleep(300);
  assert(await now() < 1, 'suena lo cortado');
  await until('para solo', `document.querySelector('video').paused`);
  assert(Math.abs(await now() - from) < 0.1, 'vuelve a su sitio');

  await press('Siguiente: Estilo');
  await press('Fuego');
  await js(`(() => { const i = document.querySelector('.settings form input'); Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(i, 'Mi marca'); i.dispatchEvent(new Event('input', { bubbles: true })); })()`);
  await press('Guardar');
  assert(await js(`[...document.querySelectorAll('.own button')].some((b) => b.textContent.endsWith('Mi marca') && b.ariaPressed === 'true')`), 'guarda un estilo propio');
  await press('Subtítulo siguiente');
  await until('hay un subtítulo', `document.querySelector('.caption span')`);
  await shot('paso-2');

  // Una fuente que no está instalada: Consolas con otro nombre. Llega como si se soltara su archivo en la ventana.
  const drop = (...paths) => js(`window.__TAURI_INTERNALS__.invoke('plugin:event|emit', ${JSON.stringify({ event: 'open-files', payload: paths })})`);
  const utf16 = (t) => Buffer.from(t, 'utf16le').swap16();
  const letters = fs.readFileSync('C:/Windows/Fonts/consola.ttf');
  for (let at; (at = letters.indexOf(utf16('Consolas'))) >= 0;) utf16('Cortexxx').copy(letters, at);
  fs.writeFileSync(path.join(base, 'mi fuente.ttf'), letters);
  const damaged = path.join(base, 'rota.ttf');
  fs.writeFileSync(damaged, 'no soy una fuente');
  await drop(damaged);
  await until('avisa de la fuente dañada', `/rota\\.ttf está dañado/.test(document.querySelector('.notice')?.textContent)`);
  await drop(path.join(base, 'mi fuente.ttf'));
  await until('fuente importada', `/Cortexxx/.test(document.querySelector('.notice')?.textContent)`);
  await js(`document.querySelectorAll('.settings details').forEach((d) => { d.open = true; })`);
  await js(`document.querySelector('#font').click()`);
  await until('lista de fuentes', `document.querySelectorAll('.faces .line').length > 20`);
  await sleep(700);
  await shot('fuentes');
  await js(`document.querySelector('.fonts input').focus()`);
  await send('Input.insertText', { text: 'cortexx' });
  await until('encuentra la importada', `document.querySelectorAll('.faces .line').length === 1`);
  await press('Favorita: Cortexxx');
  assert.equal(await js(`document.querySelector('.faces h3').textContent`), 'Favoritas');
  await press('Cortexxx');
  assert.equal((await state()).settings.style.font, 'Cortexxx');
  await until('la vista previa usa su archivo', `[...document.fonts].some((f) => /mi fuente|Cortexxx/.test(f.family) && f.status === 'loaded' && document.querySelector('.caption span').style.fontFamily.includes(f.family.replaceAll('"', '')))`);
  await js(`document.querySelector('#font').click()`);
  await until('la favorita va primero', `document.querySelector('.faces .line').dataset.font === 'Cortexxx'`);
  await shot('fuente-propia');
  await js(`document.querySelector('#font').click()`);
  // El MP4 dibuja la importada igual que la original, y no otra de repuesto.
  const drawn = async (font) => {
    const doc = await state();
    Object.assign(doc.settings.style, { font, highlightFont: '' });
    await js(`window.__TAURI_INTERNALS__.invoke('export_mp4', ${JSON.stringify({ doc, output })})`);
    return String(execFileSync('src-tauri/bin/ffmpeg.exe', ['-v', 'error', '-i', output, '-an', '-f', 'md5', '-']));
  };
  const [mine, real, other] = [await drawn('Cortexxx'), await drawn('Consolas'), await drawn('arial')];
  assert.equal(mine, real, 'la fuente importada sale en el MP4');
  assert.notEqual(mine, other);

  // Colores favoritos.
  await press('Texto');
  await until('se abre la paleta', `document.querySelector('.palette .swatches')`);
  const write = async (selector, text) => { await js(`(() => { const i = document.querySelector('${selector}'); i.focus(); i.select(); })()`); await send('Input.insertText', { text }); await key('Enter'); };
  await write('.palette input[type=text]', '12ab9F');
  assert.equal((await state()).settings.style.color, '#12ab9f');
  await press('Guardar en favoritos');
  await shot('colores');
  await press('Usar #ffffff');
  assert.equal((await state()).settings.style.color, '#ffffff');
  await press('Texto');
  await press('Borde');
  await press('Usar #12ab9f');
  assert.equal((await state()).settings.style.strokeColor, '#12ab9f', 'el favorito sirve para cualquier color');
  await press('Borde');
  await press('Fuego');

  // Un sonido propio, con un segundo de silencio delante, para lo destacado y para una palabra suelta.
  const sound = path.join(base, 'Mi golpe.mp3');
  execFileSync('src-tauri/bin/ffmpeg.exe', ['-v', 'error', '-y', '-f', 'lavfi', '-i', 'sine=300:d=0.4', '-af', 'adelay=1000', sound]);
  await drop(sound);
  await until('sonido importado', `/Sonido añadido/.test(document.querySelector('.notice')?.textContent)`);
  await press('Ninguno');
  await js(`[...document.querySelectorAll('.sounds label')].find((l) => l.textContent === 'Mi golpe').querySelector('input').click()`);
  assert.deepEqual((await state()).settings.sounds, ['propio:Mi golpe']);
  assert((await montage()).sounds.length > 0 && (await montage()).sounds.every((s) => s.id === 'propio:Mi golpe'));
  await word(3);
  await js(`(() => { const s = document.querySelector('.words .act select'); Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, 'value').set.call(s, 'whoosh'); s.dispatchEvent(new Event('change', { bubbles: true })); })()`);
  assert.equal((await state()).words[3].sound, 'whoosh');
  assert(await js(`document.querySelector('.word.tone').getBoundingClientRect().height < 40`), 'la nota no cambia el tamaño de la palabra');
  assert.equal((await montage()).sounds[0].id, 'whoosh', 'la palabra elegida suena con el suyo');
  await js(`document.querySelector('ul.sounds').scrollIntoView({ block: 'center' })`);
  await shot('sonidos');
  await key('Escape');
  await press('Todos');
  assert.equal(new Set((await state()).settings.sounds).size, 13);
  await press('Quitar Mi golpe');
  await sleep(400);
  assert.equal((await montage()).sounds.some((s) => s.id.startsWith('propio')), false, 'un sonido quitado deja de sonar');
  await press('Subtítulo siguiente');
  await until('sigue habiendo un subtítulo', `document.querySelector('.caption span')`);

  const before = (await state()).settings.style;
  const grip = await js(`(() => { const r = document.querySelector('.caption span').getBoundingClientRect(); return { x: r.x + r.width / 2, y: r.y + r.height / 2 }; })()`);
  const mouse = (type, x, y, buttons = 1) => send('Input.dispatchMouseEvent', { type, x, y, button: 'left', buttons, clickCount: 1 });
  await mouse('mousePressed', grip.x, grip.y);
  for (const n of [1, 2, 3]) await mouse('mouseMoved', grip.x + n, grip.y - n * 15);
  await mouse('mouseReleased', grip.x + 3, grip.y - 45, 0);
  const placed = (await state()).settings.style;
  assert(placed.positionY > before.positionY + 0.1 && placed.positionX === 0, `subtítulo arrastrado: ${before.positionY} → ${placed.positionY}`);
  assert(await js(`document.querySelector('video').paused`), 'arrastrar no reproduce');

  await press('Siguiente: Exportar');
  await press('Vertical');
  const vertical = await montage();
  assert(vertical.canvas[1] > vertical.canvas[0], 'forma vertical');
  assert.equal(new Set(vertical.sounds.map((s) => s.id)).size, vertical.sounds.length, 'los sonidos se turnan');
  await shot('paso-3');
  await js(`(() => { const i = document.querySelector('#name'); i.focus(); i.select(); })()`);
  await send('Input.insertText', { text: 'Mi video: final' });
  await key('Enter');
  assert.equal((await state()).name, 'Mi video final');
  const text = path.join(base, 'salida.srt');
  await js(`window.__TAURI_INTERNALS__.invoke('export_srt', ${JSON.stringify({ doc: await state(), output: text })})`);
  assert.match(fs.readFileSync(text, 'utf8'), /^1\r\n00:00:0\d,\d{3} --> 00:00:0\d,\d{3}\r\n\S/);
  await js(`window.__TAURI_INTERNALS__.invoke('export_mp4', ${JSON.stringify({ doc: await state(), output })})`);
  execFileSync('src-tauri/bin/ffmpeg.exe', ['-v', 'error', '-y', '-i', output, '-vf', 'fps=8,scale=200:-2,tile=8x2', '-frames:v', '1', path.join(shots, 'vertical.png')]);
  const about = String(spawnSync('src-tauri/bin/ffmpeg.exe', ['-hide_banner', '-i', output]).stderr);
  assert(/Video:/.test(about) && !/SAR (?!1:1 )/.test(about), `puntos cuadrados: ${about}`);

  await send('Emulation.setDeviceMetricsOverride', { width: 1440, height: 860, deviceScaleFactor: 1, mobile: false });
  await sleep(600);
  await shot('grande');
  // En una ventana estrecha los ajustes van debajo del video.
  await send('Emulation.setDeviceMetricsOverride', { width: 960, height: 640, deviceScaleFactor: 1, mobile: false });
  await sleep(600);
  await shot('estrecha');
  console.log('Unión, secciones y subtítulos correctos');
} catch (e) { failure = e; } finally { app.kill(); }
if (failure) { console.error(failure); process.exit(1); }
process.exit(0);
