import type { Clip, Montage } from './api';

const EMPTY: Montage = { clips: [], captions: [], sounds: [], duration: 0, fontScale: 0.06 };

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

  attach(video: HTMLVideoElement | null) {
    cancelAnimationFrame(this.frame);
    this.video = video;
    if (!video) return;
    const tick = () => {
      if (!video.paused) this.advance();
      this.frame = requestAnimationFrame(tick);
    };
    tick();
  }

  subscribe = (listener: () => void) => {
    this.listeners.add(listener);
    return () => { this.listeners.delete(listener); };
  };
  notify = () => this.listeners.forEach((l) => l());

  get time() { return this.video?.currentTime ?? 0; }
  get paused() { return this.video?.paused ?? true; }

  /** Instante dentro del montaje, sin contar lo cortado. */
  get position() {
    const clip = this.next(this.time);
    return clip ? clip.at + Math.max(0, this.time - clip.source.start) : this.montage.duration;
  }

  private next(time: number): Clip | undefined {
    return this.montage.clips.find((c) => time < c.source.end - 0.01);
  }

  private advance() {
    const { video } = this;
    if (!video || video.seeking) return;
    const clip = this.next(video.currentTime);
    if (!clip) video.pause();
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

  toggle = () => {
    const { video } = this;
    if (!video) return;
    if (!video.paused) return video.pause();
    if (!this.next(video.currentTime + 0.05)) video.currentTime = this.montage.clips[0]?.source.start ?? 0;
    void video.play().catch(() => {});
  };

  seek = (time: number) => {
    if (!this.video) return;
    this.video.currentTime = Math.max(0, time);
    this.notify();
  };
}
