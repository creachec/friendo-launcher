import { Fragment } from "preact";
import { useEffect, useRef, useState } from "preact/hooks";
import { RotateCcw } from "lucide-preact";
import { soundEngine } from "../../audio/soundEngine";
import { t } from "../../i18n";
import { isDirection } from "../../nav/actions";
import { useScreenActions } from "../../nav/dispatch";
import { useFocusable } from "../../nav/focus";
import { inputSource, padFamily } from "../../nav/input";
import {
  assignButton,
  assignChord,
  CHORD_FNS,
  customCount,
  isRemapFn,
  rawActionOf,
  REMAP_FNS,
  resolveBindings,
  resolveChords,
  toChordRemap,
  toRemap,
  type Bindings,
  type ButtonRemap,
  type ChordBindings,
  type ChordButton,
  type ChordFn,
  type GuideChordRemap,
  type PadButton,
  type RemapFn,
} from "../../nav/remap";
import { settings, updateSettingsPatch } from "../../state/appStore";
import { ActionRow, FormSection } from "../../ui/form";
import { glyphFor, type GlyphDevice, type GlyphInfo } from "../../ui/glyphs";
import { pushToast } from "../../ui/toast";
import { askConfirm } from "./ConfirmDialog";

// ============================================================================
// Ajustes › Controle › Remapear botões.
// A / Enter / click on a row → capture: the next pad button becomes the new
// one. Conflicts swap automatically; Confirm and Back always keep a face
// button, and any change to them must be confirmed with the NEW button
// within 10 s or it rolls back (like a display-resolution change).
// ============================================================================

const CAPTURE_MS = 8000;
const VERIFY_MS = 10000;
/** Ignore the tail of the press that opened the capture. */
const ARM_MS = 180;

function fnText(fn: RemapFn): { label: string; desc: string } {
  return {
    label: t(`remap.fn.${fn}.label`),
    desc: t(`remap.fn.${fn}.desc`),
  };
}

function chordText(fn: ChordFn): { label: string; desc: string } {
  return {
    label: t(`remap.chord.${fn}.label`),
    desc: t(`remap.chord.${fn}.desc`),
  };
}

const DPAD_GLYPH: Record<"up" | "down" | "left" | "right", string> = {
  up: "↑",
  down: "↓",
  left: "←",
  right: "→",
};

function dpadName(dir: "up" | "down" | "left" | "right"): string {
  return t(`remap.dpad.${dir}`);
}

function psName(b: PadButton): string | undefined {
  if (b === "south" || b === "east" || b === "west" || b === "north") {
    return t(`remap.ps.${b}`);
  }
  return undefined;
}

type Target = { block: "pad"; fn: RemapFn } | { block: "chord"; fn: ChordFn };

type Mode =
  | { kind: "idle" }
  | { kind: "capture"; target: Target; startedAt: number; deadline: number; error: string | null }
  | { kind: "verify"; previous: ButtonRemap; previousChords?: GuideChordRemap; deadline: number };

// ---------------------------------------------------------------------------
// Glyphs: always the controller's, even while the keyboard is in use.
// ---------------------------------------------------------------------------

function padDevice(): GlyphDevice {
  const forced = settings.value.glyphStyle;
  return forced === "auto" ? padFamily.value : forced;
}

function padGlyph(b: PadButton): GlyphInfo {
  return glyphFor(rawActionOf(b), padDevice(), false);
}

function chordGlyph(b: ChordButton): GlyphInfo {
  if (b === "start" || b === "select") return glyphFor(b, padDevice(), false);
  return { label: DPAD_GLYPH[b], shape: "face" };
}

function guideGlyph(): GlyphInfo {
  return glyphFor("guide", padDevice(), false);
}

function padName(b: PadButton): string {
  return (padDevice() === "playstation" ? psName(b) : undefined) ?? padGlyph(b).label;
}

function chordName(b: ChordButton): string {
  return b === "start" || b === "select" ? chordGlyph(b).label : dpadName(b);
}

