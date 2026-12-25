import { describe, expect, it } from "vitest";
import type { ControllerBattery } from "../api/tauri";
import { batteryLabel, weakestPad } from "./battery";

const pad = (slot: number, source: ControllerBattery["source"], level: ControllerBattery["level"] = null): ControllerBattery => ({
  slot,
  source,
  level,
  percent: level === null ? null : { empty: 5, low: 25, medium: 60, full: 100 }[level],
});

describe("controller battery", () => {
  it("shows nothing without a pad", () => {
    expect(weakestPad([])).toBeNull();
  });

  it("shows the weakest battery, not the first pad", () => {
    const list = [pad(0, "battery", "full"), pad(1, "battery", "low"), pad(2, "wired")];
    expect(weakestPad(list)?.slot).toBe(1);
  });

  it("falls back to a wired pad when no pad runs on battery", () => {
    expect(weakestPad([pad(0, "unknown"), pad(1, "wired")])?.source).toBe("wired");
    expect(weakestPad([pad(3, "unknown")])?.slot).toBe(3);
  });

  it("speaks in levels, not fake percentages", () => {
    expect(batteryLabel(pad(0, "battery", "medium"))).toBe("Controle 1: bateria média");
    expect(batteryLabel(pad(1, "battery", "empty"))).toBe("Controle 2: bateria acabando");
    expect(batteryLabel(pad(0, "wired"))).toBe("Controle 1: no cabo ou receptor 2.4 GHz (sem leitura de bateria)");
    expect(batteryLabel({ slot: 0, source: "battery", level: "full", percent: 78, name: "DualSense", exactPercent: true })).toBe("DualSense: bateria 78%");
    expect(batteryLabel(pad(0, "unknown"))).toBe("Controle 1: bateria desconhecida");
  });
});
