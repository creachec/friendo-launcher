import {
  ACCUM_FRAG, DOWN_FRAG, EMBER_FRAG, EMBER_VERT, FINAL_FRAG, QUAD_VERT, UPSCALE_FRAG, UP_FRAG, sceneFrag,
} from "./shaders";
import type { PerformanceMode } from "../../../types";

type RGB = [number, number, number];

export interface NukePalette {
  bg: RGB;
  deep: RGB;
  mid: RGB;
  hot: RGB;
}

export interface NukeState {
  /** Seconds of scene time. */
  time: number;
  palette: NukePalette;
  /** Seconds since each of the last four shock waves (negative: none). */
  pulses: [number, number, number, number];
  /** 0..1 while the core gathers energy before a launch. */
  charge: number;
  /** 1 at the instant of the detonation, falling to 0. */
  flash: number;
  /** -1..1, the scene leans towards what the user selected. */
  lean: number;
  /** Where the blast sits: 0 centre, 1 the right-hand side the home leaves free. */
  aside: number;
  embers: boolean;
}

/** Render budgets for Nuke (gaming PC native quality; `performance` is kept only for static reduced-motion frames). */
export const NUKE_TIERS: Record<PerformanceMode, {
  width: number; volume: number; steps: number; mirror: number; embers: number; fps: number; budgetMs: number;
}> = {
  quality: { width: 3840, volume: 0.55, steps: 84, mirror: 26, embers: 1400, fps: 120, budgetMs: 8 },
  auto: { width: 3840, volume: 0.5, steps: 84, mirror: 26, embers: 1400, fps: 60, budgetMs: 8 },
  performance: { width: 3840, volume: 0.5, steps: 84, mirror: 26, embers: 1400, fps: 0, budgetMs: 0 },
};

const LADDER = [1, 0.82, 0.66, 0.52, 0.4];
const GLOW_LEVELS = 6;

/** Tileable smooth noise, two octaves, one byte per voxel. */
export function noiseVolume(size = 64, seed = 7): Uint8Array {
  let s = seed >>> 0;
  const random = () => {
    s = (Math.imul(s, 1664525) + 1013904223) >>> 0;
    return s / 4294967296;
  };
  const out = new Float32Array(size ** 3);
  for (const [cells, weight] of [[8, 0.64], [16, 0.36]] as const) {
    const lattice = Float32Array.from({ length: cells ** 3 }, random);
    const at = new Int32Array(size);
    const next = new Int32Array(size);
    const mix = new Float32Array(size);
    for (let i = 0; i < size; i++) {
      const x = (i / size) * cells;
      const f = x - Math.floor(x);
      at[i] = Math.floor(x) % cells;
      next[i] = (at[i] + 1) % cells;
      mix[i] = f * f * (3 - 2 * f);
    }
    let o = 0;
    for (let z = 0; z < size; z++) {
      const z0 = at[z] * cells * cells, z1 = next[z] * cells * cells, fz = mix[z];
      for (let y = 0; y < size; y++) {
        const y0 = at[y] * cells, y1 = next[y] * cells, fy = mix[y];
        for (let x = 0; x < size; x++) {
          const a = at[x], b = next[x], fx = mix[x];
          const row = (base: number) => lattice[base + a] + (lattice[base + b] - lattice[base + a]) * fx;
          const near = row(z0 + y0) + (row(z0 + y1) - row(z0 + y0)) * fy;
          const far = row(z1 + y0) + (row(z1 + y1) - row(z1 + y0)) * fy;
          out[o++] += (near + (far - near) * fz) * weight;
        }
      }
    }
  }
  return Uint8Array.from(out, (v) => Math.max(0, Math.min(255, Math.round((v - 0.5) * 330 + 128))));
}

type Target = { tex: WebGLTexture; fbo: WebGLFramebuffer; w: number; h: number };
type Program = { prog: WebGLProgram; at: (name: string) => WebGLUniformLocation | null };

/**
 * Owns every GPU object of the scene. `dispose()` deletes them all and gives
 * the context back at once: a game must not share memory with a hidden menu.
 */
