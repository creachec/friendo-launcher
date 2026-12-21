// Nuke: a detonation held in slow motion above a wet reactor floor (ADR-0045).
// Every shader is original. Colours come from the palette, so the same scene
// burns as fission, Cherenkov blue, uranium green or fusion.

export const QUAD_VERT = `#version 300 es
precision highp float;
out vec2 vUv;
void main() {
  vec2 p = vec2(gl_VertexID == 1 ? 3.0 : -1.0, gl_VertexID == 2 ? 3.0 : -1.0);
  vUv = p * 0.5 + 0.5;
  gl_Position = vec4(p, 0.0, 1.0);
}
`;

const CAMERA = `
uniform vec3 uCamPos;
uniform mat3 uCamMat;
uniform float uFocal;
uniform float uAspect;
uniform vec2 uShift;
`;

/** Volume, floor, sky and containment rings. Noisy on purpose: the next pass accumulates it. */
export const sceneFrag = (steps: number, mirrorSteps: number) => `#version 300 es
precision highp float;
precision highp sampler3D;
in vec2 vUv;
out vec4 fragColor;
${CAMERA}
uniform sampler3D uNoise;
uniform float uTime;
uniform float uFrame;
uniform float uCharge;
uniform float uFlash;
uniform vec4 uPulse;
uniform vec3 uBg;
uniform vec3 uDeep;
uniform vec3 uMid;
uniform vec3 uHot;

const float CAP_Y = 2.42;

float hash12(vec2 p) {
  vec3 q = fract(vec3(p.xyx) * 0.1031);
  q += dot(q, q.yzx + 33.33);
  return fract((q.x + q.y) * q.z);
}
mat2 rot(float a) { float c = cos(a), s = sin(a); return mat2(c, -s, s, c); }
float smin(float a, float b, float k) {
  float h = max(k - abs(a - b), 0.0) / k;
  return min(a, b) - h * h * k * 0.25;
}
float noise(vec3 p) { return textureLod(uNoise, p, 0.0).r; }

/** Density of the cloud at p. heat: how much fire shows through the smoke there. */
float cloud(vec3 p, out float heat) {
  float r = length(p.xz);
  // The cap rolls outwards and under itself, the way a buoyant ring of gas does.
  vec2 dir = p.xz / max(r, 1e-3);
  vec2 roll = rot(-uTime * 0.16) * vec2(r - 0.95, p.y - CAP_Y);
  vec3 rolled = vec3(dir.x * (roll.x + 0.95), roll.y, dir.y * (roll.x + 0.95));
  float inCap = smoothstep(1.55, 2.05, p.y);
  vec3 rising = vec3(p.x, p.y - uTime * 0.2, p.z);
  rising.xz *= rot(p.y * 0.55 - uTime * 0.04);
  vec3 q = mix(rising, rolled, inCap);

  float n1 = noise(q * 0.155);
  float n2 = noise(q * 0.37 + 0.31);
  float n3 = noise(q * 0.92 + vec3(0.0, uTime * 0.012, 0.7));
  float n4 = noise(q * 2.3 + 0.13);
  float n = n1 * 0.4 + n2 * 0.32 + n3 * 0.18 + n4 * 0.1;

  float swell = 1.0 - uCharge * 0.22 + uFlash * 0.25;
  float cap = length(vec2(max(r - 0.86 * swell, 0.0), (p.y - CAP_Y) * 1.3)) - 0.74 * swell;
  // A second, smaller crown gives the silhouette its shoulders.
  cap = smin(cap, length(vec2(max(r - 0.34, 0.0), (p.y - CAP_Y - 0.56) * 1.3)) - 0.5 * swell, 0.45);
  float neck = 0.27 + 0.4 * exp(-p.y * 2.2) + 0.3 * smoothstep(1.2, 2.1, p.y);
  float stem = max(r - neck, p.y - CAP_Y);
  float collar = length(vec2(r - 0.72, (p.y - 1.42) * 2.6)) - 0.15;
  float skirt = length(vec2(r - 1.55, (p.y - 0.05) * 1.6)) - 0.33;
  float d = smin(smin(cap, stem, 0.34), smin(collar, skirt, 0.1), 0.16);

  float body = -(d + (n - 0.44) * 1.3);
  float dens = clamp(body * 6.0, 0.0, 1.0);
  if (dens <= 0.0) { heat = 0.0; return 0.0; }
  // Fire lives in the folds (low noise), under the cap and along the stem.
  float under = exp(-1.15 * length(vec2(r * 0.9, p.y - CAP_Y + 0.42)));
  float core = exp(-5.0 * max(r - 0.05, 0.0)) * (1.0 - smoothstep(0.2, 3.1, p.y));
  float crease = n2 * 0.5 + n3 * 0.32 + n4 * 0.18;
  float folds = 1.0 - smoothstep(0.27, 0.52, crease);
  heat = folds * (0.26 + 1.0 * under + 0.6 * core) + 0.22 * under + 0.34 * core * smoothstep(0.0, 0.5, body);
  heat += folds * 0.22 * exp(-p.y * 3.5);
  heat = clamp(heat * (1.0 + uCharge * 0.9 + uFlash * 2.2), 0.0, 2.2);
  return dens;
}

vec3 fire(float h) {
  vec3 c = mix(uDeep * 0.55, uMid, smoothstep(0.12, 0.62, h));
  return mix(c, uHot, smoothstep(0.62, 1.35, h)) * h * h * h * 9.0;
}

bool hitBox(vec3 ro, vec3 rd, out float t0, out float t1) {
  vec3 lo = vec3(-2.15, 0.0, -2.15), hi = vec3(2.15, 3.85, 2.15);
  vec3 a = (lo - ro) / rd, b = (hi - ro) / rd;
  vec3 mn = min(a, b), mx = max(a, b);
  t0 = max(max(mn.x, mn.y), max(mn.z, 0.0));
  t1 = min(mx.x, min(mx.y, mx.z));
  return t1 > t0;
}

/** rgb: light gathered along the ray. a: how much of what is behind still passes. */
vec4 burn(vec3 ro, vec3 rd, int count, float jitter) {
  float t0, t1;
  if (!hitBox(ro, rd, t0, t1)) return vec4(0.0, 0.0, 0.0, 1.0);
  float dt = (t1 - t0) / float(count);
  float t = t0 + dt * jitter;
  vec3 light = vec3(0.0);
  float pass = 1.0;
  for (int i = 0; i < count; i++) {
    vec3 p = ro + rd * t;
    float heat;
    float dens = cloud(p, heat);
    if (dens > 0.004) {
      float a = 1.0 - exp(-dens * dt * 9.5);
      float up = clamp((p.y - CAP_Y) * 0.9 + 0.35, 0.0, 1.0);
      float r = length(p - vec3(0.0, CAP_Y - 0.45, 0.0));
      vec3 smoke = uMid * 0.42 * exp(-1.7 * r) + uDeep * 0.16 * exp(-p.y * 1.4);
      // Sky light from above shapes the top, so the cloud reads against the dark.
      smoke += mix(uBg, uMid + uHot * 0.35, 0.16) * (0.03 + 0.24 * up * up);
      light += pass * a * (smoke * (1.2 - 0.85 * dens) + fire(heat));
      pass *= 1.0 - a;
      if (pass < 0.02) break;
    }
    t += dt;
  }
  return vec4(light, pass);
}

/** Distance to the nearest edge of a hexagonal tile, and the tile id. */
vec3 hexTile(vec2 p) {
  const vec2 s = vec2(1.0, 1.7320508);
  vec4 c = floor(vec4(p, p - vec2(0.5, 1.0)) / s.xyxy) + 0.5;
  vec4 h = vec4(p - c.xy * s, p - (c.zw + 0.5) * s);
  vec4 pick = dot(h.xy, h.xy) < dot(h.zw, h.zw) ? vec4(h.xy, c.xy) : vec4(h.zw, c.zw + 0.5);
  vec2 q = abs(pick.xy);
  return vec3(0.5 - max(dot(q, s * 0.5), q.x), pick.zw);
}

float shock(float r) {
  float glow = 0.0;
  for (int i = 0; i < 4; i++) {
    float age = uPulse[i];
    if (age < 0.0) continue;
    float x = (r - age * 5.2) / (0.1 + age * 0.22);
    glow += exp(-x * x) * exp(-age * 1.5);
  }
  float x = (r - (1.0 - uFlash) * 14.0) / 0.9;
  return glow + 5.0 * uFlash * exp(-x * x);
}

/** Thin containment ring in a tilted plane, with travelling charge. */
vec3 ring(vec3 ro, vec3 rd, float radius, float tiltX, float tiltZ, float spin, float backPass, float tCore) {
  vec3 o = ro - vec3(0.0, 1.42, 0.0);
  o.yz *= rot(tiltX); o.xy *= rot(tiltZ);
  vec3 d = rd;
  d.yz *= rot(tiltX); d.xy *= rot(tiltZ);
  float t = -o.y / d.y;
  if (t < 0.0) return vec3(0.0);
  vec3 p = o + d * t;
  if ((ro + rd * t).y < 0.0) return vec3(0.0);
  float r = length(p.xz);
  float px = t * 0.0011 / max(abs(d.y), 0.12);
  float x = abs(r - radius);
  float line = exp(-pow(x / (0.005 + px), 2.0)) + 0.1 * exp(-x * 17.0);
  float ang = fract(atan(p.z, p.x) / 6.2831853 + spin);
  float head = pow(ang, 7.0) * (1.0 - smoothstep(0.97, 1.0, ang));
  float bright = 0.16 + 2.6 * head + uCharge * 2.5;
  return mix(uMid, uHot, head) * line * bright * (t < tCore ? 1.0 : backPass);
}

vec3 sky(vec3 rd) {
  float h = max(rd.y, 0.0);
  vec3 c = uBg * mix(1.8, 0.6, smoothstep(0.0, 0.7, h));
  // Lit haze behind the blast, darker towards the sides.
  float side = exp(-3.1 * rd.x * rd.x);
  c += uDeep * 0.24 * exp(-h * 7.5) * (0.12 + side);
  c += uMid * 0.12 * exp(-h * 15.0) * side;
  // Ranges far away give the cloud its size.
  float a = rd.x / max(-rd.z, 0.2);
  float ridge = 0.02 + 0.075 * noise(vec3(a * 0.33, 0.17, 0.5)) + 0.02 * noise(vec3(a * 1.6, 0.6, 0.2));
  float rock = 1.0 - smoothstep(ridge - 0.0025, ridge + 0.0025, rd.y);
  c = mix(c, uBg * 0.42 + uDeep * 0.045 * side, rock);
  vec2 grid = rd.xy / max(-rd.z, 0.1) * 150.0;
  float s = hash12(floor(grid));
  vec2 off = fract(grid) - 0.5;
  c += uHot * smoothstep(0.996, 1.0, s) * exp(-dot(off, off) * 22.0) * 1.3 * smoothstep(0.12, 0.4, h) * (0.6 + 0.4 * sin(uTime + s * 900.0));
  return c;
}

void main() {
  vec2 ndc = (vUv * 2.0 - 1.0) * vec2(uAspect, 1.0) - uShift;
  vec3 rd = normalize(uCamMat * vec3(ndc, -uFocal));
  vec3 ro = uCamPos;
  float jitter = fract(52.9829189 * fract(dot(gl_FragCoord.xy, vec2(0.06711056, 0.00583715))) + uFrame * 0.61803399);

  vec4 fog = burn(ro, rd, ${steps}, jitter);
  vec3 back = sky(rd);
  float tCore = dot(vec3(0.0, 1.8, 0.0) - ro, rd);

  if (rd.y < 0.0) {
    float t = -ro.y / rd.y;
    vec3 p = ro + rd * t;
    float r = length(p.xz);
    vec3 hx = hexTile(p.xz * 1.9);
    float id = hash12(hx.yz + 7.0);
    float fade = exp(-t * 0.085);
    float seam = (1.0 - smoothstep(0.0, 0.045 + t * 0.0022, hx.x)) * fade;
    // Each plate is laid slightly off level, so the mirror breaks into facets.
    vec2 wob = (vec2(id, hash12(hx.zy + 3.0)) - 0.5) * 0.045;
    wob += (vec2(noise(p * 0.8), noise(p.zxy * 0.8)) - 0.5) * (0.012 + 0.03 * smoothstep(3.0, 11.0, t));
    vec3 n = normalize(vec3(wob.x, 1.0, wob.y));
    vec3 rr = reflect(rd, n);
    rr.y = abs(rr.y) + 1e-3;
    float fres = 0.09 + 0.91 * pow(1.0 - max(-rd.y, 0.0), 4.0);
    vec4 mirrored = burn(p + vec3(0.0, 0.002, 0.0), rr, ${mirrorSteps}, jitter);
    vec3 seen = mirrored.rgb + sky(rr) * mirrored.a;
    vec3 plate = uBg * (0.35 + 0.4 * id) + uDeep * 0.1 / (1.0 + r * r * 0.32);
    vec3 floorCol = plate + seen * fres * (0.62 + 0.3 * id) * (1.0 - seam);
    float lit = exp(-r * 0.55);
    floorCol += uMid * seam * (0.05 + 1.5 * lit * lit);
    float wave = shock(r);
    floorCol += (uMid * seam * 4.2 + mix(uMid, uHot, 0.35) * 0.18) * wave * fade;
    // A few plates keep a charge.
    floorCol += uMid * step(0.93, id) * smoothstep(0.05, 0.3, hx.x) * 0.34 * fade * (0.5 + 0.5 * sin(uTime * 0.8 + id * 700.0)) * lit;
    back = mix(back, floorCol, exp(-t * 0.045));
  }

  vec3 col = fog.rgb + back * fog.a;
  col += ring(ro, rd, 2.1, 0.32, 0.1, uTime * 0.07, fog.a, tCore);
  col += ring(ro, rd, 2.42, -0.2, 0.34, -uTime * 0.05 + 0.4, fog.a, tCore);
  col += ring(ro, rd, 2.8, 0.1, -0.24, uTime * 0.035 + 0.7, fog.a, tCore);
  col += mix(uMid, uHot, 0.5) * uFlash * uFlash * 2.4 * exp(-1.1 * length(cross(rd, vec3(0.0, 2.0, 0.0) - ro)));
  fragColor = vec4(max(col, 0.0), 1.0);
}
`;

