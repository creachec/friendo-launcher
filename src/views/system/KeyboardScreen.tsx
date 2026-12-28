import { useEffect, useRef, useState } from "preact/hooks";
import { ArrowBigUp, Check, ClipboardPaste, Delete, Space } from "lucide-preact";
import type { ComponentType } from "preact";
import type { ScreenProps } from "../../shell/Outlet";
import * as api from "../../api/tauri";
import { t } from "../../i18n";
import { soundEngine } from "../../audio/soundEngine";
import { useScreenActions } from "../../nav/dispatch";
import { useFocusable } from "../../nav/focus";
import { closeScreen } from "../../nav/router";
import { iconStroke } from "../../ui/controls";
import { useHints } from "../../ui/hints";
import { reportTextInput, settleText } from "../../ui/keyboard";
import { pushToast } from "../../ui/toast";

const LETTERS = [
  ["1", "2", "3", "4", "5", "6", "7", "8", "9", "0"],
  ["q", "w", "e", "r", "t", "y", "u", "i", "o", "p"],
  ["a", "s", "d", "f", "g", "h", "j", "k", "l", "ç"],
  ["z", "x", "c", "v", "b", "n", "m", ",", ".", "-"],
];
const ACCENTS = ["á", "à", "â", "ã", "é", "ê", "í", "ó", "ô", "õ", "ú", "ü"];
const SYMBOLS = [
  ["!", "@", "#", "$", "%", "&", "*", "(", ")", "?"],
  ["+", "-", "=", "/", "\\", ":", ";", "'", '"', "_"],
  ["[", "]", "{", "}", "<", ">", "|", "~", "^", "`"],
  ["€", "£", "°", "º", "ª", "§", "•", "…", "★", "♥"],
];

type Icon = ComponentType<{ strokeWidth?: number | string }>;

function Key(p: { id: string; label?: string; ariaLabel?: string; icon?: Icon; wide?: number; active?: boolean; primary?: boolean; hint?: string; onPress: () => void }) {
  const { ref, props } = useFocusable<HTMLButtonElement>({ id: p.id, group: "kb", onConfirm: p.onPress });
  const I = p.icon;
  return (
    <button
      ref={ref}
      {...props}
      type="button"
      class={`kb-key ${p.primary ? "kb-primary" : ""}`}
      aria-label={p.ariaLabel}
      aria-pressed={p.active ? "true" : undefined}
      style={p.wide ? { gridColumn: `span ${p.wide}` } : undefined}
      data-hint-confirm={p.hint ?? t("common.type")}
    >
      {I && <I strokeWidth={iconStroke()} />}
      {p.label}
    </button>
  );
}

interface KbParams {
  reqId: string;
  title: string;
  initial: string;
  placeholder: string;
  secret: boolean;
  maxLength: number;
  submitLabel: string;
}

function cleanPasted(raw: string): string {
  return raw.replace(/[\r\n\t]+/g, "").trim();
}

