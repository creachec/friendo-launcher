/// <reference types="@webgpu/types" />
import { signal } from "@preact/signals";
import { useEffect, useLayoutEffect, useRef, useState } from "preact/hooks";
import { primaryHdrActive, isTauriRuntime } from "../api/tauri";
import { activeScreenRoot, focusedId } from "../nav/focus";
import { topScreen } from "../nav/router";

export const hdrStatus = signal<"sdr" | "extended" | "unavailable">("sdr");
const gpu = signal<GPUDevice | null>(null);
const format = "rgba16float";

// One draw per new background, never a fullscreen frame loop. Preserve neutral
// midtones and expand the brightest highlights of SDR artwork for an HDR output.
const vertex = `
@vertex fn vs(@builtin(vertex_index) i:u32) -> @builtin(position) vec4f {
  let p = array(vec2f(-1,-1),vec2f(3,-1),vec2f(-1,3));
  return vec4f(p[i],0,1);
}`;
const art = `
@group(0) @binding(0) var original: texture_2d<f32>;
@fragment fn fs(@builtin(position) p:vec4f) -> @location(0) vec4f {
  let rgb = textureLoad(original,vec2i(p.xy),0).rgb;
  let high = max(rgb.r,max(rgb.g,rgb.b));
  let gain = 1.0 + 0.32 * smoothstep(0.73,1.0,high);
  return vec4f(rgb * gain,1.0);
}`;
const contour = `
struct Style { size:vec2f, radius:f32, width:f32, color:vec4f }
@group(0) @binding(0) var<uniform> s:Style;
@fragment fn fs(@builtin(position) p:vec4f) -> @location(0) vec4f {
  let halfSize=s.size*0.5;
  let q=abs(p.xy-halfSize)-halfSize+vec2f(s.radius+s.width);
  let d=length(max(q,vec2f(0)))+min(max(q.x,q.y),0.0)-s.radius;
  let a=1.0-smoothstep(s.width*0.52,s.width*0.52+1.0,abs(d));
  return vec4f(s.color.rgb*1.28*a,a);
}`;

function configure(canvas: HTMLCanvasElement, device: GPUDevice, alpha=false) {
  const ctx = canvas.getContext("webgpu");
  if (!ctx) throw new Error("WebGPU");
  ctx.configure({ device, format, colorSpace:"srgb", alphaMode:alpha?"premultiplied":"opaque", toneMapping:{mode:"extended"} });
  if (ctx.getConfiguration?.()?.toneMapping?.mode !== "extended") {
    ctx.unconfigure();
    throw new Error("SDR");
  }
  return ctx;
}

const pipelines = new WeakMap<GPUDevice, Map<string, GPURenderPipeline>>();
function draw(device: GPUDevice, ctx: GPUCanvasContext, program: string, resource: GPUBindingResource) {
  const cache = pipelines.get(device) ?? new Map<string, GPURenderPipeline>();
  pipelines.set(device, cache);
  let pipeline = cache.get(program);
  if (!pipeline) {
    const module = device.createShaderModule({ code:vertex + program });
    pipeline = device.createRenderPipeline({layout:"auto", vertex:{module, entryPoint:"vs"},
      fragment:{module, entryPoint:"fs", targets:[{format}]}});
    cache.set(program, pipeline);
  }
  const encoder = device.createCommandEncoder();
  const pass = encoder.beginRenderPass({colorAttachments:[{
    view:ctx.getCurrentTexture().createView(), loadOp:"clear", storeOp:"store", clearValue:[0,0,0,0],
  }]});
  pass.setPipeline(pipeline);
  pass.setBindGroup(0,device.createBindGroup({layout:pipeline.getBindGroupLayout(0),entries:[{binding:0,resource}]}));
  pass.draw(3);
  pass.end();
  device.queue.submit([encoder.finish()]);
}

export function HdrArt({ src }: { src:string }) {
  const ref = useRef<HTMLCanvasElement>(null);
  const device = gpu.value;
  const [sizeRevision, setSizeRevision] = useState(0);
  useEffect(() => {
    if (!device) return;
    let timer = 0;
    const resize = () => {
      if (ref.current) ref.current.style.visibility = "hidden";
      window.clearTimeout(timer);
      timer = window.setTimeout(() => setSizeRevision(v => v + 1), 180);
    };
    window.addEventListener("resize",resize);
    return () => { window.clearTimeout(timer); window.removeEventListener("resize",resize); };
  }, [device]);
  useEffect(() => {
    const canvas = ref.current;
    if (!canvas || !device || !src) return;
    let alive = true;
    let ctx: GPUCanvasContext | undefined;
    const image = new Image();
    image.crossOrigin = "anonymous";
    image.src = src;
    void (async () => {
      await image.decode();
      if (!alive) return;
      const ratio = Math.min(1,1920/image.naturalWidth,1080/image.naturalHeight);
      const width = Math.max(1, Math.round(image.naturalWidth*ratio));
      const height = Math.max(1, Math.round(image.naturalHeight*ratio));
      const bitmap = await createImageBitmap(image,{resizeWidth:width,resizeHeight:height});
      if (!alive) { bitmap.close(); return; }
      canvas.width=width; canvas.height=height;
      let texture: GPUTexture | undefined;
      try {
        ctx = configure(canvas,device,true);
        texture = device.createTexture({size:[width,height],format:"rgba8unorm",
          usage:GPUTextureUsage.COPY_DST | GPUTextureUsage.TEXTURE_BINDING | GPUTextureUsage.RENDER_ATTACHMENT});
        device.queue.copyExternalImageToTexture({source:bitmap},{texture},[width,height]);
        draw(device,ctx,art,texture.createView());
        canvas.style.visibility = "visible";
      } finally {
        texture?.destroy();
        bitmap.close();
        image.removeAttribute("src");
      }
    })().catch(() => { canvas.style.visibility = "hidden"; });
    return () => { alive=false; ctx?.unconfigure(); canvas.style.visibility="hidden"; };
  },[device,src,sizeRevision]);
  return device ? <canvas ref={ref} aria-hidden="true" class="hdr-art" /> : null;
}

