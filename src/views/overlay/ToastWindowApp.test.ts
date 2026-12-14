import { describe, expect, it } from "vitest";
import type { DashNotification } from "../../types";
import { enqueueToast } from "./ToastWindowApp";

const n = (id: string) => ({ id, kind: "dm", title: id, body: "", timestamp: 0, read: false }) as DashNotification;

describe("enqueueToast", () => {
  it("keeps the order, skips repeats and holds at most four", () => {
    let q: DashNotification[] = [];
    for (const id of ["a", "b", "a", "c", "d", "e"]) q = enqueueToast(q, n(id));
    expect(q.map((x) => x.id)).toEqual(["b", "c", "d", "e"]);
  });

  it("replaces capture notifications of the same kind in place and keeps at most one photo and one clip", () => {
    let q: DashNotification[] = [];
    q = enqueueToast(q, { ...n("capture-toast:photo"), title: "Captura salva", body: "Jogo A", timestamp: 1 });
    q = enqueueToast(q, { ...n("capture-toast:photo"), title: "Captura salva", body: "Jogo B", timestamp: 2 });
    q = enqueueToast(q, { ...n("capture-toast:clip"), title: "Clipe salvo", body: "Jogo B", timestamp: 3 });
    q = enqueueToast(q, { ...n("capture-toast:clip"), title: "Clipe salvo", body: "Jogo C", timestamp: 4 });
    expect(q).toHaveLength(2);
    expect(q.map((x) => [x.id, x.body])).toEqual([
      ["capture-toast:photo", "Jogo B"],
      ["capture-toast:clip", "Jogo C"],
    ]);
  });
});
