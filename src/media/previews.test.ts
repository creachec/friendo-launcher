import { describe, expect, it, vi } from "vitest";
import type { MediaGalleryItem } from "../types";
import { galleryPreview, type GalleryPreview } from "../api/tauri";
import { isPicture, requestPreview } from "./previews";

vi.mock("../api/tauri", () => ({ galleryPreview: vi.fn() }));

const clip: MediaGalleryItem = {
  id: "1", kind: "clip", title: "Jogo", filePath: "jogo.mp4", folderLabel: "Capturas",
  favorite: false, createdAt: 12, sizeBytes: 1024,
};

describe("miniaturas", () => {
  it("identifica os formatos antigos e os atuais", () => {
    expect(["photo", "screenshot", "clip", "video"].map(kind =>
      isPicture({ ...clip, kind: kind as MediaGalleryItem["kind"] }))).toEqual([true, true, false, false]);
  });

  it("compartilha pedidos, limita a dois e cancela cartões fora da tela", async () => {
    const finish: ((p: GalleryPreview | null) => void)[] = [];
    vi.mocked(galleryPreview).mockImplementation(() => new Promise(resolve => finish.push(resolve)));
    const first = vi.fn(), second = vi.fn(), canceled = vi.fn();
    const stop = requestPreview(clip, first);
    requestPreview(clip, second);
    requestPreview({ ...clip, sizeBytes: 2048 }, second);
    requestPreview({ ...clip, filePath: "outra.mp4" }, canceled)();
    requestPreview({ ...clip, filePath: "final.mp4" }, second);
    expect(finish).toHaveLength(2);
    stop();
    finish[0]({ path: "thumb.jpg", hdr: true, duration: 43 });
    await vi.waitFor(() => expect(finish).toHaveLength(3));
    expect(first).not.toHaveBeenCalled();
    expect(second.mock.calls[0][0].hdr).toBe(true);
    expect(galleryPreview).toHaveBeenLastCalledWith("final.mp4");
    expect(galleryPreview).not.toHaveBeenCalledWith("outra.mp4");
    finish[1](null);
    finish[2](null);
    await vi.waitFor(() => expect(second).toHaveBeenCalledTimes(3));
    expect(canceled).not.toHaveBeenCalled();
  });
});
