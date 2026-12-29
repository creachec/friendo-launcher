import { useEffect, useLayoutEffect, useRef, useState } from "preact/hooks";
import type { ComponentChildren } from "preact";
import type { ScreenProps } from "../../shell/Outlet";
import { t, type TranslationKey } from "../../i18n";
import type { Action } from "../../nav/actions";
import { useScreenActions } from "../../nav/dispatch";
import { closeScreen, pushScreen, resetToRoot } from "../../nav/router";
import { homeLayout } from "../../state/appStore";
import { Button } from "../../ui/controls";
import { Glyph } from "../../ui/Glyph";
import { useHints } from "../../ui/hints";
import { homeSection } from "../games/HomeScreen";
import "../../ui/boot.css";

// ============================================================================
// The short tour after the setup: the real launcher behind, one thing lit at a
// time. Where a layout has no such button, the card stays in the middle.
// ============================================================================

interface Stop {
  id: "library" | "get" | "options" | "search" | "playing";
  section: string;
  /** What to light: the first of these on screen. A focus id, or a class with its dot. */
  light: string[];
}

const STOPS: Stop[] = [
  { id: "library", section: "biblioteca", light: ["dock:biblioteca", "xb:cat:biblioteca"] },
  { id: "get", section: "baixar", light: ["dock:baixar", "xb:cat:baixar"] },
  { id: "options", section: "biblioteca", light: [".tile", ".desk-game"] },
  { id: "search", section: "biblioteca", light: ["desk:cmd", "top:search"] },
  { id: "playing", section: "inicio", light: [] },
];

export function startTour(): void {
  resetToRoot();
  pushScreen("tour", {}, { overlay: true });
}

/** "Press [x] to..." with the button of who is reading: the pad's or the keyboard's. */
function WithGlyphs({ text }: { text: string }) {
  const parts: ComponentChildren[] = text.split(/(\[\w+\])/).map((p, i) => (/^\[\w+\]$/.test(p) ? <Glyph key={i} action={p.slice(1, -1) as Action} /> : p));
  return <>{parts}</>;
}

function find(light: string[]): DOMRect | null {
  const home = document.querySelector('[data-screen-id="home"]');
  for (const id of light) {
    const el = home?.querySelector<HTMLElement>(id.startsWith(".") ? id : `[data-focus-id="${id}"]`);
    const r = el?.getBoundingClientRect();
    if (r && r.width > 0 && r.top < window.innerHeight && r.left < window.innerWidth && r.bottom > 0 && r.right > 0) return r;
  }
  return null;
}

export function TourScreen({ entry }: ScreenProps) {
  const [step, setStep] = useState(0);
  const [box, setBox] = useState<DOMRect | null>(null);
  const [card, setCard] = useState<{ left: number; top: number } | null>(null);
  const cardEl = useRef<HTMLDivElement>(null);
  const cameFrom = useRef(homeSection.peek());
  const stop = STOPS[step];
  const last = step === STOPS.length - 1;
  const close = () => {
    homeSection.value = cameFrom.current;
    closeScreen(entry.key);
  };
  const go = (d: number) => {
    const next = step + d;
    if (next >= STOPS.length) close();
    else if (next >= 0) setStep(next);
  };
  useScreenActions((a) => {
    if (a === "lb" || a === "rb") {
      go(a === "rb" ? 1 : -1);
      return true;
    }
    if (a === "start") {
      close();
      return true;
    }
    return false;
  });
  useHints([{ action: "back", label: t("tour.skip") }]);
  // B leaves the tour through the router: the section it changed goes back too.
  useEffect(() => () => void (homeSection.value = cameFrom.current), []);

  const [viewport, setViewport] = useState(() => ({ w: window.innerWidth, h: window.innerHeight }));
  useEffect(() => {
    homeSection.value = stop.section;
    const look = () => {
      setBox(find(stop.light));
      setViewport({ w: window.innerWidth, h: window.innerHeight });
    };
    // The section behind has just changed: its covers land a moment later.
    const timers = [60, 320].map((ms) => window.setTimeout(look, ms));
    window.addEventListener("resize", look);
    return () => {
      timers.forEach((x) => window.clearTimeout(x));
      window.removeEventListener("resize", look);
    };
  }, [step]);
  useLayoutEffect(() => {
    const el = cardEl.current;
    if (!el) return;
    const { offsetWidth: w, offsetHeight: h } = el;
    const { innerWidth: W, innerHeight: H } = window;
    if (!box) return setCard({ left: (W - w) / 2, top: (H - h) / 2 });
    const gap = 24;
    const below = box.bottom + gap + h < H - 60;
    const above = box.top - gap - h > 24;
    const clamp = (v: number, max: number) => Math.max(24, Math.min(v, max - 24));
    if (below || above) setCard({ left: clamp(box.left + box.width / 2 - w / 2, W - w), top: below ? box.bottom + gap : box.top - gap - h });
    else setCard({ left: clamp(box.right + gap + w < W ? box.right + gap : box.left - gap - w, W - w), top: clamp(box.top, H - h) });
  }, [box, step, viewport.w, viewport.h]);

  const desk = homeLayout.value === "mesa";
  const key = (part: "title" | "body") => `tour.${stop.id}.${part}` as TranslationKey;
  const body = desk && (stop.id === "options" || stop.id === "search") ? (`tour.${stop.id}.desk` as TranslationKey) : key("body");
  return (
    <>
      <div class="tour-catch" />
      <div class="tour-hole" data-none={box ? undefined : ""} aria-hidden="true" style={box ? { left: box.left - 6, top: box.top - 6, width: box.width + 12, height: box.height + 12 } : { left: "50%", top: "50%", width: 0, height: 0 }} />
      <div ref={cardEl} class="tour-card panel-strong" role="dialog" aria-label={t("tour.again")} style={card ? { left: card.left, top: card.top } : { visibility: "hidden" }}>
        <span class="t-label">{t("tour.step", { step: step + 1, total: STOPS.length })}</span>
        <h2>{t(key("title"))}</h2>
        <p><WithGlyphs text={t(body)} /></p>
        <footer>
          <span class="tour-dots" aria-hidden="true">{STOPS.map((s, i) => <i key={s.id} data-on={i <= step ? "" : undefined} />)}</span>
          {last ? null : <Button id="tour:skip" group="tour" label={t("tour.skip")} onConfirm={close} />}
          <Button key={step} id="tour:next" group="tour" variant="primary" autoFocus label={last ? t("onboarding.start") : t("common.next")} onConfirm={() => go(1)} />
        </footer>
      </div>
    </>
  );
}
