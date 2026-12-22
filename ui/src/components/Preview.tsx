import { Pause, Play } from 'lucide-react';
import { useEffect, useLayoutEffect, useRef, useState, type CSSProperties } from 'react';
import { clock, fileUrl, type Caption, type Font, type Montage, type Project, type Settings } from '../api';
import type { Player } from '../player';

interface Props { project: Project; file: string; settings: Settings; montage: Montage; font?: Font; player: Player; onError: (m: string | null) => void }

export function Preview({ project, file, settings, montage, font, player, onError }: Props) {
  const video = useRef<HTMLVideoElement>(null);
  const area = useRef<HTMLDivElement>(null);
  const [box, setBox] = useState({ width: 0, height: 0 });
  const [paused, setPaused] = useState(true);
  const [caption, setCaption] = useState<Caption | null>(null);
  const time = useRef<HTMLSpanElement>(null);
  const { width, height } = project.media;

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

  useEffect(() => {
    const draw = () => {
      const now = player.position;
      setCaption(montage.captions.find((c) => now >= c.start && now < c.end) ?? null);
      if (time.current) time.current.textContent = `${clock(now)} / ${clock(montage.duration)}`;
    };
    draw();
    return player.subscribe(draw);
  }, [player, montage]);

  const { style } = settings;
  const { animation } = style;
  // Al elegir una animación se enseña una vez, aunque el video esté en pausa.
  const [demo, setDemo] = useState(false);
  const chosen = useRef(animation);
  useEffect(() => {
    if (chosen.current === animation) return;
    chosen.current = animation;
    setDemo(true);
    const timer = setTimeout(() => setDemo(false), 400);
    return () => clearTimeout(timer);
  }, [animation]);
  const entrance = animation === 'alternate' ? (caption && montage.captions.indexOf(caption) % 2 ? 'right' : 'left') : animation;
  const px = montage.fontScale * box.height;
  return (
    <section className="preview" aria-label="Vista previa">
      <div className="area" ref={area}>
        <div className="stage" style={box}>
          <video
            ref={video} src={fileUrl(file)} preload="auto" playsInline
            onPlay={() => setPaused(false)} onPause={() => setPaused(true)} onSeeked={player.notify} onLoadedData={player.notify}
            onClick={player.toggle}
            onLoadedMetadata={player.loaded} onPlaying={() => onError(null)}
            onEmptied={() => setPaused(true)}
            onError={() => { if (!player.recover()) onError('El video no se puede reproducir ahora. Pulsa Reproducir para reintentarlo; exportar sigue funcionando.'); }}
          />
          {caption && (
            <div
              key={caption.start} className={`caption ${!paused || demo ? entrance : ''}`}
              style={{
                top: `${(1 - style.positionY) * 50}%`, fontSize: px, color: style.color,
                fontFamily: `"${font?.css ?? 'Segoe UI'}"`, fontWeight: font?.weight,
                '--x': `${box.width * 0.18}px`, '--y': `${box.height * 0.07}px`,
                '--enter': `${Math.min(0.28, (caption.end - caption.start) * 0.4)}s`,
                WebkitTextStroke: `${px * 0.14}px ${style.strokeColor}`,
              } as CSSProperties}
            >
              {caption.words.map((w, i) => (
                <span key={i} style={w.highlight ? { color: style.highlightColor, fontSize: '1.15em' } : undefined}>
                  {w.text}{i < caption.words.length - 1 ? ' ' : ''}
                </span>
              ))}
            </div>
          )}
        </div>
      </div>
      <div className="transport">
        <button className="icon" onClick={player.toggle} aria-label={paused ? 'Reproducir' : 'Pausar'} title={`${paused ? 'Reproducir' : 'Pausar'} (Espacio)`}>
          {paused ? <Play /> : <Pause />}
        </button>
        <span ref={time} className="digits" />
      </div>
    </section>
  );
}
