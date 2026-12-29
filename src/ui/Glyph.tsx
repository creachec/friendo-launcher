import type { Action } from "../nav/actions";
import { inputSource, padFamily, padSeen } from "../nav/input";
import { isRemapFn, rawActionOf } from "../nav/remap";
import { padBindings, settings } from "../state/appStore";
import { glyphFor, type GlyphDevice } from "./glyphs";

export function currentGlyphDevice(): GlyphDevice {
  const forced = settings.value.glyphStyle;
  if (forced === "xbox" || forced === "playstation" || forced === "switch") return forced;
  // The mouse says nothing about a controller: its buttons only once one was used.
  const pad = inputSource.value === "gamepad" || (inputSource.value === "pointer" && padSeen.value);
  return pad ? padFamily.value : "keyboard";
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
