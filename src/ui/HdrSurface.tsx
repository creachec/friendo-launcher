import { signal } from "@preact/signals";
import { useEffect, useRef } from "preact/hooks";
import { primaryHdrActive, isTauriRuntime } from "../api/tauri";
import { topScreen } from "../nav/router";

/**
 * Unified whole-app HDR controller (ADR-0043).
 *
 * Replaces multi-canvas WebGPU `rgba16float` swapchains (which caused DWM/MPO
 * black screens on Windows 11 + NVIDIA in fullscreen WebView2) with Chromium's
 * single Skia DirectComposition HDR compositor:
 *  1. 91-byte 16-bit PNGs tagged with `cICP` (BT.2020 + SMPTE ST 2084 PQ) for
 *     a persistent 1px compositor anchor and calibrated specular UI highlights;
 *  2. Display-P3 wide-gamut accent/focus tokens across the entire app;
 *  3. CSS `dynamic-range-limit` hierarchy (standard reading text, calibrated
 *     HDR focus/buttons/badges/backdrop lift, no-limit media viewer).
 */
export const hdrStatus = signal<"sdr" | "extended" | "unavailable">("sdr");

// --- Pure JS 16-bit cICP BT.2020/PQ PNG encoder (zero dependencies) ---------

const CRC_TABLE = new Uint32Array(256);
for (let n = 0; n < 256; n++) {
  let c = n;
  for (let k = 0; k < 8; k++) c = (c & 1) ? (0xedb88320 ^ (c >>> 1)) : (c >>> 1);
  CRC_TABLE[n] = c >>> 0;
}

function crc32(bytes: Uint8Array): number {
  let c = 0xffffffff;
  for (let i = 0; i < bytes.length; i++) c = CRC_TABLE[(c ^ bytes[i]) & 0xff] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
}

function adler32(bytes: Uint8Array): number {
  let a = 1;
  let b = 0;
  for (let i = 0; i < bytes.length; i++) {
    a = (a + bytes[i]) % 65521;
    b = (b + a) % 65521;
  }
  return ((b << 16) | a) >>> 0;
}

function u32be(n: number): [number, number, number, number] {
  return [(n >>> 24) & 0xff, (n >>> 16) & 0xff, (n >>> 8) & 0xff, n & 0xff];
}

function pngChunk(type: string, data: number[]): number[] {
  const body = new Uint8Array(4 + data.length);
  for (let i = 0; i < 4; i++) body[i] = type.charCodeAt(i);
  for (let i = 0; i < data.length; i++) body[4 + i] = data[i];
  const out: number[] = [...u32be(data.length)];
  for (let i = 0; i < body.length; i++) out.push(body[i]);
  out.push(...u32be(crc32(body)));
  return out;
}

/** SMPTE ST 2084 PQ OETF: absolute luminance in nits [0..10000] -> 16-bit code. */
export function nitsToPq16(nits: number): number {
  const y = Math.max(0, Math.min(1, nits / 10000));
  const m1 = 2610 / 16384;
  const m2 = (2523 / 4096) * 128;
  const c1 = 3424 / 4096;
  const c2 = (2413 / 4096) * 32;
  const c3 = (2392 / 4096) * 32;
  const ym1 = Math.pow(y, m1);
  const e = Math.pow((c1 + c2 * ym1) / (1 + c3 * ym1), m2);
  return Math.max(0, Math.min(65535, Math.round(e * 65535)));
}