function PadGlyph({ info, big }: { info: GlyphInfo; big?: boolean }) {
  const style = info.color ? { "--glyph-bg": `${info.color}26`, "--glyph-border": info.color, "--glyph-fg": info.color } : undefined;
  return (
    <span class={big ? "glyph remap-glyph-big" : "glyph"} data-shape={info.shape} style={style} aria-hidden="true">
      {info.label}
    </span>
  );
}

// ---------------------------------------------------------------------------
// Row
// ---------------------------------------------------------------------------

function BindingRow(p: {
  id: string;
  label: string;
  desc: string;
  glyphs: GlyphInfo[];
  spoken: string;
  custom: boolean;
  onConfirm: () => void;
  onReset: () => void;
}) {
  const { ref, props } = useFocusable<HTMLButtonElement>({
    id: p.id,
    group: "form",
    onConfirm: p.onConfirm,
    onOptions: p.custom ? p.onReset : undefined,
  });
  return (
    <button
      ref={ref}
      {...props}
      type="button"
      class="form-row remap-row"
      data-custom={p.custom ? "" : undefined}
      data-hint-confirm={t("remap.changeButtonHint")}
      data-hint-options={p.custom ? t("common.default") : undefined}
      aria-label={t("remap.rowAria", { label: p.label, spoken: p.spoken, custom: p.custom ? t("remap.customSuffix") : "" })}
    >
      <span class="form-text">
        <span class="form-label">{p.label}</span>
        <span class="form-desc">{p.desc}</span>
      </span>
      <span class="remap-binding" aria-hidden="true">
        {p.custom && <span class="remap-badge">{t("common.custom")}</span>}
        {p.glyphs.map((g, i) => (
          <Fragment key={i}>
            {i > 0 && <span class="remap-plus">+</span>}
            <PadGlyph info={g} />
          </Fragment>
        ))}
      </span>
    </button>
  );
}

// ---------------------------------------------------------------------------
// Section
// ---------------------------------------------------------------------------

