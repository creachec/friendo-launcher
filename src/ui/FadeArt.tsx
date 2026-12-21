import { useEffect, useRef, useState } from "preact/hooks";

/** Longer than the `art-in` animation in base.css: the old image goes only after it is covered. */
const SETTLE_MS = 620;

type Layer = { src: string; id: number };

/** Resolves once the image can be painted without a blank frame. */
async function preload(src: string): Promise<void> {
  const img = new Image();
  img.src = src;
  if (img.decode) return img.decode();
  return new Promise((resolve, reject) => {
    img.onload = () => resolve();
    img.onerror = () => reject(new Error("image"));
  });
}

export interface FadeArtProps {
  src: string;
  /** Waits out rapid D-pad navigation: only the game the user stops on is decoded. */
  delay?: number;
  /** Drawn at once, without waiting for the decode (the theme's own picture). */
  initial?: string;
  onError?: () => void;
  /** The current image is fully opaque, so what is behind it can stop drawing. */
  onSettled?: (src: string) => void;
}

/**
 * Full-screen art that changes without flashing: the next picture is decoded
 * off screen first and then fades in over the previous one. At most two
 * images are mounted, and only one after the fade.
 */
export function FadeArt({ src, delay = 160, initial, onError, onSettled }: FadeArtProps) {
  const [layers, setLayers] = useState<Layer[]>(() => (initial ? [{ src: initial, id: 0 }] : []));
  const serial = useRef(0);
  const callbacks = useRef({ onError, onSettled });
  callbacks.current = { onError, onSettled };
  const shown = useRef(initial);

  useEffect(() => {
    if (shown.current === src) return;
    let live = true;
    const wait = window.setTimeout(() => {
      void preload(src).then(
        () => {
          if (!live) return;
          shown.current = src;
          const next = { src, id: ++serial.current };
          setLayers((old) => [...old.slice(-1), next]);
        },
        () => {
          if (!live) return;
          // Better no art than the previous game's art behind this one.
          if (!initial) {
            shown.current = undefined;
            setLayers([]);
          }
          callbacks.current.onError?.();
        },
      );
    }, delay);
    return () => {
      live = false;
      window.clearTimeout(wait);
    };
  }, [src]);

  // Follows the picture on screen, not the requested one: asking for another
  // game mid-fade must not cancel the end of the fade that is running.
  const top = layers.at(-1);
  useEffect(() => {
    if (!top) return;
    const settle = window.setTimeout(() => {
      setLayers((now) => (now.at(-1)?.id === top.id ? [top] : now));
      callbacks.current.onSettled?.(top.src);
    }, SETTLE_MS);
    return () => window.clearTimeout(settle);
  }, [top?.id]);

  // Only the newest picture is ever translucent: one caught mid-fade by the
  // next becomes solid, or the background would show through both.
  return <>{layers.map((l) => <img key={l.id} class={l === top ? "art-in" : undefined} src={l.src} alt="" decoding="sync" draggable={false} />)}</>;
}
