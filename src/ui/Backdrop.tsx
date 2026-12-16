import { useEffect, useState } from "preact/hooks";
import { favoriteGames, recentGames, resolveGameArtwork } from "../state/appStore";
import { HdrArt, hdrStatus } from "./HdrSurface";
import { topScreen } from "../nav/router";
import { BackgroundStage } from "../theme/webgl/BackgroundStage";
import type { ResolvedTheme } from "../theme/manifest";
import { legacyPresetFor } from "../theme/manifest";
import { settings, standbyActive } from "../state/appStore";

const BUBBLES = [
  { left: "8%", top: "62%", size: 9, delay: 0 },
  { left: "22%", top: "18%", size: 5, delay: -6 },
  { left: "71%", top: "12%", size: 12, delay: -11 },
  { left: "86%", top: "58%", size: 6, delay: -3 },
  { left: "48%", top: "78%", size: 7, delay: -15 },
];

/** Cristal: diagonal light streaks and glass bubbles, pure CSS (no WebGL). */
function Streaks() {
  return (
    <div class="bg-streaks">
      <div class="rays">
        <i class="ray" />
        <i class="ray" />
        <i class="ray" />
        <i class="ray" />
      </div>
      {settings.value.particlesEnabled && BUBBLES.map((b, i) => (
        <b
          key={i}
          class="bubble"
          style={{ left: b.left, top: b.top, width: `${b.size}rem`, height: `${b.size}rem`, animationDelay: `${b.delay}s` }}
        />
      ))}
    </div>
  );
}

/**
 * Looping video background (XOrA waves, iiSU grid, Usagi). Unmounted while a game runs
 * (standby) so it costs nothing; replaced by the theme palette with reduced motion.
 */
function VideoBackground({ src, fallback }: { src: string; fallback: string }) {
  return (
    <div class="bg-video" style={{ background: fallback }}>
      <video
        key={src}
        src={src}
        muted
        loop
        autoPlay
        playsInline
        preload="auto"
        disablePictureInPicture
      />
    </div>
  );
}

export interface BackdropProps {
  theme: ResolvedTheme;
  /** Hero art of the focused game (themes with `background.heroArt`). */
  heroUrl?: string | null;
  /** False on non-game menus (Ajustes, Onboarding, Contas, Mídia...) so game art never bleeds behind them. */
  allowGameBackdrop?: boolean;
}

function Wallpaper({ theme, heroUrl, live, allowGameBackdrop = true }: BackdropProps & { live: boolean }) {
  const mode = settings.value.wallpaperMode;
  const base = `/themes/${theme.manifest.id}.webp`;
  const [shown, setShown] = useState<string | null>(null);
  const [rotation, setRotation] = useState<string | null>(null);
  const pool = allowGameBackdrop ? [...favoriteGames.value, ...recentGames.value] : [];
  const cycle = Array.from(new Set([base, ...pool.flatMap(g => {
    const hero = resolveGameArtwork(g,"hero");
    return hero ? [hero] : [];
  })])).slice(0, 12);
  const key = cycle.join("\n");
  useEffect(() => {
    setRotation(null);
    if (!allowGameBackdrop || !live || mode !== "dynamic" || cycle.length < 2) return;
    let i = heroUrl ? 0 : 1;
    const timer = window.setInterval(() => setRotation(cycle[i++ % cycle.length]), 24000);
    return () => window.clearInterval(timer);
  }, [key, live, mode, heroUrl, allowGameBackdrop]);
  const next = !allowGameBackdrop || mode === "theme" ? base : rotation || heroUrl || base;
  useEffect(() => {
    // Wait out rapid D-pad navigation. Only one pending artwork decode.
    const id = window.setTimeout(() => setShown(next), next === base ? 0 : 180);
    return () => window.clearTimeout(id);
  }, [next]);
  return (
    <div class={`wallpaper${live ? " live" : ""}`}>
      {live && settings.value.particlesEnabled && <span class="wallpaper-dust" />}
      <img key={shown || base} src={shown || base} alt="" decoding="async" onError={() => setShown(base)} />
      <HdrArt src={shown || base} />
    </div>
  );
}

/** The background is part of the theme: streaks, WebGL silk, CRT... */
export function Backdrop({ theme, heroUrl, allowGameBackdrop = true }: BackdropProps) {
  const s = settings.value;
  const [hidden, setHidden] = useState(document.hidden);
  useEffect(() => {
    const changed = () => setHidden(document.hidden);
    document.addEventListener("visibilitychange", changed);
    return () => document.removeEventListener("visibilitychange", changed);
  }, []);
  const kind = theme.manifest.background.kind;
  const idle = hidden || standbyActive.value || ["viewer", "stream", "idle"].includes(topScreen.value.id);
  const live = !s.reduceMotion && s.performanceMode !== "performance" && !idle;
  if (idle) return <div class="bg-layer" aria-hidden="true" />;
  const video = kind === "video" ? theme.palette.video : undefined;
  return (
    <div class="bg-layer" aria-hidden="true">
      {kind === "wallpaper" ? (
        <Wallpaper theme={theme} heroUrl={allowGameBackdrop ? heroUrl : null} allowGameBackdrop={allowGameBackdrop} live={live && topScreen.value.id === "home"} />
      ) : video ? (
        live && (
          <VideoBackground
            src={video}
            fallback={`linear-gradient(160deg, ${theme.palette.artB}, ${theme.palette.artC})`}
          />
        )
      ) : kind === "streaks" ? (
        <Streaks />
      ) : !live || (kind === "silk" && heroUrl) ? null : (
        <BackgroundStage
          theme={legacyPresetFor(theme)}
          heroUrl={null}
          // Palco's silk is meant to be discreet: no bokeh bubbles behind the art.
          particlesEnabled={(kind === "wave" || kind === "video") && s.particlesEnabled && !s.reduceMotion}
          crtDimEnabled={kind === "crt" || s.crtDimEnabled}
          performanceMode={s.performanceMode}
          standbyActive={standbyActive.value}
          wideGamut={hdrStatus.value === "extended"}
          dimHero={false}
        />
      )}
      {allowGameBackdrop && kind !== "wallpaper" && theme.manifest.background.heroArt && heroUrl && (
        <>
          <div class="bg-hero" key={heroUrl} style={{ backgroundImage: `url("${heroUrl}")` }} />
          <HdrArt src={heroUrl} />
          <div class="bg-hero-scrim" />
        </>
      )}
    </div>
  );
}
