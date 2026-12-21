import { useEffect, useRef, useState } from "preact/hooks";
import type { PerformanceMode } from "../../../types";
import type { ThemePalette } from "../../manifest";
import { hexToRgbNormalized } from "../../presets";
import { onFocusMoved } from "../../../nav/focus";
import { launchedAt } from "../../../state/appStore";
import { NUKE_TIERS, NukeRenderer, type NukePalette, type NukeState } from "./renderer";

export interface NukeStageProps {
  palette: ThemePalette;
  mode: PerformanceMode;
  /** One finished picture instead of a film (reduced motion, performance mode). */
  still: boolean;
  /** Something opaque covers the scene: keep it, stop drawing it. */
  paused: boolean;
  /** Blast on the right-hand side, leaving the left to the home screen. */
  aside: boolean;
  embers: boolean;
  wideGamut: boolean;
}

/** Seconds from the launch press to the detonation: the same as `nuke_launch.ogg`. */
export const DETONATION = 0.6;
/** Pulses closer together than this would blur into one. */
const PULSE_GAP = 0.16;
/** A driver that keeps dropping the scene gets the painted sky instead. */
const MAX_LOSSES = 2;

type RGB = [number, number, number];
const linear = (hex: string): RGB => hexToRgbNormalized(hex).map((v) => v ** 2.2) as RGB;

export function scenePalette(p: ThemePalette): NukePalette {
  return { bg: linear(p.bg), deep: linear(p.artA), mid: linear(p.artB), hot: linear(p.artC) };
}

/** Energy gathered and light released `t` seconds after the launch press. */
export function blastAt(t: number): { charge: number; flash: number } {
  if (!(t >= 0)) return { charge: 0, flash: 0 };
  if (t < DETONATION) return { charge: (t / DETONATION) ** 2, flash: 0 };
  const flash = Math.exp(-(t - DETONATION) * 2.6);
  return { charge: 0, flash: flash < 0.004 ? 0 : flash };
}

export function NukeStage(props: NukeStageProps) {
  const canvasRef = useRef<HTMLCanvasElement>(null);
  // A canvas never gives a second context, so each start needs a new element.
  const [epoch, setEpoch] = useState(0);
  const [shown, setShown] = useState(false);
  const cfg = useRef(props);
  cfg.current = props;
  const losses = useRef(0);
  const wake = useRef<() => void>(() => {});
  const tier: PerformanceMode = props.still ? "performance" : props.mode;

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas || losses.current > MAX_LOSSES) return;
    setShown(false);
    let renderer: NukeRenderer;
    try {
      renderer = new NukeRenderer(canvas, tier);
    } catch {
      return; // No WebGL2: the painted sky underneath stays.
    }

    const step = NUKE_TIERS[tier].fps ? 1000 / NUKE_TIERS[tier].fps : 0;
    const target = scenePalette(cfg.current.palette);
    let painted = cfg.current.palette;
    const state: NukeState = {
      // Starts with the cloud already standing.
      time: 40,
      palette: target,
      pulses: [-1, -1, -1, -1],
      charge: 0,
      flash: 0,
      lean: 0,
      aside: cfg.current.aside ? 1 : 0,
      embers: cfg.current.embers,
    };
    const pulseAt = [-Infinity, -Infinity, -Infinity, -Infinity];
    let nextPulse = 0;
    let lean = 0;
    let raf = 0;
    let last = 0;
    let first = true;
    let detonated = launchedAt.peek();

    const pulse = () => {
      if (state.time - Math.max(...pulseAt) < PULSE_GAP) return;
      pulseAt[nextPulse++ % 4] = state.time;
    };
    const stop = () => {
      window.cancelAnimationFrame(raf);
      raf = 0;
    };
    const fail = () => {
      stop();
      wake.current = () => {};
      renderer.dispose();
      setShown(false);
    };

    const frame = (now: number) => {
      raf = 0;
      const c = cfg.current;
      if (c.paused && !first) return;
      try {
        if (!renderer.ready()) {
          raf = window.requestAnimationFrame(frame);
          return;
        }
      } catch {
        fail();
        return;
      }
      if (step) raf = window.requestAnimationFrame(frame);
      // Keep the interface at native refresh; the scene has its own pace.
      if (step && now - last < step - 2) return;
      const dt = last ? Math.min(0.1, (now - last) / 1000) : 0;
      last = now;

      if (painted !== c.palette) {
        painted = c.palette;
        Object.assign(target, scenePalette(painted));
      }
      const snap = !step || first;
      const ease = snap ? 1 : 1 - Math.exp(-dt * 3.2);
      state.palette = Object.fromEntries(
        (["bg", "deep", "mid", "hot"] as const).map((k) => [
          k, state.palette[k].map((v, i) => v + (target[k][i] - v) * ease),
        ]),
      ) as unknown as NukePalette;
      state.aside += ((c.aside ? 1 : 0) - state.aside) * ease;
      state.embers = c.embers;
      if (step) {
        state.time += dt;
        lean *= Math.exp(-dt * 0.9);
        state.lean += (lean - state.lean) * (1 - Math.exp(-dt * 5));
        const press = launchedAt.peek();
        const t = press ? (performance.now() - press) / 1000 : -1;
        Object.assign(state, blastAt(t));
        if (press !== detonated && t >= DETONATION) {
          detonated = press;
          pulseAt[nextPulse++ % 4] = state.time;
        }
        state.pulses = pulseAt.map((at) => (at === -Infinity ? -1 : state.time - at)) as NukeState["pulses"];
      }
      renderer.setWideGamut(c.wideGamut);
      renderer.resize(window.innerWidth, window.innerHeight, window.devicePixelRatio || 1);
      renderer.render(state, !step);
      if (first) {
        first = false;
        setShown(true);
      }
    };

    wake.current = () => {
      if (raf) return;
      last = 0;
      raf = window.requestAnimationFrame(frame);
    };
    wake.current();

    const offFocus = onFocusMoved((_el, dir) => {
      if (!dir || cfg.current.paused) return;
      if (dir === "left") lean = Math.max(-1, lean - 0.5);
      if (dir === "right") lean = Math.min(1, lean + 0.5);
      pulse();
    });
    // A game or a driver reset can take the GPU away: start again when it returns.
    const lost = (e: Event) => {
      e.preventDefault();
      losses.current++;
      stop();
      setShown(false);
    };
    const restored = () => setEpoch((n) => n + 1);
    const resized = () => wake.current();
    canvas.addEventListener("webglcontextlost", lost);
    canvas.addEventListener("webglcontextrestored", restored);
    window.addEventListener("resize", resized);
    return () => {
      wake.current = () => {};
      stop();
      offFocus();
      canvas.removeEventListener("webglcontextlost", lost);
      canvas.removeEventListener("webglcontextrestored", restored);
      window.removeEventListener("resize", resized);
      renderer.dispose();
    };
  }, [tier, epoch]);

  // The film picks the change up by itself; a still frame or a paused one needs a call.
  useEffect(() => {
    if (!props.paused) wake.current();
  }, [props.paused, props.palette, props.aside, props.embers, props.wideGamut]);

  return <canvas key={`${tier}:${epoch}`} ref={canvasRef} class="nuke-canvas" data-shown={shown} />;
}
