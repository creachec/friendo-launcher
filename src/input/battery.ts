import { computed, signal } from "@preact/signals";
import * as api from "../api/tauri";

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

const LEVEL_WORDS: Record<NonNullable<api.ControllerBattery["level"]>, string> = {
  full: "bateria cheia",
  medium: "bateria média",
  low: "bateria fraca",
  empty: "bateria acabando",
};

/**
 * Spoken label, e.g. "Controle 1: bateria média". XInput only reports four
 * steps, so words are more honest than a fake percentage.
 */
export function batteryLabel(pad: api.ControllerBattery): string {
  const who = pad.name?.trim() || `Controle ${pad.slot + 1}`;
  if (pad.source === "wired") return `${who}: no cabo ou receptor 2.4 GHz (sem leitura de bateria)`;
  if (pad.source === "unknown" || !pad.level) return `${who}: bateria desconhecida`;
  if (pad.exactPercent && pad.percent !== null) return `${who}: bateria ${pad.percent}%`;
  return `${who}: ${LEVEL_WORDS[pad.level]}`;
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
