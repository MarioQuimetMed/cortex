import { mkdir, writeFile } from 'node:fs/promises';
import path from 'node:path';

const RATE = 48000;
const TAU = Math.PI * 2;
export const SFX_DIR = path.resolve(import.meta.dirname, '../workspace/sfx');

interface Sound { id: string; label: string; seconds: number; wave: () => (t: number) => number }

/** Sonidos sintetizados aquí mismo: no dependen de bibliotecas con licencia. */
export const SOUNDS: Sound[] = [
  {
    id: 'pop', label: 'Pop', seconds: 0.14,
    wave: () => { let phase = 0; return (t) => { phase += (TAU * (260 + 700 * Math.exp(-t * 38))) / RATE; return Math.sin(phase) * Math.exp(-t * 32); }; },
  },
  {
    id: 'click', label: 'Clic', seconds: 0.06,
    wave: () => (t) => (Math.sin(TAU * 2100 * t) * 0.6 + Math.sin(TAU * 3300 * t) * 0.4) * Math.exp(-t * 130),
  },
  {
    id: 'whoosh', label: 'Barrido', seconds: 0.38,
    wave: () => {
      let low = 0; let band = 0;
      return (t) => {
        const x = t / 0.38;
        const f = 2 * Math.sin((Math.PI * (400 + 3200 * Math.sin(Math.PI * x))) / RATE);
        low += f * band;
        band += f * (Math.random() * 2 - 1 - low - 0.7 * band);
        return band * Math.sin(Math.PI * x) ** 2 * 0.9;
      };
    },
  },
  {
    id: 'ding', label: 'Campana', seconds: 0.7,
    wave: () => (t) => (Math.sin(TAU * 1318 * t) * 0.6 + Math.sin(TAU * 2637 * t) * 0.25 + Math.sin(TAU * 3951 * t) * 0.1) * Math.exp(-t * 7),
  },
];

export const soundFile = (id: string) => path.join(SFX_DIR, `${id}.wav`);

export async function createSounds(): Promise<void> {
  await mkdir(SFX_DIR, { recursive: true });
  for (const sound of SOUNDS) {
    const count = Math.round(sound.seconds * RATE);
    const wav = Buffer.alloc(44 + count * 2);
    wav.write('RIFF', 0); wav.writeUInt32LE(36 + count * 2, 4); wav.write('WAVEfmt ', 8);
    wav.writeUInt32LE(16, 16); wav.writeUInt16LE(1, 20); wav.writeUInt16LE(1, 22);
    wav.writeUInt32LE(RATE, 24); wav.writeUInt32LE(RATE * 2, 28); wav.writeUInt16LE(2, 32); wav.writeUInt16LE(16, 34);
    wav.write('data', 36); wav.writeUInt32LE(count * 2, 40);
    const wave = sound.wave();
    for (let i = 0; i < count; i++) {
      const edge = Math.min(1, i / 48, (count - i) / 240); // evita chasquidos
      const v = Math.max(-1, Math.min(1, wave(i / RATE) * edge * 0.8));
      wav.writeInt16LE(Math.round(v * 32767), 44 + i * 2);
    }
    await writeFile(soundFile(sound.id), wav);
  }
}
