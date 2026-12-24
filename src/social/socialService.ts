import { computed, signal } from "@preact/signals";
import type { DirectMessage, FriendEntry, GuildChannel, GuildSummary, VoiceCallState, VoiceMember } from "../types";
import * as api from "../api/tauri";
import { soundEngine } from "../audio/soundEngine";
import { friends, messagesByChannel, profile, voiceCall } from "../state/appStore";
import { pushToast } from "../ui/toast";

// ============================================================================
// Friendo Voice in the launcher: servers, channels, voice rooms and live
// updates. Voice audio runs in the WebView with livekit-client, bundled with the
// launcher (its own chunk, loaded on the first join), using the access the
// backend gets when joining a room.
// ============================================================================

export const guilds = signal<GuildSummary[]>([]);
export const guildsError = signal<string | null>(null);
export const channelsByGuild = signal<Record<string, GuildChannel[]>>({});
/** Who is in each voice room (channel id → members), kept live by the gateway. */
export const voiceRooms = signal<Record<string, VoiceMember[]>>({});
/** Ids of people talking right now (from LiveKit). */
export const speakingIds = signal<Set<string>>(new Set());
/** Screen shares available in the current room. */
export const streams = signal<Array<{ id: string; name: string }>>([]);
/** The room the user is in: guild + channel, for the "in call" bar. */
export const currentRoom = signal<{ guildId: string | null; channelId: string; name: string } | null>(null);
export const voiceAudio = signal<"off" | "connecting" | "on" | "unavailable">("off");

export const connected = computed(() => profile.value.connectedFriendoVoice);
export const friendsPlaying = computed(() => friends.value.filter((f) => f.presence !== "offline" && f.playingGameTitle));
export const friendsOnline = computed(() => friends.value.filter((f) => f.presence !== "offline" && f.presence !== "invisible"));

// ----------------------------------------------------------------------------
// Servers and channels
// ----------------------------------------------------------------------------
export async function loadGuilds(): Promise<void> {
  try {
    guilds.value = await api.listGuilds();
    guildsError.value = null;
  } catch (e) {
    guildsError.value = String(e);
  }
}

export async function loadChannels(guildId: string): Promise<GuildChannel[]> {
  const list = await api.listGuildChannels(guildId);
  channelsByGuild.value = { ...channelsByGuild.value, [guildId]: list };
  // Seed the live room map with what the server returned.
  const rooms = { ...voiceRooms.value };
  for (const c of list) if (c.kind === "voice") rooms[c.id] = c.members;
  voiceRooms.value = rooms;
  return list;
}

export function roomMembers(channelId: string): VoiceMember[] {
  return voiceRooms.value[channelId] ?? [];
}

// ----------------------------------------------------------------------------
// Messages
// ----------------------------------------------------------------------------
// A gateway event or a send receipt can arrive before the REST snapshot.
// Carry only those arrivals across overlapping reads, never the whole old cache.
const loadingChats = new Map<string, { owner: string; arrivals: DirectMessage[] }>();

// Only a mounted placeholder needs a handoff buffer. Closed conversations
// keep using the normal history fetch when the user opens them.
const pendingDms = new Set<string>();
export function trackPendingDm(channelId: string) {
  if (!channelId.startsWith("dm:")) return;
  const friendId = channelId.slice(3);
  pendingDms.add(friendId);
  return () => { pendingDms.delete(friendId); };
}

function bindFirstDm(ownerId: string, friendId: string, channelId: string) {
  const list = friends.peek();
  if (!list.some((f) => f.id === friendId && !f.channelId)) return;
  // A live message or send receipt may arrive before the new ChatPanel starts its first read.
  if (pendingDms.has(friendId) && !loadingChats.has(channelId)) {
    loadingChats.set(channelId, { owner: ownerId, arrivals: [] });
  }
  friends.value = list.map((f) => f.id === friendId && !f.channelId ? { ...f, channelId } : f);
}

export async function loadMessages(channelId: string): Promise<DirectMessage[]> {
  const owner = profile.peek().userId;
  const previous = loadingChats.get(channelId);
  const request = { owner, arrivals: previous?.owner === owner ? previous.arrivals : [] };
  loadingChats.set(channelId, request);
  const current = () => loadingChats.get(channelId) === request && profile.peek().userId === owner;
  try {
    const history = await api.getMessages(channelId);
    if (!current()) return [];
    const byId = new Map(history.map((msg) => [msg.id, msg]));
    for (const msg of request.arrivals) {
      if (!byId.has(msg.id)) byId.set(msg.id, msg);
    }
    const list = [...byId.values()].sort((a, b) => a.timestamp - b.timestamp);
    messagesByChannel.value = { ...messagesByChannel.peek(), [channelId]: list };
    return list;
  } catch (error) {
    if (current()) throw error;
    return []; // don't surface a failure for a superseded chat
  } finally {
    if (loadingChats.get(channelId) === request) loadingChats.delete(channelId);
  }
}