/** Keep the HDR highlight on the artwork itself, excluding its caption. */
export function focusVisual(control: HTMLElement) {
  return control.querySelector<HTMLElement>(".media-card-art, .dock-bubble, .bubble-disc") ?? control;
}

export function focusRadius(css: string, width: number, height: number, scale: number) {
  const unit = css.endsWith("%") ? Math.min(width,height) / 100 : scale;
  return Math.min(width / 2, height / 2, (parseFloat(css) || 0) * unit);
}

// Draw a tight contour over the selected control on dark themes.
// Keep one persistent WebGPU canvas context per device lifetime instead of
// tearing down and recreating a DXGI HDR swapchain on every D-pad press
// (which triggers Windows 11 DWM/MPO blackouts in fullscreen WebView2).
function FocusLight({ device }: {device: GPUDevice}) {
  const id = focusedId.value;
  const ref = useRef<HTMLCanvasElement>(null);
  const ctxRef = useRef<GPUCanvasContext | null>(null);
  const screen = topScreen.value.key;

  // Release the WebGPU canvas context only when device changes or component unmounts.
  useEffect(() => {
    return () => {
      ctxRef.current?.unconfigure();
      ctxRef.current = null;
    };
  }, [device]);

  useLayoutEffect(() => {
    const canvas = ref.current;
    if (!canvas) return;
    let timer = 0;
    const paint = () => {
      canvas.style.visibility = "hidden";
      if (document.documentElement.dataset.mode === "light") return;
      const control = activeScreenRoot()?.querySelector<HTMLElement>("[data-focused]");
      if (!control || control.dataset.focusId !== id) return;
      const el = focusVisual(control);
      const rect = el.getBoundingClientRect();
      if (!rect.width || !rect.height || rect.width > innerWidth * .95 || rect.height > innerHeight * .78) return;
      // The HDR canvas lives outside the scroll container. A clipped control
      // must never paint a floating frame over the header or controller hints.
      for (let p = el.parentElement; p; p = p.parentElement) {
        const cs = getComputedStyle(p);
        if (cs.overflowX === "visible" && cs.overflowY === "visible") continue;
        const clip = p.getBoundingClientRect();
        if (cs.overflowX !== "visible" && (rect.left < clip.left - 1 || rect.right > clip.right + 1)) return;
        if (cs.overflowY !== "visible" && (rect.top < clip.top - 1 || rect.bottom > clip.bottom + 1)) return;
      }
      // A shrinking sibling can displace the target without resizing it.
      const moving = (a: Animation) => a.playState === "running" &&
        (a instanceof CSSTransition ? ["transform","width","height"].includes(a.transitionProperty)
          : a.effect?.getTiming().iterations !== Infinity);
      if (el.closest(".pad-rail")?.getAnimations({subtree:true}).some(moving)) return;
      for (let p: HTMLElement | null = el; p && p !== root?.parentElement; p = p.parentElement) {
        if (p.getAnimations().some(moving)) return;
      }
      const style = getComputedStyle(el);
      // Match the actual outline (including 4K scale), instead of a second,
      // fixed 2px ring. Leave an extra device pixel for antialiasing.
      const zoom = rect.width / (el.offsetWidth || rect.width);
      const rem = parseFloat(getComputedStyle(document.documentElement).fontSize);
      const disc = el.matches(".bubble-disc");
      const gap = disc ? .35 : el.matches(".dock-bubble") ? .1875 : el.matches(".media-card-art,.tile") ? .25 : .1;
      const line = (parseFloat(style.outlineWidth) || rem * (disc ? .3 : .25)) * zoom;
      const inset = (style.outlineStyle === "none" ? gap * rem : parseFloat(style.outlineOffset) || 0) * zoom;
      const edge = inset + line / 2;
      const pad = edge + line;
      const scale = Math.min(devicePixelRatio,2);
      const w = Math.round((rect.width+2*pad)*scale), h = Math.round((rect.height+2*pad)*scale);
      const radius = focusRadius(style.borderTopLeftRadius,rect.width,rect.height,zoom);
      const pixel = document.createElement("canvas");
      pixel.width = pixel.height = 1;
      const swatch = pixel.getContext("2d");
      if (!swatch) return;
      swatch.fillStyle = style.getPropertyValue("--focus").trim() || "white";
      swatch.fillRect(0,0,1,1);
      const [r,g,b] = swatch.getImageData(0,0,1,1).data;
      const peak = Math.max(r,g,b,1);
      if (canvas.width !== w || canvas.height !== h) {
        canvas.width = w;
        canvas.height = h;
      }
      const data = new Float32Array([w,h,(radius+edge)*scale,line*scale,r/peak,g/peak,b/peak,1]);
      const buffer = device.createBuffer({size:data.byteLength,usage:GPUBufferUsage.UNIFORM | GPUBufferUsage.COPY_DST});
      try {
        ctxRef.current ??= configure(canvas,device,true);
        device.queue.writeBuffer(buffer,0,data);
        draw(device,ctxRef.current,contour,{buffer});
        Object.assign(canvas.style,{left:(rect.left-pad)+"px",top:(rect.top-pad)+"px",
          width:(rect.width+2*pad)+"px",height:(rect.height+2*pad)+"px",visibility:"visible"});
      } catch {
        canvas.style.visibility="hidden";
        ctxRef.current?.unconfigure();
        ctxRef.current = null;
      }
      finally { buffer.destroy(); }
    };
    const update = () => {
      canvas.style.visibility="hidden";
      window.clearTimeout(timer);
      timer=window.setTimeout(paint,95);
    };
    // Focus can be set before Preact moves the row or finishes enlarging
    // the cover. Follow the measured element, not a fixed animation delay.
    const root = activeScreenRoot();
    const target = root?.querySelector<HTMLElement>("[data-focused]");
    const observer = new ResizeObserver(update);
    if (target) observer.observe(target);
    const transition = (e:Event) => {
      if (!(e.target instanceof HTMLElement) || !target) return;
      if (e.target.contains(target) || target.contains(e.target) || target.closest(".pad-rail")?.contains(e.target)) update();
    };
    root?.addEventListener("animationend",transition);
    root?.addEventListener("transitioncancel",transition);
    root?.addEventListener("transitionend",transition);
    root?.addEventListener("transitionrun",transition);
    update();
    window.addEventListener("resize", update);
    document.addEventListener("scroll", update, true);
    return () => {
      window.clearTimeout(timer);
      observer.disconnect();
      root?.removeEventListener("animationend",transition);
      root?.removeEventListener("transitioncancel",transition);
      root?.removeEventListener("transitionend",transition);
      root?.removeEventListener("transitionrun",transition);
      window.removeEventListener("resize",update);
      document.removeEventListener("scroll",update,true);
      canvas.style.visibility="hidden";
    };
  },[device,id,screen]);
  return <canvas ref={ref} class="hdr-focus" aria-hidden="true" />;
}

