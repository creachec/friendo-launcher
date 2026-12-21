import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { render } from "preact";
import { act } from "preact/test-utils";
import { FadeArt } from "./FadeArt";

describe("FadeArt: o fundo muda sem piscar", () => {
  const root = document.createElement("div");
  const pending = new Map<string, { resolve: () => void; reject: (e: Error) => void }>();
  const sources = () => [...root.querySelectorAll("img")].map((i) => i.getAttribute("src"));
  const show = (src: string, extra = {}) => act(() => render(<FadeArt src={src} delay={100} {...extra} />, root));
  const settle = async (src: string, ok = true) => {
    await act(async () => {
      if (ok) pending.get(src)!.resolve();
      else pending.get(src)!.reject(new Error("404"));
      await Promise.resolve();
    });
  };

  beforeEach(() => {
    vi.useFakeTimers();
    pending.clear();
    vi.stubGlobal("Image", class {
      src = "";
      decode() {
        return new Promise<void>((resolve, reject) => pending.set(this.src, { resolve, reject }));
      }
    });
  });
  afterEach(() => {
    act(() => render(null, root));
    vi.unstubAllGlobals();
    vi.useRealTimers();
  });

  it("mantém a arte anterior até a próxima estar decodificada e depois a remove", async () => {
    const onSettled = vi.fn();
    show("/a.jpg", { onSettled });
    act(() => { vi.advanceTimersByTime(100); });
    await settle("/a.jpg");
    act(() => { vi.advanceTimersByTime(700); });
    expect(sources()).toEqual(["/a.jpg"]);
    expect(onSettled).toHaveBeenLastCalledWith("/a.jpg");

    show("/b.jpg", { onSettled });
    act(() => { vi.advanceTimersByTime(100); });
    expect(sources()).toEqual(["/a.jpg"]);
    await settle("/b.jpg");
    expect(sources()).toEqual(["/a.jpg", "/b.jpg"]);
    act(() => { vi.advanceTimersByTime(700); });
    expect(sources()).toEqual(["/b.jpg"]);
  });

  it("termina a transição em curso quando o usuário pede outro jogo e volta", async () => {
    const onSettled = vi.fn();
    show("/a.jpg", { initial: "/base.webp", onSettled });
    act(() => { vi.advanceTimersByTime(100); });
    await settle("/a.jpg");
    expect(sources()).toEqual(["/base.webp", "/a.jpg"]);
    show("/b.jpg", { initial: "/base.webp", onSettled });
    show("/a.jpg", { initial: "/base.webp", onSettled });
    expect(onSettled).not.toHaveBeenCalledWith("/a.jpg");
    act(() => { vi.advanceTimersByTime(700); });
    expect(sources()).toEqual(["/a.jpg"]);
    expect(onSettled).toHaveBeenCalledExactlyOnceWith("/a.jpg");
  });

  it("deixa opaca a imagem que ainda surgia quando chega a seguinte", async () => {
    for (const src of ["/a.jpg", "/b.jpg"]) {
      show(src);
      act(() => { vi.advanceTimersByTime(100); });
      await settle(src);
    }
    const images = [...root.querySelectorAll("img")];
    expect(images.map((i) => [i.getAttribute("src"), i.className])).toEqual([["/a.jpg", ""], ["/b.jpg", "art-in"]]);
  });

  it("numa navegação rápida só decodifica o jogo em que o usuário parou", () => {
    for (const src of ["/1.jpg", "/2.jpg", "/3.jpg"]) {
      show(src);
      act(() => { vi.advanceTimersByTime(40); });
    }
    act(() => { vi.advanceTimersByTime(100); });
    expect([...pending.keys()]).toEqual(["/3.jpg"]);
  });

  it("não deixa a arte do jogo anterior quando a nova falha", async () => {
    const onError = vi.fn();
    show("/a.jpg", { onError });
    act(() => { vi.advanceTimersByTime(100); });
    await settle("/a.jpg");
    show("/quebrada.jpg", { onError });
    act(() => { vi.advanceTimersByTime(100); });
    await settle("/quebrada.jpg", false);
    expect(sources()).toEqual([]);
    expect(onError).toHaveBeenCalledTimes(1);
  });
});
