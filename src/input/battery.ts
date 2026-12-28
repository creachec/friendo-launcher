import { computed, signal } from "@preact/signals";
import * as api from "../api/tauri";
import { t, type TranslationKey } from "../i18n";

// ============================================================================
// Controller battery (XInput). Rust polls the pads and emits
// `controller-battery`; the low-battery toast also comes from Rust, so it shows
// over a game too. Each window (launcher, HUD) keeps its own copy here.
// ============================================================================

export const controllerBattery = signal<api.ControllerBattery[]>([]);

/** The pad to show: the weakest battery first, then a wired one, else none. */
export function weakestPad(list: api.ControllerBattery[]): api.ControllerBattery | null {
  const onBattery = list.filter((p) => p.source === "battery" && p.percent !== null);
  if (onBattery.length) {
    return onBattery.reduce((low, p) => ((p.percent ?? 100) < (low.percent ?? 100) ? p : low));
  }
  return list.find((p) => p.source === "wired") ?? list[0] ?? null;
}

export const shownPad = computed(() => weakestPad(controllerBattery.value));

const LEVEL_KEYS: Record<NonNullable<api.ControllerBattery["level"]>, TranslationKey> = {
  full: "battery.level.full",
  medium: "battery.level.medium",
  low: "battery.level.low",
  empty: "battery.level.empty",
};

/**
 * Spoken label, e.g. "Controle 1: bateria média" / "Controller 1: medium battery". XInput only reports four
 * steps, so words are more honest than a fake percentage.
 */
export function batteryLabel(pad: api.ControllerBattery): string {
  const who = pad.name?.trim() || t("battery.controller", { slot: pad.slot + 1 });
  if (pad.source === "wired") return t("battery.wired", { name: who });
  if (pad.source === "unknown" || !pad.level) return t("battery.unknown", { name: who });
  if (pad.exactPercent && pad.percent !== null) return t("battery.percent", { name: who, percent: pad.percent });
  return t("battery.withLevel", { name: who, level: t(LEVEL_KEYS[pad.level]) });
}

/** Loads the last reading and follows changes. Returns the cleanup. */
export function startControllerBattery(): () => void {
  let disposed = false;
  void api.getControllerBattery().then((list) => {
    if (!disposed) controllerBattery.value = list;
  }).catch(() => {});
  const off = api.subscribeEvent<api.ControllerBattery[]>("controller-battery", (list) => {
    controllerBattery.value = list;
  });
  return () => {
    disposed = true;
    void off.then((u) => u()).catch(() => {});
  };
}
