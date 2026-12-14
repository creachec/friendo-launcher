import type { Direction } from "./actions";

// ============================================================================
// Pure spatial navigation: given the focused rectangle and a direction, pick
// the best next rectangle. No DOM here, so it is unit-tested directly.
// Scoring follows Android's FocusFinder (beam first, then 13·major² + minor²),
// which behaves well on mixed layouts: hero card + shelves + grid + dock.
// ============================================================================

export interface Rect {
  left: number;
  top: number;
  width: number;
  height: number;
}

export interface Candidate<T = string> {
  id: T;
  rect: Rect;
}

const right = (r: Rect) => r.left + r.width;
const bottom = (r: Rect) => r.top + r.height;
const centerX = (r: Rect) => r.left + r.width / 2;
const centerY = (r: Rect) => r.top + r.height / 2;

/** Is `dest` somewhere in `dir` from `src` (allowing overlap, like a hero card)? */
export function isCandidate(src: Rect, dest: Rect, dir: Direction): boolean {
  // Items on the same row (or column) are never "above" (or "beside") each
  // other, even when a focus animation has lifted one by a few pixels.
  if (sameLine(src, dest, dir)) return false;
  switch (dir) {
    case "left":
      return (right(src) > right(dest) || src.left >= right(dest)) && src.left > dest.left;
    case "right":
      return (src.left < dest.left || right(src) <= dest.left) && right(src) < right(dest);
    case "up":
      return (bottom(src) > bottom(dest) || src.top >= bottom(dest)) && src.top > dest.top;
    case "down":
      return (src.top < dest.top || bottom(src) <= dest.top) && bottom(src) < bottom(dest);
  }
}

/** Do the rects share most of their extent along the axis of `dir`? */
function sameLine(src: Rect, dest: Rect, dir: Direction): boolean {
  const vertical = dir === "up" || dir === "down";
  const a0 = vertical ? src.top : src.left;
  const a1 = vertical ? bottom(src) : right(src);
  const b0 = vertical ? dest.top : dest.left;
  const b1 = vertical ? bottom(dest) : right(dest);
  const overlap = Math.min(a1, b1) - Math.max(a0, b0);
  const smaller = Math.min(a1 - a0, b1 - b0);
  return smaller > 0 && overlap > smaller * 0.75;
}

/** Do the two rects overlap on the axis perpendicular to `dir`? */
function inBeam(src: Rect, dest: Rect, dir: Direction): boolean {
  if (dir === "left" || dir === "right") {
    return bottom(dest) > src.top && dest.top < bottom(src);
  }
  return right(dest) > src.left && dest.left < right(src);
}

function isToDirectionOf(src: Rect, dest: Rect, dir: Direction): boolean {
  switch (dir) {
    case "left":
      return src.left >= right(dest);
    case "right":
      return right(src) <= dest.left;
    case "up":
      return src.top >= bottom(dest);
    case "down":
      return bottom(src) <= dest.top;
  }
}

function majorAxisDistance(src: Rect, dest: Rect, dir: Direction): number {
  switch (dir) {
    case "left":
      return Math.max(0, src.left - right(dest));
    case "right":
      return Math.max(0, dest.left - right(src));
    case "up":
      return Math.max(0, src.top - bottom(dest));
    case "down":
      return Math.max(0, dest.top - bottom(src));
  }
}

function majorAxisDistanceToFarEdge(src: Rect, dest: Rect, dir: Direction): number {
  switch (dir) {
    case "left":
      return Math.max(1, src.left - dest.left);
    case "right":
      return Math.max(1, right(dest) - right(src));
    case "up":
      return Math.max(1, src.top - dest.top);
    case "down":
      return Math.max(1, bottom(dest) - bottom(src));
  }
}

function minorAxisDistance(src: Rect, dest: Rect, dir: Direction): number {
  if (dir === "left" || dir === "right") return Math.abs(centerY(src) - centerY(dest));
  return Math.abs(centerX(src) - centerX(dest));
}

function weightedDistance(src: Rect, dest: Rect, dir: Direction): number {
  const major = majorAxisDistance(src, dest, dir);
  const minor = minorAxisDistance(src, dest, dir);
  return 13 * major * major + minor * minor;
}

/** Does `a` win over `b` only because it sits in the beam of the source? */
function beamBeats(src: Rect, a: Rect, b: Rect, dir: Direction): boolean {
  const aInBeam = inBeam(src, a, dir);
  const bInBeam = inBeam(src, b, dir);
  if (bInBeam || !aInBeam) return false;
  if (!isToDirectionOf(src, b, dir)) return true;
  if (dir === "left" || dir === "right") return true;
  return majorAxisDistance(src, a, dir) < majorAxisDistanceToFarEdge(src, b, dir);
}

function isBetter(src: Rect, candidate: Rect, best: Rect | null, dir: Direction): boolean {
  if (!isCandidate(src, candidate, dir)) return false;
  // Left/right stay on the same row: at the end of a row nothing happens,
  // instead of jumping diagonally into the next shelf (TV behaviour).
  if ((dir === "left" || dir === "right") && !inBeam(src, candidate, dir)) return false;
  if (!best) return true;
  if (beamBeats(src, candidate, best, dir)) return true;
  if (beamBeats(src, best, candidate, dir)) return false;
  return weightedDistance(src, candidate, dir) < weightedDistance(src, best, dir);
}

export function pickNext<T>(from: Rect, dir: Direction, candidates: Candidate<T>[]): Candidate<T> | null {
  let best: Candidate<T> | null = null;
  for (const c of candidates) {
    if (c.rect.width <= 0 || c.rect.height <= 0) continue;
    if (isBetter(from, c.rect, best?.rect ?? null, dir)) best = c;
  }
  return best;
}

/** First focus of a screen: top-most, then left-most rectangle. */
export function pickFirst<T>(candidates: Candidate<T>[]): Candidate<T> | null {
  let best: Candidate<T> | null = null;
  for (const c of candidates) {
    if (c.rect.width <= 0 || c.rect.height <= 0) continue;
    if (
      !best ||
      c.rect.top < best.rect.top - 1 ||
      (Math.abs(c.rect.top - best.rect.top) <= 1 && c.rect.left < best.rect.left)
    ) {
      best = c;
    }
  }
  return best;
}