export class NukeRenderer {
  private gl: WebGL2RenderingContext;
  private programs = new Map<string, Program>();
  private pending: Array<{ name: string; prog: WebGLProgram; shaders: WebGLShader[] }> = [];
  private targets: Target[] = [];
  private noise: WebGLTexture | null = null;
  private vao: WebGLVertexArrayObject | null = null;
  private scene!: Target;
  private history: Target[] = [];
  private full!: Target;
  private glow: Target[] = [];
  private frame = 0;
  private rung = 0;
  private hold = 0;
  private hdr: boolean;
  private parallel: { COMPLETION_STATUS_KHR: number } | null;
  private timer: { TIME_ELAPSED_EXT: number; GPU_DISJOINT_EXT: number } | null;
  private query: WebGLQuery | null = null;
  private measuring = false;
  private disposed = false;
  /** Smoothed GPU cost of a frame in milliseconds, when the driver reports it. */
  gpuMs = 0;

  constructor(private canvas: HTMLCanvasElement, private mode: PerformanceMode) {
    const gl = canvas.getContext("webgl2", {
      alpha: false, antialias: false, depth: false, stencil: false,
      powerPreference: "high-performance",
      // A still frame has to survive after the only draw.
      preserveDrawingBuffer: mode === "performance",
    });
    if (!gl) throw new Error("WebGL2 unavailable");
    this.gl = gl;
    this.hdr = Boolean(gl.getExtension("EXT_color_buffer_float") || gl.getExtension("EXT_color_buffer_half_float"));
    this.parallel = gl.getExtension("KHR_parallel_shader_compile");
    this.timer = gl.getExtension("EXT_disjoint_timer_query_webgl2");
    this.vao = gl.createVertexArray();
    const tier = NUKE_TIERS[mode];
    this.compile("scene", QUAD_VERT, sceneFrag(tier.steps, tier.mirror));
    this.compile("accum", QUAD_VERT, ACCUM_FRAG);
    this.compile("upscale", QUAD_VERT, UPSCALE_FRAG);
    this.compile("ember", EMBER_VERT, EMBER_FRAG);
    this.compile("down", QUAD_VERT, DOWN_FRAG);
    this.compile("up", QUAD_VERT, UP_FRAG);
    this.compile("final", QUAD_VERT, FINAL_FRAG);
  }

  private compile(name: string, vert: string, frag: string): void {
    const gl = this.gl;
    const prog = gl.createProgram();
    const shaders = ([[gl.VERTEX_SHADER, vert], [gl.FRAGMENT_SHADER, frag]] as const).map(([type, src]) => {
      const sh = gl.createShader(type)!;
      gl.shaderSource(sh, src);
      gl.compileShader(sh);
      gl.attachShader(prog, sh);
      return sh;
    });
    gl.linkProgram(prog);
    this.pending.push({ name, prog, shaders });
  }

  /**
   * True once every program is linked. The driver compiles on its own threads,
   * so the menu keeps answering the controller while the scene gets ready.
   */
  ready(): boolean {
    const gl = this.gl;
    if (this.disposed || gl.isContextLost()) return false;
    while (this.pending.length) {
      const { name, prog, shaders } = this.pending[0];
      if (this.parallel && !gl.getProgramParameter(prog, this.parallel.COMPLETION_STATUS_KHR)) return false;
      this.pending.shift();
      const ok = gl.getProgramParameter(prog, gl.LINK_STATUS);
      const why = ok ? "" : shaders.map((s) => gl.getShaderInfoLog(s) ?? "").join("\n") + (gl.getProgramInfoLog(prog) ?? "");
      for (const sh of shaders) gl.deleteShader(sh);
      if (!ok) {
        gl.deleteProgram(prog);
        throw new Error(`Nuke shader "${name}": ${why}`);
      }
      const cache = new Map<string, WebGLUniformLocation | null>();
      this.programs.set(name, {
        prog,
        at: (u) => {
          if (!cache.has(u)) cache.set(u, gl.getUniformLocation(prog, u));
          return cache.get(u)!;
        },
      });
    }
    if (!this.noise) this.uploadNoise();
    return true;
  }