/** Builds a valid 91-byte 1x1 16-bit RGB PNG tagged with BT.2020 + ST 2084 PQ (`cICP`). */
export function makeHdrPqPngBytes(rNits: number, gNits = rNits, bNits = rNits): Uint8Array {
  const r = nitsToPq16(rNits);
  const g = nitsToPq16(gNits);
  const b = nitsToPq16(bNits);
  const ihdr = [...u32be(1), ...u32be(1), 16, 2, 0, 0, 0];
  // cICP: primaries=9 (BT.2020), transfer=16 (SMPTE ST 2084 PQ), matrix=0 (RGB), fullRange=1
  const cicp = [9, 16, 0, 1];
  const raw = new Uint8Array([
    0,
    (r >>> 8) & 0xff, r & 0xff,
    (g >>> 8) & 0xff, g & 0xff,
    (b >>> 8) & 0xff, b & 0xff,
  ]);
  const len = raw.length;
  const nlen = (~len) & 0xffff;
  const zlib = [
    0x78, 0x01,
    0x01,
    len & 0xff, (len >>> 8) & 0xff,
    nlen & 0xff, (nlen >>> 8) & 0xff,
    ...raw,
    ...u32be(adler32(raw)),
  ];
  return new Uint8Array([
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a,
    ...pngChunk("IHDR", ihdr),
    ...pngChunk("cICP", cicp),
    ...pngChunk("IDAT", zlib),
    ...pngChunk("IEND", []),
  ]);
}

function bytesToBase64(bytes: Uint8Array): string {
  let bin = "";
  for (let i = 0; i < bytes.length; i++) bin += String.fromCharCode(bytes[i]);
  return btoa(bin);
}

const pqUriCache = new Map<string, string>();

/** Cached `data:image/png;base64,...` URI for a 1x1 16-bit BT.2020 PQ pixel. */
export function makeHdrPqPngDataUri(rNits: number, gNits = rNits, bNits = rNits): string {
  const key = `${Math.round(rNits)}:${Math.round(gNits)}:${Math.round(bNits)}`;
  const cached = pqUriCache.get(key);
  if (cached) return cached;
  const uri = `data:image/png;base64,${bytesToBase64(makeHdrPqPngBytes(rNits, gNits, bNits))}`;
  if (pqUriCache.size >= 64) {
    const first = pqUriCache.keys().next().value;
    if (first) pqUriCache.delete(first);
  }
  pqUriCache.set(key, uri);
  return uri;
}

// --- Color space helpers (sRGB -> Display-P3 & BT.2020) ---------------------

function srgbToLinear(c: number): number {
  return c <= 0.04045 ? c / 12.92 : Math.pow((c + 0.055) / 1.055, 2.4);
}

function linearToSrgb(c: number): number {
  const v = Math.max(0, Math.min(1, c));
  return v <= 0.0031308 ? 12.92 * v : 1.055 * Math.pow(v, 1 / 2.4) - 0.055;
}

export function parseHexRgb(css: string | undefined): [number, number, number] | null {
  if (!css) return null;
  const raw = css.trim();
  if (!raw.startsWith("#")) return null;
  const hex = raw.slice(1);
  if (hex.length === 3 || hex.length === 4) {
    const r = parseInt(hex[0] + hex[0], 16);
    const g = parseInt(hex[1] + hex[1], 16);
    const b = parseInt(hex[2] + hex[2], 16);
    if (Number.isNaN(r) || Number.isNaN(g) || Number.isNaN(b)) return null;
    return [r / 255, g / 255, b / 255];
  }
  if (hex.length === 6 || hex.length === 8) {
    const r = parseInt(hex.slice(0, 2), 16);
    const g = parseInt(hex.slice(2, 4), 16);
    const b = parseInt(hex.slice(4, 6), 16);
    if (Number.isNaN(r) || Number.isNaN(g) || Number.isNaN(b)) return null;
    return [r / 255, g / 255, b / 255];
  }
  return null;
}

/** ITU-R BT.2087 linear sRGB -> linear BT.2020 conversion. */
export function srgbToBt2020Linear(r: number, g: number, b: number): [number, number, number] {
  const rl = srgbToLinear(r);
  const gl = srgbToLinear(g);
  const bl = srgbToLinear(b);
  return [
    0.6274039 * rl + 0.3292830 * gl + 0.0433131 * bl,
    0.0690973 * rl + 0.9195404 * gl + 0.0113623 * bl,
    0.0163914 * rl + 0.0880133 * gl + 0.8955953 * bl,
  ];
}

