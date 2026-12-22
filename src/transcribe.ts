import os from 'node:os';
import path from 'node:path';
import { env, pipeline } from '@huggingface/transformers';
import type { Interval, RawWord } from './shared/types.ts';

export const MODEL_ID = 'onnx-community/whisper-small_timestamped';
const SAMPLE_RATE = 16000;

// Ruta corta a propósito: ONNX Runtime no abre rutas de más de 260 caracteres en Windows.
env.cacheDir = process.env.RITMOCUT_MODELS ?? path.join(os.homedir(), '.ritmocut', 'models');

type Chunk = { text: string; timestamp: [number, number | null] };
type Recognizer = (audio: Float32Array, options: object) => Promise<{ chunks?: Chunk[] }>;

let recognizer: Promise<Recognizer> | undefined;

/** Carga Whisper una sola vez. La primera vez descarga ~250 MB a `~/.ritmocut/models`. */
export function loadModel(onProgress?: (percent: number) => void): Promise<Recognizer> {
  recognizer ??= (async () => {
    const files = new Map<string, { loaded: number; total: number }>();
    const pipe = await pipeline('automatic-speech-recognition', MODEL_ID, {
      dtype: { encoder_model: 'q8', decoder_model_merged: 'q8' },
      progress_callback: (info: any) => {
        if (info.status !== 'progress' || !info.total) return;
        files.set(info.file, { loaded: info.loaded, total: info.total });
        let loaded = 0, total = 0;
        for (const f of files.values()) { loaded += f.loaded; total += f.total; }
        if (total > 50e6) onProgress?.(Math.round((loaded / total) * 100));
      },
    });
    return pipe as unknown as Recognizer;
  })();
  // Si falla (p. ej. sin internet), permite reintentar.
  recognizer.catch(() => { recognizer = undefined; });
  return recognizer;
}

// Frases que Whisper inventa cuando escucha ruido o música sin voz.
const HALLUCINATIONS = [
  /amara\.org/i,
  /^\W*(muchas )?gracias por ver( el v[ií]deo)?\W*$/i,
  /^\W*subt[ií]tulos (realizados )?por/i,
  /^\W*(thanks|thank you) for watching\W*$/i,
  /^\W*[[(].*[\])]\W*$/,
];

/**
 * Transcribe cada tramo de voz por separado. Whisper tiende a omitir las frases
 * repetidas cuando las oye juntas, y aquí justamente necesitamos verlas todas.
 */
export async function transcribe(
  pcm: Float32Array,
  spans: Interval[],
  language: string,
  onProgress: (done: number, total: number, words: RawWord[]) => void,
): Promise<RawWord[]> {
  const run = await loadModel();
  const words: RawWord[] = [];
  for (const [i, span] of spans.entries()) {
    const from = Math.max(0, span.start - 0.15);
    const to = Math.min(pcm.length / SAMPLE_RATE, span.end + 0.2);
    const audio = pcm.slice(Math.floor(from * SAMPLE_RATE), Math.floor(to * SAMPLE_RATE));
    const result = await run(audio, { language, task: 'transcribe', return_timestamps: 'word' });
    const chunks = result.chunks ?? [];
    const text = chunks.map((c) => c.text).join('');
    if (!HALLUCINATIONS.some((re) => re.test(text.trim()))) {
      let cursor = span.start;
      for (const c of chunks) {
        const clean = c.text.trim();
        if (!clean) continue;
        const start = Math.min(span.end, Math.max(cursor, from + c.timestamp[0]));
        const end = Math.min(span.end, Math.max(start + 0.04, from + (c.timestamp[1] ?? to - from)));
        words.push({ text: clean, start, end: Math.max(start, end) });
        cursor = Math.max(start, end);
      }
    }
    onProgress(i + 1, spans.length, words);
  }
  return words;
}
