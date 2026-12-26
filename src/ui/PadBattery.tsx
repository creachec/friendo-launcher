import { Battery, BatteryFull, BatteryLow, BatteryMedium, BatteryWarning, Cable, Gamepad2 } from "lucide-preact";
import { batteryLabel, shownPad } from "../input/battery";
import { iconStroke } from "./controls";

/**
 * Small battery gauge for the top bar and the HUD. Shows the weakest pad;
 * nothing at all when no XInput pad is connected. Not focusable: it only informs.
 */
export function PadBattery(p: { class?: string }) {
  const pad = shownPad.value;
  if (!pad) return null;
  const level = pad.source === "battery" ? pad.level : null;
  const Icon =
    pad.source === "wired" ? Cable
      : level === "full" ? BatteryFull
        : level === "medium" ? BatteryMedium
          : level === "low" ? BatteryLow
            : level === "empty" ? BatteryWarning
              : pad.source === "unknown" ? Gamepad2 : Battery;
  const low = level === "low" || level === "empty";
  const label = batteryLabel(pad);
  return (
    <span
      class={`pad-battery ${low ? "is-low" : ""} ${p.class ?? ""}`}
      role="status"
      aria-label={label}
      title={label}
      data-level={level ?? pad.source}
    >
      <Icon strokeWidth={iconStroke()} aria-hidden="true" />
      {pad.source === "battery" && pad.exactPercent && pad.percent !== null && (
        <span class="pad-battery-pct t-num">{pad.percent}%</span>
      )}
      {pad.slot > 0 && <span class="pad-battery-slot t-num">{pad.slot + 1}</span>}
    </span>
  );
}