/** Exponential accumulation: hides the ray-march noise the scene pass leaves on purpose. */
export const ACCUM_FRAG = `#version 300 es
precision highp float;
in vec2 vUv;
out vec4 fragColor;
uniform sampler2D uSrc;
uniform sampler2D uHistory;
uniform vec2 uTexel;
uniform float uBlend;
void main() {
  vec3 now = texture(uSrc, vUv).rgb;
  // Clamp the past to what the neighbourhood allows, or moving fire would smear.
  vec3 lo = now, hi = now;
  for (int y = -1; y <= 1; y++) for (int x = -1; x <= 1; x++) {
    vec3 c = texture(uSrc, vUv + vec2(x, y) * uTexel).rgb;
    lo = min(lo, c); hi = max(hi, c);
  }
  vec3 past = clamp(texture(uHistory, vUv).rgb, lo * 0.92, hi * 1.08);
  fragColor = vec4(mix(past, now, uBlend), 1.0);
}
`;

/** Bicubic enlargement, so a half-size volume does not look like one. */
export const UPSCALE_FRAG = `#version 300 es
precision highp float;
in vec2 vUv;
out vec4 fragColor;
uniform sampler2D uSrc;
uniform vec2 uTexel;
vec4 cubic(float v) {
  vec4 n = vec4(1.0, 2.0, 3.0, 4.0) - v;
  vec4 s = n * n * n;
  float x = s.x, y = s.y - 4.0 * s.x, z = s.z - 4.0 * s.y + 6.0 * s.x;
  return vec4(x, y, z, 6.0 - x - y - z) / 6.0;
}
void main() {
  vec2 st = vUv / uTexel - 0.5;
  vec2 f = fract(st);
  st -= f;
  vec4 cx = cubic(f.x), cy = cubic(f.y);
  vec4 c = st.xxyy + vec2(-0.5, 1.5).xyxy;
  vec4 s = vec4(cx.xz + cx.yw, cy.xz + cy.yw);
  vec4 o = (c + vec4(cx.yw, cy.yw) / s) * uTexel.xxyy;
  float sx = s.x / (s.x + s.y), sy = s.z / (s.z + s.w);
  fragColor = mix(
    mix(texture(uSrc, o.yw), texture(uSrc, o.xw), sx),
    mix(texture(uSrc, o.yz), texture(uSrc, o.xz), sx), sy);
}
`;

