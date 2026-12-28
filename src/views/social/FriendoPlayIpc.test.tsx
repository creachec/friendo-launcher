import { emit } from "@tauri-apps/api/event";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { render } from "preact";
import { act } from "preact/test-utils";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { initRouter, topScreen } from "../../nav/router";
import { applyLanguageSetting, ptBR } from "../../i18n";
import { Outlet } from "../../shell/Outlet";
import { send, startSocialLive } from "../../social/socialService";
import { activeSession, friends, games, messagesByChannel, netplayRoom, profile } from "../../state/appStore";
import type { DirectMessage, FriendEntry, GameRecord, NetplayRoom } from "../../types";
import { dismissToast, toasts } from "../../ui/toast";
import { ChatScreen } from "./SocialScreens";
import { NetplayScreen } from "./NetplayScreen";

// Exercise the guest's real adapter, event wiring, store and views. Only the other
// side of Tauri IPC is simulated; no network, emulator or actual friend is used.
const root = document.createElement("div");
const defaults = profile.peek();
const code = "ABCD-1234@100.64.0.7:55435";
const invitation: DirectMessage = {
  id: "20", channelId: "8", authorId: "42", authorName: "Ana", timestamp: 20, reactions: [],
  content: `Bora jogar Rally?\n[FRIENDO_NETPLAY:ROOM=${code}|GAME=Rally]`,
  netplayRoomCode: code, netplayGameTitle: "Rally",
};
const guest: NetplayRoom = {
  roomCode: "ABCD-1234", hostVirtualIp: "100.64.0.7", port: 55435, status: "joined",
  gameId: "local-b", gameTitle: "Rally", emulatorId: "retroarch", emulatorVersion: "auto",
  createdAt: 1, hostName: "Host", transport: "tailscale", peers: [],
};
const friend: FriendEntry = {
  id: "42", displayName: "Ana", username: "ana", presence: "online", chirperId: "test", pinned: false, channelId: "8",
};
let stopLive: () => void;
const history = vi.fn();
const current = vi.fn();
const leave = vi.fn();
const ipc = vi.fn((command: string, args?: unknown) => {
  switch (command) {
    case "get_messages": return history(args);
    case "get_netplay_room": return current();
    case "detect_tailscale": return {
      connected: true, installed: true, selfIp: "100.64.0.8", tailnetName: null,
      peers: [{ name: "Host", virtualIp: guest.hostVirtualIp, hashMatch: "unknown" }],
    };
    case "join_netplay_room": return guest;
    case "launch_netplay_game": return { sessionId: "test", gameId: guest.gameId };
    case "leave_netplay_room": return leave();
    default: throw new Error(`Comando não esperado: ${command}`);
  }
});

beforeEach(() => {
  applyLanguageSetting("pt-BR");
  document.body.append(root);
  profile.value = { ...defaults, userId: "84", connectedFriendoVoice: true };
  friends.value = [friend];
  games.value = [{
    id: guest.gameId, title: "Rally", sortKey: "Rally", platformLabel: "SNES",
    emulatorId: guest.emulatorId, provider: "emulator", genres: [] as string[],
  } as GameRecord];
  vi.stubGlobal("__TAURI_INTERNALS__", {});
  vi.stubGlobal("__TAURI_EVENT_PLUGIN_INTERNALS__", {});
  history.mockReturnValue([]);
  current.mockReturnValue(null);
  mockIPC(ipc, { shouldMockEvents: true });
  stopLive = startSocialLive();
});

afterEach(async () => {
  stopLive();
  act(() => render(null, root));
  await Promise.resolve();
  root.remove();
  clearMocks();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
  ipc.mockClear();
  history.mockReset();
  current.mockReset();
  leave.mockReset();
  messagesByChannel.value = {};
  activeSession.value = null;
  netplayRoom.value = null;
  friends.value = [];
  profile.value = defaults;
  games.value = [];
  for (const t of toasts.peek()) dismissToast(t.id);
});

// Effects start the adapter after render. Let the full invoke chain finish.
const settle = () => act(async () => { await new Promise<void>((resolve) => window.setTimeout(resolve, 0)); });
const calls = (name: string) => ipc.mock.calls.filter(([cmd]) => cmd === name);
async function openChat(channelId = "8") {
  initRouter("chat", { channelId, title: "Ana" });
  await act(async () => { render(<Outlet screens={{ chat: ChatScreen, netplay: NetplayScreen }} />, root); });
  await settle();
}
async function press(id: string, times = 1) {
  const el = root.querySelector<HTMLElement>(`[data-vis="active"] [data-focus-id="${id}"]`);
  expect(el, id).not.toBeNull();
  expect(el!.hasAttribute("data-disabled"), id).toBe(false);
  await act(async () => { for (let i = 0; i < times; i++) el!.click(); });
  await settle();
}

