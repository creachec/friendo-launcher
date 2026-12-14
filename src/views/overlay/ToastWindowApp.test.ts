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
});