/** Embers: no buffers, every spark's path is a function of its index and the clock. */
export const EMBER_VERT = `#version 300 es
precision highp float;
${CAMERA}
uniform float uTime;
uniform float uScale;
uniform float uFlash;
out float vHeat;
float h(float n) { return fract(sin(n * 127.1) * 43758.5453); }
void main() {
  float i = float(gl_VertexID);
  float life = mix(5.0, 13.0, h(i + 0.3));
  float age = fract(uTime / life + h(i));
  float turn = h(i + 0.7) * 6.2831853 + age * mix(-2.4, 2.4, h(i + 0.9)) + sin(uTime * 0.3 + i) * 0.12;
  float reach = mix(0.35, 4.6, pow(h(i + 0.5), 1.6)) * (0.45 + age * 0.9) + uFlash * 2.0 * h(i + 0.2);
  vec3 p = vec3(cos(turn) * reach, age * mix(0.7, 4.4, h(i + 0.1)) + 0.03, sin(turn) * reach);
  p.x += sin(p.y * 3.1 + i) * 0.09;
  vec3 v = (p - uCamPos) * uCamMat;
  float z = max(-v.z, 0.05);
  gl_Position = v.z > -0.2 ? vec4(2.0, 2.0, 2.0, 1.0)
    : vec4((v.xy * uFocal / z + uShift) / vec2(uAspect, 1.0), 0.0, 1.0);
  float blink = 0.55 + 0.45 * sin(uTime * mix(3.0, 11.0, h(i + 0.4)) + i);
  vHeat = sin(age * 3.14159) * blink * (1.0 + uFlash * 3.0);
  gl_PointSize = clamp(uScale * mix(0.008, 0.024, h(i + 0.6)) / z, 1.0, 22.0);
}
`;