export async function send(channelId: string, content: string, extra?: { sketch?: string; netplayCode?: string; netplayGame?: string }): Promise<void> {
  if (extra?.netplayCode && !api.isTauriRuntime()) {
    throw new Error("Envie convites pelo Friendo Launcher instalado.");
  }
  const owner = profile.peek().userId;
  const msg = await api.sendMessage(channelId, content, extra?.sketch ?? null, extra?.netplayCode ?? null, extra?.netplayGame ?? null);
  if (profile.peek().userId !== owner) throw new Error("A conta mudou durante o envio. Confira a conversa antes de reenviar.");
  if (extra?.netplayCode) {
    // An older backend may return an offline SQLite message, not a receipt.
    const firstDm = channelId.startsWith("dm:");
    if (!msg.id?.trim() || msg.id.startsWith("local_") || !msg.channelId || msg.channelId.startsWith("dm:") ||
        (!firstDm && msg.channelId !== channelId) || msg.netplayRoomCode !== extra.netplayCode) {
      throw new Error("Convite sem confirmação. Confira a conversa antes de reenviar.");
    }
    if (firstDm) bindFirstDm(owner, channelId.slice(3), msg.channelId);
  }
  appendMessage(msg);
}

function appendMessage(msg: DirectMessage): void {
  const loading = loadingChats.get(msg.channelId);
  const cur = messagesByChannel.peek()[msg.channelId];
  if (!cur && !loading) return; // not open: it loads fresh when opened
  if (loading && loading.owner !== profile.peek().userId) return;
  loading?.arrivals.push(msg);
  if (cur?.some((m) => m.id === msg.id)) return;
  messagesByChannel.value = { ...messagesByChannel.peek(), [msg.channelId]: [...(cur ?? []), msg] };
}

/** Invite code inside a message: `ABCD-1234@100.64.0.7:55435`. */
export function inviteOf(msg: DirectMessage): { code: string; host: string | null; game: string | null } | null {
  if (!msg.netplayRoomCode || msg.id.startsWith("local_")) return null;
  const raw = msg.netplayRoomCode;
  const at = raw.indexOf("@");
  return {
    code: at < 0 ? raw : raw.slice(0, at),
    host: at < 0 ? null : raw.slice(at + 1),
    game: msg.netplayGameTitle ?? null,
  };
}

// ----------------------------------------------------------------------------
// Voice (LiveKit in the WebView)
// ----------------------------------------------------------------------------
/* Minimal shape of the livekit-client API we use. */
interface LkParticipant {
  identity: string;
  name?: string;
}
interface LkTrack {
  kind: string;
  source?: string;
  attach(): HTMLMediaElement;
  detach(): HTMLMediaElement[];
}
interface LkRoom {
  connect(url: string, token: string): Promise<void>;
  disconnect(): Promise<void>;
  on(event: string, cb: (...args: unknown[]) => void): LkRoom;
  localParticipant: { setMicrophoneEnabled(on: boolean): Promise<unknown> };
  remoteParticipants: Map<string, LkParticipant & { trackPublications: Map<string, { track?: LkTrack; kind: string }> }>;
}
interface LkGlobal {
  Room: new (opts?: Record<string, unknown>) => LkRoom;
  RoomEvent: Record<string, string>;
}

let lkPromise: Promise<LkGlobal> | null = null;
let room: LkRoom | null = null;
/** Bumped on every connect/disconnect: a connect that finishes after the user left is discarded. */
let audioGen = 0;
/** Bumped on every join/leave/remote-disconnect: stale `joinVoiceChannel` replies are discarded. */
let voiceOpGen = 0;
let pendingChannelId: string | null = null;
let leavingLocallyOp: number | null = null;
const audioEls = new Map<string, HTMLMediaElement>();
const videoTracks = new Map<string, LkTrack>();

function loadLivekit(): Promise<LkGlobal> {
  if (lkPromise) return lkPromise;
  lkPromise = import("livekit-client")
    .then((mod) => mod as unknown as LkGlobal)
    .catch((e) => {
      lkPromise = null; // try again on the next join
      throw new Error(`livekit-client não carregou: ${e instanceof Error ? e.message : e}`);
    });
  return lkPromise;
}

