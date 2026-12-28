import { useEffect, useRef, useState } from "preact/hooks";
import type { ScreenProps } from "../../shell/Outlet";
import type { Action } from "../../nav/actions";
import { useScreenActions } from "../../nav/dispatch";
import { closeScreen } from "../../nav/router";
import { localizeError, t } from "../../i18n";
import { send } from "../../social/socialService";
import { askConfirm } from "../system/ConfirmDialog";
import { useHints } from "../../ui/hints";
import { pushToast } from "../../ui/toast";

// ============================================================================
// Pictoverse: draw a quick sketch and send it in the chat. Made for the
// controller: the d-pad moves a pen, A puts it down or lifts it, X changes the
// ink, Y the brush, LB undoes and START sends. A mouse or pen also draws.
// ============================================================================

export const INKS = [
  { get name() { return t("sketch.ink.cream"); }, value: "#f3e6d1" },
  { get name() { return t("sketch.ink.wine"); }, value: "#d8304b" },
  { get name() { return t("sketch.ink.cyan"); }, value: "#33c3f0" },
  { get name() { return t("sketch.ink.yellow"); }, value: "#fea621" },
  { get name() { return t("sketch.ink.green"); }, value: "#4cd08a" },
  { get name() { return t("sketch.ink.black"); }, value: "#14161a" },
];
export const BRUSHES = [4, 8, 14, 24];

const W = 960;
const H = 540;
const STEP = 14;

interface Stroke {
  color: string;
  size: number;
  points: Array<{ x: number; y: number }>;
}

export function renderSketch(ctx: CanvasRenderingContext2D, strokes: Stroke[]): void {
  ctx.fillStyle = "#1b1d22";
  ctx.fillRect(0, 0, W, H);
  ctx.fillStyle = "rgba(243, 230, 209, 0.07)";
  for (let x = 20; x < W; x += 30) for (let y = 20; y < H; y += 30) ctx.fillRect(x, y, 2, 2);
  for (const s of strokes) {
    if (s.points.length === 0) continue;
    ctx.strokeStyle = s.color;
    ctx.lineWidth = s.size;
    ctx.lineCap = "round";
    ctx.lineJoin = "round";
    ctx.beginPath();
    ctx.moveTo(s.points[0].x, s.points[0].y);
    for (const pt of s.points.slice(1)) ctx.lineTo(pt.x, pt.y);
    if (s.points.length === 1) ctx.lineTo(s.points[0].x + 0.5, s.points[0].y + 0.5);
    ctx.stroke();
  }
}