  private uploadNoise(): void {
    const gl = this.gl;
    const size = 64;
    this.noise = gl.createTexture();
    gl.bindTexture(gl.TEXTURE_3D, this.noise);
    gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1);
    gl.texImage3D(gl.TEXTURE_3D, 0, gl.R8, size, size, size, 0, gl.RED, gl.UNSIGNED_BYTE, noiseVolume(size));
    for (const wrap of [gl.TEXTURE_WRAP_S, gl.TEXTURE_WRAP_T, gl.TEXTURE_WRAP_R]) gl.texParameteri(gl.TEXTURE_3D, wrap, gl.REPEAT);
    gl.texParameteri(gl.TEXTURE_3D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_3D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
  }

  private target(w: number, h: number): Target {
    const gl = this.gl;
    const tex = gl.createTexture()!;
    const fbo = gl.createFramebuffer()!;
    gl.bindTexture(gl.TEXTURE_2D, tex);
    if (this.hdr) gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA16F, w, h, 0, gl.RGBA, gl.HALF_FLOAT, null);
    else gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, w, h, 0, gl.RGBA, gl.UNSIGNED_BYTE, null);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
    gl.bindFramebuffer(gl.FRAMEBUFFER, fbo);
    gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, tex, 0);
    gl.clearColor(0, 0, 0, 1);
    gl.clear(gl.COLOR_BUFFER_BIT);
    const made = { tex, fbo, w, h };
    this.targets.push(made);
    return made;
  }

  private freeTargets(): void {
    for (const t of this.targets) {
      this.gl.deleteTexture(t.tex);
      this.gl.deleteFramebuffer(t.fbo);
    }
    this.targets = [];
    this.history = [];
    this.glow = [];
  }

  /** Buffers for a window of this size in device pixels; no-op when nothing changed. */
  resize(cssWidth: number, cssHeight: number, dpr: number): void {
    const tier = NUKE_TIERS[this.mode];
    const k = Math.min(dpr, tier.width / Math.max(1, cssWidth));
    const w = Math.max(16, Math.round(cssWidth * k));
    const h = Math.max(16, Math.round(cssHeight * k));
    if (this.canvas.width !== w || this.canvas.height !== h || !this.targets.length) {
      this.canvas.width = w;
      this.canvas.height = h;
      this.allocate();
    }
  }

  private allocate(): void {
    this.freeTargets();
    const { width: w, height: h } = this.canvas;
    const v = NUKE_TIERS[this.mode].volume * LADDER[this.rung];
    const vw = Math.max(8, Math.round(w * v));
    const vh = Math.max(8, Math.round(h * v));
    this.scene = this.target(vw, vh);
    this.history = [this.target(vw, vh), this.target(vw, vh)];
    this.full = this.target(w, h);
    for (let i = 1; i <= GLOW_LEVELS; i++) {
      this.glow.push(this.target(Math.max(2, w >> i), Math.max(2, h >> i)));
    }
    this.frame = 0;
  }

  private bind(p: Program, target: Target | null, samplers: Record<string, WebGLTexture>): void {
    const gl = this.gl;
    gl.bindFramebuffer(gl.FRAMEBUFFER, target?.fbo ?? null);
    gl.viewport(0, 0, target?.w ?? this.canvas.width, target?.h ?? this.canvas.height);
    gl.useProgram(p.prog);
    let unit = 0;
    for (const [name, tex] of Object.entries(samplers)) {
      gl.activeTexture(gl.TEXTURE0 + unit);
      gl.bindTexture(name === "uNoise" ? gl.TEXTURE_3D : gl.TEXTURE_2D, tex);
      gl.uniform1i(p.at(name), unit++);
    }
  }

  private camera(p: Program, s: NukeState, aspect: number): void {
    const gl = this.gl;
    const swing = Math.sin(s.time * 0.045) * 0.16 + s.lean * 0.05;
    const dist = 8.4 - s.charge * 0.5 + (1 - s.aside) * 0.9;
    const pos: RGB = [Math.sin(swing) * dist, 1.02 + Math.sin(s.time * 0.07) * 0.09, Math.cos(swing) * dist];
    const look: RGB = [0, 1.62, 0];
    const norm = (a: RGB): RGB => {
      const l = Math.hypot(...a) || 1;
      return [a[0] / l, a[1] / l, a[2] / l];
    };
    const back = norm([pos[0] - look[0], pos[1] - look[1], pos[2] - look[2]]);
    const right = norm([back[2], 0, -back[0]]);
    const up: RGB = [
      back[1] * right[2] - back[2] * right[1],
      back[2] * right[0] - back[0] * right[2],
      back[0] * right[1] - back[1] * right[0],
    ];
    gl.uniform3f(p.at("uCamPos"), ...pos);
    gl.uniformMatrix3fv(p.at("uCamMat"), false, [...right, ...up, ...back]);
    gl.uniform1f(p.at("uFocal"), 2.45);
    gl.uniform1f(p.at("uAspect"), aspect);
    gl.uniform2f(p.at("uShift"), ...this.shift(s, aspect));
  }

  private shift(s: NukeState, aspect: number): [number, number] {
    return [s.aside * aspect * 0.4 - s.lean * 0.02, 0.1];
  }

  private paint(p: Program, s: NukeState): void {
    const gl = this.gl;
    gl.uniform3f(p.at("uBg"), ...s.palette.bg);
    gl.uniform3f(p.at("uDeep"), ...s.palette.deep);
    gl.uniform3f(p.at("uMid"), ...s.palette.mid);
    gl.uniform3f(p.at("uHot"), ...s.palette.hot);
    gl.uniform1f(p.at("uTime"), s.time);
    gl.uniform1f(p.at("uFlash"), s.flash);
    gl.uniform1f(p.at("uCharge"), s.charge);
  }

  /** Draws one frame. `still` accumulates enough samples for a clean picture at once. */
  render(s: NukeState, still = false): void {
    if (this.disposed || this.pending.length || !this.targets.length) return;
    const gl = this.gl;
    const aspect = this.canvas.width / this.canvas.height;
    const timed = this.beginTimer();
    const get = (n: string) => this.programs.get(n)!;
    gl.bindVertexArray(this.vao);
    gl.disable(gl.BLEND);

    let shown = this.history[0];
    for (let i = 0; i < (still ? 24 : 1); i++) {
      const scene = get("scene");
      this.bind(scene, this.scene, { uNoise: this.noise! });
      this.camera(scene, s, aspect);
      this.paint(scene, s);
      gl.uniform1f(scene.at("uFrame"), this.frame % 1024);
      gl.uniform4f(scene.at("uPulse"), ...s.pulses);
      gl.drawArrays(gl.TRIANGLES, 0, 3);

      shown = this.history[this.frame % 2];
      const accum = get("accum");
      this.bind(accum, shown, { uSrc: this.scene.tex, uHistory: this.history[(this.frame + 1) % 2].tex });
      gl.uniform2f(accum.at("uTexel"), 1 / this.scene.w, 1 / this.scene.h);
      gl.uniform1f(accum.at("uBlend"), this.frame === 0 ? 1 : Math.max(0.12, s.flash, 1 / (this.frame + 1)));
      gl.drawArrays(gl.TRIANGLES, 0, 3);
      this.frame++;
    }

    const upscale = get("upscale");
    this.bind(upscale, this.full, { uSrc: shown.tex });
    gl.uniform2f(upscale.at("uTexel"), 1 / shown.w, 1 / shown.h);
    gl.drawArrays(gl.TRIANGLES, 0, 3);

    gl.blendFunc(gl.ONE, gl.ONE);
    if (s.embers) {
      gl.enable(gl.BLEND);
      const ember = get("ember");
      this.bind(ember, this.full, {});
      this.camera(ember, s, aspect);
      this.paint(ember, s);
      gl.uniform1f(ember.at("uScale"), this.canvas.height);
      gl.drawArrays(gl.POINTS, 0, NUKE_TIERS[this.mode].embers);
      gl.disable(gl.BLEND);
    }

    const down = get("down");
    let from = this.full;
    this.glow.forEach((level, i) => {
      this.bind(down, level, { uSrc: from.tex });
      gl.uniform2f(down.at("uTexel"), 1 / from.w, 1 / from.h);
      gl.uniform1f(down.at("uKnee"), i === 0 ? 0.55 : 0);
      gl.drawArrays(gl.TRIANGLES, 0, 3);
      from = level;
    });
    gl.enable(gl.BLEND);
    const up = get("up");
    for (let i = this.glow.length - 1; i > 0; i--) {
      this.bind(up, this.glow[i - 1], { uSrc: this.glow[i].tex });
      gl.uniform2f(up.at("uTexel"), 1 / this.glow[i].w, 1 / this.glow[i].h);
      gl.drawArrays(gl.TRIANGLES, 0, 3);
    }
    gl.disable(gl.BLEND);

    const final = get("final");
    this.bind(final, null, { uSrc: this.full.tex, uGlow: this.glow[0].tex, uNoise: this.noise! });
    this.paint(final, s);
    gl.uniform1f(final.at("uAspect"), aspect);
    gl.uniform2f(final.at("uShift"), ...this.shift(s, aspect));
    gl.uniform1f(final.at("uExposure"), 1.05 * (1 - s.charge * 0.35) + s.flash * 5);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
    if (timed) {
      gl.endQuery(this.timer!.TIME_ELAPSED_EXT);
      this.measuring = true;
    }
  }

  /** One query in flight at a time; its result also steers the resolution. */
  private beginTimer(): boolean {
    const { gl, timer } = this;
    if (!timer) return false;
    if (this.measuring && this.query) {
      if (!gl.getQueryParameter(this.query, gl.QUERY_RESULT_AVAILABLE)) return false;
      if (!gl.getParameter(timer.GPU_DISJOINT_EXT)) {
        this.adapt(gl.getQueryParameter(this.query, gl.QUERY_RESULT) / 1e6);
      }
      this.measuring = false;
    }
    this.query ??= gl.createQuery();
    if (!this.query) return false;
    gl.beginQuery(timer.TIME_ELAPSED_EXT, this.query);
    return true;
  }

  private adapt(ms: number): void {
    this.gpuMs = this.gpuMs ? this.gpuMs * 0.9 + ms * 0.1 : ms;
    const { budgetMs } = NUKE_TIERS[this.mode];
    if (!budgetMs || ++this.hold < 50) return;
    const next = nextRung(this.rung, this.gpuMs, budgetMs);
    if (next === this.rung) return;
    this.rung = next;
    this.hold = 0;
    this.gpuMs = 0;
    this.allocate();
  }

  setWideGamut(on: boolean): void {
    try {
      if ("drawingBufferColorSpace" in this.gl) this.gl.drawingBufferColorSpace = on ? "display-p3" : "srgb";
    } catch {
      // sRGB on drivers without Display-P3 output.
    }
  }

  dispose(): void {
    if (this.disposed) return;
    this.disposed = true;
    const gl = this.gl;
    this.freeTargets();
    for (const { prog } of this.programs.values()) gl.deleteProgram(prog);
    for (const { prog, shaders } of this.pending) {
      for (const sh of shaders) gl.deleteShader(sh);
      gl.deleteProgram(prog);
    }
    this.programs.clear();
    this.pending = [];
    gl.deleteTexture(this.noise);
    gl.deleteVertexArray(this.vao);
    if (this.query) gl.deleteQuery(this.query);
    this.noise = this.vao = this.query = null;
    this.canvas.width = this.canvas.height = 1;
    gl.getExtension("WEBGL_lose_context")?.loseContext();
  }
}

/** Where on the resolution ladder a frame of `ms` belongs. Climbs back only with ample room. */
export function nextRung(rung: number, ms: number, budget: number): number {
  if (ms > budget * 1.15) return Math.min(LADDER.length - 1, rung + 1);
  if (rung > 0 && ms < budget * 0.5) return rung - 1;
  return rung;
}
