import { describe, expect, it } from "vitest";
import { formatClock, isVideoFile, playerCommand } from "./ImageViewer";

describe("gallery video player", () => {
  it("maps the controller to player commands", () => {
    expect(playerCommand("confirm")).toEqual({ kind: "toggle" });
    expect(playerCommand("left")).toEqual({ kind: "seek", by: -10 });
    expect(playerCommand("right")).toEqual({ kind: "seek", by: 10 });
    expect(playerCommand("rt")).toEqual({ kind: "seek", by: 30 });
    expect(playerCommand("down")).toEqual({ kind: "volume", by: -0.1 });
    expect(playerCommand("options")).toEqual({ kind: "restart" });
    expect(playerCommand("search")).toEqual({ kind: "mute" });
    expect(playerCommand("back")).toBeNull();
    expect(playerCommand("lb")).toBeNull();
  });

  it("formats clip times", () => {
    expect(formatClock(0)).toBe("0:00");
    expect(formatClock(75.9)).toBe("1:15");
    expect(formatClock(3725)).toBe("1:02:05");
    expect(formatClock(Number.NaN)).toBe("0:00");
  });

  it("detects video files", () => {
    expect(isVideoFile("C:/clips/replay.mp4")).toBe(true);
    expect(isVideoFile("shot.png")).toBe(false);
  });
});