it("abre o convite do gateway, escolhe a cópia local e só inicia após Jogar, mesmo com duplo clique", async () => {
  await openChat();
  await act(async () => {
    await emit("social-message", invitation);
    await emit("social-message", invitation);
  });
  expect(root.querySelectorAll(".msg-invite")).toHaveLength(1);
  expect(root.textContent).not.toContain(guest.hostVirtualIp);
  expect(root.textContent).not.toContain("FRIENDO_NETPLAY");
  expect(topScreen.peek().id).toBe("chat");
  await press("msg:20");
  expect(topScreen.peek().params).toMatchObject({ invite: code, gameTitle: "Rally" });
  expect(calls("join_netplay_room")).toHaveLength(0);
  await press("np:g:local-b", 2);
  expect(calls("join_netplay_room")).toEqual([["join_netplay_room", { roomCode: code, gameId: "local-b" }]]);
  expect(netplayRoom.peek()).toEqual(guest);
  expect(activeSession.peek()).toBeNull();
  expect(calls("launch_netplay_game")).toHaveLength(0);
  await press("np:play", 2);
  expect(calls("launch_netplay_game")).toHaveLength(1);
  expect(activeSession.peek()?.gameId).toBe("local-b");
  expect(calls("send_message")).toHaveLength(0);
});

it("um convite recebido não substitui outra sala, inclusive se a primeira tentativa de sair falhar", async () => {
  const other = { ...guest, roomCode: "WXYZ-1234" };
  history.mockReturnValue([invitation]);
  current.mockReturnValue(other);
  leave.mockRejectedValueOnce("Aguarde");
  const errLog = vi.spyOn(console, "error").mockImplementation(() => {});
  await openChat();
  await press("msg:20");
  expect(calls("leave_netplay_room")).toHaveLength(0);
  await press("np:leave");
  expect(netplayRoom.peek()).toEqual(other);
  expect(toasts.peek()[0]).toMatchObject({ kind: "error", body: ptBR["errors.generic"] });
  expect(errLog).toHaveBeenCalledWith("[Friendo Launcher error detail]", "Aguarde");
  await press("np:leave");
  expect(netplayRoom.peek()).toBeNull();
  expect(calls("join_netplay_room")).toHaveLength(0);
  await press("np:g:local-b");
  expect(netplayRoom.peek()).toEqual(guest);
  expect(calls("launch_netplay_game")).toHaveLength(0);
});

it("abre a primeira DM só depois do vínculo privado da conta atual, sem perder o convite imediato", async () => {
  friends.value = [{ ...friend, channelId: null }];
  await openChat("dm:42");
  const binding = { ownerId: "84", friendId: "42", channelId: "8" };
  await act(async () => {
    await emit("social-message", { ...invitation, channelId: "9" }); // a group message isn't a DM
    await emit("social-dm", { ...binding, ownerId: "83" });
    await emit("social-dm", { ...binding, friendId: "43" });
  });
  expect(friends.peek()[0].channelId).toBeNull();
  expect(root.querySelector(".msg-invite")).toBeNull();
  await act(async () => {
    await emit("social-dm", binding);
    await emit("social-message", invitation);
    await emit("social-dm", binding);
    await emit("social-dm", { ...binding, channelId: "9" });
  });
  await settle();
  expect(friends.peek()[0]).toEqual(friend);
  expect(history.mock.calls).toEqual([[{ channelId: "dm:42" }], [{ channelId: "8" }]]);
  expect(root.querySelectorAll(".msg-invite")).toHaveLength(1);
  expect(calls("send_message")).toHaveLength(0);
  await press("msg:20");
  expect(topScreen.peek().params).toMatchObject({ invite: code });
});

it("preserva o primeiro convite enviado mesmo com histórico inicial vazio", async () => {
  friends.value = [{ ...friend, channelId: null }];
  await openChat("dm:42");
  ipc.mockReturnValueOnce({ ...invitation, authorId: "84", authorName: "Bia" });
  await act(async () => { await send("dm:42", "Bora jogar Rally?", { netplayCode: code }); });
  await settle();
  expect(friends.peek()[0].channelId).toBe("8");
  expect(root.querySelectorAll(".msg-invite")).toHaveLength(1);
});

it("não associa um recibo atrasado a outra conta", async () => {
  friends.value = [{ ...friend, channelId: null }];
  ipc.mockReturnValueOnce({ ...invitation, authorId: "84" });
  const sent = send("dm:42", "Bora jogar Rally?", { netplayCode: code });
  profile.value = { ...profile.peek(), userId: "85" };
  await expect(sent).rejects.toThrow(/conta/);
  expect(friends.peek()[0].channelId).toBeNull();
});