/**
 * Promotes a theme hex colour into a Display-P3 CSS colour with a restrained
 * wide-gamut chroma expansion (`boost`). Neutrals (`r === g === b`) remain
 * 100% neutral so white/cream focus rings never pick up a tint.
 */
export function toWideGamutP3(cssColor: string | undefined, boost = 0.42): string | null {
  const rgb = parseHexRgb(cssColor);
  if (!rgb) return null;
  const [r, g, b] = rgb;
  const rl = srgbToLinear(r);
  const gl = srgbToLinear(g);
  const bl = srgbToLinear(b);
  // Exact linear sRGB -> linear Display-P3 matrix.
  const p3r = 0.822462 * rl + 0.177538 * gl;
  const p3g = 0.033194 * rl + 0.966806 * gl;
  const p3b = 0.017083 * rl + 0.072397 * gl + 0.910520 * bl;
  const k = Math.max(0, Math.min(0.65, boost));
  const outR = linearToSrgb(p3r + (rl - p3r) * k);
  const outG = linearToSrgb(p3g + (gl - p3g) * k);
  const outB = linearToSrgb(p3b + (bl - p3b) * k);
  return `color(display-p3 ${outR.toFixed(4)} ${outG.toFixed(4)} ${outB.toFixed(4)})`;
}

/** Generates a theme-tinted 16-bit BT.2020 PQ specular highlight data URI. */
export function makeTintedHdrPqUri(cssColor: string | undefined, peakNits: number): string {
  const rgb = parseHexRgb(cssColor);
  if (!rgb) return makeHdrPqPngDataUri(peakNits);
  const [r2020, g2020, b2020] = srgbToBt2020Linear(rgb[0], rgb[1], rgb[2]);
  const peak = Math.max(r2020, g2020, b2020, 0.01);
  // Mix 52% theme hue with 48% specular white so highlights feel luminous, never muddy.
  const mix = (v: number) => (0.48 + 0.52 * (v / peak)) * peakNits;
  return makeHdrPqPngDataUri(mix(r2020), mix(g2020), mix(b2020));
}

// Persistent 203-nit PQ anchor pixel keeps Skia's unified HDR compositor warm
// across screens without allocating any WebGPU swapchain.
const HDR_ANCHOR_URI = makeHdrPqPngDataUri(203);

/**
 * Zero-swapchain HDR highlight lift for hero/wallpaper backdrops.
 * Composites a static 91-byte BT.2020 PQ specular layer via `mix-blend-mode: soft-light`
 * inside an isolated backdrop container, expanding highlights while keeping pure black at #000.
 */
export function HdrArt({ src }: { src?: string }) {
  if (!src || hdrStatus.value !== "extended") return null;
  return <div class="hdr-art-boost" aria-hidden="true" />;
}

/** Keep focus art helpers exported for UI geometry tests and future overlays. */
export function focusVisual(control: HTMLElement) {
  return control.querySelector<HTMLElement>(".media-card-art, .dock-bubble, .bubble-disc") ?? control;
}

export function focusRadius(css: string, width: number, height: number, scale: number) {
  const unit = css.endsWith("%") ? Math.min(width, height) / 100 : scale;
  return Math.min(width / 2, height / 2, (parseFloat(css) || 0) * unit);
}

export interface HdrInterfaceProps {
  enabled: boolean;
  lightMode?: boolean;
  accentColor?: string;
  focusColor?: string;
}

function clearHdrVars(root: HTMLElement): void {
  root.dataset.hdr = "off";
  root.style.removeProperty("--hdr-sheen");
  root.style.removeProperty("--hdr-specular");
  root.style.removeProperty("--hdr-focus-tex");
  root.style.removeProperty("--hdr-accent-tex");
  root.style.removeProperty("--accent-hdr");
  root.style.removeProperty("--focus-hdr");
}

