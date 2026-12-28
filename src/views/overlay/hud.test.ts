import { beforeEach, describe, expect, it } from "vitest";
import { applyLanguageSetting } from "../../i18n";

beforeEach(() => {
  applyLanguageSetting("pt-BR");
});
import type { GameStreamState } from "../../api/tauri";
import type { DirectMessage, FriendEntry, GuildChannel, VoiceMember } from "../../types";
import {
  dmConversations,
  guildPeople,
  HUD_TABS,
  nextHudTab,
  replayProviderBadge,
  replayTabNote,
  roomPeople,
  socialMessageToastBody,
  streamPhase,
  streamStatusLabel,
  streamTelemetrySummary,
} from "./OverlayApp";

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

describe("HUD game stream status and telemetry", () => {
  it("distinguishes idle, connecting, live awaiting first frame, confirmed live, reconnecting, and error", () => {
    const idle: GameStreamState = { live: false, status: "idle", audio: false };
    expect(streamPhase(idle)).toBe("idle");
    expect(streamStatusLabel(idle)).toBe("Aguardando");
    expect(streamTelemetrySummary(idle)).toBe("");

    const connecting: GameStreamState = {
      live: false,
      status: "connecting",
      starting: true,
      audio: true,
      sourceResolution: "2560x1440",
      width: 1920,
      height: 1080,
      configuredFps: 60,
      configuredBitrateKbps: 8000,
      encoder: "h264_nvenc",
      firstFrameSent: false,
    };
    expect(streamPhase(connecting)).toBe("connecting");
    expect(streamStatusLabel(connecting)).toBe("Conectando…");
    expect(streamTelemetrySummary(connecting)).toBe("1920×1080 · 60 FPS config. · 8 Mbps config. · NVENC · aguardando 1º quadro");

    const liveAwaitingFirstFrame: GameStreamState = {
      ...connecting,
      live: true,
      status: "live",
      starting: false,
      firstFrameSent: false,
      connectionNote: "Conectado à sala · aguardando primeiro quadro…",
    };
    expect(streamPhase(liveAwaitingFirstFrame)).toBe("live");
    expect(streamStatusLabel(liveAwaitingFirstFrame)).toBe("Conectando · aguardando 1º quadro");
    expect(streamTelemetrySummary(liveAwaitingFirstFrame)).toContain("8 Mbps config.");
    expect(streamTelemetrySummary(liveAwaitingFirstFrame)).toContain("aguardando 1º quadro");

    const liveConfirmed: GameStreamState = {
      ...liveAwaitingFirstFrame,
      firstFrameSent: true,
      firstFrameAt: 1766767252000,
      fps: 60,
      bitrateKbps: 7850,
    };
    expect(streamStatusLabel(liveConfirmed)).toBe("Ao vivo");
    expect(streamTelemetrySummary(liveConfirmed)).toBe("1920×1080 · 60 FPS · 7.8 Mbps · NVENC · 1º quadro enviado");

    const reconnecting: GameStreamState = {
      ...liveConfirmed,
      status: "reconnecting",
      reconnectCount: 1,
      packetLossWarnings: 2,
      lastWarning: "Timeout/instabilidade UDP na conexão ICE",
      connectionNote: "Instabilidade ICE/UDP detectada — tentando reconectar…",
    };
    expect(streamPhase(reconnecting)).toBe("reconnecting");
    expect(streamStatusLabel(reconnecting)).toBe("Reconectando…");
    expect(streamTelemetrySummary(reconnecting)).toBe("1920×1080 · 60 FPS · 7.8 Mbps · NVENC · 1º quadro enviado");

    const errored: GameStreamState = {
      live: false,
      status: "error",
      starting: false,
      audio: true,
      width: 1920,
      height: 1080,
      configuredFps: 60,
      configuredBitrateKbps: 8000,
      encoder: "h264_nvenc",
      firstFrameSent: false,
      error: "Tempo esgotado ao conectar na sala (timeout ICE/UDP). Confira firewall/rede e tente novamente.",
    };
    expect(streamPhase(errored)).toBe("error");
    expect(streamStatusLabel(errored)).toBe("Erro na transmissão");
    expect(streamTelemetrySummary(errored)).toBe("1920×1080 · 60 FPS config. · 8 Mbps config. · NVENC");
  });

  it("infers phase cleanly for legacy states without explicit status", () => {
    expect(streamPhase({ live: false, starting: true, audio: false })).toBe("connecting");
    expect(streamPhase({ live: true, audio: true })).toBe("live");
    expect(streamPhase({ live: false, audio: false, error: "falhou" })).toBe("error");
    expect(streamTelemetrySummary({ live: true, status: "live", audio: false, sourceResolution: "2560x1440", bitrateKbps: 850, firstFrameSent: true }))
      .toBe("2560×1440 · 850 kbps · 1º quadro enviado");
  });
});
