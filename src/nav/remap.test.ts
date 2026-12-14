import { describe, expect, it } from "vitest";
import {
  ALT_TAB_BUTTONS,
  applyRemap,
  assignButton,
  assignChord,
  CHORD_BUTTONS,
  CHORD_FNS,
  DEFAULT_CHORDS,
  defaultBindings,
  FACE_BUTTONS,
  PAD_BUTTONS,
  REMAP_FNS,
  resolveBindings,
  resolveChords,
  toChordRemap,
  toRemap,
  type Bindings,
  type ChordBindings,
} from "./remap";

const isBijection = (b: Bindings) => new Set(REMAP_FNS.map((f) => b[f])).size === REMAP_FNS.length;
const isValidChords = (c: ChordBindings) =>
  new Set(CHORD_FNS.map((f) => c[f])).size === CHORD_FNS.length && ALT_TAB_BUTTONS.includes(c.altTab);

describe("launcher buttons", () => {
  it("defaults follow the A/B swap", () => {
    expect(defaultBindings(false).confirm).toBe("south");
    expect(defaultBindings(true).confirm).toBe("east");
    expect(applyRemap("confirm", defaultBindings(false))).toBe("confirm");
    expect(applyRemap("confirm", defaultBindings(true))).toBe("back");
    expect(applyRemap("up", defaultBindings(true))).toBe("up");
    expect(applyRemap("guide", defaultBindings(true))).toBe("guide");
  });

  it("X on Buscar swaps with Opções", () => {
    const r = assignButton(defaultBindings(false), "search", "west");
    expect(r.ok && r.bindings.search).toBe("west");
    expect(r.ok && r.bindings.options).toBe("north");
    expect(r.ok && r.moved).toEqual(["options"]);
  });

  it("Confirmar and Voltar refuse shoulder and menu buttons", () => {
    expect(assignButton(defaultBindings(false), "confirm", "lb")).toEqual({ ok: false, reason: "critical-needs-face" });
    expect(assignButton(defaultBindings(false), "back", "start").ok).toBe(false);
  });

  it("taking Confirm's button never pushes Confirm off the face buttons", () => {
    const r = assignButton(defaultBindings(false), "start", "south");
    expect(r.ok).toBe(true);
    if (!r.ok) return;
    expect(r.bindings.start).toBe("south");
    expect(FACE_BUTTONS).toContain(r.bindings.confirm);
    expect(FACE_BUTTONS).toContain(r.bindings.back);
    expect(isBijection(r.bindings)).toBe(true);
  });

  it("every single assignment from every reachable state stays valid", () => {
    // High bits of the LCG avoid low-bit parity lock, plus exhaustive sweeps over every (fn, button) pair.
    let seed = 7;
    const rnd = (n: number) => ((seed = (seed * 1103515245 + 12345) % 2147483648), (seed >>> 16) % n);
    for (const swap of [false, true]) {
      let b = defaultBindings(swap);
      for (let i = 0; i < 400; i++) {
        // Exhaustively verify all 100 (fn, button) transitions from sampled states (including Back displacement).
        if (i % 40 === 0) {
          for (const fn of REMAP_FNS) {
            for (const btn of PAD_BUTTONS) {
              const probe = assignButton(b, fn, btn);
              if (!probe.ok) continue;
              expect(isBijection(probe.bindings)).toBe(true);
              expect(FACE_BUTTONS).toContain(probe.bindings.confirm);
              expect(FACE_BUTTONS).toContain(probe.bindings.back);
              expect(resolveBindings(toRemap(probe.bindings, swap), swap)).toEqual(probe.bindings);
            }
          }
        }
        const r = assignButton(b, REMAP_FNS[rnd(10)], PAD_BUTTONS[rnd(10)]);
        if (!r.ok) continue;
        b = r.bindings;
        expect(isBijection(b)).toBe(true);
        expect(FACE_BUTTONS).toContain(b.confirm);
        expect(FACE_BUTTONS).toContain(b.back);
        expect(resolveBindings(toRemap(b, swap), swap)).toEqual(b);
      }
    }
  });

  it("taking Back's face button never pushes Back off the face buttons", () => {
    const r = assignButton(defaultBindings(false), "start", "east");
    expect(r.ok).toBe(true);
    if (!r.ok) return;
    expect(r.bindings.start).toBe("east");
    expect(FACE_BUTTONS).toContain(r.bindings.back);
    expect(FACE_BUTTONS).toContain(r.bindings.confirm);
    expect(isBijection(r.bindings)).toBe(true);
  });

  it("junk and duplicates in a save still resolve to a safe bijection", () => {
    const b = resolveBindings({ confirm: "lb", back: "lb", search: "nope" as never, start: "south" }, false);
    expect(isBijection(b)).toBe(true);
    expect(FACE_BUTTONS).toContain(b.confirm);
    expect(FACE_BUTTONS).toContain(b.back);
  });

  it("applyRemap is the inverse of the bindings", () => {
    const r = assignButton(defaultBindings(false), "search", "west");
    if (!r.ok) throw new Error("unexpected");
    expect(applyRemap("options", r.bindings)).toBe("search"); // the left face button
    expect(applyRemap("search", r.bindings)).toBe("options"); // the top face button
  });
});

describe("guide combos", () => {
  it("defaults match input/guide_chord.rs", () => {
    expect(DEFAULT_CHORDS).toEqual({ screenshot: "down", instantReplay: "up", toggleMouse: "select", altTab: "start" });
  });

  it("Alt+Tab only accepts Start or Select", () => {
    expect(assignChord(DEFAULT_CHORDS, "altTab", "left").ok).toBe(false);
    const r = assignChord(DEFAULT_CHORDS, "altTab", "select");
    expect(r.ok && r.chords).toEqual({ screenshot: "down", instantReplay: "up", toggleMouse: "start", altTab: "select" });
  });

  it("taking Start from Alt+Tab moves Alt+Tab to Select, never to the d-pad", () => {
    const r = assignChord(DEFAULT_CHORDS, "screenshot", "start");
    expect(r.ok).toBe(true);
    if (!r.ok) return;
    expect(r.chords.screenshot).toBe("start");
    expect(r.chords.altTab).toBe("select");
    expect(r.chords.toggleMouse).toBe("down");
    expect(isValidChords(r.chords)).toBe(true);
  });

  it("every assignment stays valid and round-trips through the save", () => {
    let c: ChordBindings = { ...DEFAULT_CHORDS };
    for (const fn of CHORD_FNS) {
      for (const b of CHORD_BUTTONS) {
        for (const fn2 of CHORD_FNS) {
          for (const b2 of CHORD_BUTTONS) {
            let x = c;
            for (const [f, btn] of [[fn, b], [fn2, b2]] as const) {
              const r = assignChord(x, f, btn);
              if (r.ok) x = r.chords;
            }
            expect(isValidChords(x)).toBe(true);
            expect(resolveChords(toChordRemap(x))).toEqual(x);
            c = x;
          }
        }
      }
    }
  });
});
