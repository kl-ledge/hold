import { useEffect, useImperativeHandle, useRef, useState, type Ref } from "react";

/** What the keyboard asks of the player. */
export interface MediaHandle {
  /** Plays, or pauses. */
  toggle: () => void;
  /** Goes so many seconds back (negative) or forward, within the file. */
  seek: (by: number) => void;
  /** Cuts the sound, or gives it back. */
  mute: () => void;
}

/**
 * Why a media is not played: `silent`, no byte came (`hold-view` answered 404: the file does not
 * answer); `notRead`, bytes came and the WebView could not read them (a codec it lacks, in a
 * container it said it might read: `canPlayType` answers `maybe` for any MP4 or MKV).
 */
export type MediaFailure = "silent" | "notRead";

/**
 * Why an error stops a media (decisions 187 and 188): a network error (`MEDIA_ERR_NETWORK`, a 404
 * on a later piece: the share fell, or hold-view refused a piece past its cap) or an abort is the
 * file's, even after bytes came; a decode error is the WebView's; otherwise bytes that came say it
 * is the WebView's.
 * @param code - The element's `error.code`, if it gave one.
 * @param came - Bytes came from hold-view.
 * @returns Why it is not played.
 */
export function mediaFailure(code: number | undefined, came: boolean): MediaFailure {
  if (code === 1 || code === 2) return "silent";
  if (code === 3) return "notRead";
  return came ? "notRead" : "silent";
}

/** What ← and → move by, in seconds (spec, « Les touches »). */
export const MEDIA_STEP = 5;

/**
 * A time as the controls write it: `1:24`, `12:07`, `1:42:15`.
 * @param seconds - The time; not a number (no duration yet) counts as 0.
 * @returns The text.
 */
export function clock(seconds: number): string {
  const s = Number.isFinite(seconds) ? Math.max(0, Math.floor(seconds)) : 0;
  const [h, m, r] = [Math.floor(s / 3600), Math.floor((s % 3600) / 60), s % 60];
  const two = (n: number) => String(n).padStart(2, "0");
  return h > 0 ? `${h}:${two(m)}:${two(r)}` : `${m}:${two(r)}`;
}

/** The play and pause icons, and the sound's, as the mockup draws them. */
const PLAY = <path d="M7 4.5v15l12-7.5z" />;
const PAUSE = (
  <>
    <rect x="6" y="5" width="4" height="14" rx="1" />
    <rect x="14" y="5" width="4" height="14" rx="1" />
  </>
);
const SPEAKER = <path d="M4 9h4l5-4v14l-5-4H4z" />;
const SOUND_ON = <path d="M16.5 8.5a5 5 0 0 1 0 7M19 6a8.5 8.5 0 0 1 0 12" />;
const SOUND_OFF = <path d="M17 9.5l5 5M22 9.5l-5 5" />;
const NOTE = (
  <>
    <path d="M9 18V5l11-2v13" />
    <circle cx="6.5" cy="18" r="2.5" />
    <circle cx="17.5" cy="16" r="2.5" />
  </>
);

/**
 * A video or a sound in the preview, through the WebView's `<video>` and `<audio>` fed by
 * `hold-view` by pieces. Nothing starts by itself: it opens paused on the first image, and a
 * new element per file stops the last one (the cursor left it). `paused` (the viewer is over the
 * quick view) pauses it too.
 * @param props - `src`; `cover`: for a sound, the address of its cover (a 404 without one: the
 * note in its place), `null` for a video; `paused`; `onError`: it cannot be played, and why; `ref`.
 * @returns The screen and the controls.
 */
