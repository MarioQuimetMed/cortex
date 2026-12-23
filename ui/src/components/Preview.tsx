import { Pause, Play, SkipBack, SkipForward } from 'lucide-react';
import { useEffect, useLayoutEffect, useRef, useState, type CSSProperties } from 'react';
import { clock, fileUrl, type Font, type Montage, type Project, type Settings, type Style } from '../api';
import { lit, pose } from '../captions';
import type { Player } from '../player';

interface Props {
  project: Project; file: string; settings: Settings; montage: Montage; font?: Font; highlightFont?: Font; player: Player; onError: (m: string | null) => void;
  onStyle: (patch: Partial<Style>, key: string) => void;
}
/** Tan cerca del centro, el subtítulo se queda en él. */
const CENTER = 0.05;
type Shown = { index: number } | null;

export function Preview({ project, file, settings, montage, font, highlightFont, player, onError, onStyle }: Props) {
  const video = useRef<HTMLVideoElement>(null);
  const area = useRef<HTMLDivElement>(null);
  const words = useRef<HTMLDivElement>(null);
  const [box, setBox] = useState({ width: 0, height: 0 });
  const [paused, setPaused] = useState(true);
  const [shown, setShown] = useState<Shown>(null);
  const time = useRef<HTMLSpanElement>(null);
  const [width, height] = montage.canvas;
  const { style } = settings;

  useEffect(() => { player.attach(video.current); return () => player.attach(null); }, [player]);

  useLayoutEffect(() => {
    const fit = () => {
      const room = area.current!.getBoundingClientRect();
      const scale = Math.min(room.width / width, room.height / height);
      setBox({ width: Math.floor(width * scale), height: Math.floor(height * scale) });
    };
    const observer = new ResizeObserver(fit);
    observer.observe(area.current!);
    return () => observer.disconnect();
  }, [width, height]);

  /** Muestra de la animación: momento del montaje en que empezó y a qué hora. */
  const demo = useRef<{ from: number; to: number; began: number } | null>(null);
  const draw = useRef(() => {});
  const { media } = project;
  const ratio = box.width / width;
  draw.current = () => {
    const d = demo.current;
    const now = d ? Math.min(d.to, d.from + (performance.now() - d.began) / 1000) : player.position;
    if (time.current) time.current.textContent = `${clock(player.position)} / ${clock(montage.duration)}`;
    // Cada sección con su giro y su tamaño.
    const clip = player.clip ?? montage.clips.at(-1);
    if (video.current) {
      const turn = clip?.turn ?? 0;
      video.current.style.transform = `translate(-50%, -50%) rotate(${turn}deg) scale(${clip?.scale ?? 1})`;
    }
    const index = montage.captions.findIndex((c) => now >= c.start && now < c.end);
    setShown((s) => (index < 0 ? null : s?.index === index ? s : { index }));
    const c = montage.captions[index];
    const nodes = words.current?.children;
    if (!c || !nodes || nodes.length !== c.words.length) return;
    c.words.forEach((w, i) => {
      const p = pose(style, montage.canvas, c, index, w, now);
      const el = nodes[i] as HTMLElement;
      const on = lit(style, w, now);
      const glow = on ? style.glow : 0;
      el.style.transform = `translate(${p.x * ratio}px, ${p.y * ratio}px) translate(-50%, -50%) rotate(${p.angle}deg) scale(${p.scale})`;
      el.style.opacity = String(p.alpha);
      el.style.filter = p.blur > 0.05 ? `blur(${p.blur * ratio}px)` : '';
      el.style.color = on ? style.highlightColor : style.color;
      const size = w.size * ratio * glow;
      el.style.textShadow = glow ? `0 0 ${size * 0.18}px ${style.glowColor}, 0 0 ${size * 0.5}px ${style.glowColor}` : '';
    });
  };
  // También justo al cambiar de subtítulo: sus palabras nuevas necesitan sitio antes de verse.
  useLayoutEffect(() => { draw.current(); }, [montage, style, box, shown]);
  useEffect(() => player.subscribe(() => draw.current()), [player]);

  // Al cambiar el movimiento se enseña una vez, aunque el video esté en pausa.
  const motion = [
    style.animation, style.highlightAnimation, style.exit, style.easing, style.duration, style.distance, style.blur, style.reveal, style.layout, style.karaoke,
  ].join();
  const before = useRef(motion);
  const captions = useRef(montage.captions);
  captions.current = montage.captions;
  useEffect(() => {
    if (before.current === motion) return;
    before.current = motion;
    if (!player.paused) return;
    let frame = 0;
    // El montaje con el estilo nuevo tarda un instante en llegar.
    const wait = setTimeout(() => {
      const near = captions.current.filter((c) => c.end > player.position);
      const c = near.slice(0, 4).find((n) => n.words.some((w) => w.highlight)) ?? near[0] ?? captions.current.at(-1);
      if (!c) return;
      demo.current = { from: c.start, to: c.end - 0.001, began: performance.now() };
      const tick = () => {
        const d = demo.current;
        if (!d) return;
        if (!player.paused || performance.now() - d.began > (d.to - d.from) * 1000 + 300) demo.current = null;
        else frame = requestAnimationFrame(tick);
        draw.current();
      };
      tick();
    }, 120);
    return () => { clearTimeout(wait); cancelAnimationFrame(frame); demo.current = null; };
  }, [motion, player]);

  const caption = shown && montage.captions[shown.index];
  const jump = (direction: -1 | 1) => {
    const now = player.position;
    const next = direction > 0 ? montage.captions.find((c) => c.start > now + 0.02) : montage.captions.findLast((c) => c.end < now) ?? montage.captions[0];
    // Un poco después de empezar: al principio todavía está entrando y no se lee.
    if (next) player.show(next.start + Math.min(0.6, (next.end - next.start) * 0.6));
  };

  // El subtítulo se coloca arrastrándolo.
  const held = useRef<{ x: number; y: number; left: number; up: number } | null>(null);
  const hold = (e: React.PointerEvent) => {
    if (e.button !== 0 || !caption) return;
    e.stopPropagation();
    player.stop();
    (e.target as HTMLElement).setPointerCapture(e.pointerId);
    held.current = { x: e.clientX, y: e.clientY, left: (caption.x / width) * 2 - 1, up: 1 - (caption.y / height) * 2 };
  };
  const drag = (e: React.PointerEvent) => {
    const h = held.current;
    if (!h || !(e.buttons & 1)) return;
    const [dx, dy] = [e.clientX - h.x, e.clientY - h.y];
    if (Math.abs(dx) + Math.abs(dy) < 3) return;
    const place = (v: number) => Math.round(Math.max(-0.9, Math.min(0.9, v)) * 100) / 100;
    const across = place(h.left + (dx / box.width) * 2);
    onStyle({ positionX: Math.abs(across) < CENTER ? 0 : across, positionY: place(h.up - (dy / box.height) * 2) }, 'position');
  };
  return (
    <section className="preview" aria-label="Vista previa">
      <div className="area" ref={area}>
        <div className="stage" style={box} onClick={player.toggle}>
          <video
            ref={video} src={fileUrl(file)} preload="auto" playsInline style={{ width: media.width * ratio, height: media.height * ratio }}
            onPlay={() => setPaused(false)} onPause={() => setPaused(true)} onSeeked={player.notify} onLoadedData={player.notify}
            onLoadedMetadata={player.loaded} onPlaying={() => onError(null)}
            onEmptied={() => setPaused(true)}
            onError={() => { if (!player.recover()) onError('El video no se puede reproducir ahora. Pulsa Reproducir para reintentarlo; exportar sigue funcionando.'); }}
          />
          {caption && (
            <div
              ref={words} className="caption" key={shown.index} title="Arrástralo para cambiarlo de lugar"
              onPointerDown={hold} onPointerMove={drag} onPointerUp={() => { held.current = null; }} onClick={(e) => e.stopPropagation()}
            >
              {caption.words.map((w, i) => {
                const face = w.highlight ? highlightFont ?? font : font;
                const size = w.size * ratio;
                return (
                  <span key={i} style={{
                    fontSize: size, fontFamily: `"${face?.css ?? 'Segoe UI'}"`, fontWeight: face?.weight,
                    WebkitTextStroke: style.stroke ? `${size * 0.14 * style.stroke}px ${style.strokeColor}` : undefined,
                  } as CSSProperties}>{w.text}</span>
                );
              })}
            </div>
          )}
        </div>
      </div>
      <div className="transport">
        <button className="icon" onClick={player.toggle} aria-label={paused ? 'Reproducir' : 'Pausar'} title={`${paused ? 'Reproducir' : 'Pausar'} (Espacio)`}>
          {paused ? <Play /> : <Pause />}
        </button>
        <span ref={time} className="digits" />
        <span className="fill" />
        {montage.captions.length > 0 && (
          <>
            <button className="icon" onClick={() => jump(-1)} aria-label="Subtítulo anterior" title="Subtítulo anterior"><SkipBack /></button>
            <span className="digits soft">{shown ? shown.index + 1 : '–'} / {montage.captions.length}</span>
            <button className="icon" onClick={() => jump(1)} aria-label="Subtítulo siguiente" title="Subtítulo siguiente"><SkipForward /></button>
          </>
        )}
      </div>
    </section>
  );
}