/** Big on-screen keyboard: every key reachable with the D-pad; physical typing & Ctrl+V work too. */
export function KeyboardScreen({ entry }: ScreenProps) {
  const p = entry.params as unknown as KbParams;
  const [text, setText] = useState(p.initial);
  const [caps, setCaps] = useState(false);
  const [mode, setMode] = useState<"abc" | "sym" | "acc">("abc");
  const textRef = useRef(text);
  textRef.current = text;
  const done = useRef(false);

  const update = (next: string) => {
    const capped = p.maxLength ? next.slice(0, p.maxLength) : next;
    setText(capped);
    reportTextInput(p.reqId, capped);
  };
  const type = (ch: string) => {
    soundEngine.playTick(1);
    update(textRef.current + (caps ? ch.toUpperCase() : ch));
  };
  const erase = () => {
    if (!textRef.current) return;
    soundEngine.playBack();
    update(textRef.current.slice(0, -1));
  };
  const pasteText = (raw: string | null | undefined) => {
    const cleaned = cleanPasted(raw ?? "");
    if (!cleaned) {
      pushToast({ kind: "info", title: t("keyboard.emptyClipboard") });
      return;
    }
    soundEngine.playConfirm();
    update(textRef.current + cleaned);
  };
  const pasteFromClipboard = async () => {
    let clip: string | null = null;
    if (api.isTauriRuntime()) {
      clip = await api.readClipboardText().catch(() => null);
    }
    if (!clip && typeof navigator !== "undefined" && navigator.clipboard?.readText) {
      clip = await navigator.clipboard.readText().catch(() => null);
    }
    pasteText(clip);
  };
  const submit = () => {
    done.current = true;
    soundEngine.playConfirm();
    settleText(p.reqId, textRef.current);
    closeScreen(entry.key);
  };

  // Backing out (B, or the screen closed from elsewhere) cancels.
  useEffect(() => () => {
    if (!done.current) settleText(p.reqId, null);
  }, []);

  // Physical keyboard: printable keys type, Backspace erases, Enter submits, Ctrl+V pastes, Ctrl+Backspace clears.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && !e.altKey) {
        const lower = e.key.toLowerCase();
        if (lower === "v") {
          e.preventDefault();
          e.stopImmediatePropagation();
          void pasteFromClipboard();
          return;
        }
        if (e.key === "Backspace" || e.key === "Delete") {
          e.preventDefault();
          e.stopImmediatePropagation();
          soundEngine.playBack();
          update("");
          return;
        }
        return;
      }
      if (e.altKey) return;
      if (e.key === "Backspace") erase();
      else if (e.key === "Enter") submit();
      else if (e.key.length === 1) update(textRef.current + e.key);
      else return;
      e.preventDefault();
      e.stopImmediatePropagation();
    };
    const onPaste = (e: ClipboardEvent) => {
      const data = e.clipboardData?.getData("text/plain");
      if (!data) return;
      e.preventDefault();
      e.stopImmediatePropagation();
      pasteText(data);
    };
    window.addEventListener("keydown", onKey, true);
    window.addEventListener("paste", onPaste, true);
    return () => {
      window.removeEventListener("keydown", onKey, true);
      window.removeEventListener("paste", onPaste, true);
    };
  }, []);

  useScreenActions((a) => {
    if (a === "options") return erase(), true;
    if (a === "search") return type(" "), true;
    if (a === "start") return submit(), true;
    if (a === "lt" || a === "lb") return setCaps((c) => !c), true;
    if (a === "rt" || a === "rb") return setMode((m) => (m === "abc" ? "sym" : m === "sym" ? "acc" : "abc")), true;
    return false;
  });
  useHints([
    { action: "options", label: t("keyboard.erase") },
    { action: "search", label: t("keyboard.space") },
    { action: "start", label: p.submitLabel },
    { action: "back", label: t("common.cancel") },
  ]);

  const rows = mode === "sym" ? SYMBOLS : LETTERS;
  const shown = p.secret ? "•".repeat(text.length) : text;
  return (
    <>
      <div class="screen-overlay" />
      <div class="kb panel-strong" role="dialog" aria-label={p.title}>
        <div class="kb-head">
          <div class="t-label">{p.title}</div>
          <span class="t-caption">{t("keyboard.pasteHint")}</span>
        </div>
        <div class="kb-field" aria-live="polite">
          {shown ? <span>{shown}</span> : <span class="form-placeholder">{p.placeholder}</span>}
          <span class="kb-caret" />
        </div>
        <div class="kb-grid">
          {mode === "acc"
            ? ACCENTS.map((ch) => <Key key={ch} id={`kb:${ch}`} label={caps ? ch.toUpperCase() : ch} onPress={() => type(ch)} />)
            : rows.flat().map((ch) => <Key key={ch} id={`kb:${ch}`} label={caps ? ch.toUpperCase() : ch} onPress={() => type(ch)} />)}
          <Key id="kb:caps" icon={ArrowBigUp} label={t("keyboard.caps")} wide={2} active={caps} hint={t("keyboard.capsHint")} onPress={() => setCaps((c) => !c)} />
          <Key
            id="kb:mode"
            label={mode === "abc" ? "#+=" : mode === "sym" ? "áéí" : "abc"}
            wide={1}
            hint={t("keyboard.switchKeys")}
            onPress={() => setMode((m) => (m === "abc" ? "sym" : m === "sym" ? "acc" : "abc"))}
          />
          <Key id="kb:paste" icon={ClipboardPaste} label={t("keyboard.paste")} wide={2} hint={t("keyboard.pasteBtnHint")} onPress={() => void pasteFromClipboard()} />
          <Key id="kb:space" icon={Space} label={t("keyboard.space")} wide={2} onPress={() => type(" ")} />
          <Key id="kb:del" icon={Delete} ariaLabel={t("keyboard.erase")} wide={1} hint={t("keyboard.erase")} onPress={erase} />
          <Key id="kb:ok" icon={Check} label={p.submitLabel} wide={2} primary hint={p.submitLabel} onPress={submit} />
        </div>
      </div>
    </>
  );
}