export const EMBER_FRAG = `#version 300 es
precision highp float;
in float vHeat;
out vec4 fragColor;
uniform vec3 uMid;
uniform vec3 uHot;
void main() {
  float d = length(gl_PointCoord - 0.5) * 2.0;
  float a = exp(-d * d * 4.5) - 0.012;
  if (a <= 0.0) discard;
  fragColor = vec4(mix(uMid, uHot, clamp(vHeat * 1.1 - d, 0.0, 1.0)) * a * vHeat * 2.6, 1.0);
}
`;

/** First level: keeps only what is brighter than the scene around it. */
export const DOWN_FRAG = `#version 300 es
precision highp float;
in vec2 vUv;
out vec4 fragColor;
uniform sampler2D uSrc;
uniform vec2 uTexel;
uniform float uKnee;
void main() {
  vec3 c = texture(uSrc, vUv).rgb * 4.0;
  c += texture(uSrc, vUv - uTexel).rgb + texture(uSrc, vUv + uTexel).rgb;
  c += texture(uSrc, vUv + vec2(uTexel.x, -uTexel.y)).rgb + texture(uSrc, vUv - vec2(uTexel.x, -uTexel.y)).rgb;
  c *= 0.125;
  if (uKnee > 0.0) {
    float l = max(c.r, max(c.g, c.b));
    c *= max(l - uKnee, 0.0) / max(l, 1e-4);
    c = min(c, vec3(14.0));
  }
  fragColor = vec4(c, 1.0);
}
`;

