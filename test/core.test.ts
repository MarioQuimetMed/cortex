import assert from 'node:assert/strict';
import { test } from 'node:test';
import { buildDraft } from '../src/capcut.ts';
import { detectSpeech, transcriptionSpans } from '../src/audio.ts';
import { markRepeats, toWords } from '../src/repeats.ts';
import { buildCaptions, buildClips, DEFAULT_SETTINGS, highlightTimes, toTimeline, totalDuration } from '../src/shared/timeline.ts';
import type { Interval } from '../src/shared/types.ts';

/** Cada frase ocupa 0,3 s por palabra y va seguida de 1 s de silencio. */
function script(...phrases: string[]) {
  const speech: Interval[] = [];
  let t = 1;
  const raw = phrases.flatMap((p) => {
    const start = t;
    const words = p.split(' ').map((text) => ({ text, start: t, end: (t += 0.3) }));
    speech.push({ start, end: t });
    t += 1;
    return words;
  });
  const words = toWords(raw, speech.map((s) => s.start));
  markRepeats(words);
  return { words, speech, duration: t, kept: words.filter((w) => !w.cut).map((w) => w.text).join(' ') };
}

test('conserva solo la última toma', () => {
  assert.equal(script('Hoy les voy a mos', 'Hoy les voy a mostrar', 'Hoy les voy a mostrar un truco').kept, 'Hoy les voy a mostrar un truco');
});
test('quita una toma partida en varias frases', () => {
  assert.equal(script('Hoy les voy a mostrar', 'cómo editar vid', 'Hoy les voy a mostrar cómo editar videos').kept, 'Hoy les voy a mostrar cómo editar videos');
});
test('quita solo el final si solo se repitió el final', () => {
  assert.equal(script('Hoy veremos cómo editar rápido', 'cómo editar rápido y bien').kept, 'Hoy veremos cómo editar rápido y bien');
});
test('quita tartamudeos dentro de una frase', () => {
  assert.equal(script('quiero que quiero que veas esto').kept, 'quiero que veas esto');
});
test('respeta los recursos retóricos y el énfasis', () => {
  for (const p of [['No es caro.', 'No es difícil.'], ['Es muy muy bueno'], ['Vas a ganar tiempo', 'Vas a ganar dinero']]) {
    assert.equal(script(...p).kept, p.join(' '));
  }
});

test('los clips quedan contiguos, en fotogramas exactos y sin lo cortado', () => {
  const { words, speech, duration } = script('uno dos tres cuatro', 'cinco seis siete', 'ocho nueve diez');
  for (const w of words) if (w.phrase === 1) w.cut = 'manual';
  for (const pace of ['off', 'soft', 'normal', 'aggressive'] as const) {
    const clips = buildClips(words, speech, duration, 30, pace);
    let at = 0;
    for (const c of clips) {
      assert.ok(Math.abs(c.at - at) < 1e-6);
      assert.ok(Math.abs(c.source.start * 30 - Math.round(c.source.start * 30)) < 1e-6);
      assert.ok(c.source.end <= speech[1]!.start || c.source.start >= speech[1]!.end, `${pace} conserva voz cortada`);
      at += c.source.end - c.source.start;
    }
    for (const i of [0, 2]) assert.ok(clips.some((c) => c.source.start <= speech[i]!.start && c.source.end >= speech[i]!.end), `${pace} recorta voz`);
  }
});
test('ritmos más agresivos dan montajes más cortos', () => {
  const { words, speech, duration } = script('uno dos', 'tres cuatro', 'cinco seis');
  const length = (p: 'off' | 'soft' | 'normal' | 'aggressive') => totalDuration(buildClips(words, speech, duration, 30, p));
  assert.ok(length('off') > length('soft') && length('soft') > length('normal') && length('normal') > length('aggressive'));
});
test('cortarlo todo deja el montaje vacío', () => {
  const { words, speech, duration } = script('uno dos', 'tres');
  for (const w of words) w.cut = 'manual';
  assert.equal(buildClips(words, speech, duration, 30, 'normal').length, 0);
});
test('traduce tiempos del original al montaje', () => {
  const clips = [{ source: { start: 1, end: 2 }, at: 0 }, { source: { start: 5, end: 6 }, at: 1 }];
  assert.equal(toTimeline(5.5, clips), 1.5);
  assert.equal(toTimeline(4.9, clips), 1);
});

test('detecta la voz en medio del silencio con ruido', () => {
  const pcm = new Float32Array(16000 * 4);
  for (let i = 0; i < pcm.length; i++) pcm[i] = Math.sin(i * 1.7) * 0.001 + (i > 16000 && i < 40000 ? Math.sin(i * 0.1) * 0.3 : 0);
  const [s, ...rest] = detectSpeech(pcm);
  assert.equal(rest.length, 0);
  assert.ok(Math.abs(s!.start - 1) < 0.05 && Math.abs(s!.end - 2.5) < 0.05);
  assert.deepEqual(detectSpeech(new Float32Array(32000)), []);
});
test('los tramos para Whisper no pasan de 28 s y cubren todo', () => {
  const spans = transcriptionSpans([{ start: 0, end: 70 }]);
  assert.equal(spans.length, 3);
  assert.equal(spans.at(-1)!.end, 70);
});

test('el proyecto de CapCut es coherente', () => {
  const { words, speech, duration } = script('Edita tus videos', 'con «énfasis» y rapidez 🎬 total');
  words[2]!.highlight = true;
  words[6]!.highlight = true;
  const clips = buildClips(words, speech, duration, 29.97, 'normal');
  const captions = buildCaptions(words, clips, DEFAULT_SETTINGS.style);
  const draft = buildDraft({
    name: 'x', media: { width: 1080, height: 1920, duration, fps: 29.97, hasAudio: true }, clips, captions,
    soundTimes: highlightTimes(captions), settings: DEFAULT_SETTINGS, videoPath: 'C:\\a\\v.mp4', soundPath: 'C:\\a\\pop.wav',
    soundDuration: 0.14, fontPath: null,
  });
  assert.deepEqual(draft.tracks.map((t) => t.type), ['video', 'text', 'audio']);
  const ids = new Set(Object.values(draft.materials).flat().map((m: any) => m.id));
  for (const track of draft.tracks) {
    let end = 0;
    for (const s of track.segments as any[]) {
      const { start, duration: d } = s.target_timerange;
      assert.ok(Number.isInteger(start) && Number.isInteger(d) && d > 0);
      assert.ok(start >= end, 'segmentos solapados');
      if (track.type === 'video') assert.equal(start, end, 'hueco en el video');
      end = start + d;
      assert.ok(end <= draft.duration);
      for (const ref of [s.material_id, ...s.extra_material_refs]) assert.ok(ids.has(ref));
    }
  }
  for (const text of draft.materials.texts as any[]) {
    const content = JSON.parse(text.content);
    assert.equal(content.styles[0].range[0], 0);
    assert.equal(content.styles.at(-1).range[1], content.text.length);
  }
  assert.equal((draft.materials.videos![0] as any).path, 'C:/a/v.mp4');
});
