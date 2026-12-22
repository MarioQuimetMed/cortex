import { execFile, spawn } from 'node:child_process';
import { promisify } from 'node:util';
import type { Interval, MediaInfo } from './shared/types.ts';

const run = promisify(execFile);
export const SAMPLE_RATE = 16000;
const HOP = 160; // 10 ms

export interface Probe extends MediaInfo { needsProxy: boolean }

const rate = (value: string | undefined) => {
  const [n, d] = (value ?? '0/1').split('/').map(Number);
  return d ? n! / d : 0;
};

export async function probe(file: string): Promise<Probe> {
  const { stdout } = await run('ffprobe', [
    '-v', 'error', '-show_streams', '-show_format', '-of', 'json', file,
  ], { maxBuffer: 16e6 });
  const data = JSON.parse(stdout);
  const video = data.streams.find((s: any) => s.codec_type === 'video' && !s.disposition?.attached_pic);
  if (!video) throw new Error('El archivo no contiene video.');
  const rotation = Number(video.side_data_list?.find((s: any) => s.rotation !== undefined)?.rotation ?? 0);
  const sideways = Math.abs(rotation) % 180 === 90;
  const fps = rate(video.avg_frame_rate) || rate(video.r_frame_rate) || 30;
  return {
    width: sideways ? video.height : video.width,
    height: sideways ? video.width : video.height,
    duration: Math.min(Number(video.duration ?? Infinity), Number(data.format.duration)),
    fps: Math.min(120, fps),
    hasAudio: data.streams.some((s: any) => s.codec_type === 'audio'),
    needsProxy: video.codec_name !== 'h264' || !/^yuvj?420p$/.test(video.pix_fmt)
      || !/mp4|mov/.test(data.format.format_name),
  };
}

/** Audio mono a 16 kHz, alineado con el inicio del video. */
export function extractPcm(file: string): Promise<Float32Array> {
  return new Promise((resolve, reject) => {
    const ff = spawn('ffmpeg', [
      '-v', 'error', '-nostdin', '-i', file, '-map', '0:a:0', '-ac', '1', '-ar', String(SAMPLE_RATE),
      '-af', 'aresample=async=1:first_pts=0,highpass=f=80', '-f', 'f32le', 'pipe:1',
    ], { stdio: ['ignore', 'pipe', 'pipe'] });
    const parts: Buffer[] = [];
    let errors = '';
    ff.stdout.on('data', (b: Buffer) => parts.push(b));
    ff.stderr.on('data', (b) => { errors += b; });
    ff.on('error', reject);
    ff.on('close', (code) => {
      if (code !== 0) return reject(new Error(`No se pudo leer el audio: ${errors.trim()}`));
      const bytes = new Uint8Array(Buffer.concat(parts));
      resolve(new Float32Array(bytes.buffer, 0, Math.floor(bytes.length / 4)));
    });
  });
}

/** Copia ligera para los formatos que el navegador no reproduce (HEVC, 10 bits, MKV…). */
export async function makeProxy(file: string, output: string): Promise<void> {
  await run('ffmpeg', [
    '-v', 'error', '-nostdin', '-y', '-i', file, '-map', '0:v:0', '-map', '0:a:0?',
    '-vf', "scale='if(gt(iw,ih),-2,min(720,iw))':'if(gt(iw,ih),min(720,ih),-2)',format=yuv420p",
    '-c:v', 'libx264', '-preset', 'veryfast', '-crf', '26', '-g', '15', '-c:a', 'aac',
    '-movflags', '+faststart', output,
  ], { maxBuffer: 16e6 });
}

/** Detecta voz por energía, con un umbral que se adapta al ruido de fondo de cada grabación. */
export function detectSpeech(pcm: Float32Array): Interval[] {
  const frames = Math.floor(pcm.length / HOP);
  if (!frames) return [];
  const level = new Float32Array(frames);
  for (let f = 0; f < frames; f++) {
    let sum = 0;
    const from = Math.max(0, f * HOP - HOP / 2);
    const to = Math.min(pcm.length, from + HOP * 2);
    for (let i = from; i < to; i++) sum += pcm[i]! * pcm[i]!;
    level[f] = Math.max(-80, 10 * Math.log10(sum / (to - from) + 1e-10));
  }
  const sorted = level.slice().sort();
  const floor = sorted[Math.floor(frames * 0.1)]!;
  const loud = sorted[Math.floor(frames * 0.95)]!;
  if (loud < -55) return [];                      // pista muda
  if (loud - floor < 8) return [{ start: 0, end: pcm.length / SAMPLE_RATE }]; // sin pausas distinguibles
  const threshold = Math.max(floor + 5, Math.min(floor + (loud - floor) * 0.4, loud - 12), loud - 38);

  const intervals: Interval[] = [];
  for (let f = 0; f < frames; f++) {
    if (level[f]! < threshold) continue;
    const start = (f * HOP) / SAMPLE_RATE;
    const end = start + HOP / SAMPLE_RATE;
    const last = intervals.at(-1);
    if (last && start - last.end < 0.12) last.end = end;
    else intervals.push({ start, end });
  }
  return intervals.filter((i) => i.end - i.start >= 0.08); // descarta clics
}

/** Une la voz en tramos aptos para Whisper: se separan en cada pausa y no pasan de 28 s. */
export function transcriptionSpans(speech: Interval[]): Interval[] {
  const spans: Interval[] = [];
  for (const s of speech) {
    for (let start = s.start; start < s.end; start += 28) {
      const part = { start, end: Math.min(s.end, start + 28) };
      const last = spans.at(-1);
      if (last && part.start - last.end < 0.45 && part.end - last.start <= 28) last.end = part.end;
      else spans.push(part);
    }
  }
  return spans.filter((s) => s.end - s.start >= 0.2);
}

export function waveform(pcm: Float32Array, points = 1600): number[] {
  const step = Math.max(1, Math.ceil(pcm.length / points));
  const peaks: number[] = [];
  let max = 0;
  for (let i = 0; i < pcm.length; i += step) {
    let peak = 0;
    for (let j = i; j < Math.min(pcm.length, i + step); j++) peak = Math.max(peak, Math.abs(pcm[j]!));
    peaks.push(peak);
    max = Math.max(max, peak);
  }
  return peaks.map((p) => Math.round((p / (max || 1)) * 100) / 100);
}
