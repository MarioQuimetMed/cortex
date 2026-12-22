import type { Clip, Montage } from './api';

export const EMPTY: Montage = { canvas: [16, 9], clips: [], captions: [], sounds: [], duration: 0 };

/** Milisegundos sin avanzar para darlo por colgado. */
const STALLED = 4000;
/** Espera antes de cada recarga: un fallo pasajero necesita un momento para pasar. */
const RETRIES = [200, 1000, 3000];

/**
 * Reproduce el montaje sobre el video original: salta los cortes y sigue el orden de las secciones. Vive fuera de React:
 * avanza en cada fotograma y solo avisa a quien necesita dibujar.
 */
export class Player {
  video: HTMLVideoElement | null = null;
  private current: Montage = EMPTY;
  /** Clip que suena o, si se está parado en un corte, el que sonaría después. */
  private index = 0;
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
    this.locate();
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

  get montage() { return this.current; }
  set montage(montage: Montage) {
    this.current = montage;
    this.locate();
  }
  get clip(): Clip | undefined { return this.current.clips[this.index]; }

  /** El instante del original no basta para saber el clip mientras suena: donde acaba uno puede empezar otro que va en otro sitio. */
  private locate() {
    const { time } = this;
    const { clips } = this.current;
    let found = clips.findIndex((c) => time >= c.source.start - 0.01 && time < c.source.end - 0.01);
    if (found < 0) {
      let next = Infinity;
      clips.forEach(({ source }, i) => { if (source.start > time && source.start < next) { next = source.start; found = i; } });
    }
    this.index = found < 0 ? clips.length : found;
  }

  get time() { return this.resume ?? this.video?.currentTime ?? 0; }
  get paused() { return this.video?.paused ?? true; }

  /** Instante dentro del montaje, sin contar lo cortado. */
  get position() {
    const { clip } = this;
    if (!clip) return this.montage.duration;
    const { start, end } = clip.source;
    return clip.at + Math.max(0, Math.min(end - start, this.time - start));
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
    if (!video) return;
    if (this.resume === null) {
      // Recién abierto: se empieza por lo primero que se verá, que puede no ser el principio del original.
      this.index = 0;
      video.currentTime = this.clip?.source.start ?? 0;
      return;
    }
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
    if (this.clip && video.currentTime >= this.clip.source.end - 0.01) this.index++;
    const { clip } = this;
    if (!clip) this.pause(video);
    else if (video.currentTime < clip.source.start - 0.03 || video.currentTime > clip.source.end) video.currentTime = clip.source.start;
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
    const { clip } = this;
    const last = this.index >= this.montage.clips.length - 1;
    if (!clip || (last && video.currentTime > clip.source.end - 0.05)) {
      this.index = 0;
      video.currentTime = this.clip?.source.start ?? 0;
    }
    this.play(video);
  };

  seek = (time: number) => {
    if (!this.video) return;
    if (this.resume !== null) this.resume = Math.max(0, time);
    this.video.currentTime = Math.max(0, time);
    this.locate();
    this.notify();
  };
}
