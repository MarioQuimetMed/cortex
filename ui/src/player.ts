import type { Clip, Montage } from './api';

const EMPTY: Montage = { clips: [], captions: [], sounds: [], duration: 0, fontScale: 0.06 };

/** Milisegundos sin avanzar para darlo por colgado. */
const STALLED = 4000;
/** Espera antes de cada recarga: un fallo pasajero necesita un momento para pasar. */
const RETRIES = [200, 1000, 3000];

/**
 * Reproduce el montaje sobre el video original saltando los cortes. Vive fuera de React:
 * avanza en cada fotograma y solo avisa a quien necesita dibujar.
 */
export class Player {
  video: HTMLVideoElement | null = null;
  montage: Montage = EMPTY;
  sound: { url: string; volume: number } | null = null;
  private listeners = new Set<() => void>();
  private last = 0;
  private frame = 0;
  private effect: HTMLAudioElement | null = null;
  /** Lo que pidió la persona, aunque el video se haya detenido por un fallo. */
  private wanted = false;
  private moved = { time: 0, at: 0 };
  private rescues: number[] = [];
  /** Dónde continuar cuando termine de recargarse. */
  private resume: number | null = null;
  private retry = 0;

  attach(video: HTMLVideoElement | null) {
    cancelAnimationFrame(this.frame);
    this.video = video;
    this.wanted = false;
    this.rescues = [];
    this.resume = null;
    clearTimeout(this.retry);
    if (!video) return;
    const tick = () => {
      if (!video.paused) this.advance();
      this.watch(video);
      this.frame = requestAnimationFrame(tick);
    };
    tick();
  }

  subscribe = (listener: () => void) => {
    this.listeners.add(listener);
    return () => { this.listeners.delete(listener); };
  };
  notify = () => this.listeners.forEach((l) => l());

  /** Antes de cambiar el archivo del video: al cargar el nuevo seguirá en el mismo punto. */
  keep = () => { if (this.video) this.resume ??= this.video.currentTime; };

  get time() { return this.resume ?? this.video?.currentTime ?? 0; }
  get paused() { return this.video?.paused ?? true; }

  /** Instante dentro del montaje, sin contar lo cortado. */
  get position() {
    const clip = this.next(this.time);
    return clip ? clip.at + Math.max(0, this.time - clip.source.start) : this.montage.duration;
  }

  private next(time: number): Clip | undefined {
    return this.montage.clips.find((c) => time < c.source.end - 0.01);
  }

  /** Detecta que debería avanzar y no avanza: el decodificador puede colgarse sin avisar. */
  private watch(video: HTMLVideoElement) {
    const now = performance.now();
    if (video.paused || video.currentTime !== this.moved.time) this.moved = { time: video.currentTime, at: now };
    else if (now - this.moved.at > STALLED) {
      this.moved.at = now;
      this.recover();
    }
  }

  /** Vuelve a cargar el video donde estaba. Devuelve `false` si ya falló varias veces seguidas. */
  recover = (): boolean => {
    const { video } = this;
    if (!video) return true;
    const now = performance.now();
    this.rescues = this.rescues.filter((t) => now - t < 20_000);
    this.resume ??= video.currentTime;
    const delay = RETRIES[this.rescues.length];
    if (delay === undefined) return false;
    this.rescues.push(now);
    clearTimeout(this.retry);
    this.retry = window.setTimeout(() => video.load(), delay);
    return true;
  };

  /** El video terminó de recargarse: sigue donde estaba. */
  loaded = () => {
    const { video } = this;
    if (!video || this.resume === null) return;
    video.currentTime = this.resume;
    this.resume = null;
    if (this.wanted) this.play(video);
  };

  private play(video: HTMLVideoElement) {
    this.wanted = true;
    // Si falla, el propio video emite `error`; aquí solo llega el aviso de haberlo interrumpido.
    void video.play().catch(() => {});
  }

  private advance() {
    const { video } = this;
    if (!video || video.seeking) return;
    const clip = this.next(video.currentTime);
    if (!clip) this.pause(video);
    else if (video.currentTime < clip.source.start - 0.03) video.currentTime = clip.source.start;
    const now = this.position;
    if (now > this.last && now - this.last < 0.4 && this.montage.sounds.some((t) => t > this.last && t <= now)) this.playSound();
    this.last = now;
    this.notify();
  }

  playSound = () => {
    if (!this.sound) return;
    if (this.effect?.src !== this.sound.url) this.effect = new Audio(this.sound.url);
    this.effect.volume = this.sound.volume;
    this.effect.currentTime = 0;
    void this.effect.play().catch(() => {});
  };

  stop = () => { if (this.video) this.pause(this.video); };

  private pause(video: HTMLVideoElement) {
    this.wanted = false;
    video.pause();
  }

  toggle = () => {
    const { video } = this;
    if (!video) return;
    if (video.error) {
      this.wanted = true;
      this.rescues = [];
      this.recover();
      return;
    }
    if (!video.paused) return this.pause(video);
    if (!this.next(video.currentTime + 0.05)) video.currentTime = this.montage.clips[0]?.source.start ?? 0;
    this.play(video);
  };

  seek = (time: number) => {
    if (!this.video) return;
    if (this.resume !== null) this.resume = Math.max(0, time);
    this.video.currentTime = Math.max(0, time);
    this.notify();
  };
}
