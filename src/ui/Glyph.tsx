import type { Action } from "../nav/actions";
import { inputSource, padFamily } from "../nav/input";
import { isRemapFn, rawActionOf } from "../nav/remap";
import { padBindings, settings } from "../state/appStore";
import { glyphFor, type GlyphDevice } from "./glyphs";

export function currentGlyphDevice(): GlyphDevice {
  const forced = settings.value.glyphStyle;
  if (forced === "xbox" || forced === "playstation" || forced === "switch") return forced;
  return inputSource.value === "gamepad" ? padFamily.value : inputSource.value === "keyboard" ? "keyboard" : padFamily.value;
}

export function Glyph({ action }: { action: Action }) {
  const device = currentGlyphDevice();
  const info =
    device !== "keyboard" && isRemapFn(action)
      ? glyphFor(rawActionOf(padBindings.value[action]), device, false)
      : glyphFor(action, device, settings.value.swapConfirmBack);
  const style = info.color
    ? { "--glyph-bg": `${info.color}26`, "--glyph-border": info.color, "--glyph-fg": info.color }
    : undefined;
  return (
    <span class="glyph" data-shape={info.shape} style={style} aria-hidden="true">
      {info.label}
    </span>
  );
}
