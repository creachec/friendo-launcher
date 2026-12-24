import { emit } from "@tauri-apps/api/event";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { messagesByChannel, profile, voiceCall } from "../state/appStore";
import type { DirectMessage } from "../types";
import { currentRoom, joinRoom, leaveRoom, loadMessages, send, startSocialLive, voiceAudio } from "./socialService";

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

describe("salas de voz sem vazamento de microfone em saída e troca rápida", () => {
  interface FakeRoomRecord {
    token: string;
    connected: boolean;
    mic: boolean;
    disconnected: boolean;
  }

  let rooms: FakeRoomRecord[] = [];
  let holdConnect: ((token: string) => Promise<void>) | null = null;
  let holdDisconnect: ((token: string) => Promise<void>) | null = null;

  beforeEach(() => {
    rooms = [];
    holdConnect = null;
    holdDisconnect = null;
    vi.doMock("livekit-client", () => {
      class FakeRoom {
        rec: FakeRoomRecord;
        localParticipant = {
          setMicrophoneEnabled: async (on: boolean) => {
            this.rec.mic = on;
          },
        };
        constructor() {
          this.rec = { token: "", connected: false, mic: false, disconnected: false };
          rooms.push(this.rec);
        }
        on() {
          return this;
        }
        async connect(_url: string, token: string) {
          this.rec.token = token;
          if (holdConnect) await holdConnect(token);
          this.rec.connected = true;
        }
        async disconnect() {
          if (holdDisconnect) await holdDisconnect(this.rec.token);
          this.rec.disconnected = true;
          this.rec.mic = false;
        }
      }
      return {
        Room: FakeRoom,
        RoomEvent: {
          TrackSubscribed: "TrackSubscribed",
          TrackUnsubscribed: "TrackUnsubscribed",
          ActiveSpeakersChanged: "ActiveSpeakersChanged",
          Disconnected: "Disconnected",
        },
      };
    });
  });

  afterEach(async () => {
    ipc.mockResolvedValue({ connected: false, muted: false, deafened: false, participants: [] });
    await leaveRoom();
    voiceCall.value = { connected: false, muted: false, deafened: false, participants: [] };
    vi.doUnmock("livekit-client");
  });

  const makeJoin = (id: string, name: string, token: string) => ({
    call: { connected: true, muted: false, deafened: false, roomName: id, channelName: name, participants: [] },
    livekit: { url: "wss://voice.example", token },
  });

  it("não abre o microfone se o usuário sair antes de join_voice_channel responder", async () => {
    let finishJoin!: (v: unknown) => void;
    ipc.mockImplementation((cmd: string) => {
      if (cmd === "join_voice_channel") return new Promise((r) => { finishJoin = r; });
      if (cmd === "leave_voice_channel") return Promise.resolve({ connected: false, muted: false, deafened: false, participants: [] });
      return Promise.resolve(null);
    });

    const joining = joinRoom({ id: "chA", name: "Sala A", guildId: "g1" });
    // Let joinRoom pass disconnectAudio() so join_voice_channel is actually in flight on IPC.
    await Promise.resolve();
    await leaveRoom();
    finishJoin(makeJoin("chA", "Sala A", "tokA"));
    await joining;
    await new Promise((r) => setTimeout(r, 15));

    expect(currentRoom.value).toBeNull();
    expect(voiceAudio.value).toBe("off");
    expect(rooms.some((r) => r.mic && !r.disconnected)).toBe(false);
  });

  it("descarta a resposta atrasada e mantém apenas um microfone aberto na troca rápida de sala", async () => {
    let finishA!: (v: unknown) => void;
    let finishB!: (v: unknown) => void;
    ipc.mockImplementation((cmd: string, args?: { channelId?: string }) => {
      if (cmd === "join_voice_channel" && args?.channelId === "ch1") return new Promise((r) => { finishA = r; });
      if (cmd === "join_voice_channel" && args?.channelId === "ch2") return new Promise((r) => { finishB = r; });
      if (cmd === "leave_voice_channel") return Promise.resolve({ connected: false, muted: false, deafened: false, participants: [] });
      return Promise.resolve(null);
    });

    const p1 = joinRoom({ id: "ch1", name: "Sala 1", guildId: "g1" });
    await Promise.resolve();
    const p2 = joinRoom({ id: "ch2", name: "Sala 2", guildId: "g1" });
    await Promise.resolve();
    finishB(makeJoin("ch2", "Sala 2", "tok2"));
    await p2;
    await vi.waitFor(() => expect(voiceAudio.value).toBe("on"));
    // Stale response from Sala 1 arrives after Sala 2 is already live.
    finishA(makeJoin("ch1", "Sala 1", "tok1"));
    await p1;
    await new Promise((r) => setTimeout(r, 15));

    expect(currentRoom.value?.channelId).toBe("ch2");
    expect(voiceAudio.value).toBe("on");
    const open = rooms.filter((r) => r.mic && !r.disconnected);
    expect(open).toHaveLength(1);
    expect(open[0].token).toBe("tok2");
  });

  it("desconecta a sala anterior ao trocar depois de já estar conectado no LiveKit", async () => {
    ipc.mockImplementation((cmd: string, args?: { channelId?: string; channelName?: string }) => {
      if (cmd === "join_voice_channel") {
        return Promise.resolve(makeJoin(args?.channelId ?? "", args?.channelName ?? "", `tok_${args?.channelId}`));
      }
      if (cmd === "leave_voice_channel") return Promise.resolve({ connected: false, muted: false, deafened: false, participants: [] });
      return Promise.resolve(null);
    });

    await joinRoom({ id: "ch1", name: "Sala 1", guildId: "g1" });
    await vi.waitFor(() => expect(voiceAudio.value).toBe("on"));
    await joinRoom({ id: "ch2", name: "Sala 2", guildId: "g1" });
    await vi.waitFor(() => expect(rooms.some((r) => r.token === "tok_ch2" && r.mic && !r.disconnected)).toBe(true));

    const open = rooms.filter((r) => r.mic && !r.disconnected);
    expect(open).toHaveLength(1);
    expect(open[0].token).toBe("tok_ch2");
    expect(rooms.find((r) => r.token === "tok_ch1")?.disconnected).toBe(true);
  });

  it("cancela conexão em andamento quando o overlay desconecta antes do LiveKit terminar", async () => {
    let releaseLk!: () => void;
    holdConnect = () => new Promise<void>((r) => { releaseLk = r; });
    ipc.mockImplementation((cmd: string) => {
      if (cmd === "join_voice_channel") return Promise.resolve(makeJoin("ch1", "Sala 1", "tok_slow"));
      return Promise.resolve({ connected: false, muted: false, deafened: false, participants: [] });
    });

    await joinRoom({ id: "ch1", name: "Sala 1", guildId: "g1" });
    await new Promise((r) => setTimeout(r, 15));
    expect(voiceAudio.value).toBe("connecting");

    // In-game HUD leaves while LiveKit room.connect() is still pending (room === null).
    await emit("social-voice-state", { connected: false, muted: false, deafened: false, participants: [] });
    releaseLk();
    await new Promise((r) => setTimeout(r, 15));

    expect(currentRoom.value).toBeNull();
    expect(voiceAudio.value).toBe("off");
    expect(rooms.every((r) => r.disconnected && !r.mic)).toBe(true);
  });

  it("não envia leave_voice_channel obsoleto se o usuário entrar noutra sala durante um disconnect lento", async () => {
    let releaseDisc!: () => void;
    let leaveCalls = 0;
    ipc.mockImplementation((cmd: string, args?: { channelId?: string; channelName?: string }) => {
      if (cmd === "join_voice_channel") {
        return Promise.resolve(makeJoin(args?.channelId ?? "", args?.channelName ?? "", `tok_${args?.channelId}`));
      }
      if (cmd === "leave_voice_channel") {
        leaveCalls += 1;
        return Promise.resolve({ connected: false, muted: false, deafened: false, participants: [] });
      }
      return Promise.resolve(null);
    });

    await joinRoom({ id: "ch1", name: "Sala 1", guildId: "g1" });
    await vi.waitFor(() => expect(voiceAudio.value).toBe("on"));

    holdDisconnect = (tok) => (tok === "tok_ch1" ? new Promise<void>((r) => { releaseDisc = r; }) : Promise.resolve());
    const leaving = leaveRoom();
    await Promise.resolve();
    const joiningB = joinRoom({ id: "ch2", name: "Sala 2", guildId: "g1" });
    await joiningB;
    await vi.waitFor(() => expect(rooms.some((r) => r.token === "tok_ch2" && r.mic && !r.disconnected)).toBe(true));

    releaseDisc();
    await leaving;
    await new Promise((r) => setTimeout(r, 15));

    expect(leaveCalls).toBe(0);
    expect(currentRoom.value?.channelId).toBe("ch2");
    expect(voiceAudio.value).toBe("on");
    const open = rooms.filter((r) => r.mic && !r.disconnected);
    expect(open).toHaveLength(1);
    expect(open[0].token).toBe("tok_ch2");
    holdDisconnect = null;
  });

  it("permite tentar entrar novamente na mesma sala se o áudio tiver falhado ou caído", async () => {
    let failFirst = true;
    holdConnect = async () => {
      if (failFirst) {
        failFirst = false;
        throw new Error("falha de rede");
      }
    };
    ipc.mockImplementation((cmd: string) => {
      if (cmd === "join_voice_channel") return Promise.resolve(makeJoin("ch1", "Sala 1", "tok_retry"));
      return Promise.resolve({ connected: false, muted: false, deafened: false, participants: [] });
    });

    await joinRoom({ id: "ch1", name: "Sala 1", guildId: "g1" });
    await vi.waitFor(() => expect(voiceAudio.value).toBe("unavailable"));

    // Clicking the same room again retries instead of being deduplicated.
    await joinRoom({ id: "ch1", name: "Sala 1", guildId: "g1" });
    await vi.waitFor(() => expect(voiceAudio.value).toBe("on"));
    expect(rooms.filter((r) => r.mic && !r.disconnected)).toHaveLength(1);
  });

  it("não ignora desconexão do HUD em sala nova enquanto uma saída anterior ainda aguarda IPC", async () => {
    let finishOldLeave!: (v: unknown) => void;
    ipc.mockImplementation((cmd: string, args?: { channelId?: string; channelName?: string }) => {
      if (cmd === "leave_voice_channel") return new Promise((r) => { finishOldLeave = r; });
      if (cmd === "join_voice_channel") {
        return Promise.resolve(makeJoin(args?.channelId ?? "", args?.channelName ?? "", `tok_${args?.channelId}`));
      }
      return Promise.resolve(null);
    });

    const oldLeave = leaveRoom();
    await Promise.resolve();
    await joinRoom({ id: "chB", name: "Sala B", guildId: "g1" });
    await vi.waitFor(() => expect(voiceAudio.value).toBe("on"));

    // HUD disconnects Sala B while oldLeave's IPC is still pending.
    await emit("social-voice-state", { connected: false, muted: false, deafened: false, participants: [] });
    await vi.waitFor(() => expect(voiceAudio.value).toBe("off"));
    expect(currentRoom.value).toBeNull();
    expect(rooms.every((r) => r.disconnected && !r.mic)).toBe(true);

    finishOldLeave({ connected: false, muted: false, deafened: false, participants: [] });
    await oldLeave;
  });
});
