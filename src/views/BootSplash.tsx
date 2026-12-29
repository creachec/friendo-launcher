import { useCallback, useEffect, useRef, useState } from "preact/hooks";
import { t } from "../i18n";
import { soundEngine } from "../audio/soundEngine";
import "../ui/boot.css";

export interface BootSplashProps {
  /** False while settings & library are still hydrating from SQLite. */
  hydrated?: boolean;
  displayName?: string;
  welcomeVoiceCueEnabled?: boolean;
  /** Incremented by the shell when the user presses a controller button to skip. */
  skipTick?: number;
  /** The very first opening: the mark draws itself and takes its place in the setup. */
  first?: boolean;
  reduceMotion?: boolean;
  onComplete: () => void;
}

/** When the picture leaves and when the launcher takes over, from the moment the data is in. */
const TIMES = { first: [4500, 4800], again: [2050, 2400], still: [250, 400] } as const;

export function BootSplash({
  hydrated = true,
  displayName,
  welcomeVoiceCueEnabled = true,
  skipTick = 0,
  first = false,
  reduceMotion = false,
  onComplete,
}: BootSplashProps) {
  const [fadingOut, setFadingOut] = useState(false);
  const completedRef = useRef(false);
  const fadingRef = useRef(false);
  const welcomePlayedRef = useRef(false);
  const initialSkipTickRef = useRef(skipTick);
  const kind = reduceMotion ? "still" : first ? "first" : "again";

  const finishOnce = useCallback(() => {
    if (completedRef.current) return;
    completedRef.current = true;
    onComplete();
  }, [onComplete]);

  const triggerSkip = useCallback((playTick: boolean) => {
    if (!hydrated || fadingRef.current || completedRef.current) return;
    fadingRef.current = true;
    if (playTick) soundEngine.playTick(1);
    setFadingOut(true);
    window.setTimeout(finishOnce, 150);
  }, [hydrated, finishOnce]);

  useEffect(() => {
    if (!hydrated) return;
    if (welcomeVoiceCueEnabled && !welcomePlayedRef.current) {
      welcomePlayedRef.current = true;
      soundEngine.playWelcomeCue();
    }
    const [out, done] = TIMES[kind];
    const leave = window.setTimeout(() => {
      if (fadingRef.current || completedRef.current) return;
      fadingRef.current = true;
      setFadingOut(true);
    }, out);
    const end = window.setTimeout(finishOnce, done);
    const onKey = () => triggerSkip(false);
    window.addEventListener("keydown", onKey, { once: true });
    return () => {
      window.clearTimeout(leave);
      window.clearTimeout(end);
      window.removeEventListener("keydown", onKey);
    };
  }, [hydrated, welcomeVoiceCueEnabled, kind, finishOnce, triggerSkip]);

  useEffect(() => {
    if (skipTick !== initialSkipTickRef.current) triggerSkip(true);
  }, [skipTick, triggerSkip]);

  return (
    <div
      class="boot"
      data-boot-splash=""
      data-hydrated={hydrated ? "true" : "false"}
      data-kind={hydrated ? kind : undefined}
      data-out={fadingOut ? "" : undefined}
      role="status"
      aria-live="polite"
      aria-label="Friendo Launcher"
      onClick={() => triggerSkip(true)}
    >
      <i class="boot-ribbon" aria-hidden="true" />
      <svg class="boot-mark" viewBox="0 0 48 48" fill="none" aria-hidden="true">
        <circle class="boot-dot" cx="24" cy="24" r="4" />
        <circle class="boot-ring" cx="24" cy="24" r="19" pathLength="1" />
        <path class="boot-plus" d="M24 14.5v19M14.5 24h19" />
      </svg>
      <div class="boot-word" aria-hidden="true">
        <strong>Friendo Launcher</strong>
        {hydrated && !first && <span>{displayName ? t("boot.hello", { name: displayName }) : t("boot.helloNobody")}</span>}
      </div>
      {hydrated && (
        <button
          type="button"
          class="boot-skip"
          onClick={(e) => {
            e.stopPropagation();
            triggerSkip(true);
          }}
        >
          {t("boot.skip")}
        </button>
      )}
    </div>
  );
}
