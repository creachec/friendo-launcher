import { useEffect, useRef, useState } from "preact/hooks";
import { Pause, Play, RotateCcw, Volume1, Volume2, VolumeX } from "lucide-preact";
import type { ScreenProps } from "../../shell/Outlet";
import type { Action } from "../../nav/actions";
import { t } from "../../i18n";
import { useScreenActions } from "../../nav/dispatch";
import { useFocusable } from "../../nav/focus";
import { useHints, type Hint } from "../../ui/hints";
import type { MediaGalleryItem } from "../../types";
import { requestPreview, isPicture } from "../../media/previews";
import { toAssetUrl, openExternalUrl } from "../../api/tauri";
import { soundEngine } from "../../audio/soundEngine";

/** A file is played as a video when it has a video extension. */
export function isVideoFile(src: string): boolean {
  return /\.(mp4|m4v|webm|mov|mkv)(\?|#|$)/i.test(src);
}

/** 75 → "1:15", 3725 → "1:02:05". */
export function formatClock(sec: number): string {
  const s = Math.max(0, Math.floor(Number.isFinite(sec) ? sec : 0));
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const r = String(s % 60).padStart(2, "0");
  return h > 0 ? `${h}:${String(m).padStart(2, "0")}:${r}` : `${m}:${r}`;
}

/** What a controller button does to the video; null = not a player action. */
export type PlayerCommand =
  | { kind: "toggle" }
  | { kind: "seek"; by: number }
  | { kind: "volume"; by: number }
  | { kind: "restart" }
  | { kind: "mute" };

export function playerCommand(a: Action): PlayerCommand | null {
  switch (a) {
    case "confirm":
      return { kind: "toggle" };
    case "left":
      return { kind: "seek", by: -10 };
    case "right":
      return { kind: "seek", by: 10 };
    case "lt":
      return { kind: "seek", by: -30 };
    case "rt":
      return { kind: "seek", by: 30 };
    case "up":
      return { kind: "volume", by: 0.1 };
    case "down":
      return { kind: "volume", by: -0.1 };
    case "options":
      return { kind: "restart" };
    case "search":
      return { kind: "mute" };
    default:
      return null;
  }
}

function videoHints(): Hint[] {
  return [
    { action: "confirm", label: t("viewer.playPause") },
    { action: "left", label: "−10 s" },
    { action: "right", label: "+10 s" },
    { action: "options", label: t("viewer.fromStart") },
    { action: "search", label: t("viewer.muted") },
  ];
}

/**
 * Full-screen picture or video (screenshots, replays, gallery), inside the
 * launcher. Pictures: ← → / LB RB change item. Videos use the launcher's own
 * player: A plays/pauses, ← → skip 10 s, LT/RT 30 s, ↑ ↓ volume, X restarts,
 * Y mutes, LB/RB change item, B closes.
 */
export function ImageViewer({ entry }: ScreenProps) {
  const images = (entry.params.images as string[]) ?? [];
  const captions = (entry.params.captions as string[] | undefined) ?? [];
  const kinds = (entry.params.kinds as Array<"image" | "video"> | undefined) ?? [];
  const [i, setI] = useState(Number(entry.params.index ?? 0));
  const video = useRef<HTMLVideoElement>(null);
  const captures = entry.params.captures as MediaGalleryItem[] | undefined;
  const count = captures?.length ?? images.length;
  const capture = captures?.[i];
  const src = capture ? toAssetUrl(capture.filePath) : images[i];
  const caption = capture?.title || captions[i];
  const isVideo = capture ? !isPicture(capture) : kinds[i] ? kinds[i] === "video" : isVideoFile(src ?? "");

  const [broken, setBroken] = useState(false);
  const [hdr, setHdr] = useState(false);
  useEffect(() => {
    setHdr(false);
    setBroken(false);
    if (capture) return requestPreview(capture, (p) => setHdr(!!p?.hdr));
  }, [capture,src]);
  const openOriginal = () => { if (capture) void openExternalUrl(capture.filePath); };

  // Player state, mirrored from the <video> element.
  const [playing, setPlaying] = useState(false);
  const [time, setTime] = useState(0);
  const [duration, setDuration] = useState(0);
  const [volume, setVolume] = useState(1);
  const [muted, setMuted] = useState(false);
  const [ended, setEnded] = useState(false);
  const [chromeVisible, setChromeVisible] = useState(true);
  const [flash, setFlash] = useState<string | null>(null);
  const hideTimer = useRef<number>();
  const flashTimer = useRef<number>();

  /** Shows the controls; they fade 3 s after the last input while playing. */
  const wake = () => {
    setChromeVisible(true);
    window.clearTimeout(hideTimer.current);
    hideTimer.current = window.setTimeout(() => {
      if (video.current && !video.current.paused) setChromeVisible(false);
    }, 3000);
  };
  const showFlash = (text: string) => {
    setFlash(text);
    window.clearTimeout(flashTimer.current);
    flashTimer.current = window.setTimeout(() => setFlash(null), 700);
  };

  const run = (c: PlayerCommand) => {
    const v = video.current;
    if (!v) return;
    wake();
    switch (c.kind) {
      case "toggle":
        if (v.paused || v.ended) {
          if (v.ended) v.currentTime = 0;
          void v.play().catch(() => { if (video.current === v && v.error) setBroken(true); });
        } else v.pause();
        break;
      case "seek": {
        const end = Number.isFinite(v.duration) ? v.duration : v.currentTime + Math.abs(c.by);
        v.currentTime = Math.min(Math.max(0, v.currentTime + c.by), end);
        soundEngine.playTick(1);
        showFlash(`${c.by > 0 ? "+" : "−"}${Math.abs(c.by)} s`);
        break;
      }
      case "volume": {
        const next = Math.round(Math.min(1, Math.max(0, v.volume + c.by)) * 10) / 10;
        v.volume = next;
        v.muted = next === 0;
        showFlash(t("viewer.volumeFlash", { pct: Math.round(next * 100) }));
        break;
      }
      case "restart":
        v.currentTime = 0;
        void v.play().catch(() => { if (video.current === v && v.error) setBroken(true); });
        showFlash(t("viewer.fromStart"));
        break;
      case "mute":
        v.muted = !v.muted;
        showFlash(v.muted ? t("viewer.muted") : t("viewer.unmuted"));
        break;
    }
  };

  const step = (d: number) => {
    if (count < 2) return;
    soundEngine.playTick(1);
    setI((cur) => (cur + d + count) % count);
  };

  // One focusable so the screen owns focus; ← → are consumed by it.
  const { ref, props } = useFocusable<HTMLDivElement>({
    id: "viewer",
    autoFocus: true,
    onAdjust: (d) => {
      if (isVideo) run({ kind: "seek", by: d * 10 });
      else step(d);
      return true;
    },
  });
  useScreenActions((a) => {
    if (a === "lb" || a === "rb") {
      step(a === "rb" ? 1 : -1);
      return true;
    }
    if (broken && capture && a === "confirm") { openOriginal(); return true; }
    if (!isVideo) return false;
    const c = playerCommand(a);
    if (!c) return false;
    run(c);
    return true;
  });

  // A new item starts from a clean state; leaving pauses the clip.
  useEffect(() => {
    setPlaying(false);
    setFlash(null);
    setTime(0);
    setDuration(0);
    setEnded(false);
    setChromeVisible(true);
    const player = video.current;
    return () => {
      window.clearTimeout(hideTimer.current);
      window.clearTimeout(flashTimer.current);
      if (player) {
        player.pause();
        player.removeAttribute("src");
        player.load();
      }
    };
  }, [i]);

  useHints([
    ...(broken && capture ? [{ action: "confirm" as const, label: t("viewer.openInWindows") }] : isVideo ? videoHints() : []),
    ...(count > 1
      ? [
          { action: "lb" as const, label: t("viewer.prev") },
          { action: "rb" as const, label: t("viewer.next") },
        ]
      : []),
  ]);

  const seekTo = (ev: MouseEvent) => {
    const v = video.current;
    const bar = ev.currentTarget as HTMLElement;
    if (!v || !Number.isFinite(v.duration)) return;
    const r = bar.getBoundingClientRect();
    v.currentTime = Math.min(Math.max(0, (ev.clientX - r.left) / r.width), 1) * v.duration;
    wake();
  };
  const pct = duration > 0 ? Math.min(100, (time / duration) * 100) : 0;
  const VolIcon = muted || volume === 0 ? VolumeX : volume < 0.5 ? Volume1 : Volume2;

  return (
    <div
      class={`viewer ${isVideo && !chromeVisible ? "is-idle" : ""}`}
      ref={ref}
      {...props}
      data-hint-confirm={broken && capture ? t("viewer.openInWindows") : isVideo ? t("viewer.playPause") : ""}
      onMouseMove={isVideo ? wake : undefined}
    >
      {broken ? (
        <div class="viewer-error"><p>{t("viewer.unsupportedFormat")}</p>
          {capture && <button class="btn btn-primary" type="button" onClick={openOriginal}>{t("viewer.openInWindows")}</button>}
        </div>
      ) : isVideo ? (
        <video
          key={src}
          ref={video}
          src={src}
          preload="metadata"
          onError={(e) => { if (video.current === e.currentTarget) setBroken(true); }}
          autoPlay
          playsInline
          onClick={() => run({ kind: "toggle" })}
          onPlay={() => {
            setPlaying(true);
            setEnded(false);
            wake();
          }}
          onPause={() => {
            setPlaying(false);
            setChromeVisible(true);
          }}
          onEnded={() => {
            setEnded(true);
            setChromeVisible(true);
          }}
          onTimeUpdate={(e) => setTime((e.currentTarget as HTMLVideoElement).currentTime)}
          onLoadedMetadata={(e) => {
            const v = e.currentTarget;
            v.volume = volume;
            v.muted = muted;
            setDuration(v.duration);
          }}
          onDurationChange={(e) => setDuration((e.currentTarget as HTMLVideoElement).duration)}
          onVolumeChange={(e) => {
            const v = e.currentTarget as HTMLVideoElement;
            setVolume(v.volume);
            setMuted(v.muted);
          }}
        />
      ) : (
        <img key={src} src={src} alt={caption ?? ""} draggable={false} onError={() => setBroken(true)} />
      )}
      <div class="viewer-bar">
        {hdr && <strong>HDR</strong>}
        {caption && <span>{caption}</span>}
        {count > 1 && (
          <span class="t-num">
            {i + 1} / {count}
          </span>
        )}
      </div>
      {isVideo && flash && <div class="vplayer-flash t-num">{flash}</div>}
      {isVideo && !broken && (
        <div class="vplayer glass">
          <button type="button" class="vplayer-btn" tabIndex={-1} onClick={() => run({ kind: "toggle" })} aria-label={playing ? t("viewer.pause") : t("viewer.play")}>
            {ended ? <RotateCcw /> : playing ? <Pause /> : <Play />}
          </button>
          <span class="vplayer-time t-num">{formatClock(time)}</span>
          <div class="vplayer-track" onClick={seekTo} role="slider" aria-valuemin={0} aria-valuemax={duration} aria-valuenow={time} aria-label={t("viewer.positionAria")}>
            <div class="vplayer-fill" style={{ width: `${pct}%` }} />
            <div class="vplayer-knob" style={{ left: `${pct}%` }} />
          </div>
          <span class="vplayer-time t-num">{formatClock(duration)}</span>
          <button type="button" class="vplayer-btn" tabIndex={-1} onClick={() => run({ kind: "mute" })} aria-label={t("viewer.soundAria")}>
            <VolIcon />
          </button>
          <span class="vplayer-vol t-num">{muted ? "0" : Math.round(volume * 100)}%</span>
        </div>
      )}
    </div>
  );
}