export const UP_FRAG = `#version 300 es
precision highp float;
in vec2 vUv;
out vec4 fragColor;
uniform sampler2D uSrc;
uniform vec2 uTexel;
void main() {
  vec3 c = texture(uSrc, vUv + vec2(-uTexel.x * 2.0, 0.0)).rgb + texture(uSrc, vUv + vec2(uTexel.x * 2.0, 0.0)).rgb;
  c += texture(uSrc, vUv + vec2(0.0, uTexel.y * 2.0)).rgb + texture(uSrc, vUv + vec2(0.0, -uTexel.y * 2.0)).rgb;
  c += (texture(uSrc, vUv + uTexel).rgb + texture(uSrc, vUv - uTexel).rgb) * 2.0;
  c += (texture(uSrc, vUv + vec2(uTexel.x, -uTexel.y)).rgb + texture(uSrc, vUv + vec2(-uTexel.x, uTexel.y)).rgb) * 2.0;
  fragColor = vec4(c / 12.0, 1.0);
}
`;

/** Lens and film: heat haze, colour fringe, glow, ACES curve, vignette, grain. */
export const FINAL_FRAG = `#version 300 es
precision highp float;
precision highp sampler3D;
in vec2 vUv;
out vec4 fragColor;
uniform sampler2D uSrc;
uniform sampler2D uGlow;
uniform sampler3D uNoise;
uniform float uTime;
uniform float uAspect;
uniform vec2 uShift;
uniform float uFlash;
uniform float uCharge;
uniform float uExposure;
vec3 aces(vec3 x) { return clamp((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14), 0.0, 1.0); }
float hash(vec2 p) {
  vec3 q = fract(vec3(p.xyx) * 0.1031);
  q += dot(q, q.yzx + 33.33);
  return fract((q.x + q.y) * q.z);
}
void main() {
  vec2 c = (vUv * 2.0 - 1.0) * vec2(uAspect, 1.0) - uShift;
  float near = exp(-1.4 * dot(c, c));
  vec2 haze = vec2(
    textureLod(uNoise, vec3(vUv * 2.6, uTime * 0.09), 0.0).r,
    textureLod(uNoise, vec3(vUv.yx * 2.6 + 0.4, uTime * 0.09), 0.0).r) - 0.5;
  vec2 uv = vUv + haze * (0.0022 + 0.012 * uCharge) * near;
  vec2 fringe = (vUv - 0.5) * (0.0016 + 0.006 * uFlash) * dot(vUv - 0.5, vUv - 0.5) * 4.0;
  vec3 col = vec3(texture(uSrc, uv + fringe).r, texture(uSrc, uv).g, texture(uSrc, uv - fringe).b);
  col += texture(uGlow, uv).rgb * (0.075 + 0.16 * uFlash);
  col *= uExposure;
  col = aces(col);
  float vig = dot((vUv - 0.5) * vec2(1.05, 0.95), (vUv - 0.5) * vec2(1.05, 0.95));
  col *= 1.0 - 0.75 * smoothstep(0.14, 0.62, vig);
  col = pow(col, vec3(1.0 / 2.2));
  col += (hash(gl_FragCoord.xy + fract(uTime) * 311.0) - 0.5) * 0.026;
  fragColor = vec4(col, 1.0);
}
`;
