import { t } from "../i18n";
import { inputSource } from "../nav/input";
import { popScreen, pushScreen, topScreen } from "../nav/router";
import { activeSession, bootDone } from "../state/appStore";
import { undoLast } from "../state/undo";
import { focusDeskSearch } from "../views/games/DeskHome";
import { openPalette } from "../views/system/Palette";
import { pushToast } from "../ui/toast";

// ============================================================================
// The keys that work on every screen for who has a keyboard. The single keys
// (arrows, Enter, Q, E...) are in src/nav/actions.ts; these all hold Ctrl.
// ============================================================================

/** Screens that own the keyboard: a shortcut would take the user out of them. */
const CLOSED_TO = new Set(["keyboard", "onboarding", "standby", "confirm", "tour"]);

export function runShortcut(e: Pick<KeyboardEvent, "key" | "ctrlKey" | "metaKey" | "altKey" | "shiftKey">, typing: boolean): boolean {
  if (!e.ctrlKey || e.altKey || e.metaKey || !bootDone.peek() || activeSession.peek() || CLOSED_TO.has(topScreen.peek().id)) return false;
  switch (e.key.toLowerCase()) {
    case "k":
    case "p":
      if (topScreen.peek().id === "palette") popScreen();
      else openPalette();
      return true;
    case "f":
      if (topScreen.peek().id !== "home" || !focusDeskSearch()) openPalette();
      return true;
    case "j":
      pushScreen("downloads", { section: "queue" });
      return true;
    case ",":
      pushScreen("settings");
      return true;
    case "z":
      // In a text box Ctrl+Z belongs to the text.
      if (typing || e.shiftKey) return false;
      void undoLast().then((what) => pushToast({ id: "undo", kind: "info", title: what ? t("undo.done") : t("undo.nothing"), body: what ?? undefined })).catch(() => {});
      return true;
    default:
      return false;
  }
}

export function installShortcuts(): () => void {
  const onKey = (e: KeyboardEvent) => {
    if (e.repeat) return;
    const el = e.target as HTMLElement | null;
    const typing = Boolean(el && (el.isContentEditable || /^(INPUT|TEXTAREA)$/.test(el.tagName)));
    if (!runShortcut(e, typing)) return;
    inputSource.value = "keyboard";
    document.documentElement.dataset.input = "keyboard";
    e.preventDefault();
    e.stopPropagation();
  };
  window.addEventListener("keydown", onKey, true);
  return () => window.removeEventListener("keydown", onKey, true);
}
