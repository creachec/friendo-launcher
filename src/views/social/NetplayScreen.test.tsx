import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { render } from "preact";
import { act } from "preact/test-utils";
import * as api from "../../api/tauri";
import { applyLanguageSetting, ptBR } from "../../i18n";
import { dispatchAction } from "../../nav/dispatch";
import { focusById } from "../../nav/focus";
import { initRouter, topScreen } from "../../nav/router";
import { Outlet } from "../../shell/Outlet";
import { channelsByGuild, currentRoom, guilds, inviteOf, send, voiceRooms } from "../../social/socialService";
import { activeSession, friends, games, messagesByChannel, netplayRoom, profile } from "../../state/appStore";
import type { DirectMessage, FriendEntry, GameRecord, NetplayRoom } from "../../types";
import * as keyboard from "../../ui/keyboard";
import { MenuSheet } from "../../ui/MenuSheet";
import { dismissToast, toasts } from "../../ui/toast";
import { ConfirmDialog } from "../system/ConfirmDialog";
import { ChatScreen, GuildScreen } from "./SocialScreens";
import { NetplayScreen } from "./NetplayScreen";

const root = document.createElement("div");
const defaults = profile.peek();
const code = "ABCD-1234@100.64.0.7:55435";
const room = {
  roomCode: "ABCD-1234", hostVirtualIp: "100.64.0.7", port: 55435, emulatorId: "retroarch",
  status: "hosting", gameId: "1", gameTitle: "Corrida",
} as NetplayRoom;
const connection: api.TailscaleStatus = {
  connected: true, installed: true, selfIp: room.hostVirtualIp, tailnetName: null, peers: [],
};
const receipt: DirectMessage = {
  id: "9000", channelId: "8", netplayRoomCode: code, netplayGameTitle: room.gameTitle, content: "Bora?",
  authorId: "me", authorName: "Bia", timestamp: 10, reactions: [],
};
const game = (id: string, title = "Corrida") =>
  ({ id, title, sortKey: title, platformLabel: "SNES", emulatorId: "retroarch", provider: "emulator", genres: [] as string[] } as GameRecord);
const button = (id: string) => root.querySelector<HTMLButtonElement>(`[data-focus-id="${id}"]`);
// Effects kick off mocked IPC after paint. Settle them in a separate act scope.
const settle = () => act(async () => { await new Promise<void>((resolve) => queueMicrotask(resolve)); });
async function click(id: string) {
  await act(async () => { button(id)!.click(); });
  await settle();
}
async function show(params = {}, page = "netplay") {
  initRouter(page, params);
  await act(async () => {
    render(<Outlet screens={{ netplay: NetplayScreen, guild: GuildScreen, chat: ChatScreen, confirm: ConfirmDialog, menu: MenuSheet }} />, root);
  });
  await settle();
}

