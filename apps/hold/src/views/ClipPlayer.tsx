import { useEffect, useImperativeHandle, useRef, useState, type Ref } from "react";
import { clock } from "./PreviewMedia";

/** What the page's keys ask of the player. */
export interface ClipHandle {
  /** Plays, or pauses. */
  toggle: () => void;
}

/** The play and pause icons, as the mockup draws them. */
const PLAY = (
  <svg aria-hidden="true" width="14" height="14" viewBox="0 0 24 24" fill="currentColor">
    <path d="M7 4.5v15l12.5-7.5z" />
  </svg>
);
const PAUSE = (
  <svg aria-hidden="true" width="14" height="14" viewBox="0 0 24 24" fill="currentColor">
    <rect x="6" y="4.5" width="4" height="15" rx="1" />
    <rect x="14" y="4.5" width="4" height="15" rx="1" />
  </svg>
);

/**
 * A clip of « Quoi de neuf », without sound: the video, and under it play or pause, the bar (a click goes there) and the
 * time. Drawn anew for each clip (its `key`). Paused, « Lire » is over its picture. A video that is not there or cannot
 * be read leaves a message in its place.
 * @param props - `video` and `poster`, their addresses; `seconds`, how long the notes say it lasts, until the video
 * says it; `autoplay`, it starts by itself; `paused`, a question is in front: it stops, then plays on if it was
 * playing; `onEnd`, it played to its end; `onFace`, a button of it came or went, the one with the focus perhaps; `ref`.
 * @returns The video and its controls.
 */
export function ClipPlayer({
  video,
  poster,
  seconds,
  autoplay,
  paused,
  onEnd,
  onFace,
  ref,
}: {
  video?: string | undefined;
  poster?: string | undefined;
  seconds: number;
  autoplay: boolean;
  paused: boolean;
  onEnd: () => void;
  onFace: () => void;
  ref?: Ref<ClipHandle>;
}) {
  const media = useRef<HTMLVideoElement>(null);
  // whether it is to play while nothing is in front: not once the person paused it, nor at its end
  const wanted = useRef(autoplay);
  const [playing, setPlaying] = useState(autoplay && !paused);
  const [time, setTime] = useState(0);
  const [length, setLength] = useState(Number.NaN);
  const [failed, setFailed] = useState(false);
  const broken = failed || video === undefined;

  const start = () => {
    const el = media.current;
    // (refused, or stopped before it started: « Lire » is there)
    el?.play().catch(() => setPlaying(!el.paused));
  };
  const toggle = () => {
    const el = media.current;
    if (!el) return;
    wanted.current = el.paused;
    if (el.paused) start();
    else el.pause();
  };
  useImperativeHandle(ref, () => ({ toggle }));

  useEffect(() => {
    if (paused) media.current?.pause();
    else if (wanted.current) start();
  }, [paused]);

  // the bar follows the video at each frame: the element tells its time four times a second only
  useEffect(() => {
    if (!playing || broken) return;
    let frame = 0;
    const read = () => {
      setTime(media.current?.currentTime ?? 0);
      frame = requestAnimationFrame(read);
    };
    frame = requestAnimationFrame(read);
    return () => cancelAnimationFrame(frame);
  }, [playing, broken]);

  useEffect(onFace, [playing, broken, onFace]);

  const total = broken ? 0 : Number.isFinite(length) && length > 0 ? length : seconds;
  const does = playing && !broken ? "Mettre en pause" : "Lire";
  const readTime = () => setTime(media.current?.currentTime ?? 0);
  const readLength = () => setLength(media.current?.duration ?? Number.NaN);
  const seek = (event: React.MouseEvent) => {
    const el = media.current;
    const bar = event.currentTarget.getBoundingClientRect();
    if (!el || !Number.isFinite(el.duration) || bar.width === 0) return;
    el.currentTime = Math.max(0, Math.min(1, (event.clientX - bar.left) / bar.width)) * el.duration;
    readTime();
  };
  return (
    <>
      <div className="hold-news-stage">
        {broken ? (
          <div className="hold-news-broken" role="status">
            <b>La vidéo ne se lit pas</b>
            <span>Le texte ci-dessous dit l’essentiel.</span>
          </div>
        ) : (
          <>
            <video
              ref={media}
              src={video}
              poster={poster}
              muted
              playsInline
              preload="auto"
              onPlay={() => setPlaying(true)}
              onPause={() => setPlaying(false)}
              onTimeUpdate={readTime}
              onSeeked={readTime}
              onLoadedMetadata={readLength}
              onDurationChange={readLength}
              onEnded={() => {
                wanted.current = false;
                onEnd();
              }}
              onError={() => setFailed(true)}
            />
            {!playing && (
              <button type="button" className="hold-news-big" aria-label="Lire" onClick={toggle}>
                <span>{PLAY}</span>
              </button>
            )}
          </>
        )}
      </div>
      <div className="hold-news-ctrl">
        <button type="button" className="hold-news-play" aria-label={does} title={`${does} (Espace)`} disabled={broken} onClick={toggle}>
          {playing && !broken ? PAUSE : PLAY}
        </button>
        {/* (the time beside it says the same) */}
        <div className="hold-news-track" aria-hidden="true" onClick={seek}>
          <i style={{ width: `${total > 0 ? Math.min(100, (time / total) * 100) : 0}%` }} />
        </div>
        <span className="hold-news-time">
          {clock(broken ? 0 : time)} / {clock(total)}
        </span>
      </div>
    </>
  );
}
