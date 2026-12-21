import { emit } from "@tauri-apps/api/event";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { messagesByChannel, profile } from "../state/appStore";
import type { DirectMessage } from "../types";
import { loadMessages, send, startSocialLive } from "./socialService";

const originalProfile = profile.peek();
const invite: DirectMessage = {
  id: "20", channelId: "8", authorId: "42", authorName: "Ana", timestamp: 20,
  content: "Bora jogar?", netplayRoomCode: "ABCD-1234@100.64.0.7:55435", netplayGameTitle: "Rally", reactions: [],
};
const older = { ...invite, id: "10", timestamp: 10, content: "Oi", netplayRoomCode: null, netplayGameTitle: null };
const ipc = vi.fn();
let stopLive: () => void;

// A controlled snapshot lets the gateway beat the REST response without timers.
function pendingHistory() {
  let finish!: (messages: DirectMessage[]) => void;
  let fail!: (error: Error) => void;
  const result = new Promise<DirectMessage[]>((resolve, reject) => { finish = resolve; fail = reject; });
  ipc.mockReturnValueOnce(result);
  return { result: loadMessages("8"), finish, fail };
}

beforeEach(() => {
  vi.stubGlobal("__TAURI_INTERNALS__", {});
  vi.stubGlobal("__TAURI_EVENT_PLUGIN_INTERNALS__", {});
  mockIPC(ipc, { shouldMockEvents: true });
  stopLive = startSocialLive();
});

afterEach(async () => {
  stopLive();
  await Promise.resolve(); // let the subscription promises unregister their listeners
  clearMocks();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
  ipc.mockReset();
  messagesByChannel.value = {};
  profile.value = originalProfile;
});

it("preserva o convite ao vivo durante a primeira leitura, sem abrir outros canais", async () => {
  const first = pendingHistory();
  expect(ipc).toHaveBeenCalledWith("get_messages", { channelId: "8" });
  await emit("social-message", invite);
  await emit("social-message", invite);
  await emit("social-message", { ...invite, channelId: "9" });
  first.finish([older]);
  expect(await first.result).toEqual([older, invite]);
  expect(messagesByChannel.peek()).toEqual({ "8": [older, invite] });
});

it("só a leitura mais nova atualiza o histórico, sem duplicar o eco nem perder as mensagens do intervalo", async () => {
  const stale = { ...older, id: "4", timestamp: 4 };
  messagesByChannel.value = { "8": [stale] };
  const first = pendingHistory();
  await emit("social-message", invite);
  const second = pendingHistory();
  const reply = { ...older, id: "30", timestamp: 30, content: "Já entro" };
  await emit("social-message", reply);
  second.finish([older, reply]);
  await second.result;
  first.finish([stale]);
  await first.result;
  expect(messagesByChannel.peek()["8"]).toEqual([older, invite, reply]);
});

it("mantém um único convite quando o envio confirmado e o eco chegam antes do histórico", async () => {
  const first = pendingHistory();
  ipc.mockResolvedValueOnce(invite);
  await send("8", invite.content, { netplayCode: invite.netplayRoomCode!, netplayGame: "Rally" });
  expect(ipc).toHaveBeenLastCalledWith("send_message", {
    channelId: "8", content: invite.content, sketchDataUrl: null,
    netplayRoomCode: invite.netplayRoomCode, netplayGameTitle: "Rally",
  });
  await emit("social-message", invite);
  first.finish([]);
  await first.result;
  expect(messagesByChannel.peek()["8"]).toEqual([invite]);
});

it("distingue falha de IPC de histórico vazio e aceita uma nova leitura", async () => {
  messagesByChannel.value = { "8": [older] };
  vi.spyOn(console, "error").mockImplementation(() => {});
  ipc.mockRejectedValueOnce("Sem conexão");
  await expect(loadMessages("8")).rejects.toThrow("Sem conexão");
  expect(messagesByChannel.peek()["8"]).toEqual([older]);
  ipc.mockResolvedValueOnce([]);
  await expect(loadMessages("8")).resolves.toEqual([]);
  expect(messagesByChannel.peek()["8"]).toEqual([]);
});

it("ignora uma falha tardia da leitura substituída sem apagar a conversa mais nova", async () => {
  vi.spyOn(console, "error").mockImplementation(() => {});
  const first = pendingHistory();
  const second = pendingHistory();
  second.finish([invite]);
  await second.result;
  first.fail(new Error("Tempo esgotado"));
  await expect(first.result).resolves.toEqual([]);
  expect(messagesByChannel.peek()["8"]).toEqual([invite]);
});

it("não repõe mensagens da conta anterior em uma conversa após troca de perfil", async () => {
  const first = pendingHistory();
  profile.value = { ...originalProfile, userId: "outra-conta" };
  messagesByChannel.value = {};
  first.finish([invite]);
  await first.result;
  expect(messagesByChannel.peek()).toEqual({});
});

it("preserva convite já presente no cache quando chega eco ao vivo durante recarga com snapshot defasado", async () => {
  messagesByChannel.value = { "8": [older, invite] };
  const reload = pendingHistory();
  await emit("social-message", invite);
  reload.finish([older]);
  await reload.result;
  expect(messagesByChannel.peek()["8"]).toEqual([older, invite]);
});
