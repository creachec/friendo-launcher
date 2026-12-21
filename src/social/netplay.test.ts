import { expect, it } from "vitest";
import type { FriendEntry, NetplayRoom } from "../types";
import { emulatorHint, inviteTargets, matchesRoom, parsePlayInvite } from "./netplay";

it("normaliza o convite completo e distingue outra sala no mesmo PC", () => {
  const parsed = parsePlayInvite("  abcd1234@100.64.0.7:55435  ")!;
  expect(parsed.full).toBe("ABCD-1234@100.64.0.7:55435");
  const room = { roomCode: "ABCD-1234", hostVirtualIp: "100.64.0.7", port: 55435 } as NetplayRoom;
  expect(matchesRoom(parsed, room)).toBe(true);
  expect(matchesRoom(parsed, { ...room, port: 10000 })).toBe(false);
  expect(matchesRoom(parsed, { ...room, roomCode: "ZBCD-1234" })).toBe(false);
  expect(parsePlayInvite("ABCD-1234@100.127.255.255:65535")).not.toBeNull();
});

it("recusa convites incompletos, links e endereços fora da faixa do Tailscale", () => {
  for (const raw of [
    "", "ABCD-1234", "ABCD-1234@100.64.0.1", "ABCD-1234@100.64.0.1:0",
    "ABCD-1234@100.64.0.1:65536", "ABCD-1234@100.64.0.256:1", "ABCD-1234@100.64.01.1:1",
    "ABCD-1234@100.63.0.1:1", "ABCD-1234@100.128.0.1:1", "ABCD-1234@127.0.0.1:1",
    "ABCD-1234@100.64.0.1:1@other", "https://example.com", "ABCD-1234@100.64.0.1:1/test",
  ]) expect(parsePlayInvite(raw), raw).toBeNull();
});

it("prioriza amigos na chamada sem limitar a doze, incluir o próprio usuário ou estranhos", () => {
  const friends = Array.from({ length: 18 }, (_, i) => ({
    id: String(i), displayName: `Nome ${i}`, presence: i === 0 ? "offline" : i === 1 ? "invisible" : "online",
  } as FriendEntry));
  const list = inviteTargets(friends, "2", new Set(["17", "fora"]));
  expect(list).toHaveLength(16);
  expect(list[0]).toMatchObject({ friend: { id: "17" }, status: "Na chamada" });
  expect(list.at(-1)?.friend.id).toBe("0");
  expect(list.map((t) => t.friend.id)).not.toContain("fora");
});

it("distingue emuladores que pedem configuração manual", () => {
  const room = { emulatorId: "azahar", roomCode: "ABCD-1234", hostVirtualIp: "100.65.0.9", port: 24872 } as NetplayRoom;
  expect(emulatorHint(room)).toContain("100.65.0.9:24872");
  expect(emulatorHint({ ...room, emulatorId: "ryujinx" })).toContain("FRIENDO-ABCD1234");
  expect(emulatorHint({ ...room, emulatorId: "outro" })).toContain("só abre");
});
