import { useEffect, useState } from "preact/hooks";
import * as api from "../api/tauri";
import { focusedId } from "../nav/focus";
import { topScreen } from "../nav/router";
import { stageGame } from "../shell/stage";
import { activeSession, settings } from "../state/appStore";
import { soundEngine } from "./soundEngine";

// A single download can finish after the cursor moved. Do not queue a
// downloader for every game the controller crossed on the way there.
let inFlight: Promise<api.GameTheme | null> | null = null;

export async function themeForFocus(id:string, download:boolean, active:()=>boolean) {
  const cached = await api.getGameTheme(id);
  if (cached || !download || !active()) return cached;
  while (inFlight) {
    await inFlight.catch(() => null);
    if (!active()) return null;
  }
  inFlight = api.getGameTheme(id,true);
  try {
    return await inFlight;
  } finally {
    inFlight = null;
  }
}

export function GameThemePlayer({ enabled }:{ enabled:boolean }) {
  const [visible, setVisible] = useState(!document.hidden);
  useEffect(() => {
    const visibility = () => setVisible(!document.hidden);
    document.addEventListener("visibilitychange",visibility);
    return () => document.removeEventListener("visibilitychange",visibility);
  },[]);
  const screen = topScreen.value;
  const game = stageGame.value;
  const focus = focusedId.value ?? "";
  const s = settings.value;
  const onGame = screen.id === "game" ? screen.params.gameId === game?.id :
    (screen.id === "home" || screen.id === "search") && !!game && (
      focus.endsWith(":" + game.id) || focus.startsWith("hero:") ||
      focus === "ps-play" || focus === "ps-more" || focus === "console-media"
    );
  const id = enabled && onGame && visible && !activeSession.value && s.gameThemesEnabled &&
    s.bgmVolume > .01 && game?.provider !== "windows_app" ? game?.id : null;
  const local = game?.soundbitePath;
  const download = s.downloadGameThemes;
  useEffect(() => {
    if (!id) {
      soundEngine.stopSoundbite(!enabled || !visible || !!activeSession.peek());
      return;
    }
    soundEngine.waitForNextTheme();
    let alive = true;
    const timer = window.setTimeout(async () => {
      const track = local || (await themeForFocus(id,download,()=>alive).catch(() => null))?.path;
      if (alive && !document.hidden && !activeSession.peek() && track) {
        soundEngine.playSoundbite(api.toAssetUrl(track),true);
      }
    }, 850);
    return () => {
      alive = false;
      window.clearTimeout(timer);
      soundEngine.cancelPendingTheme();
    };
  }, [id,local,download]);
  useEffect(() => () => soundEngine.stopSoundbite(true), []);
  return null;
}