export function ButtonRemapSection() {
  const s = settings.value;
  const swap = s.swapConfirmBack;
  const bindings = resolveBindings(s.buttonRemap, swap);
  const chords = resolveChords(s.guideChordRemap);
  const defaults = resolveBindings(undefined, swap);
  const chordDefaults = resolveChords(undefined);
  const custom = customCount(bindings, chords, swap);

  const [mode, setMode] = useState<Mode>({ kind: "idle" });
  const [now, setNow] = useState(() => Date.now());
  const modeRef = useRef<Mode>(mode);
  modeRef.current = mode;

  const saveButtons = (next: Bindings) => {
    void updateSettingsPatch({ buttonRemap: toRemap(next, swap) });
  };
  const saveChords = (next: ChordBindings) => {
    void updateSettingsPatch({ guideChordRemap: toChordRemap(next) });
  };
  const restoreButtons = (remap: ButtonRemap, previousChords?: GuideChordRemap) => {
    if (previousChords !== undefined) {
      void updateSettingsPatch({ buttonRemap: remap, guideChordRemap: previousChords });
    } else {
      void updateSettingsPatch({ buttonRemap: remap });
    }
  };

  // Safety net: if the view unmounts while awaiting confirmation of a Confirm/Back
  // change, roll back so the user is never stranded with an unverified button map.
  useEffect(() => {
    return () => {
      if (modeRef.current.kind === "verify") {
        const { previous, previousChords } = modeRef.current;
        if (previousChords !== undefined) {
          void updateSettingsPatch({ buttonRemap: previous, guideChordRemap: previousChords });
        } else {
          void updateSettingsPatch({ buttonRemap: previous });
        }
      }
    };
  }, []);

  // Countdown, timeouts, and the hint bar hidden while a panel is open.
  useEffect(() => {
    if (mode.kind === "idle") return;
    const root = document.documentElement;
    root.dataset.remap = mode.kind;
    const timer = window.setInterval(() => setNow(Date.now()), 250);
    return () => {
      window.clearInterval(timer);
      delete root.dataset.remap;
    };
  }, [mode.kind]);

  useEffect(() => {
    if (mode.kind === "capture" && now >= mode.deadline) {
      soundEngine.playBack();
      setMode({ kind: "idle" });
    }
    if (mode.kind === "verify" && now >= mode.deadline) revert(t("remap.timeoutReverted"));
  }, [now]);

  const startCapture = (target: Target) => {
    soundEngine.playOpen();
    const ts = Date.now();
    setNow(ts);
    setMode({ kind: "capture", target, startedAt: ts, deadline: ts + CAPTURE_MS, error: null });
  };

  const cancel = () => {
    soundEngine.playBack();
    setMode({ kind: "idle" });
  };

  const captureError = (error: string) => {
    if (mode.kind !== "capture") return;
    soundEngine.playError();
    const ts = Date.now();
    setNow(ts);
    setMode({ ...mode, error, deadline: ts + CAPTURE_MS });
  };

  const keep = () => {
    soundEngine.playConfirm();
    setMode({ kind: "idle" });
    pushToast({ kind: "success", title: t("remap.savedToast") });
  };

  function revert(body: string) {
    if (mode.kind !== "verify") return;
    restoreButtons(mode.previous, mode.previousChords);
    soundEngine.playBack();
    setMode({ kind: "idle" });
    pushToast({ kind: "info", title: t("remap.revertedTitle"), body });
  }

  const commitPad = (fn: RemapFn, button: PadButton) => {
    const r = assignButton(bindings, fn, button);
    if (!r.ok) {
      const faces = (["south", "east", "west", "north"] as const).map((b) => padGlyph(b).label).join(", ");
      captureError(t("remap.needsFaceButton", { label: fnText(fn).label, faces }));
      return;
    }
    if (r.bindings === bindings) {
      soundEngine.playConfirm();
      setMode({ kind: "idle" });
      return;
    }
    const previous = toRemap(bindings, swap);
    saveButtons(r.bindings);
    if (r.moved.length) {
      pushToast({
        kind: "info",
        title: t("remap.reassignedTitle", { label: fnText(fn).label, button: padName(button) }),
        body: r.moved.map((f) => t("remap.movedBody", { label: fnText(f).label, button: padName(r.bindings[f]) })).join(" · "),
      });
    }
    const touchesCritical = r.bindings.confirm !== bindings.confirm || r.bindings.back !== bindings.back;
    if (touchesCritical) {
      soundEngine.playOpen();
      const ts = Date.now();
      setNow(ts);
      setMode({ kind: "verify", previous, deadline: ts + VERIFY_MS });
    } else {
      soundEngine.playConfirm();
      setMode({ kind: "idle" });
    }
  };

  const commitChord = (fn: ChordFn, button: ChordButton) => {
    const r = assignChord(chords, fn, button);
    if (!r.ok) {
      captureError(t("remap.altTabRule", { start: chordName("start"), select: chordName("select") }));
      return;
    }
    soundEngine.playConfirm();
    setMode({ kind: "idle" });
    if (r.chords === chords) return;
    saveChords(r.chords);
    if (r.moved.length) {
      pushToast({
        kind: "info",
        title: t("remap.chordAssignedTitle", { label: chordText(fn).label, button: chordName(button) }),
        body: r.moved.map((f) => t("remap.chordMovedBody", { label: chordText(f).label, button: chordName(r.chords[f]) })).join(" · "),
      });
    }
  };

  // X on a customized row: back to its default (a default never fails the face-button rule).
  const resetPad = (fn: RemapFn) => commitPad(fn, defaults[fn]);

  const resetChord = (fn: ChordFn) => commitChord(fn, chordDefaults[fn]);

  const restoreAll = () =>
    askConfirm({
      title: t("remap.restoreAllTitle"),
      body: t("remap.restoreAllBody"),
      confirmLabel: t("common.restore"),
      onConfirm: () => {
        const previous = toRemap(bindings, swap);
        const previousChords = toChordRemap(chords);
        const touchesCritical = bindings.confirm !== defaults.confirm || bindings.back !== defaults.back;
        void updateSettingsPatch({ buttonRemap: {}, guideChordRemap: {} });
        if (touchesCritical) {
          soundEngine.playOpen();
          const ts = Date.now();
          setNow(ts);
          setMode({ kind: "verify", previous, previousChords, deadline: ts + VERIFY_MS });
        } else {
          pushToast({ kind: "success", title: t("remap.restoredToast") });
        }
      },
    });

  // Every action goes here first while a panel is open (top-screen handler).
  useScreenActions((action) => {
    if (mode.kind === "idle") return false;

    if (mode.kind === "verify") {
      // Input is already remapped: "confirm" here is the NEW Confirm button.
      if (action === "confirm") keep();
      else if (action === "back") revert(t("remap.userUndid"));
      return true;
    }

    if (Date.now() - mode.startedAt < ARM_MS) return true;
    const source = inputSource.value;
    if (source === "keyboard") {
      if (action === "back") cancel();
      else captureError(t("remap.useControllerError"));
      return true;
    }
    if (source !== "gamepad") return true;
    if (action === "guide") {
      cancel();
      return true;
    }

    const { target } = mode;
    if (target.block === "pad") {
      if (isDirection(action)) cancel();
      else if (isRemapFn(action)) commitPad(target.fn, bindings[action]);
      return true;
    }

    // Guide combo: the d-pad, Start or Select (as physical buttons).
    if (isDirection(action)) {
      commitChord(target.fn, action);
      return true;
    }
    if (isRemapFn(action)) {
      const physical = bindings[action];
      if (physical === "start" || physical === "select") commitChord(target.fn, physical);
      else if (action === "back") cancel();
      else captureError(t("remap.chordAllowedError", { start: chordName("start"), select: chordName("select") }));
    }
    return true;
  });

  const secondsLeft = mode.kind === "idle" ? 0 : Math.max(0, Math.ceil((mode.deadline - now) / 1000));
  const total = mode.kind === "verify" ? VERIFY_MS : CAPTURE_MS;
  const frac = mode.kind === "idle" ? 0 : Math.min(1, Math.max(0, (mode.deadline - now) / total));

  return (
    <>
      <FormSection title={t("remap.sectionTitle")} desc={t("remap.sectionDesc")}>
        {REMAP_FNS.map((fn) => {
          const b = bindings[fn];
          const text = fnText(fn);
          return (
            <BindingRow
              key={fn}
              id={`ct:remap:${fn}`}
              label={text.label}
              desc={text.desc}
              glyphs={[padGlyph(b)]}
              spoken={t("remap.spokenButton", { name: padName(b) })}
              custom={b !== defaults[fn]}
              onConfirm={() => startCapture({ block: "pad", fn })}
              onReset={() => resetPad(fn)}
            />
          );
        })}
      </FormSection>

      <FormSection title={t("remap.chordsSectionTitle")} desc={t("remap.chordsSectionDesc")}>
        {CHORD_FNS.map((fn) => {
          const b = chords[fn];
          const text = chordText(fn);
          return (
            <BindingRow
              key={fn}
              id={`ct:guide:${fn}`}
              label={text.label}
              desc={text.desc}
              glyphs={[guideGlyph(), chordGlyph(b)]}
              spoken={t("remap.spokenChord", { name: chordName(b) })}
              custom={b !== chordDefaults[fn]}
              onConfirm={() => startCapture({ block: "chord", fn })}
              onReset={() => resetChord(fn)}
            />
          );
        })}
      </FormSection>

      <FormSection title={t("remap.defaultsSection")}>
        <ActionRow
          id="ct:remap:reset"
          icon={RotateCcw}
          label={t("remap.restoreDefaults")}
          desc={custom ? t("remap.customCount", { count: custom }) : t("remap.allDefault")}
          hint={t("common.restore")}
          disabled={custom === 0}
          onConfirm={restoreAll}
        />
      </FormSection>

      {mode.kind === "capture" && (
        <div class="remap-layer" onClick={(e) => e.target === e.currentTarget && cancel()}>
          <div class="remap-card panel-strong" role="dialog" aria-modal="true" aria-labelledby="remap-title" aria-describedby="remap-prompt">
            <p class="t-label remap-kicker">{mode.target.block === "pad" ? t("remap.captureButtonKicker") : t("remap.captureChordKicker")}</p>
            <h2 id="remap-title" class="t-title">
              {mode.target.block === "pad" ? fnText(mode.target.fn).label : chordText(mode.target.fn).label}
            </h2>
            <div class="remap-stage" aria-hidden="true">
              {mode.target.block === "chord" && (
                <>
                  <PadGlyph info={guideGlyph()} big />
                  <span class="remap-plus">+</span>
                </>
              )}
              <span class="remap-slot">
                <span class="remap-pulse" />
                <span class="remap-slot-mark">?</span>
              </span>
            </div>
            <p id="remap-prompt" class="t-body remap-prompt" aria-live="assertive">
              {mode.target.block === "pad" ? t("remap.pressNewButton") : t("remap.pressChordButton")}
            </p>
            <p class="t-caption remap-current">
              {t("remap.currentLabel")}{" "}
              {mode.target.block === "pad" ? (
                <PadGlyph info={padGlyph(bindings[mode.target.fn])} />
              ) : (
                <>
                  <PadGlyph info={guideGlyph()} />
                  <span class="remap-plus">+</span>
                  <PadGlyph info={chordGlyph(chords[mode.target.fn])} />
                </>
              )}
            </p>
            {mode.error && (
              <p class="remap-error" role="alert">
                {mode.error}
              </p>
            )}
            <div class="remap-foot">
              <span class="remap-timer" aria-hidden="true">
                <span class="remap-timer-fill" style={{ transform: `scaleX(${frac})` }} />
              </span>
              <span class="t-caption remap-foot-text">
                {mode.target.block === "pad" ? t("remap.padCancelHint") : t("remap.chordCancelHint")} · {t("common.secondsShort", { count: secondsLeft })}
              </span>
              <button type="button" class="btn" onClick={cancel}>
                {t("common.cancel")}
              </button>
            </div>
          </div>
        </div>
      )}

      {mode.kind === "verify" && (
        <div class="remap-layer">
          <div class="remap-card panel-strong" role="alertdialog" aria-modal="true" aria-labelledby="remap-title" aria-describedby="remap-prompt">
            <p class="t-label remap-kicker">{t("remap.verifyKicker")}</p>
            <h2 id="remap-title" class="t-title">
              {t("remap.verifyTitle")}
            </h2>
            <div class="remap-stage" aria-hidden="true">
              <PadGlyph info={padGlyph(bindings.confirm)} big />
            </div>
            <p id="remap-prompt" class="t-body remap-prompt" aria-live="assertive">
              {t("remap.verifyPrompt", { button: padName(bindings.confirm) })}
            </p>
            <div class="remap-foot">
              <span class="remap-timer" aria-hidden="true">
                <span class="remap-timer-fill" style={{ transform: `scaleX(${frac})` }} />
              </span>
              <span class="t-caption remap-foot-text">
                {t("remap.verifyCountdown", { seconds: secondsLeft })}
              </span>
              <button type="button" class="btn" onClick={() => revert(t("remap.userUndid"))}>
                {t("remap.undo")}
              </button>
              <button type="button" class="btn btn-primary" onClick={keep}>
                {t("remap.keep")}
              </button>
            </div>
          </div>
        </div>
      )}
    </>
  );
}
