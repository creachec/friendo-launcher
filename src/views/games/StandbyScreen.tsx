import { useEffect, useState } from "preact/hooks";
import { CircleStop, Gamepad2, Radio, Square } from "lucide-preact";
import type { ScreenProps } from "../../shell/Outlet";
import * as api from "../../api/tauri";
import { localizeBackendText, localizeError, t } from "../../i18n";
import { activeSession, completeSessionWithRecap, formatSessionHms, voiceCall } from "../../state/appStore";
import { useScreenActions } from "../../nav/dispatch";
import { Button, iconStroke } from "../../ui/controls";
import { useHints } from "../../ui/hints";
import { pushToast } from "../../ui/toast";
import { askConfirm } from "../system/ConfirmDialog";

/** While a game runs the launcher rests here (background paused, ~30 MB). */
export function StandbyScreen(_: ScreenProps) {
  const session = activeSession.value;
  const [now, setNow] = useState(Date.now());
  const [stream, setStream] = useState<api.GameStreamState>({ live: false, audio: false });
  useEffect(() => {
    // Nobody sees the clock behind the game: tick only while the window is on screen.
    const tick = () => { if (!document.hidden) setNow(Date.now()); };
    const t = window.setInterval(tick, 1000);
    document.addEventListener("visibilitychange", tick);
    void api.getGameStream().then(setStream);
    // Keep the promise: cleanup must still unlisten if `listen` resolves after unmount.
    const off = api.subscribeEvent<api.GameStreamState>("game-stream-state", setStream);
    return () => {
      window.clearInterval(t);
      document.removeEventListener("visibilitychange", tick);
      void off.then((u) => u()).catch(() => {});
    };
  }, []);
  const vc = voiceCall.value;
  const startStream = async () => {
    if (!vc.connected || !vc.roomName) return;
    try {
      const s = await api.startGameStream({ channelId: vc.roomName, channelName: vc.channelName ?? t("standby.roomFallbackCap"), audio: true });
      setStream(s);
      if (s.error) pushToast({ kind: "error", title: t("standby.streamNotStarted"), body: localizeBackendText(s.error) });
    } catch (err) {
      pushToast({ kind: "error", title: t("standby.streamNotStarted"), body: localizeError(err) });
    }
  };
  // B does nothing here: the game is still running.
  useScreenActions((a) => a === "back");
  useHints([{ action: "guide", label: t("standby.inGameMenu") }]);

  if (!session) return null;
  const elapsed = Math.max(0, session.elapsedMs, now - session.startedAt);
  const stage = session.loadingStage ?? "running";
  const isLaunching = stage === "launching";
  const isLoading = stage === "loading";
  const isStarting = isLaunching || isLoading;
  const stageLabel = isLaunching ? t("standby.stageLaunching") : isLoading ? t("standby.stageLoading") : t("standby.stageRunning");
  const loadingNote = session.loadingNote ? localizeBackendText(session.loadingNote) : t("standby.defaultLoadingNote");
  const slowLoading = isStarting && elapsed >= 12_000;

  return (
    <div class="standby">
      <div class="standby-card glass">
        <Gamepad2
          class="big"
          aria-hidden="true"
          strokeWidth={iconStroke()}
          style={{ width: "4.5rem", height: "4.5rem", color: "var(--accent)" }}
        />
        <span class="t-label">{stageLabel}</span>
        <h1 class="t-hero">{session.gameTitle}</h1>
        <span class="t-title t-num">{formatSessionHms(elapsed)}</span>
        {isStarting && (
          <>
            <progress
              class="standby-progress"
              aria-label={isLaunching ? t("standby.launchingAria", { title: session.gameTitle }) : t("standby.loadingAria", { title: session.gameTitle })}
              style={{ inlineSize: "min(24rem, 100%)", accentColor: "var(--accent)" }}
            />
            <p class="t-body" style={{ margin: 0, color: "var(--text-dim)", maxWidth: "42rem" }}>
              {loadingNote}
            </p>
            {slowLoading && (
              <span class="t-caption">
                {t("standby.slowLoading")}
              </span>
            )}
          </>
        )}
        {(stream.live || stream.starting || stream.status === "reconnecting" || stream.status === "connecting") && (
          <span class="t-caption">
            {stream.status === "reconnecting"
              ? t("standby.reconnectingStream")
              : stream.live
                ? stream.firstFrameSent
                  ? t("standby.live")
                  : t("standby.connectedWaitingFrame")
                : t("standby.connecting")}{" "}
            {t("standby.inChannel", { channel: stream.channelName ?? "" })}
            {stream.fps ? ` · ${stream.fps} FPS` : ""}
            {stream.bitrateKbps ? ` · ${(stream.bitrateKbps / 1000).toFixed(1)} Mbps` : ""}
          </span>
        )}
        {stream.status === "error" && stream.error && (
          <span class="t-caption" role="alert">{t("standby.streamError", { error: localizeBackendText(stream.error) })}</span>
        )}
        <div class="hero-actions">
          {stream.live || stream.starting || stream.status === "reconnecting" || stream.status === "connecting" ? (
            <Button id="sb:stream" label={t("standby.stopStream")} icon={CircleStop} onConfirm={async () => setStream(await api.stopGameStream())} />
          ) : (
            vc.connected &&
            vc.roomName && <Button id="sb:stream" label={t("standby.streamIn", { channel: vc.channelName ?? t("standby.roomFallback") })} icon={Radio} onConfirm={() => void startStream()} />
          )}
          <Button
            id="sb:end"
            label={t("standby.endSession")}
            icon={Square}
            autoFocus
            onConfirm={() =>
              askConfirm({
                title: t("standby.endSessionConfirmTitle", { title: session.gameTitle }),
                body: t("standby.endSessionConfirmBody"),
                confirmLabel: t("standby.endSessionBtn"),
                onConfirm: async () => {
                  try {
                    const recap = await api.forceEndSession();
                    if (recap) completeSessionWithRecap(recap);
                    else activeSession.value = null;
                  } catch (err) {
                    pushToast({ kind: "error", title: t("standby.endSessionError"), body: localizeError(err) });
                  }
                },
              })
            }
          />
        </div>
      </div>
    </div>
  );
}
