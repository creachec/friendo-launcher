import { useEffect, useRef, useState } from "preact/hooks";
import type { PerformanceMode, ThemePreset } from "../../types";
import { hexToRgbNormalized } from "../presets";

export interface BackgroundStageProps {
  theme: ThemePreset;
  particlesEnabled: boolean;
  crtDimEnabled: boolean;
  performanceMode: PerformanceMode;
  standbyActive: boolean;
  wideGamut?: boolean;
  heroUrl?: string | null;
  wallpaperUrl?: string | null;
  dimHero?: boolean;
}

const VERT_SRC = `#version 300 es
precision highp float;
const vec2 POS[6] = vec2[](
  vec2(-1.0, -1.0), vec2( 1.0, -1.0), vec2(-1.0,  1.0),
  vec2(-1.0,  1.0), vec2( 1.0, -1.0), vec2( 1.0,  1.0)
);
out vec2 vUv;
void main() {
  vec2 p = POS[gl_VertexID];
  vUv = p * 0.5 + 0.5;
  gl_Position = vec4(p, 0.0, 1.0);
}
`;

const FRAG_SRC = `#version 300 es
precision highp float;

in vec2 vUv;
out vec4 fragColor;

uniform vec2 uResolution;
uniform float uTime;
uniform float uParticles;
uniform float uCrtDim;
uniform float uIsLight;
uniform vec3 uBgBase;
uniform vec3 uWaveA;
uniform vec3 uWaveB;
uniform vec3 uWaveC;
uniform vec3 uParticleCol;

float hash21(vec2 p) {
  p = fract(p * vec2(123.34, 456.21));
  p += dot(p, p + 45.32);
  return fract(p.x * p.y);
}

// Smooth XMB Silk Wave Ribbon evaluator
float silkWave(vec2 uv, float t, float freq, float amp, float speed, float yOffset, float width) {
  float x = uv.x * freq;
  float y = yOffset
    + sin(x + t * speed) * amp
    + sin(x * 1.85 - t * speed * 0.72 + 1.4) * (amp * 0.45)
    + cos(x * 0.62 + t * speed * 0.41) * (amp * 0.35);
  float dist = abs(uv.y - y);
  // Translucent silk core + sharp luminous crest
  float ribbon = exp(-pow(dist / width, 2.0));
  float ridge = exp(-pow(dist / (width * 0.16), 2.0));
  return ribbon * 0.65 + ridge * 0.55;
}

void main() {
  vec2 uv = vUv;
  float aspect = uResolution.x / max(uResolution.y, 1.0);
  float t = uTime;

  // Base vertical + subtle radial vignette gradient
  vec3 topCol = mix(uBgBase * 1.18, uBgBase * 0.94, uIsLight);
  vec3 botCol = mix(uBgBase * 0.76, uBgBase * 1.04, uIsLight);
  vec3 col = mix(botCol, topCol, smoothstep(0.0, 1.0, uv.y));

  // Subtle Friendo Palco diagonal warm bloom on dark mode
  float diag = smoothstep(1.35, -0.25, length((uv - vec2(0.74, 0.28)) * vec2(aspect * 0.65, 1.0)));
  col = mix(col, uWaveA, diag * (uIsLight > 0.5 ? 0.14 : 0.24));

  // 5 layered PS3/XOrA sweeping translucent silk wave ribbons
  float w1 = silkWave(uv, t, 3.1, 0.11, 0.36, 0.46, 0.16);
  float w2 = silkWave(uv, t + 2.3, 2.4, 0.13, 0.29, 0.52, 0.13);
  float w3 = silkWave(uv, t + 5.1, 4.0, 0.085, 0.45, 0.43, 0.09);
  float w4 = silkWave(uv, t + 8.4, 2.9, 0.095, 0.24, 0.58, 0.11);
  float w5 = silkWave(uv, t + 11.0, 5.2, 0.055, 0.52, 0.49, 0.055);

  float specular = smoothstep(0.35, 0.95, w3 * 0.6 + w5 * 0.7);
  vec3 waveTint = mix(uWaveA, uWaveB, smoothstep(0.05, 0.92, uv.x));
  vec3 silk = waveTint * (w1 * 0.42 + w2 * 0.36 + w4 * 0.28)
            + uWaveC * (specular * (uIsLight > 0.5 ? 0.32 : 0.38));

  if (uIsLight > 0.5) {
    col = mix(col, mix(col, waveTint, 0.65) + uWaveC * 0.15, clamp(w1 * 0.38 + w2 * 0.32 + w3 * 0.24, 0.0, 0.85));
  } else {
    col += silk * 0.78;
  }

  // Ambient floating Bokeh particles (GPU evaluated — zero CPU overhead)
  if (uParticles > 0.5) {
    float bokehAcc = 0.0;
    for (int i = 0; i < 18; i++) {
      float fi = float(i);
      float seedX = hash21(vec2(fi, 1.37));
      float seedY = hash21(vec2(fi, 7.91));
      float size = mix(0.014, 0.052, hash21(vec2(fi, 3.19)));
      float speed = mix(0.015, 0.042, hash21(vec2(fi, 5.73)));
      vec2 center = vec2(
        fract(seedX + sin(t * 0.18 + fi * 1.9) * 0.06 + t * speed * 0.35),
        fract(seedY + t * speed)
      );
      vec2 delta = (uv - center) * vec2(aspect, 1.0);
      float d = length(delta);
      float circle = smoothstep(size, size * 0.32, d);
      float rim = smoothstep(size, size * 0.76, d) * smoothstep(size * 0.55, size * 0.85, d);
      float pulse = 0.55 + 0.45 * sin(t * 1.2 + fi * 2.4);
      bokehAcc += (circle * 0.35 + rim * 0.5) * pulse;
    }
    col = mix(col, uParticleCol, clamp(bokehAcc * (uIsLight > 0.5 ? 0.18 : 0.26), 0.0, 0.45));
  }

  // Optional 4x3 RGB Aperture-Grille CRT DIM shader pass
  if (uCrtDim > 0.5) {
    vec2 px = gl_FragCoord.xy;
    float scan = 0.84 + 0.16 * sin(px.y * 2.0943951); // 3px period
    int triad = int(mod(px.x, 4.0));
    vec3 grille = triad == 0 ? vec3(1.06, 0.90, 0.90)
                : triad == 1 ? vec3(0.90, 1.06, 0.90)
                : triad == 2 ? vec3(0.90, 0.90, 1.06)
                             : vec3(0.82, 0.82, 0.84);
    float vig = smoothstep(1.15, 0.25, length((uv - 0.5) * vec2(1.15, 1.05)));
    col *= scan * grille * mix(0.72, 1.0, vig) * 0.92;
  }

  // Gentle vignette
  float softVig = smoothstep(1.38, 0.25, length((uv - 0.5) * vec2(1.1, 1.0)));
  col *= mix(uIsLight > 0.5 ? 0.93 : 0.78, 1.0, softVig);

  fragColor = vec4(clamp(col, 0.0, 1.0), 1.0);
}
`;