const baseIdentity = (id: string) => id.split("~")[0];

function applyDeafen(): void {
  const deaf = voiceCall.value.deafened;
  for (const el of audioEls.values()) el.muted = deaf;
}

async function connectAudio(access: { url: string; token: string }): Promise<void> {
  const gen = ++audioGen;
  const stale = () => gen !== audioGen;
  // Release any previously connected room before opening a new one so rapid joins never leak an open mic.
  const prev = room;
  room = null;
  for (const el of audioEls.values()) el.remove();
  audioEls.clear();
  videoTracks.clear();
  streams.value = [];
  speakingIds.value = new Set();
  voiceAudio.value = "connecting";
  if (prev) await prev.disconnect().catch(() => {});
  if (stale()) return;
  try {
    const Lk = await loadLivekit();
    if (stale()) return;
    const r = new Lk.Room({ adaptiveStream: true, dynacast: true });
    const E = Lk.RoomEvent;
    r.on(E.TrackSubscribed, (...args) => {
      if (stale()) return;
      const [track, , participant] = args as [LkTrack, unknown, LkParticipant];
      const key = `${participant.identity}:${track.source ?? track.kind}`;
      if (track.kind === "audio") {
        const el = track.attach();
        el.muted = voiceCall.value.deafened;
        audioEls.set(key, el);
        document.body.appendChild(el);
      } else if (track.kind === "video") {
        videoTracks.set(participant.identity, track);
        const name = participant.name || participant.identity;
        streams.value = [...streams.value.filter((s) => s.id !== participant.identity), { id: participant.identity, name }];
      }
    });
    r.on(E.TrackUnsubscribed, (...args) => {
      const [track, , participant] = args as [LkTrack, unknown, LkParticipant];
      const key = `${participant.identity}:${track.source ?? track.kind}`;
      for (const el of track.detach()) el.remove();
      audioEls.delete(key);
      if (track.kind === "video") {
        videoTracks.delete(participant.identity);
        streams.value = streams.value.filter((s) => s.id !== participant.identity);
      }
    });
    r.on(E.ActiveSpeakersChanged, (...args) => {
      if (stale()) return;
      const [speakers] = args as [LkParticipant[]];
      speakingIds.value = new Set(speakers.map((p) => baseIdentity(p.identity)));
    });
    r.on(E.Disconnected, () => {
      if (stale()) return;
      // Dropped by the network: release the dead room and its <audio> elements too.
      if (room === r) void disconnectAudio();
      else {
        voiceAudio.value = "off";
        speakingIds.value = new Set();
        streams.value = [];
      }
    });
    await r.connect(access.url, access.token);
    // The user left or switched rooms while we were connecting: never open the mic here.
    if (stale()) {
      await r.disconnect().catch(() => {});
      return;
    }
    room = r;
    await r.localParticipant.setMicrophoneEnabled(!voiceCall.value.muted).catch(() => {
      pushToast({ kind: "error", title: "Microfone indisponível", body: "Você entra ouvindo; confira a permissão do microfone." });
    });
    if (stale()) {
      if (room === r) room = null;
      await r.disconnect().catch(() => {});
      return;
    }
    voiceAudio.value = "on";
  } catch (e) {
    if (stale()) return;
    voiceAudio.value = "unavailable";
    pushToast({ kind: "error", title: "Sem áudio na sala", body: String(e instanceof Error ? e.message : e) });
  }
}

async function disconnectAudio(): Promise<void> {
  audioGen++;
  const r = room;
  room = null;
  for (const el of audioEls.values()) el.remove();
  audioEls.clear();
  videoTracks.clear();
  streams.value = [];
  speakingIds.value = new Set();
  voiceAudio.value = "off";
  if (r) await r.disconnect().catch(() => {});
}

export async function joinRoom(channel: { id: string; name: string; guildId?: string | null }): Promise<void> {
  const activeInChannel =
    currentRoom.value?.channelId === channel.id &&
    (voiceAudio.value === "on" || voiceAudio.value === "connecting");
  if (activeInChannel || pendingChannelId === channel.id) return;
  const op = ++voiceOpGen;
  const stale = () => op !== voiceOpGen;
  const hadRoom = Boolean(currentRoom.value || voiceCall.value.connected);
  pendingChannelId = channel.id;
  try {
    await disconnectAudio();
    if (stale()) return;
    currentRoom.value = null;
    const res = await api.joinVoiceChannel(channel.id, channel.name, channel.guildId ?? null);
    if (stale()) return;
    voiceCall.value = res.call;
    currentRoom.value = { guildId: channel.guildId ?? null, channelId: channel.id, name: channel.name };
    soundEngine.playConfirm();
    if (res.livekit) void connectAudio(res.livekit);
    else voiceAudio.value = api.isTauriRuntime() ? "unavailable" : "off";
  } catch (e) {
    if (stale()) return;
    if (hadRoom) {
      leavingLocallyOp = op;
      try {
        const vc = await api.leaveVoiceChannel();
        if (!stale()) voiceCall.value = vc;
      } catch {
        /* ignore cleanup errors */
      } finally {
        if (leavingLocallyOp === op) leavingLocallyOp = null;
      }
    }
    pushToast({ kind: "error", title: "Não foi possível entrar na sala", body: String(e) });
  } finally {
    if (pendingChannelId === channel.id && !stale()) pendingChannelId = null;
  }
}