export function HdrInterface({enabled, lightMode = false}:{enabled:boolean; lightMode?:boolean}) {
  const screen = topScreen.value.id;
  // Light themes (e.g. Cristal) stay on crisp SDR UI compositing so Windows 11
  // extended-HDR scRGB swapchains never wash out light surfaces or drop MPO planes to black.
  const active = enabled && !lightMode && !["viewer","stream","idle"].includes(screen);
  useEffect(() => {
    const mq = window.matchMedia?.("(dynamic-range: high)");
    let seq = 0;
    const release = () => {
      const old = gpu.peek();
      gpu.value=null;
      hdrStatus.value="sdr";
      old?.destroy();
    };
    const refresh = async () => {
      const token=++seq;
      if (!active || document.hidden) { release(); return; }
      const high = mq?.matches || (isTauriRuntime() && await primaryHdrActive().catch(()=>false));
      if (token!==seq) return;
      if (!high) { release(); return; }
      if (gpu.peek()) return;
      let device: GPUDevice | undefined;
      try {
        const adapter = await navigator.gpu?.requestAdapter();
        if (!adapter) throw new Error("GPU");
        device=await adapter.requestDevice();
        if (token!==seq) { device.destroy(); return; }
        const test = document.createElement("canvas");
        configure(test,device).unconfigure();
        const failed = () => {
          if (gpu.peek() !== device) return;
          release();
          hdrStatus.value="unavailable";
        };
        void device.lost.then(failed);
        device.addEventListener("uncapturederror",failed);
        gpu.value=device;
        hdrStatus.value="extended";
      } catch {
        device?.destroy();
        if(token===seq) hdrStatus.value="unavailable";
      }
    };
    void refresh();
    mq?.addEventListener("change",refresh);
    window.addEventListener("focus",refresh);
    document.addEventListener("visibilitychange",refresh);
    return () => {
      ++seq;
      mq?.removeEventListener("change",refresh);
      window.removeEventListener("focus",refresh);
      document.removeEventListener("visibilitychange",refresh);
      release();
    };
  },[active]);
  return active && gpu.value ? <FocusLight device={gpu.value} /> : null;
}