function compileShader(gl: WebGL2RenderingContext, type: number, src: string): WebGLShader | null {
  const shader = gl.createShader(type);
  if (!shader) return null;
  gl.shaderSource(shader, src);
  gl.compileShader(shader);
  if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS)) {
    gl.deleteShader(shader);
    return null;
  }
  return shader;
}

function createProgram(gl: WebGL2RenderingContext): WebGLProgram | null {
  const vs = compileShader(gl, gl.VERTEX_SHADER, VERT_SRC);
  const fs = compileShader(gl, gl.FRAGMENT_SHADER, FRAG_SRC);
  if (!vs || !fs) return null;
  const prog = gl.createProgram();
  if (!prog) return null;
  gl.attachShader(prog, vs);
  gl.attachShader(prog, fs);
  gl.linkProgram(prog);
  gl.deleteShader(vs);
  gl.deleteShader(fs);
  if (!gl.getProgramParameter(prog, gl.LINK_STATUS)) {
    gl.deleteProgram(prog);
    return null;
  }
  return prog;
}

export function BackgroundStage(props: BackgroundStageProps) {
  const {
    theme,
    particlesEnabled,
    crtDimEnabled,
    performanceMode,
    standbyActive,
    wideGamut = false,
    heroUrl,
    wallpaperUrl,
    dimHero = true,
  } = props;

  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const [webglFailed, setWebglFailed] = useState(false);
  // A canvas never gives a second context, so each start needs a new element.
  const [epoch, setEpoch] = useState(0);

  // Keep latest reactive props in refs for smooth uniform interpolation without re-creating WebGL context
  const glRef = useRef<WebGL2RenderingContext | null>(null);
  const configRef = useRef({
    theme,
    particlesEnabled,
    crtDimEnabled,
    performanceMode,
    standbyActive,
    wideGamut,
  });
  configRef.current = { theme, particlesEnabled, crtDimEnabled, performanceMode, standbyActive, wideGamut };

  // Switch WebGL2 drawing buffer color space smoothly without recreating the context.
  useEffect(() => {
    const gl = glRef.current;
    if (!gl) return;
    try {
      if ("drawingBufferColorSpace" in gl) {
        (gl as WebGL2RenderingContext & { drawingBufferColorSpace: string }).drawingBufferColorSpace =
          wideGamut ? "display-p3" : "srgb";
      }
    } catch {
      // Fall back to sRGB on drivers without Display-P3 WebGL2 output.
    }
  }, [wideGamut]);

  // Smooth color interpolation state
  const colorLerpRef = useRef({
    bg: hexToRgbNormalized(theme.bgBase),
    a: hexToRgbNormalized(theme.waveColorA),
    b: hexToRgbNormalized(theme.waveColorB),
    c: hexToRgbNormalized(theme.waveColorC),
    p: hexToRgbNormalized(theme.particleColor),
    isLight: theme.isLight ? 1 : 0,
  });

  // WebGL2 render loop + Standby 1x1 teardown
  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;

    // Standby Teardown: immediately collapse canvas to 1x1 & cancel RAF to free GPU memory!
    if (standbyActive) {
      canvas.width = 1;
      canvas.height = 1;
      return;
    }

    let gl: WebGL2RenderingContext | null = null;
    try {
      gl = canvas.getContext("webgl2", {
        alpha: false,
        antialias: false,
        depth: false,
        stencil: false,
        powerPreference: performanceMode === "performance" ? "low-power" : "high-performance",
      });
    } catch {
      gl = null;
    }

    if (!gl) {
      setWebglFailed(true);
      return;
    }
    setWebglFailed(false);
    glRef.current = gl;
    try {
      if ("drawingBufferColorSpace" in gl) {
        (gl as WebGL2RenderingContext & { drawingBufferColorSpace: string }).drawingBufferColorSpace =
          configRef.current.wideGamut ? "display-p3" : "srgb";
      }
    } catch {
      // Fall back to sRGB on drivers without Display-P3 WebGL2 output.
    }

    let rafId = 0;
    const prog = createProgram(gl);
    if (!prog) {
      // Release the context we just made, or every retry leaks one (browsers cap them at ~16).
      gl.getExtension("WEBGL_lose_context")?.loseContext();
      setWebglFailed(true);
      return;
    }

    // A game or a driver reset can take the GPU away: start again when it returns.
    const lost = (e: Event) => {
      e.preventDefault();
      window.cancelAnimationFrame(rafId);
    };
    const restored = () => setEpoch((n) => n + 1);
    canvas.addEventListener("webglcontextlost", lost);
    canvas.addEventListener("webglcontextrestored", restored);

    const vao = gl.createVertexArray();
    gl.bindVertexArray(vao);
    gl.useProgram(prog);

    const locRes = gl.getUniformLocation(prog, "uResolution");
    const locTime = gl.getUniformLocation(prog, "uTime");
    const locParticles = gl.getUniformLocation(prog, "uParticles");
    const locCrt = gl.getUniformLocation(prog, "uCrtDim");
    const locLight = gl.getUniformLocation(prog, "uIsLight");
    const locBg = gl.getUniformLocation(prog, "uBgBase");
    const locWaveA = gl.getUniformLocation(prog, "uWaveA");
    const locWaveB = gl.getUniformLocation(prog, "uWaveB");
    const locWaveC = gl.getUniformLocation(prog, "uWaveC");
    const locPart = gl.getUniformLocation(prog, "uParticleCol");

    const resize = () => {
      if (!canvas || !gl) return;
      const cfg = configRef.current;
      if (cfg.standbyActive) {
        canvas.width = 1;
        canvas.height = 1;
        return;
      }
      const maxDpr = cfg.performanceMode === "performance" ? 1 : cfg.performanceMode === "auto" ? 1.5 : 2;
      const dpr = Math.min(window.devicePixelRatio || 1, maxDpr);
      // The soft procedural background doesn't need a full-size 4K buffer.
      const maxWidth = cfg.performanceMode === "performance" ? 1280 : cfg.performanceMode === "auto" ? 1440 : 1920;
      const scale = Math.min(1, maxWidth / Math.max(1, window.innerWidth * dpr));
      const w = Math.max(1, Math.floor(window.innerWidth * dpr * scale));
      const h = Math.max(1, Math.floor(window.innerHeight * dpr * scale));
      if (canvas.width !== w || canvas.height !== h) {
        canvas.width = w;
        canvas.height = h;
      }
      gl.viewport(0, 0, canvas.width, canvas.height);
    };

    resize();
    window.addEventListener("resize", resize);

    const startTs = performance.now();
    let lastDrawTs = 0;

    const lerp3 = (cur: [number, number, number], target: [number, number, number], k: number) => {
      cur[0] += (target[0] - cur[0]) * k;
      cur[1] += (target[1] - cur[1]) * k;
      cur[2] += (target[2] - cur[2]) * k;
    };

    let palette: ThemePreset | undefined;
    let targets: typeof colorLerpRef.current;

    const draw = (now: number) => {
      const cfg = configRef.current;
      if (cfg.standbyActive) {
        canvas.width = 1;
        canvas.height = 1;
        return;
      }

      // Keep the interface at native refresh, redraw the slow backdrop separately.
      const minDelta = cfg.performanceMode === "auto" || cfg.performanceMode === "performance" ? 32 : 16;
      if (now - lastDrawTs >= minDelta) {
        lastDrawTs = now;
        const t = (now - startTs) * 0.001;
        const cState = colorLerpRef.current;
        if (palette !== cfg.theme) {
          palette = cfg.theme;
          targets = {
            bg: hexToRgbNormalized(palette.bgBase),
            a: hexToRgbNormalized(palette.waveColorA),
            b: hexToRgbNormalized(palette.waveColorB),
            c: hexToRgbNormalized(palette.waveColorC),
            p: hexToRgbNormalized(palette.particleColor),
            isLight: palette.isLight ? 1 : 0,
          };
        }
        const k = minDelta === 32 ? 0.154 : 0.08;
        lerp3(cState.bg, targets.bg, k);
        lerp3(cState.a, targets.a, k);
        lerp3(cState.b, targets.b, k);
        lerp3(cState.c, targets.c, k);
        lerp3(cState.p, targets.p, k);
        cState.isLight += (targets.isLight - cState.isLight) * k;

        gl!.useProgram(prog);
        gl!.bindVertexArray(vao);
        gl!.uniform2f(locRes, canvas.width, canvas.height);
        gl!.uniform1f(locTime, t);
        gl!.uniform1f(locParticles, cfg.particlesEnabled ? 1.0 : 0.0);
        gl!.uniform1f(locCrt, cfg.crtDimEnabled ? 1.0 : 0.0);
        gl!.uniform1f(locLight, cState.isLight);
        gl!.uniform3fv(locBg, cState.bg);
        gl!.uniform3fv(locWaveA, cState.a);
        gl!.uniform3fv(locWaveB, cState.b);
        gl!.uniform3fv(locWaveC, cState.c);
        gl!.uniform3fv(locPart, cState.p);
        gl!.drawArrays(gl!.TRIANGLES, 0, 6);
      }

      rafId = window.requestAnimationFrame(draw);
    };

    rafId = window.requestAnimationFrame(draw);

    return () => {
      window.cancelAnimationFrame(rafId);
      window.removeEventListener("resize", resize);
      canvas.removeEventListener("webglcontextlost", lost);
      canvas.removeEventListener("webglcontextrestored", restored);
      if (gl) {
        glRef.current = null;
        gl.deleteVertexArray(vao);
        gl.deleteProgram(prog);
        canvas.width = canvas.height = 1;
        // Without this the driver keeps the context until the garbage collector runs.
        gl.getExtension("WEBGL_lose_context")?.loseContext();
      }
    };
  }, [standbyActive, performanceMode, epoch]);

  const activeWallpaper = heroUrl || wallpaperUrl || theme.wallpaperPath || null;

  return (
    <div
      aria-hidden="true"
      data-standby={standbyActive ? "true" : "false"}
      style={{
        position: "fixed",
        inset: 0,
        zIndex: 0,
        overflow: "hidden",
        pointerEvents: "none",
        background: webglFailed
          ? `radial-gradient(ellipse at 70% 35%, ${theme.waveColorA} 0%, ${theme.bgBase} 72%)`
          : theme.bgBase,
      }}
    >
      {/* Layer 1: WebGL2 Silk Wave + Bokeh Canvas (collapses to 1x1 on Standby) */}
      <canvas
        key={`${performanceMode}:${standbyActive}:${epoch}`}
        ref={canvasRef}
        style={{
          position: "absolute",
          inset: 0,
          width: standbyActive ? "1px" : "100%",
          height: standbyActive ? "1px" : "100%",
          display: "block",
          opacity: standbyActive ? 0 : 1,
        }}
      />

      {/* Layer 2: Dynamic per-game full-bleed blurred Hero wallpaper crossfade */}
      {!standbyActive && activeWallpaper && (
        <div
          key={activeWallpaper}
          class="fl-anim-fade"
          style={{
            position: "absolute",
            inset: "-24px",
            backgroundImage: `url("${activeWallpaper}")`,
            backgroundSize: "cover",
            backgroundPosition: "center",
            filter: "blur(18px) saturate(1.12)",
            opacity: theme.isLight ? 0.24 : 0.36,
            transform: "scale(1.06)",
            transition: "opacity 420ms ease",
          }}
        />
      )}

      {!standbyActive && activeWallpaper && dimHero && (
        <div
          style={{
            position: "absolute",
            inset: 0,
            background: theme.isLight
              ? "linear-gradient(180deg, rgba(244,247,252,0.72) 0%, rgba(244,247,252,0.52) 48%, rgba(244,247,252,0.86) 100%)"
              : "linear-gradient(180deg, rgba(10,11,14,0.72) 0%, rgba(10,11,14,0.44) 45%, rgba(10,11,14,0.88) 100%)",
          }}
        />
      )}

      {/* Optional CSS Aperture-Grille CRT DIM reinforcement over hero/video */}
      {!standbyActive && crtDimEnabled && <div class="fl-crt-grille" />}
    </div>
  );
}
