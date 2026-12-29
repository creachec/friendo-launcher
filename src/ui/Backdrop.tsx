import { signal } from "@preact/signals";
import { useEffect, useState } from "preact/hooks";
import type { GameRecord } from "../types";
import { favoriteGames, recentGames, resolveGameArtwork } from "../state/appStore";
import { FadeArt } from "./FadeArt";
import { HdrArt, hdrStatus } from "./HdrSurface";
import { topScreen } from "../nav/router";
import { BackgroundStage } from "../theme/webgl/BackgroundStage";
import type { ResolvedTheme } from "../theme/manifest";
import { legacyPresetFor, themePicture } from "../theme/manifest";
import { launchedAt, settings, standbyActive } from "../state/appStore";
import { Clip, useGameClip, useReducedMotion } from "../views/downloads/catalogUi";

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
  /** Focused game eligible for silent gameplay clip on Início (never on system screens). */
  clipGame?: GameRecord | null;
  /** False on non-game menus (Ajustes, Onboarding, Contas, Mídia...) so game art never bleeds behind them. */
  allowGameBackdrop?: boolean;
  /** The home screen's first section is open, alone or under an overlay. */
  onStart?: boolean;
  onHome?: boolean;
}

type NukeModule = typeof import("../theme/webgl/nuke/NukeStage");
const nukeModule = signal<NukeModule | null>(null);

/** Nuke's scene is its own download: the other themes never load it. */
function NukeSky({ theme, ...stage }: { theme: ResolvedTheme } & Omit<Parameters<NukeModule["NukeStage"]>[0], "palette">) {
  useEffect(() => {
    if (nukeModule.value) return;
    import("../theme/webgl/nuke/NukeStage").then((m) => (nukeModule.value = m), () => {});
  }, []);
  const Stage = nukeModule.value?.NukeStage;
  return (
    <div class="nuke-sky" data-aside={stage.aside}>
      <div class="nuke-still" style={{ backgroundImage: `url("${themePicture(theme.manifest, theme.palette.id)}")` }} />
      {Stage && <Stage palette={theme.palette} {...stage} />}
    </div>
  );
}

/** How long the detonation may go on after the game took over. */
const FINALE_MS = 1300;
function useFinale(enabled: boolean): boolean {
  const at = launchedAt.value;
  const [over, setOver] = useState(at);
  useEffect(() => {
    if (!at) return;
    const timer = window.setTimeout(() => setOver(at), FINALE_MS);
    return () => window.clearTimeout(timer);
  }, [at]);
  return enabled && at !== over;
}

function Wallpaper({ theme, heroUrl, clip, clipKey, live, allowGameBackdrop = true }: BackdropProps & { clip?: string | null; clipKey?: string; live: boolean }) {
  const mode = settings.value.wallpaperMode;
  const base = `/themes/${theme.manifest.id}.webp`;
  const [broken, setBroken] = useState<string | null>(null);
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
  const art = next === broken ? base : next;
  const showClip = allowGameBackdrop && mode !== "theme" && Boolean(clip);
  return (
    <div class={`wallpaper${live ? " live" : ""}`} data-video={showClip ? "" : undefined}>
      {live && settings.value.particlesEnabled && <span class="wallpaper-dust" />}
      {/* Leaving the game screens drops the game art at once instead of fading it. */}
      <FadeArt key={String(allowGameBackdrop)} src={art} initial={base} delay={art === base ? 0 : 180} onError={() => { if (art !== base) setBroken(art); }} />
      {showClip && clip && <Clip key={clipKey ?? clip} src={clip} paused={!live} class="bg-hero-clip" />}
      <HdrArt src={art} />
    </div>
  );
}

/** The background is part of the theme: streaks, WebGL silk, CRT... */
export function Backdrop({ theme, heroUrl, clipGame = null, allowGameBackdrop = true, onStart = false, onHome = false }: BackdropProps) {
  const s = settings.value;
  const reduced = useReducedMotion();
  const [hidden, setHidden] = useState(document.hidden);
  const [settled, setSettled] = useState(false);
  useEffect(() => {
    const changed = () => setHidden(document.hidden);
    document.addEventListener("visibilitychange", changed);
    return () => document.removeEventListener("visibilitychange", changed);
  }, []);
  const kind = theme.manifest.background.kind;
  const moving = !reduced;
  const finale = useFinale(kind === "nuke" && moving);
  const idle = hidden || (standbyActive.value && !finale) || ["viewer", "stream", "idle"].includes(topScreen.value.id);
  const live = moving && !idle;
  const homeClipEligible =
    allowGameBackdrop &&
    onStart &&
    live &&
    theme.manifest.background.heroArt &&
    !(kind === "nuke" && (onHome || finale)) &&
    (kind !== "wallpaper" || s.wallpaperMode !== "theme");
  const clip = useGameClip(homeClipEligible ? clipGame : null, { active: homeClipEligible, delayMs: 650 });
  useEffect(() => {
    if (!heroUrl || idle) setSettled(false);
  }, [heroUrl, idle]);
  if (idle) return <div class="bg-layer" aria-hidden="true" />;
  const video = kind === "video" ? theme.palette.video : undefined;
  // On its home screen Nuke is the picture; the game page still gets the game's art.
  const hero = allowGameBackdrop && kind !== "wallpaper" && !(kind === "nuke" && (onHome || finale)) && theme.manifest.background.heroArt ? heroUrl : null;
  // The silk keeps drawing until the art really covers it, then stops costing anything.
  const covered = kind === "silk" && Boolean(hero) && settled;
  const clipKey = clipGame && clip ? `${clipGame.id}:${clip}` : undefined;
  return (
    <div class="bg-layer" aria-hidden="true">
      {kind === "wallpaper" ? (
        <Wallpaper theme={theme} heroUrl={allowGameBackdrop ? heroUrl : null} clip={clip} clipKey={clipKey} allowGameBackdrop={allowGameBackdrop} live={live && topScreen.value.id === "home"} />
      ) : kind === "nuke" ? (
        <NukeSky
          theme={theme}
          mode="quality"
          still={!moving}
          paused={Boolean(hero) && settled}
          aside={onStart}
          embers={s.particlesEnabled}
          wideGamut={hdrStatus.value === "extended"}
        />
      ) : video ? (
        live && (
          <VideoBackground
            src={video}
            fallback={`linear-gradient(160deg, ${theme.palette.artB}, ${theme.palette.artC})`}
          />
        )
      ) : kind === "streaks" ? (
        <Streaks />
      ) : !live || covered ? null : (
        <BackgroundStage
          theme={legacyPresetFor(theme)}
          heroUrl={null}
          // Palco's silk is meant to be discreet: no bokeh bubbles behind the art.
          particlesEnabled={(kind === "wave" || kind === "video") && s.particlesEnabled && !reduced}
          crtDimEnabled={kind === "crt" || s.crtDimEnabled}
          performanceMode="quality"
          standbyActive={standbyActive.value}
          wideGamut={hdrStatus.value === "extended"}
          dimHero={false}
        />
      )}
      {(hero || (allowGameBackdrop && kind !== "wallpaper" && clip)) && (
        <>
          <div class="bg-hero">
            {hero && <FadeArt src={hero} onSettled={() => setSettled(true)} onError={() => setSettled(false)} />}
            {clip && <Clip key={clipKey} src={clip} paused={!live} class="bg-hero-clip" />}
          </div>
          {hero && <HdrArt src={hero} />}
          <div class="bg-hero-scrim" data-video={clip ? "" : undefined} />
        </>
      )}
    </div>
  );
}
