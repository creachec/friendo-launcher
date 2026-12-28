import { useCallback, useEffect, useRef, useState } from "preact/hooks";
import { t, type TranslationKey } from "../i18n";
import { soundEngine } from "../audio/soundEngine";

export interface BootSplashProps {
  /** False while settings & library are still hydrating from SQLite. */
  hydrated?: boolean;
  displayName?: string;
  welcomeVoiceCueEnabled?: boolean;
  /** Incremented by the shell when the user presses a controller button to skip. */
  skipTick?: number;
  onComplete: () => void;
}

const PROTOCOL_LINE_KEYS: TranslationKey[] = [
  "boot.protocol.0",
  "boot.protocol.1",
  "boot.protocol.2",
];

export function BootSplash({
  hydrated = true,
  displayName,
  welcomeVoiceCueEnabled = true,
  skipTick = 0,
  onComplete,
}: BootSplashProps) {
  const effectiveName = displayName || t("common.playerDefault");
  const [stepIdx, setStepIdx] = useState(0);
  const [fadingOut, setFadingOut] = useState(false);
  const completedRef = useRef(false);
  const fadingRef = useRef(false);
  const welcomePlayedRef = useRef(false);
  const initialSkipTickRef = useRef(skipTick);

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

    const t1 = window.setTimeout(() => setStepIdx(1), 520);
    const t2 = window.setTimeout(() => setStepIdx(2), 1280);
    const t3 = window.setTimeout(() => {
      if (fadingRef.current || completedRef.current) return;
      fadingRef.current = true;
      setFadingOut(true);
    }, 2050);
    const t4 = window.setTimeout(finishOnce, 2400);

    const onKey = () => triggerSkip(false);
    window.addEventListener("keydown", onKey, { once: true });

    return () => {
      window.clearTimeout(t1);
      window.clearTimeout(t2);
      window.clearTimeout(t3);
      window.clearTimeout(t4);
      window.removeEventListener("keydown", onKey);
    };
  }, [hydrated, welcomeVoiceCueEnabled, finishOnce, triggerSkip]);

  useEffect(() => {
    if (skipTick !== initialSkipTickRef.current) {
      triggerSkip(true);
    }
  }, [skipTick, triggerSkip]);

  const handleSkip = () => triggerSkip(true);

  return (
    <div
      data-boot-splash=""
      data-hydrated={hydrated ? "true" : "false"}
      role="status"
      aria-live="polite"
      onClick={handleSkip}
      style={{
        position: "fixed",
        inset: 0,
        zIndex: 500,
        display: "flex",
        flexDirection: "column",
        alignItems: "center",
        justifyContent: "center",
        background: "#0a0b0e",
        color: "#f1f1f3",
        overflow: "hidden",
        cursor: hydrated ? "pointer" : "default",
        opacity: fadingOut ? 0 : 1,
        transition: "opacity 320ms cubic-bezier(0.2, 0.8, 0.2, 1)",
      }}
    >
      {/* Sweeping Palco diagonal wine light beam */}
      <div
        aria-hidden="true"
        style={{
          position: "absolute",
          inset: "-20% -30%",
          background:
            "linear-gradient(108deg, transparent 36%, rgba(92, 13, 26, 0.55) 48%, rgba(216, 48, 75, 0.28) 52%, transparent 64%)",
          animation: "fl-boot-beam 2.5s cubic-bezier(0.2, 0.8, 0.2, 1) forwards",
          pointerEvents: "none",
        }}
      />

      {/* Subtle architectural stage framing lines */}
      <div
        aria-hidden="true"
        style={{
          position: "absolute",
          inset: "28px",
          border: "1px solid rgba(243, 230, 209, 0.1)",
          borderRadius: "24px",
          pointerEvents: "none",
        }}
      />

      {/* Friendo Voice Emblem */}
      <div
        class="fl-anim-slide-up"
        style={{
          display: "flex",
          flexDirection: "column",
          alignItems: "center",
          gap: "22px",
          zIndex: 2,
          textAlign: "center",
          padding: "0 24px",
        }}
      >
        <div
          style={{
            width: "84px",
            height: "84px",
            borderRadius: "24px",
            background: "linear-gradient(145deg, #5c0d1a 0%, #d8304b 100%)",
            border: "1.5px solid rgba(243, 230, 209, 0.45)",
            display: "flex",
            alignItems: "center",
            justifyContent: "center",
            boxShadow: "0 20px 56px rgba(216, 48, 75, 0.32)",
          }}
        >
          <svg width="46" height="46" viewBox="0 0 48 48" fill="none" aria-hidden="true">
            <path
              d="M12 10H36V16.5H19V22.5H32.5V29H19V38H12V10Z"
              fill="#f3e6d1"
            />
            <circle cx="34.5" cy="34.5" r="4.5" fill="#f3e6d1" opacity="0.92" />
          </svg>
        </div>

        <div>
          <p
            class="fl-stage-label"
            style={{
              margin: "0 0 8px",
              fontSize: "12px",
              letterSpacing: "0.28em",
              color: "#e2cca8",
            }}
          >
            {t("boot.subtitle")}
          </p>
          <h1
            class="fl-serif"
            style={{
              margin: 0,
              fontSize: "clamp(38px, 5vw, 56px)",
              color: "#f3e6d1",
            }}
          >
            Friendo Launcher
          </h1>
        </div>

        {/* Protocol sequence status */}
        <div
          style={{
            marginTop: "8px",
            minHeight: "54px",
            display: "flex",
            flexDirection: "column",
            alignItems: "center",
            gap: "12px",
          }}
        >
          <div
            class="fl-stage-label"
            style={{
              fontSize: "15px",
              letterSpacing: "0.14em",
              color: stepIdx >= 1 ? "#f3e6d1" : "#aeb3a2",
            }}
          >
            {t(PROTOCOL_LINE_KEYS[stepIdx])}
          </div>

          {hydrated && stepIdx >= 1 && (
            <div style={{ fontSize: "13px", color: "#a6a9b1" }}>
              {t("boot.activeProfile")} <strong style={{ color: "#f3e6d1" }}>{effectiveName}</strong>
            </div>
          )}
        </div>

        {/* Progress track */}
        <div
          style={{
            width: "260px",
            height: "4px",
            borderRadius: "999px",
            background: "rgba(255, 255, 255, 0.1)",
            overflow: "hidden",
          }}
        >
          <div
            style={{
              height: "100%",
              width: !hydrated ? "22%" : stepIdx === 0 ? "36%" : stepIdx === 1 ? "72%" : "100%",
              background: "linear-gradient(90deg, #a0142c 0%, #d8304b 60%, #f3e6d1 100%)",
              borderRadius: "999px",
              transition: "width 520ms cubic-bezier(0.2, 0.8, 0.2, 1)",
            }}
          />
        </div>
      </div>

      {hydrated && (
        <button
          type="button"
          onClick={(e) => {
            e.stopPropagation();
            handleSkip();
          }}
          style={{
            position: "absolute",
            bottom: "38px",
            background: "transparent",
            border: "1px solid rgba(243, 230, 209, 0.22)",
            color: "#a6a9b1",
            borderRadius: "999px",
            padding: "6px 16px",
            fontSize: "12px",
            cursor: "pointer",
          }}
        >
          {t("boot.skip")}
        </button>
      )}
    </div>
  );
}
