import { describe, expect, it } from "vitest";
import type { DirectMessage, FriendEntry, GuildChannel, VoiceMember } from "../../types";
import { dmConversations, guildPeople, HUD_TABS, nextHudTab, replayProviderBadge, replayTabNote, roomPeople, socialMessageToastBody } from "./OverlayApp";

describe("HUD guide tabs", () => {
  it("has the Xbox-guide tabs in order, with Mensagens after Friendo Voice", () => {
    expect(HUD_TABS.map((t) => t.id)).toEqual(["inicio", "voz", "mensagens", "capturar", "transmitir", "conquistas", "som"]);
  });

  it("LB / RB move between tabs and wrap around", () => {
    expect(nextHudTab("inicio", 1)).toBe("voz");
    expect(nextHudTab("voz", 1)).toBe("mensagens");
    expect(nextHudTab("som", 1)).toBe("inicio");
    expect(nextHudTab("inicio", -1)).toBe("som");
    expect(nextHudTab("transmitir", -1)).toBe("capturar");
  });
});

const member = (userId: string, name: string): VoiceMember => ({ userId, name, avatarUrl: null, muted: false, deafened: false });
const room = (id: string, members: VoiceMember[] = []): GuildChannel => ({ id, guildId: "g", name: id, kind: "voice", parentId: null, position: 0, members });

describe("HUD voice rooms by server", () => {
  it("counts people in a server's rooms, preferring the live list", () => {
    const rooms = [room("a", [member("1", "Velho")]), room("b"), room("c")];
    const live = { a: [member("1", "Ana"), member("2", "Bia")], c: [member("3", "Caio")] };
    expect(roomPeople(rooms[0], live).map((m) => m.name)).toEqual(["Ana", "Bia"]);
    expect(roomPeople(rooms[1], live)).toEqual([]);
    expect(guildPeople(rooms, live)).toBe(3);
    expect(guildPeople(undefined, live)).toBe(0);
  });
});

const friend = (id: string, name: string, presence: string, channelId: string | null): FriendEntry =>
  ({ id, username: name, displayName: name, presence, chirperId: "x", pinned: false, channelId }) as FriendEntry;
const msg = (channelId: string, timestamp: number): DirectMessage =>
  ({ id: `${channelId}:${timestamp}`, channelId, authorId: "x", authorName: "x", content: "oi", timestamp, reactions: [] }) as DirectMessage;

describe("HUD conversations", () => {
  it("lists new messages first, then online friends, and skips friends with no DM channel", () => {
    const friends = [
      friend("1", "Zé", "online", "dm1"),
      friend("2", "Ana", "offline", "dm2"),
      friend("3", "Bia", "online", "dm3"),
      friend("4", "Sem canal", "online", null),
    ];
    const order = dmConversations(friends, [msg("dm2", 10)]).map((f) => f.displayName);
    expect(order).toEqual(["Ana", "Bia", "Zé"]);
  });
});

describe("HUD notification previews", () => {
  it("does not duplicate the native invite toast or show its endpoint", () => {
    expect(socialMessageToastBody({ content: "Entre em TEST-1234@100.64.0.3:55435", netplayRoomCode: "TEST-1234@100.64.0.3:55435" })).toBeNull();
    expect(socialMessageToastBody({ content: "Bora? [FRIENDO_NETPLAY:ROOM=TEST-1234@100.64.0.3:55435|GAME=RPG]" })).toBeNull();
  });

  it("keeps the existing previews for ordinary chat and drawings", () => {
    expect(socialMessageToastBody({ content: " Olá! ", netplayRoomCode: null })).toBe("Olá!");
    expect(socialMessageToastBody({ content: "" })).toBe("Enviou um desenho");
  });
});

describe("HUD universal capture provider labels", () => {
  it("formats provider badges and guidance for NVIDIA, AMD Adrenalin, Xbox Game Bar and None", () => {
    const base = { running: true, mcp: false, instantReplayOn: null, recording: null };
    expect(replayProviderBadge({ ...base, provider: "nvidia", mcp: true })).toBe("NVIDIA");
    expect(replayProviderBadge({ ...base, provider: "amd" })).toBe("AMD Adrenalin");
    expect(replayProviderBadge({ ...base, provider: "gamebar" })).toBe("Game Bar");
    expect(replayProviderBadge({ ...base, provider: "none", running: false })).toBe("indisponível");

    expect(replayTabNote({ ...base, provider: "amd", saveShortcut: "Ctrl+Shift+S", recordShortcut: "Ctrl+Shift+R" })).toContain("AMD Adrenalin");
    expect(replayTabNote({ ...base, provider: "amd", saveShortcut: "Ctrl+Shift+S", recordShortcut: "Ctrl+Shift+R" })).toContain("Ctrl+Shift+R");
    expect(replayTabNote({ ...base, provider: "gamebar", instantReplayOn: false })).toContain("Gravar o que aconteceu");
    expect(replayTabNote({ ...base, provider: "gamebar", instantReplayOn: true })).toContain("Win+Alt+G");
    expect(replayTabNote({ ...base, provider: "none", running: false })).toContain("AMD Adrenalin");
  });
});