function applyHdrVars(root: HTMLElement, lightMode: boolean, accentColor?: string, focusColor?: string): void {
  const sheenNits = lightMode ? 280 : 410;
  const specularNits = lightMode ? 320 : 500;
  const focusNits = lightMode ? 295 : 440;
  const accentNits = lightMode ? 290 : 420;
  const p3Boost = lightMode ? 0.3 : 0.44;

  root.dataset.hdr = "on";
  root.style.setProperty("--hdr-sheen", `url("${makeHdrPqPngDataUri(sheenNits)}")`);
  root.style.setProperty("--hdr-specular", `url("${makeHdrPqPngDataUri(specularNits)}")`);
  root.style.setProperty("--hdr-focus-tex", `url("${makeTintedHdrPqUri(focusColor, focusNits)}")`);
  root.style.setProperty("--hdr-accent-tex", `url("${makeTintedHdrPqUri(accentColor, accentNits)}")`);

  const accentP3 = toWideGamutP3(accentColor, p3Boost) ?? accentColor ?? "";
  const focusP3 = toWideGamutP3(focusColor, p3Boost) ?? focusColor ?? "";
  if (accentP3) root.style.setProperty("--accent-hdr", accentP3);
  if (focusP3) root.style.setProperty("--focus-hdr", focusP3);
}

export function HdrInterface({
  enabled,
  lightMode = false,
  accentColor,
  focusColor,
}: HdrInterfaceProps) {
  const screen = topScreen.value.id;
  // Keep HDR active on all themes (including Cristal) and even across viewer/stream
  // so Windows never flips the fullscreen WebView2 window SDR <-> HDR mid-navigation.
  const active = enabled && screen !== "idle";

  const paletteRef = useRef({ lightMode, accentColor, focusColor });
  paletteRef.current = { lightMode, accentColor, focusColor };

  // 1. Probe display HDR capability only on lifecycle/display events (never on palette changes).
  useEffect(() => {
    const root = document.documentElement;
    const mq = window.matchMedia?.("(dynamic-range: high)");
    let seq = 0;

    const disable = () => {
      clearHdrVars(root);
      hdrStatus.value = "sdr";
    };

    const refresh = async () => {
      const token = ++seq;
      if (!active || document.hidden) {
        disable();
        return;
      }
      const high = Boolean(mq?.matches) || (isTauriRuntime() && await primaryHdrActive().catch(() => false));
      if (token !== seq) return;
      if (!high) {
        disable();
        return;
      }
      const p = paletteRef.current;
      applyHdrVars(root, p.lightMode, p.accentColor, p.focusColor);
      hdrStatus.value = "extended";
    };

    void refresh();
    mq?.addEventListener("change", refresh);
    window.addEventListener("focus", refresh);
    document.addEventListener("visibilitychange", refresh);
    return () => {
      ++seq;
      mq?.removeEventListener("change", refresh);
      window.removeEventListener("focus", refresh);
      document.removeEventListener("visibilitychange", refresh);
    };
  }, [active]);

  // 2. Apply theme/palette color changes synchronously without re-probing native HDR.
  useEffect(() => {
    if (!active || hdrStatus.peek() !== "extended") return;
    applyHdrVars(document.documentElement, lightMode, accentColor, focusColor);
  }, [active, lightMode, accentColor, focusColor]);

  // Clear HDR variables only when unmounting the component (theme/accent changes
  // keep the current HDR state active until refresh finishes so Windows never flips SDR <-> HDR).
  useEffect(
    () => () => {
      clearHdrVars(document.documentElement);
      hdrStatus.value = "sdr";
    },
    [],
  );

  if (!active || hdrStatus.value !== "extended") return null;
  return (
    <img
      class="hdr-anchor"
      src={HDR_ANCHOR_URI}
      alt=""
      aria-hidden="true"
      width={1}
      height={1}
      decoding="async"
    />
  );
}
