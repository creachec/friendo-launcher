import { useEffect, useState } from "preact/hooks";
import { CircleStop, Gamepad2, Radio, Square } from "lucide-preact";
import type { ScreenProps } from "../../shell/Outlet";
import * as api from "../../api/tauri";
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
      const s = await api.startGameStream({ channelId: vc.roomName, channelName: vc.channelName ?? "Sala", audio: true });
      setStream(s);
      if (s.error) pushToast({ kind: "error", title: "Transmissão não começou", body: s.error });
    } catch (err) {
      pushToast({ kind: "error", title: "Transmissão não começou", body: String(err) });
    }
  };
  // B does nothing here: the game is still running.
  useScreenActions((a) => a === "back");
  useHints([{ action: "guide", label: "Menu no jogo" }]);

  if (!session) return null;
  const elapsed = Math.max(session.elapsedMs, now - session.startedAt);
  return (
    <div class="standby">
      <div class="standby-card glass">
        <Gamepad2 class="big" strokeWidth={iconStroke()} style={{ width: "4.5rem", height: "4.5rem", color: "var(--accent)" }} />
        <span class="t-label">Jogando agora</span>
        <h1 class="t-hero">{session.gameTitle}</h1>
        <span class="t-title t-num">{formatSessionHms(elapsed)}</span>
        {(stream.live || stream.starting) && (
          <span class="t-caption">{stream.live ? "Transmitindo" : "Conectando"} em {stream.channelName}</span>
        )}
        <div class="hero-actions">
          {stream.live || stream.starting ? (
            <Button id="sb:stream" label="Parar transmissão" icon={CircleStop} onConfirm={async () => setStream(await api.stopGameStream())} />
          ) : (
            vc.connected &&
            vc.roomName && <Button id="sb:stream" label={`Transmitir em ${vc.channelName ?? "sala"}`} icon={Radio} onConfirm={() => void startStream()} />
          )}
          <Button
            id="sb:end"
            label="Encerrar sessão"
            icon={Square}
            autoFocus
            onConfirm={() =>
              askConfirm({
                title: `Encerrar ${session.gameTitle}?`,
                body: "Use quando o jogo já fechou e o launcher não percebeu. O tempo de jogo é salvo.",
                confirmLabel: "Encerrar",
                onConfirm: async () => {
                  try {
                    const recap = await api.forceEndSession();
                    if (recap) completeSessionWithRecap(recap);
                    else activeSession.value = null;
                  } catch (err) {
                    pushToast({ kind: "error", title: "Não foi possível encerrar", body: String(err) });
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