beforeEach(() => {
  applyLanguageSetting("pt-BR");
  document.body.append(root);
  games.value = [game("1")];
  friends.value = [{ id: "42", displayName: "Mari", username: "mari", presence: "online" } as FriendEntry];
  profile.value = { ...defaults, userId: "me", connectedFriendoVoice: true };
  vi.spyOn(api, "isTauriRuntime").mockReturnValue(true);
  vi.spyOn(api, "getNetplayRoom").mockResolvedValue(null);
  vi.spyOn(api, "detectTailscale").mockResolvedValue(connection);
  vi.spyOn(api, "netplayInviteCode").mockResolvedValue(code);
  vi.spyOn(api, "createNetplayRoom").mockResolvedValue(room);
  vi.spyOn(api, "joinNetplayRoom").mockResolvedValue({ ...room, status: "joined" });
  vi.spyOn(api, "sendMessage").mockResolvedValue(receipt);
  vi.spyOn(api, "getMessages").mockResolvedValue([]);
  vi.spyOn(api, "launchNetplayGame").mockRejectedValue(new Error("Sem emulador no teste"));
  vi.spyOn(keyboard, "askText").mockResolvedValue(null);
});
afterEach(() => {
  act(() => render(null, root));
  root.remove();
  for (const toast of toasts.peek()) dismissToast(toast.id);
  netplayRoom.value = null;
  activeSession.value = null;
  profile.value = defaults;
  games.value = [];
  friends.value = [];
  messagesByChannel.value = {};
  guilds.value = [];
  currentRoom.value = null;
  voiceRooms.value = {};
  channelsByGuild.value = {};
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

it("convida só o amigo selecionado na chamada e abre a primeira DM apenas após confirmação", async () => {
  const members = ["42", "99"].map((userId) => ({ userId, name: userId, muted: false, deafened: false }));
  currentRoom.value = { guildId: "g", channelId: "voice", name: "Lobby" };
  guilds.value = [{ id: "g", name: "Teste" }];
  vi.spyOn(api, "listGuildChannels").mockResolvedValue([{ id: "voice", name: "Lobby", kind: "voice", guildId: "g", position: 0, members }]);
  await show({ guildId: "g" }, "guild");
  await click("mem:99");
  await click("mem:me");
  expect(topScreen.peek().id).toBe("guild");
  await click("mem:42");
  expect(topScreen.peek().params).toMatchObject({ channelId: "dm:42", channelTitle: "Mari" });
  await click("np:g:1");
  expect(topScreen.peek().id).toBe("confirm");
  expect(api.sendMessage).not.toHaveBeenCalled();
  await click("confirm:cancel");
  expect(api.sendMessage).not.toHaveBeenCalled();
  expect(netplayRoom.peek()).toEqual(room);
  await click("np:target");
  await click("confirm:ok");
  expect(api.sendMessage).toHaveBeenCalledExactlyOnceWith("dm:42", "Bora jogar Corrida?", null, code, "Corrida");
  expect(friends.peek()[0].channelId).toBe("8");
  expect(toasts.peek()[0].title).toBe("Convite enviado");
  expect(api.launchNetplayGame).not.toHaveBeenCalled();
});

it("avisa antes de publicar em canal compartilhado e mantém a sala ao falhar", async () => {
  vi.mocked(api.sendMessage).mockRejectedValue(new Error("Sem rede"));
  const errLog = vi.spyOn(console, "error").mockImplementation(() => {});
  await show({ channelId: "8", channelTitle: "#jogos", sharedChannel: true });
  await click("np:g:1");
  expect(root.textContent).toContain("Todos com acesso ao canal");
  await click("confirm:ok");
  expect(toasts.peek()[0]).toMatchObject({ kind: "error", body: ptBR["errors.generic"] });
  expect(errLog).toHaveBeenCalledWith("[Friendo Launcher error detail]", "Sem rede");
  expect(button("np:copy")).not.toBeNull();
  expect(netplayRoom.peek()).toEqual(room);
});

it("não confirma nem exibe como convite um retorno local, incompleto ou de outro canal", async () => {
  messagesByChannel.value = { "8": [] };
  const local = { ...receipt, id: "local_1" };
  for (const msg of [local, { ...receipt, netplayRoomCode: null }, { ...receipt, channelId: "9" }]) {
    vi.mocked(api.sendMessage).mockResolvedValueOnce(msg);
    await expect(send("8", "Bora?", { netplayCode: code })).rejects.toThrow(/sem confirmação/);
  }
  expect(inviteOf(local)).toBeNull();
  expect(messagesByChannel.peek()["8"]).toHaveLength(0);
  vi.mocked(api.sendMessage).mockResolvedValueOnce({ ...local, netplayRoomCode: null });
  await send("8", "Mensagem comum");
  expect(messagesByChannel.peek()["8"]).toHaveLength(1);
  vi.mocked(api.isTauriRuntime).mockReturnValue(false);
  await expect(send("8", "Bora?", { netplayCode: code })).rejects.toThrow(/instalado/);
  expect(api.sendMessage).toHaveBeenCalledTimes(4);
});

it("a conversa aberta passa a usar o canal real após o primeiro convite", async () => {
  await show({ channelId: "dm:42", title: "Mari" }, "chat");
  await click("chat:play");
  await click("np:g:1");
  await click("confirm:ok");
  expect(api.getMessages).toHaveBeenLastCalledWith("8");
});

it("copia somente por ação explícita e bloqueia um código de outra sala", async () => {
  const writeText = vi.fn().mockResolvedValue(undefined);
  vi.stubGlobal("navigator", { clipboard: { writeText } });
  vi.mocked(api.getNetplayRoom).mockResolvedValue(room);
  await show();
  expect(writeText).not.toHaveBeenCalled();
  await click("np:copy");
  expect(writeText).toHaveBeenCalledExactlyOnceWith(code);
  vi.mocked(api.netplayInviteCode).mockResolvedValue("WXYZ-1234@100.64.0.7:55435");
  await click("np:copy");
  expect(writeText).toHaveBeenCalledTimes(1);
  expect(toasts.peek()[0].kind).toBe("error");
  expect(api.sendMessage).not.toHaveBeenCalled();
});

it("oferece o código para cópia manual quando o WebView nega a área de transferência", async () => {
  vi.stubGlobal("navigator", { clipboard: { writeText: vi.fn().mockRejectedValue(new Error("Bloqueado")) } });
  vi.mocked(api.getNetplayRoom).mockResolvedValue(room);
  await show();
  expect(root.textContent).not.toContain(code);
  await click("np:copy");
  expect(root.textContent).toContain(code);
  expect(root.querySelector('[data-focus-id="np:code"]')?.textContent).toBe(code);
  await click("np:code");
  expect(window.getSelection()?.toString()).toBe(code);
  expect(toasts.peek()[0].kind).toBe("info");
});

it("confere o convite colado sem entrar ou jogar sozinho; só o convidado escolhe a cópia", async () => {
  vi.mocked(api.detectTailscale).mockResolvedValue({ ...connection, selfIp: "100.64.0.8", peers: [{ name: "PC do amigo", virtualIp: "100.64.0.7", hashMatch: "unknown" }] });
  vi.mocked(keyboard.askText).mockResolvedValueOnce("ABCD-1234").mockResolvedValueOnce("abcd1234@100.64.0.7:55435");
  await show();
  await click("np:paste");
  expect(toasts.peek()[0].title).toBe("Convite inválido");
  await click("np:paste");
  expect(root.textContent).toContain("PC do amigo");
  expect(api.joinNetplayRoom).not.toHaveBeenCalled();
  await click("np:g:1");
  expect(api.joinNetplayRoom).toHaveBeenCalledExactlyOnceWith(code, "1");
  expect(button("np:copy")).toBeNull();
  expect(button("np:invite")).toBeNull();
  expect(api.launchNetplayGame).not.toHaveBeenCalled();
});

it("não tenta entrar no próprio PC nem em endereços adulterados recebidos no chat", async () => {
  await show({ invite: code });
  expect(root.textContent).toContain("próprio PC");
  expect(button("np:g:1")).toBeNull();
  const bad = { ...receipt, netplayRoomCode: `${code}@extra` };
  expect(inviteOf(bad)?.host).toContain("@extra");
  expect(api.joinNetplayRoom).not.toHaveBeenCalled();
});

it("recupera a conexão e mantém acessíveis versões alternativas além de quarenta jogos", async () => {
  games.value = [
    game("2", "Corrida 2"), ...Array.from({ length: 43 }, (_, i) => game(`g${i}`, `Teste ${i}`)),
    game("1"), game("3", "Ação"),
    { ...game("hidden"), hidden: true }, { ...game("steam"), provider: "steam" },
  ];
  vi.mocked(api.detectTailscale).mockResolvedValueOnce({ ...connection, connected: false, selfIp: null })
    .mockResolvedValue({ ...connection, selfIp: "100.64.0.8" });
  await show({ invite: code, gameTitle: "Corrida" });
  await click("np:g:1");
  expect(api.joinNetplayRoom).not.toHaveBeenCalled();
  await click("np:ts");
  expect(root.querySelector('[data-focus-group="np-games"]')?.getAttribute("data-focus-id")).toBe("np:g:1");
  expect(button("np:g:2")).not.toBeNull();
  await click("np:more");
  expect(button("np:g:3")).not.toBeNull();
  expect(button("np:g:hidden")).toBeNull();
  expect(button("np:g:steam")).toBeNull();
  vi.mocked(keyboard.askText).mockResolvedValue("acao");
  await click("np:search");
  expect(button("np:g:3")).not.toBeNull();
  expect(button("np:g:2")).toBeNull();
  expect(api.joinNetplayRoom).not.toHaveBeenCalled();
});

it("o controle dá prioridade à chamada e cancelar não distribui convites", async () => {
  vi.spyOn(HTMLElement.prototype, "getClientRects").mockImplementation(function (this: HTMLElement) {
    return [this.getBoundingClientRect()] as unknown as DOMRectList;
  });
  currentRoom.value = { guildId: "g", channelId: "voice", name: "Lobby" };
  voiceRooms.value = { voice: [{ userId: "42", name: "Mari", muted: false, deafened: false }] };
  friends.value = [...friends.value, { id: "43", displayName: "Ana", username: "Ana", presence: "online" } as FriendEntry];
  vi.mocked(api.getNetplayRoom).mockResolvedValue(room);
  await show();
  act(() => { focusById("np:invite"); dispatchAction("confirm"); });
  expect(topScreen.peek().id).toBe("menu");
  expect(root.querySelector('[data-focus-group="menu"]')?.textContent).toContain("Mari");
  act(() => { focusById("menu:42"); dispatchAction("confirm"); });
  expect(topScreen.peek().id).toBe("confirm");
  act(() => dispatchAction("back"));
  expect(topScreen.peek().id).toBe("netplay");
  expect(api.sendMessage).not.toHaveBeenCalled();
});

it("permite sair da sala mesmo quando a verificação do Tailscale falha", async () => {
  netplayRoom.value = room;
  vi.mocked(api.detectTailscale).mockRejectedValueOnce(new Error("Tailscale fora"));
  const leave = vi.spyOn(api, "leaveNetplayRoom").mockResolvedValue();
  await show();
  expect(button("np:leave")?.hasAttribute("data-disabled")).toBe(false);
  await click("np:leave");
  expect(leave).toHaveBeenCalledTimes(1);
  expect(netplayRoom.peek()).toBeNull();
});

it("não deixa sondagem antiga de outra instância apagar uma sala recém-criada", async () => {
  let resolveOldProbe!: (status: api.TailscaleStatus) => void;
  vi.mocked(api.detectTailscale)
    .mockImplementationOnce(() => new Promise((resolve) => { resolveOldProbe = resolve; }))
    .mockResolvedValue(connection);
  vi.mocked(api.getNetplayRoom).mockResolvedValue(null);
  await show();
  await act(async () => { render(null, root); });
  await show();
  await click("np:g:1");
  expect(netplayRoom.peek()).toEqual(room);
  await act(async () => { resolveOldProbe(connection); });
  await settle();
  expect(netplayRoom.peek()).toEqual(room);
});