export async function leaveRoom(): Promise<void> {
  const op = ++voiceOpGen;
  pendingChannelId = null;
  currentRoom.value = null;
  await disconnectAudio();
  if (op !== voiceOpGen) return;
  leavingLocallyOp = op;
  try {
    const vc = await api.leaveVoiceChannel();
    if (op === voiceOpGen) voiceCall.value = vc;
  } finally {
    if (leavingLocallyOp === op) leavingLocallyOp = null;
  }
}

export async function toggleMute(): Promise<void> {
  voiceCall.value = await api.toggleVoiceMute();
  await room?.localParticipant.setMicrophoneEnabled(!voiceCall.value.muted).catch(() => {});
}

export async function toggleDeafen(): Promise<void> {
  voiceCall.value = await api.toggleVoiceDeafen();
  applyDeafen();
  await room?.localParticipant.setMicrophoneEnabled(!voiceCall.value.muted).catch(() => {});
}

/** Puts a friend's screen share in `container` (the stream viewer screen). */
export function attachStream(id: string, container: HTMLElement): () => void {
  const track = videoTracks.get(id);
  if (!track) return () => {};
  const el = track.attach();
  el.setAttribute("playsinline", "");
  container.appendChild(el);
  return () => {
    track.detach().forEach((e) => {
      if (e === el) e.remove();
    });
    el.remove();
  };
}

// ----------------------------------------------------------------------------
// Live events from the gateway (started once by the Shell)
// ----------------------------------------------------------------------------
let started = false;
export function startSocialLive(): () => void {
  if (started) return () => {};
  started = true;
  const offs: Array<Promise<() => void>> = [
    // Only the gateway's verified private-channel event can resolve a first DM.
    // Messages by the same author in a shared channel must never do so.
    api.subscribeEvent<{ ownerId: string; friendId: string; channelId: string }>("social-dm", ({ ownerId, friendId, channelId }) => {
      const me = profile.peek();
      if (!me.connectedFriendoVoice || me.userId !== ownerId || friendId === ownerId || !channelId) return;
      bindFirstDm(ownerId, friendId, channelId);
    }),
    api.subscribeEvent<DirectMessage>("social-message", (m) => {
      appendMessage(m);
    }),
    api.subscribeEvent<FriendEntry>("social-presence", (f) => {
      const list = friends.value;
      const i = list.findIndex((x) => x.id === f.id);
      friends.value = i >= 0 ? list.map((x) => (x.id === f.id ? f : x)) : [...list, f];
    }),
    api.subscribeEvent<VoiceCallState>("social-voice-state", (vc) => {
      // Also changed from the in-game overlay: keep the audio in step.
      if (!vc.connected) {
        // Only ignore the echo of our own active leave_voice_channel call, never a HUD leave after a newer join.
        if (leavingLocallyOp !== null && leavingLocallyOp === voiceOpGen) return;
        voiceCall.value = vc;
        if (currentRoom.value || pendingChannelId || room || voiceAudio.value !== "off") {
          voiceOpGen++;
          pendingChannelId = null;
          currentRoom.value = null;
          void disconnectAudio();
        }
        return;
      }
      voiceCall.value = vc;
      applyDeafen();
      void room?.localParticipant.setMicrophoneEnabled(!vc.muted).catch(() => {});
    }),
    api.subscribeEvent<Record<string, VoiceMember[]>>("social-voice-rooms", (rooms) => {
      voiceRooms.value = rooms;
    }),
    // The in-game HUD asks to join a room: the audio lives in this window.
    api.subscribeEvent<{ id: string; name: string; guildId?: string | null }>("hud-join-room", (ch) => {
      void joinRoom(ch);
    }),
  ];
  return () => {
    started = false;
    for (const p of offs) void p.then((off) => off());
  };
}