export function SketchScreen({ entry }: ScreenProps) {
  const channelId = String(entry.params.channelId);
  const title = String(entry.params.title ?? "");
  const canvas = useRef<HTMLCanvasElement>(null);
  const [strokes, setStrokes] = useState<Stroke[]>([]);
  const [ink, setInk] = useState(0);
  const [brush, setBrush] = useState(1);
  const [pen, setPen] = useState({ x: W / 2, y: H / 2 });
  const [down, setDown] = useState(false);
  const [sending, setSending] = useState(false);
  const pointerDown = useRef(false);
  // Several presses can arrive before a render: read the latest pen from refs.
  const penRef = useRef(pen);
  penRef.current = pen;
  const downRef = useRef(down);
  downRef.current = down;
  const inkRef = useRef(ink);
  inkRef.current = ink;
  const brushRef = useRef(brush);
  brushRef.current = brush;

  useEffect(() => {
    const ctx = canvas.current?.getContext("2d");
    if (ctx) renderSketch(ctx, strokes);
  }, [strokes]);

  const startStroke = (x: number, y: number) =>
    setStrokes((prev) => [...prev, { color: INKS[inkRef.current].value, size: BRUSHES[brushRef.current], points: [{ x, y }] }]);
  const extendStroke = (x: number, y: number) =>
    setStrokes((prev) => {
      if (prev.length === 0) return prev;
      const last = prev[prev.length - 1];
      return [...prev.slice(0, -1), { ...last, points: [...last.points, { x, y }] }];
    });

  const submit = async () => {
    if (strokes.length === 0 || sending) return;
    const c = canvas.current;
    if (!c) return;
    setSending(true);
    try {
      await send(channelId, "", { sketch: c.toDataURL("image/png") });
      pushToast({ kind: "social", title: t("sketch.sentToast") });
      closeScreen(entry.key);
    } catch (e) {
      pushToast({ kind: "error", title: t("sketch.notSentToast"), body: localizeError(e) });
    } finally {
      setSending(false);
    }
  };

  useScreenActions((a: Action) => {
    if (a === "up" || a === "down" || a === "left" || a === "right") {
      const cur = penRef.current;
      const nx = Math.max(0, Math.min(W, cur.x + (a === "left" ? -STEP : a === "right" ? STEP : 0)));
      const ny = Math.max(0, Math.min(H, cur.y + (a === "up" ? -STEP : a === "down" ? STEP : 0)));
      penRef.current = { x: nx, y: ny };
      setPen(penRef.current);
      if (downRef.current) extendStroke(nx, ny);
      return true;
    }
    if (a === "confirm") {
      if (!downRef.current) startStroke(penRef.current.x, penRef.current.y);
      downRef.current = !downRef.current;
      setDown(downRef.current);
      return true;
    }
    if (a === "options") {
      inkRef.current = (inkRef.current + 1) % INKS.length;
      setInk(inkRef.current);
      downRef.current = false;
      setDown(false);
      return true;
    }
    if (a === "search") {
      brushRef.current = (brushRef.current + 1) % BRUSHES.length;
      setBrush(brushRef.current);
      downRef.current = false;
      setDown(false);
      return true;
    }
    if (a === "lb") {
      setStrokes((prev) => prev.slice(0, -1));
      downRef.current = false;
      setDown(false);
      return true;
    }
    if (a === "rb") {
      setStrokes([]);
      downRef.current = false;
      setDown(false);
      return true;
    }
    if (a === "start") {
      void submit();
      return true;
    }
    if (a === "back" && strokes.length > 0) {
      askConfirm({
        title: t("sketch.discardTitle"),
        body: t("sketch.discardBody"),
        confirmLabel: t("sketch.discardBtn"),
        danger: true,
        onConfirm: () => closeScreen(entry.key),
      });
      return true;
    }
    return false;
  });

  useHints([
    { action: "confirm", label: down ? t("sketch.liftPen") : t("sketch.draw") },
    { action: "options", label: t("sketch.inkHint", { name: INKS[ink].name }) },
    { action: "search", label: t("sketch.brushHint") },
    { action: "lb", label: t("sketch.undoHint") },
    { action: "start", label: t("common.send") },
  ]);

  const toCanvas = (e: PointerEvent) => {
    const c = canvas.current!;
    const r = c.getBoundingClientRect();
    return { x: ((e.clientX - r.left) / r.width) * W, y: ((e.clientY - r.top) / r.height) * H };
  };

  return (
    <div class="page sketch-page">
      <header class="page-head">
        <div class="page-title">
          <div class="t-label">Pictoverse</div>
          <h1 class="t-section">{t("sketch.titleFor", { title })}</h1>
        </div>
        <div class="page-aside sketch-tools">
          {INKS.map((c, i) => (
            <span key={c.value} class="sketch-ink" aria-pressed={i === ink} style={{ background: c.value }} title={c.name} />
          ))}
          <span class="sketch-brush" style={{ width: `${BRUSHES[brush] / 8}rem`, height: `${BRUSHES[brush] / 8}rem` }} />
        </div>
      </header>
      <div class="sketch-stage">
        <canvas
          ref={canvas}
          width={W}
          height={H}
          class="sketch-canvas"
          onPointerDown={(e) => {
            pointerDown.current = true;
            (e.target as HTMLElement).setPointerCapture(e.pointerId);
            const p = toCanvas(e);
            setPen(p);
            startStroke(p.x, p.y);
          }}
          onPointerMove={(e) => {
            if (!pointerDown.current) return;
            const p = toCanvas(e);
            setPen(p);
            extendStroke(p.x, p.y);
          }}
          onPointerUp={() => (pointerDown.current = false)}
        />
        <span
          class="sketch-pen"
          data-down={down ? "" : undefined}
          style={{
            left: `${(pen.x / W) * 100}%`,
            top: `${(pen.y / H) * 100}%`,
            width: `${BRUSHES[brush] / 8 + 0.75}rem`,
            height: `${BRUSHES[brush] / 8 + 0.75}rem`,
            borderColor: INKS[ink].value,
          }}
        />
      </div>
    </div>
  );
}