export function PreviewMedia({
  src,
  cover,
  paused = false,
  onError,
  ref,
}: {
  src: string;
  cover: string | null;
  paused?: boolean;
  onError?: (why: MediaFailure) => void;
  ref?: Ref<MediaHandle>;
}) {
  const media = useRef<HTMLVideoElement & HTMLAudioElement>(null);
  const [playing, setPlaying] = useState(false);
  const [time, setTime] = useState(0);
  const [length, setLength] = useState(Number.NaN);
  const [muted, setMuted] = useState(false);
  const [volume, setVolume] = useState(1);
  const [bare, setBare] = useState(false);
  // bytes came from hold-view: an error after them is the WebView's, not the file's
  const came = useRef(false);
  const sound = cover !== null;

  const toggle = () => {
    const el = media.current;
    if (!el) return;
    if (el.paused) el.play().catch(() => undefined);
    else el.pause();
  };
  const seekTo = (to: number) => {
    const el = media.current;
    if (!el || !Number.isFinite(el.duration)) return;
    el.currentTime = Math.max(0, Math.min(el.duration, to));
    setTime(el.currentTime);
  };
  const mute = () => {
    const el = media.current;
    if (el) el.muted = !el.muted;
  };
  useImperativeHandle(ref, () => ({ toggle, seek: (by) => seekTo((media.current?.currentTime ?? 0) + by), mute }), []);

  useEffect(() => {
    if (paused) media.current?.pause();
  }, [paused]);

  // the line and its knob: clicked or dragged, the time under the pointer
  const fromPointer = (event: React.PointerEvent<HTMLElement>, set: (part: number) => void) => {
    const bar = event.currentTarget;
    const at = (x: number) => {
      const frame = bar.getBoundingClientRect();
      set(frame.width > 0 ? Math.max(0, Math.min(1, (x - frame.left) / frame.width)) : 0);
    };
    at(event.clientX);
    bar.setPointerCapture?.(event.pointerId);
    const move = (e: PointerEvent) => at(e.clientX);
    const stop = () => {
      bar.removeEventListener("pointermove", move);
      bar.removeEventListener("pointerup", stop);
      bar.removeEventListener("pointercancel", stop);
    };
    bar.addEventListener("pointermove", move);
    bar.addEventListener("pointerup", stop);
    bar.addEventListener("pointercancel", stop);
  };

  const part = Number.isFinite(length) && length > 0 ? Math.min(1, time / length) : 0;
  const shared = {
    ref: media,
    src,
    preload: "metadata",
    onPlay: () => setPlaying(true),
    onPause: () => setPlaying(false),
    onEnded: () => setPlaying(false),
    onTimeUpdate: () => setTime(media.current?.currentTime ?? 0),
    onLoadedMetadata: () => setLength(media.current?.duration ?? Number.NaN),
    onDurationChange: () => setLength(media.current?.duration ?? Number.NaN),
    onVolumeChange: () => {
      setMuted(media.current?.muted ?? false);
      setVolume(media.current?.volume ?? 1);
    },
    onProgress: () => (came.current = true),
    onError: () => onError?.(mediaFailure(media.current?.error?.code, came.current)),
  } as const;
  return (
    <>
      <div className={`l8-screen${sound && bare ? " is-none l8-sound" : ""}`} onClick={sound ? undefined : toggle}>
        {sound ? (
          <>
            {bare ? (
              <svg role="img" aria-label="Pas de pochette" width="96" height="96" viewBox="0 0 24 24">
                {NOTE}
              </svg>
            ) : (
              <img className="l8-cover" src={cover} alt="La pochette" onError={() => setBare(true)} />
            )}
            <audio {...shared} />
          </>
        ) : (
          <div className="l8-frame">
            <video {...shared} aria-label={playing ? "La vidéo" : "La première image de la vidéo, en pause"} />
            {!playing && (
              <span className="l8-frame-play" aria-hidden="true">
                <svg width="26" height="26" viewBox="0 0 24 24">
                  <path d="M8 5v14l11-7z" />
                </svg>
              </span>
            )}
          </div>
        )}
      </div>
      <div className="l8-controls" role="group" aria-label="Lecture">
        <button
          type="button"
          className="l8-ctl"
          aria-label={playing ? "Pause" : "Lecture"}
          title={`${playing ? "Pause" : "Lecture"} (Espace)`}
          onClick={toggle}
        >
          <svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24">
            {playing ? PAUSE : PLAY}
          </svg>
        </button>
        <span className="l8-time">
          {clock(time)} / {clock(length)}
        </span>
        <button
          type="button"
          className="l8-seek"
          aria-label={`Position : ${clock(time)}`}
          onPointerDown={(e) => fromPointer(e, (p) => seekTo(p * (media.current?.duration ?? 0)))}
        >
          <span style={{ width: `${part * 100}%` }} />
          <i style={{ left: `${part * 100}%` }} />
        </button>
        <button type="button" className="l8-ctl" aria-pressed={muted} aria-label="Muet" title="Muet (M)" onClick={mute}>
          <svg aria-hidden="true" className="is-line" width="16" height="16" viewBox="0 0 24 24">
            {SPEAKER}
            {muted ? SOUND_OFF : SOUND_ON}
          </svg>
        </button>
        <span
          className={`l8-vol${muted ? " is-muted" : ""}`}
          role="slider"
          aria-label="Volume"
          aria-valuemin={0}
          aria-valuemax={100}
          aria-valuenow={Math.round(volume * 100)}
          onPointerDown={(e) =>
            fromPointer(e, (p) => {
              if (!media.current) return;
              media.current.volume = p;
              media.current.muted = false;
            })
          }
        >
          <span style={{ width: `${volume * 100}%` }} />
        </span>
      </div>
    </>
  );
}
