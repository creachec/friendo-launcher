import { soundEngine } from "../../audio/soundEngine";
import { useEffect, useMemo, useRef, useState } from "preact/hooks";
import type { ComponentChildren } from "preact";
import {
  Bell,
  CheckCheck,
  Clock3,
  Gamepad2,
  Hash,
  HeadphoneOff,
  Headphones,
  LogIn,
  MessageSquare,
  Mic,
  MicOff,
  MonitorPlay,
  PenLine,
  PhoneOff,
  Pin,
  PinOff,
  RefreshCw,
  Send,
  Trophy,
  UserRound,
  Eye,
  EyeOff,
  Minus,
  Plus,
  Users,
  Volume2,
  VolumeX,
} from "lucide-preact";
import type { ChirperMascot, DirectMessage, FriendEntry, GuildChannel, PresenceMode, VoiceMember } from "../../types";
import type { ScreenProps } from "../../shell/Outlet";
import * as api from "../../api/tauri";
import { compareLocale, formatDate, formatTime, locale, localizeBackendText, localizeError, t } from "../../i18n";
import { focusById, useFocusable } from "../../nav/focus";
import { useScreenActions } from "../../nav/dispatch";
import { closeScreen, pushScreen } from "../../nav/router";
import { settings, updateSettingsPatch, friends, games, messagesByChannel, notifications, profile, syncPlatformStats, voiceCall } from "../../state/appStore";
import { platformDisplayName, recentLines, recentTime, recentInfo, usePlayer } from "../../state/player";
import { chirperName, chirperTagline } from "../../theme/presets";
import {
  attachStream,
  channelsByGuild,
  setStreamVolume,
  stepStreamVolume,
  stopWatchingStream,
  streamMuted,
  streamVideoReady,
  streamVolume,
  toggleStreamMute,
  watchingStreamId,
  connected,
  currentRoom,
  friendsOnline,
  friendsPlaying,
  guilds,
  guildsError,
  inviteOf,
  joinRoom,
  leaveRoom,
  loadChannels,
  loadGuilds,
  loadMessages,
  roomMembers,
  send,
  speakingIds,
  streams,
  trackPendingDm,
  toggleDeafen,
  toggleMute,
  voiceAudio,
} from "../../social/socialService";
import { Button, Chip, iconStroke } from "../../ui/controls";
import { ActionRow, FormSection, PickerRow, TextRow } from "../../ui/form";
import { useHints } from "../../ui/hints";
import { askText } from "../../ui/keyboard";
import { openMenu } from "../../ui/MenuSheet";
import { Page, SplitPage } from "../../ui/Page";
import { pushToast } from "../../ui/toast";

// ---------------------------------------------------------------------------
// Small parts
// ---------------------------------------------------------------------------
function presenceLabel(presence: string): string {
  switch (presence) {
    case "online": return t("common.online");
    case "away":
    case "idle": return t("common.away");
    case "busy":
    case "dnd": return t("common.busy");
    case "invisible": return t("common.invisible");
    case "offline": return t("common.offline");
    default: return presence;
  }
}

function initials(name: string): string {
  return name
    .split(/\s+/)
    .filter(Boolean)
    .slice(0, 2)
    .map((w) => w[0]!.toUpperCase())
    .join("");
}

export function Avatar(p: { url?: string | null; name: string; presence?: string; speaking?: boolean; big?: boolean }) {
  return (
    <span class={`avatar ${p.big ? "big" : ""}`} data-speaking={p.speaking ? "" : undefined}>
      {p.url ? <img src={p.url} alt="" loading="lazy" /> : <span class="avatar-initials">{initials(p.name) || "?"}</span>}
      {p.presence && <span class="presence-dot" data-presence={p.presence} />}
    </span>
  );
}

function Row(p: {
  id: string;
  group: string;
  thumb: ComponentChildren;
  title: ComponentChildren;
  sub?: ComponentChildren;
  end?: ComponentChildren;
  hint?: string;
  optionsHint?: string;
  autoFocus?: boolean;
  disabled?: boolean;
  class?: string;
  onConfirm?: () => void;
  onOptions?: () => void;
  onFocus?: () => void;
}) {
  const { ref, props } = useFocusable<HTMLButtonElement>({
    id: p.id,
    group: p.group,
    autoFocus: p.autoFocus,
    disabled: p.disabled,
    onConfirm: p.onConfirm,
    onOptions: p.onOptions,
    onFocus: p.onFocus,
  });
  return (
    <button
      ref={ref}
      {...props}
      type="button"
      class={`list-row ${p.class ?? ""}`}
      data-hint-confirm={p.onConfirm ? p.hint ?? t("common.open") : ""}
      data-hint-options={p.onOptions ? p.optionsHint ?? t("common.options") : undefined}
    >
      {p.thumb}
      <span class="list-main">
        <span class="list-title">{p.title}</span>
        {p.sub && <span class="list-sub">{p.sub}</span>}
      </span>
      {p.end && <span class="list-end">{p.end}</span>}
    </button>
  );
}

function friendSub(f: FriendEntry): string {
  if (f.playingGameTitle) return t("social.playing", { game: f.playingGameTitle });
  if (f.inVoiceChannel) return t("social.inRoom", { room: f.inVoiceChannel });
  if (f.listeningTrack) return t("social.listening", { track: f.listeningTrack });
  return f.activityText || presenceLabel(f.presence);
}

export function dmChannel(f: FriendEntry): string {
  return f.channelId || `dm:${f.id}`;
}

export function openChat(channelId: string, title: string): void {
  pushScreen("chat", { channelId, title }, { single: false });
}

/** The button pressed went away (Entrar ↔ Mutar): keep the focus on the room controls. */
function focusAfterRender(id: string): void {
  window.setTimeout(() => focusById(id, { silent: true }), 0);
}

function NotConnected(p: { text?: string }) {
  return (
    <section class="empty glass">
      <Headphones class="big" strokeWidth={iconStroke()} />
      <h1 class="t-section">{t("nav.voice")}</h1>
      <p class="t-body" style={{ margin: 0, color: "var(--text-dim)" }}>
        {p.text ?? t("social.notConnectedDesc")}
      </p>
      <div class="hero-actions">
        <Button id="fv:login" label={t("common.enter")} icon={LogIn} variant="primary" onConfirm={() => pushScreen("settings", { section: "contas" })} />
      </div>
    </section>
  );
}

// ---------------------------------------------------------------------------
// The room the user is in (dock section, server page, overlay all show it)
// ---------------------------------------------------------------------------
export function CallBar(p: { group?: string; hideOpen?: boolean }) {
  const room = currentRoom.value;
  const vc = voiceCall.value;
  if (!room || !vc.connected) return null;
  const g = p.group ?? "callbar";
  const audio = voiceAudio.value;
  return (
    <section class="callbar glass" aria-label={t("social.voiceRoomAria")}>
      <span class="callbar-icon">
        <Volume2 strokeWidth={iconStroke()} />
      </span>
      <div class="callbar-text">
        <span class="t-label">{audio === "on" ? t("social.inVoiceRoom") : audio === "connecting" ? t("social.connectingAudio") : t("social.inVoiceNoAudio")}</span>
        <span class="t-title">{room.name}</span>
      </div>
      <div class="callbar-people">
        {roomMembers(room.channelId)
          .slice(0, 6)
          .map((m) => (
            <Avatar key={m.userId} url={m.avatarUrl} name={m.name} speaking={speakingIds.value.has(m.userId)} />
          ))}
      </div>
      <div class="hero-actions">
        <Button id={`${g}:mute`} group={g} label={vc.muted ? t("social.unmuteMic") : t("social.mute")} icon={vc.muted ? MicOff : Mic} onConfirm={() => void toggleMute()} />
        <Button id={`${g}:deaf`} group={g} label={vc.deafened ? t("social.undeafen") : t("social.deafen")} icon={vc.deafened ? HeadphoneOff : Headphones} onConfirm={() => void toggleDeafen()} />
        {room.guildId && !p.hideOpen && <Button id={`${g}:open`} group={g} label={t("social.openRoom")} icon={Users} onConfirm={() => pushScreen("guild", { guildId: room.guildId, channelId: room.channelId })} />}
        <Button id={`${g}:leave`} group={g} label={t("social.leave")} icon={PhoneOff} onConfirm={() => void leaveRoom()} />
      </div>
    </section>
  );
}

// ---------------------------------------------------------------------------
// Dock section "Friendo Voice"
// ---------------------------------------------------------------------------
function GuildCard(p: { id: string; name: string; icon?: string | null; sub?: string }) {
  const { ref, props } = useFocusable<HTMLButtonElement>({
    id: `guild:${p.id}`,
    group: "guilds",
    onConfirm: () => pushScreen("guild", { guildId: p.id }),
  });
  return (
    <button ref={ref} {...props} type="button" class="guild-card" data-hint-confirm={t("social.openServerHint")}>
      <span class="guild-icon">{p.icon ? <img src={p.icon} alt="" loading="lazy" decoding="async" /> : <span>{initials(p.name)}</span>}</span>
      <span class="guild-name">{p.name}</span>
      {p.sub && <span class="t-caption">{p.sub}</span>}
    </button>
  );
}

export function VoiceSection() {
  useEffect(() => {
    if (connected.value || !api.isTauriRuntime()) void loadGuilds();
  }, [connected.value]);

  if (!connected.value && api.isTauriRuntime()) return <NotConnected />;
  const online = friendsOnline.value;
  return (
    <div class="section-pad voice-section">
      <div class="section-head" style={{ padding: "1rem 0 0.5rem" }}>
        <h1 class="t-section">{t("nav.voice")}</h1>
        <span class="t-caption">{profile.value.displayName}</span>
      </div>
      <CallBar />
      <h2 class="shelf-title list-head">{t("social.servers")}</h2>
      {guildsError.value && guilds.value.length === 0 ? (
        <p class="t-body" style={{ color: "var(--text-dim)" }}>
          {t("social.serversLoadError", { error: localizeError(guildsError.value) })}
        </p>
      ) : (
        <div class="guild-grid">
          {guilds.value.map((g) => (
            <GuildCard key={g.id} id={g.id} name={g.name} icon={g.iconUrl} />
          ))}
        </div>
      )}
      <h2 class="shelf-title list-head">{t("social.friendsOnlineCount", { count: online.length })}</h2>
      <div class="list">
        {online.slice(0, 8).map((f) => (
          <Row
            key={f.id}
            id={`vfr:${f.id}`}
            group="voice-friends"
            thumb={<Avatar url={f.avatarUrl} name={f.displayName} presence={f.presence} />}
            title={f.displayName}
            sub={friendSub(f)}
            hint={t("social.chatHint")}
            onConfirm={() => openChat(dmChannel(f), f.displayName)}
          />
        ))}
        {online.length === 0 && <p class="t-body" style={{ color: "var(--text-dim)" }}>{t("social.nobodyOnline")}</p>}
      </div>
      <div class="hero-actions" style={{ marginTop: "1.5rem" }}>
        <Button id="fv:friends" group="voice-more" label={t("social.allFriends")} icon={Users} onConfirm={() => pushScreen("friends")} />
        <Button id="fv:profile" group="voice-more" label={t("home.profileAndNotifs")} icon={UserRound} onConfirm={() => pushScreen("profile")} />
      </div>
    </div>
  );
}

/** "Amigos jogando agora" on Início. */
export function FriendsPlayingShelf() {
  const list = friendsPlaying.value;
  if (list.length === 0) return null;
  return (
    <section class="shelf">
      <header class="shelf-head">
        <h2 class="shelf-title">{t("social.friendsPlayingNow")}</h2>
        <span class="t-caption t-num">{list.length}</span>
      </header>
      <div class="friend-strip">
        {list.slice(0, 10).map((f) => (
          <Row
            key={f.id}
            id={`fp:${f.id}`}
            group="shelf-friends"
            class="friend-chip"
            thumb={<Avatar url={f.avatarUrl} name={f.displayName} presence={f.presence} />}
            title={f.displayName}
            sub={f.playingGameTitle}
            hint={t("social.chatHint")}
            onConfirm={() => openChat(dmChannel(f), f.displayName)}
          />
        ))}
      </div>
    </section>
  );
}

// ---------------------------------------------------------------------------
// Chat (text channel or DM)
// ---------------------------------------------------------------------------
function quickReplies(): string[] {
  return [
    t("social.quickReply.0"),
    t("social.quickReply.1"),
    t("social.quickReply.2"),
    t("social.quickReply.3"),
    t("social.quickReply.4"),
  ];
}

function time(ts: number): string {
  const d = new Date(ts);
  const today = new Date();
  const hm = formatTime(d, { hour: "2-digit", minute: "2-digit" });
  return d.toDateString() === today.toDateString() ? hm : `${formatDate(d, { day: "2-digit", month: "2-digit" })} ${hm}`;
}

function MessageRow({ m, mine }: { m: DirectMessage; mine: boolean }) {
  const invite = inviteOf(m);
  const text = m.content.replace(/\[FRIENDO_NETPLAY:[^\]]*\]/g, "").trim();
  const onConfirm = invite
    ? () => pushScreen("netplay", { invite: invite.host ? `${invite.code}@${invite.host}` : invite.code, gameTitle: invite.game })
    : m.sketchDataUrl
      ? () => pushScreen("viewer", { images: [m.sketchDataUrl], captions: [t("social.sketchBy", { author: m.authorName })], index: 0 }, { overlay: true })
      : undefined;
  const { ref, props } = useFocusable<HTMLDivElement>({ id: `msg:${m.id}`, group: "chat-msgs", onConfirm });
  return (
    <div
      ref={ref}
      {...props}
      class={`msg ${mine ? "mine" : ""}`}
      data-hint-confirm={invite ? t("social.joinRoomHint") : m.sketchDataUrl ? t("social.viewSketchHint") : ""}
    >
      <Avatar url={m.authorAvatar} name={m.authorName} />
      <div class="msg-body">
        <div class="msg-head">
          <span class="msg-author">{m.authorName}</span>
          <span class="t-caption t-num">{time(m.timestamp)}</span>
        </div>
        {text && <p class="msg-text">{text}</p>}
        {m.sketchDataUrl && <img class="msg-sketch" src={m.sketchDataUrl} alt={t("social.sketchAlt")} />}
        {invite && (
          <div class="msg-invite">
            <Gamepad2 strokeWidth={iconStroke()} />
            <span>
              <b>{invite.game ?? t("organizer.playTogether")}</b>
              <span class="t-caption">{t("social.roomCodeLabel", { code: invite.code })}</span>
            </span>
          </div>
        )}
      </div>
    </div>
  );
}

export function ChatPanel(p: { channelId: string; title: string; focusComposer?: boolean; sharedChannel?: boolean }) {
  const list = messagesByChannel.value[p.channelId];
  const [loading, setLoading] = useState(!list);
  const scroller = useRef<HTMLDivElement>(null);
  const me = profile.value.userId;

  useEffect(() => {
    let alive = true;
    const stopTracking = trackPendingDm(p.channelId);
    setLoading(!messagesByChannel.value[p.channelId]);
    loadMessages(p.channelId)
      .catch((e) => pushToast({ kind: "error", title: t("social.messagesUnavailable"), body: localizeError(e) }))
      .finally(() => alive && setLoading(false));
    return () => {
      alive = false;
      stopTracking?.();
    };
  }, [p.channelId]);

  // New messages: keep the end in view.
  useEffect(() => {
    const el = scroller.current;
    if (el) el.scrollTop = el.scrollHeight;
  }, [list?.length]);

  const write = async (initial = "") => {
    const text = await askText({ title: t("social.messageTo", { title: p.title }), initial, submitLabel: t("common.send"), maxLength: 2000 });
    if (!text?.trim()) return;
    try {
      await send(p.channelId, text.trim());
      focusById("chat:write", { silent: true });
    } catch (e) {
      pushToast({ kind: "error", title: t("social.notSent"), body: localizeError(e) });
    }
  };

  const msgs = (list ?? []).slice(-60);
  return (
    <div class="chat">
      <div class="chat-log" ref={scroller}>
        {loading && <p class="t-body chat-empty">{t("common.loading")}</p>}
        {!loading && msgs.length === 0 && <p class="t-body chat-empty">{t("social.chatEmpty")}</p>}
        {msgs.map((m) => (
          <MessageRow key={m.id} m={m} mine={m.authorId === me} />
        ))}
      </div>
      <div class="chat-compose" role="toolbar" aria-label={t("social.write")}>
        <Button id="chat:write" group="chat-compose" label={t("social.write")} icon={Send} variant="primary" autoFocus={p.focusComposer} onConfirm={() => void write()} />
        <Button id="chat:draw" group="chat-compose" label={t("social.draw")} icon={PenLine} onConfirm={() => pushScreen("sketch", { channelId: p.channelId, title: p.title })} />
        <Button id="chat:play" group="chat-compose" label={t("social.inviteToPlay")} icon={Gamepad2} onConfirm={() => pushScreen("netplay", { channelId: p.channelId, channelTitle: p.title, sharedChannel: p.sharedChannel })} />
        {quickReplies().map((q, i) => (
          <Chip
            key={i}
            id={`chat:q${i}`}
            group="chat-compose"
            label={q}
            hint={t("common.send")}
            onConfirm={() => void send(p.channelId, q).catch((e) => pushToast({ kind: "error", title: t("social.notSent"), body: localizeError(e) }))}
          />
        ))}
      </div>
    </div>
  );
}

export function ChatScreen({ entry }: ScreenProps) {
  // A first invitation may have opened a real DM while this screen was hidden.
  const requested = String(entry.params.channelId);
  const channelId = requested.startsWith("dm:")
    ? friends.value.find((f) => f.id === requested.slice(3))?.channelId || requested
    : requested;
  const title = String(entry.params.title ?? t("social.chatDefaultTitle"));
  useHints([{ action: "back", label: t("common.back") }]);
  return (
    <Page kicker={t("social.chatKicker")} title={title} class="chat-page">
      <ChatPanel channelId={channelId} title={title} focusComposer />
    </Page>
  );
}

// ---------------------------------------------------------------------------
// Server: channels on the left, text chat or voice room on the right
// ---------------------------------------------------------------------------
function ChannelItem(p: { c: GuildChannel; active: boolean; autoFocus?: boolean; onFocus: () => void; onEnter: () => void }) {
  const voice = p.c.kind === "voice";
  const members = voice ? roomMembers(p.c.id) : [];
  const here = currentRoom.value?.channelId === p.c.id;
  const { ref, props } = useFocusable<HTMLButtonElement>({
    id: `ch:${p.c.id}`,
    group: "channels",
    autoFocus: p.autoFocus,
    onFocus: p.onFocus,
    onConfirm: p.onEnter,
  });
  const I = voice ? Volume2 : Hash;
  return (
    <>
      <button
        ref={ref}
        {...props}
        type="button"
        class="nav-item channel-item"
        aria-current={p.active ? "page" : undefined}
        data-here={here ? "" : undefined}
        data-hint-confirm={voice ? (here ? t("social.openRoom") : t("social.joinRoomHint")) : t("common.open")}
      >
        <I strokeWidth={iconStroke()} />
        <span>{p.c.name}</span>
        {voice && members.length > 0 && <span class="nav-badge">{members.length}</span>}
      </button>
      {voice && members.length > 0 && (
        <div class="channel-members">
          {members.map((m) => (
            <span key={m.userId} class="channel-member" data-speaking={speakingIds.value.has(m.userId) ? "" : undefined}>
              <Avatar url={m.avatarUrl} name={m.name} speaking={speakingIds.value.has(m.userId)} />
              <span>{m.name}</span>
              {m.muted && <MicOff class="tiny" strokeWidth={iconStroke()} />}
            </span>
          ))}
        </div>
      )}
    </>
  );
}

function MemberRow({ m, here }: { m: VoiceMember; here: boolean }) {
  const speaking = speakingIds.value.has(m.userId);
  const friend = here && m.userId !== profile.value.userId
    ? friends.value.find((f) => f.id === m.userId)
    : undefined;
  return (
    <Row
      id={`mem:${m.userId}`}
      group="room-members"
      thumb={<Avatar url={m.avatarUrl} name={m.name} speaking={speaking} />}
      title={m.name}
      sub={speaking ? t("social.speaking") : m.deafened ? t("social.noAudio") : m.muted ? t("home.micMuted") : here ? t("social.inVoiceRoom") : ""}
      end={friend ? <Gamepad2 strokeWidth={iconStroke()} /> : m.deafened ? <HeadphoneOff strokeWidth={iconStroke()} /> : m.muted ? <MicOff strokeWidth={iconStroke()} /> : undefined}
      hint={t("social.inviteToPlay")}
      onConfirm={friend ? () => pushScreen("netplay", { channelId: dmChannel(friend), channelTitle: friend.displayName }) : undefined}
    />
  );
}

function RoomPanel({ c }: { c: GuildChannel }) {
  const here = currentRoom.value?.channelId === c.id;
  const me = profile.value;
  const listed = roomMembers(c.id);
  // Just joined: show yourself before the gateway confirms.
  const members =
    here && !listed.some((m) => m.userId === me.userId)
      ? [{ userId: me.userId, name: me.displayName, avatarUrl: me.avatarUrl, muted: voiceCall.value.muted, deafened: voiceCall.value.deafened }, ...listed]
      : listed;
  const vc = voiceCall.value;
  return (
    <div class="room">
      <div class="room-head">
        <span class="t-label">{t("social.voiceRoomAria")}</span>
        <h2 class="t-section">{c.name}</h2>
        <span class="t-caption">{members.length === 0 ? t("social.nobodyInRoom") : t("common.peopleCount", { count: members.length })}</span>
      </div>
      <div class="hero-actions">
        {here ? (
          <>
            <Button id="room:mute" group="room-actions" label={vc.muted ? t("social.unmuteMic") : t("social.mute")} icon={vc.muted ? MicOff : Mic} onConfirm={() => void toggleMute()} />
            <Button id="room:deaf" group="room-actions" label={vc.deafened ? t("social.undeafen") : t("social.deafen")} icon={vc.deafened ? HeadphoneOff : Headphones} onConfirm={() => void toggleDeafen()} />
            <Button id="room:leave" group="room-actions" label={t("social.leaveRoom")} icon={PhoneOff} onConfirm={() => void leaveRoom().then(() => focusAfterRender("room:join"))} />
          </>
        ) : (
          <Button id="room:join" group="room-actions" label={t("social.joinRoomHint")} icon={Volume2} variant="primary" onConfirm={() => void joinRoom(c).then(() => focusAfterRender("room:mute"))} />
        )}
      </div>
      {here && streams.value.length > 0 && (
        <>
          <h3 class="shelf-title list-head">{t("social.streaming")}</h3>
          <div class="list">
            {streams.value.map((s) => {
              const watching = watchingStreamId.value === s.id;
              return (
                <Row
                  key={s.id}
                  id={`stream:${s.id}`}
                  group="room-streams"
                  thumb={
                    <span class="list-thumb">
                      <MonitorPlay strokeWidth={iconStroke()} />
                    </span>
                  }
                  title={t("social.streamOf", { name: s.name.replace(/~tela$/, "") })}
                  sub={watching ? t("social.watchingNowDesc") : t("social.watchOnDemandDesc")}
                  end={<span class="badge-pill">{watching ? t("social.watching") : t("social.watch")}</span>}
                  hint={t("social.watchStreamHint")}
                  onConfirm={() => pushScreen("stream", { id: s.id, name: s.name })}
                />
              );
            })}
          </div>
        </>
      )}
      <h3 class="shelf-title list-head">{t("social.inVoiceRoom")}</h3>
      <div class="list">
        {members.map((m) => (
          <MemberRow key={m.userId} m={m} here={here} />
        ))}
      </div>
    </div>
  );
}

export function GuildScreen({ entry }: ScreenProps) {
  const guildId = String(entry.params.guildId);
  const guild = guilds.value.find((g) => g.id === guildId);
  const channels = channelsByGuild.value[guildId];
  const [active, setActive] = useState<string | null>((entry.params.channelId as string) ?? null);
  const bodyRef = useRef<HTMLDivElement>(null);
  const focusTimer = useRef(0);

  useEffect(() => {
    loadChannels(guildId).catch((e) => pushToast({ kind: "error", title: t("social.channelsUnavailable"), body: localizeError(e) }));
    if (!guild) void loadGuilds();
  }, [guildId]);

  const list = channels ?? [];
  const selectable = list.filter((c) => c.kind !== "category");
  const current = list.find((c) => c.id === active) ?? selectable.find((c) => c.kind === "text") ?? selectable[0] ?? null;

  useHints([{ action: "back", label: t("common.back") }]);

  const enter = (c: GuildChannel) => {
    window.clearTimeout(focusTimer.current);
    setActive(c.id);
    if (c.kind === "voice" && currentRoom.value?.channelId !== c.id) void joinRoom(c);
    window.requestAnimationFrame(() => {
      const target = c.kind === "text" ? "chat:write" : currentRoom.value?.channelId === c.id ? "room:mute" : "room:join";
      focusById(target);
    });
  };

  return (
    <div class="page split-page guild-page">
      <header class="page-head">
        <div class="page-title">
          <div class="t-label">{t("social.serverKicker")}</div>
          <h1 class="t-section">{guild?.name ?? t("social.serverFallback")}</h1>
        </div>
        <div class="page-aside">
          {current?.id !== currentRoom.value?.channelId && <CallBar group="guild-call" hideOpen={currentRoom.value?.guildId === guildId} />}
        </div>
      </header>
      <div class="split">
        <nav class="split-nav channel-nav" data-focus-region="nav" aria-label={t("social.channelsAria")} data-scroll-pad-y="3rem">
          {!channels && <p class="t-caption">{t("social.loadingChannels")}</p>}
          {list.map((c) =>
            c.kind === "category" ? (
              <div key={c.id} class="channel-cat t-label">
                {c.name}
              </div>
            ) : (
              <ChannelItem
                key={c.id}
                c={c}
                active={current?.id === c.id}
                autoFocus={current?.id === c.id}
                onFocus={() => {
                  window.clearTimeout(focusTimer.current);
                  focusTimer.current = window.setTimeout(() => setActive(c.id), 180);
                }}
                onEnter={() => enter(c)}
              />
            ),
          )}
        </nav>
        <div class="split-body" ref={bodyRef} data-focus-region="content" data-scroll-pad-y="4rem" key={current?.id ?? "none"}>
          {current?.kind === "text" && <ChatPanel sharedChannel channelId={current.id} title={`#${current.name}`} />}
          {current?.kind === "voice" && <RoomPanel c={current} />}
          {channels && !current && <p class="t-body">{t("social.noVisibleChannels")}</p>}
        </div>
      </div>
    </div>
  );
}

/** A friend's screen share, full screen, with independent volume and stream controls. */
export function StreamScreen({ entry }: ScreenProps) {
  const id = String(entry.params.id);
  const cleanName = String(entry.params.name ?? "").replace(/~tela$/, "");
  const box = useRef<HTMLDivElement>(null);
  const [controlsOpen, setControlsOpen] = useState(true);
  const vc = voiceCall.value;
  const volPct = Math.round(streamVolume.value * 100);
  const audioOff = streamMuted.value || vc.deafened || volPct === 0;
  const live = streams.value.some((s) => s.id === id);
  const ready = streamVideoReady.value;

  const stopAndClose = () => {
    stopWatchingStream(id);
    closeScreen(entry.key);
  };

  useHints([
    { action: "back", label: t("social.stopWatching") },
    { action: "lb", label: t("social.soundDown") },
    { action: "rb", label: t("social.soundUp") },
  ]);

  useScreenActions((action) => {
    if (action === "lb") {
      stepStreamVolume(-0.1);
      setControlsOpen(true);
      return true;
    }
    if (action === "rb") {
      stepStreamVolume(0.1);
      setControlsOpen(true);
      return true;
    }
    if (!controlsOpen && (action === "up" || action === "down" || action === "left" || action === "right" || action === "confirm")) {
      setControlsOpen(true);
      focusAfterRender("st:mute-stream");
      return true;
    }
    return false;
  });

  useEffect(() => {
    if (!box.current) return;
    return attachStream(id, box.current);
  }, [id]);

  return (
    <div
      class="stream-view"
      onMouseMove={() => { if (!controlsOpen) setControlsOpen(true); }}
      onClick={() => { if (!controlsOpen) setControlsOpen(true); }}
    >
      <div class="stream-stage" ref={box} />
      {!live ? (
        <p class="t-section stream-ended">{t("social.streamEnded")}</p>
      ) : !ready ? (
        <p class="t-body stream-ended">{t("social.connectingToStream", { name: cleanName })}</p>
      ) : null}
      <div class="stream-label t-caption">
        {t("social.streamLabel", { name: cleanName, audio: audioOff ? t("social.mutedLower") : `${volPct}%` })}
      </div>
      {controlsOpen ? (
        <div
          class="stream-controls"
          role="toolbar"
          aria-label={t("social.streamControlsAria")}
          data-focus-region="stream-controls"
          onClick={(e) => e.stopPropagation()}
        >
          <Button
            id="st:mute-stream"
            group="stream-bar"
            autoFocus
            icon={audioOff ? VolumeX : Volume2}
            label={vc.deafened ? t("social.audioDeafened") : audioOff ? t("social.unmuteSound") : t("social.muteSound")}
            disabled={vc.deafened}
            onConfirm={() => {
              if (vc.deafened) return;
              if (!streamMuted.peek() && volPct === 0) {
                setStreamVolume(0.5);
              } else {
                toggleStreamMute();
                if (volPct === 0 && !streamMuted.peek()) setStreamVolume(0.5);
              }
            }}
          />
          <Button
            id="st:vol-down"
            group="stream-bar"
            icon={Minus}
            label={t("common.decrease")}
            onConfirm={() => stepStreamVolume(-0.1)}
          />
          <label class="stream-vol-readout" aria-label={t("social.streamVolumeAria", { pct: volPct })}>
            <input
              class="stream-vol-slider"
              type="range"
              min={0}
              max={100}
              step={5}
              value={audioOff ? 0 : volPct}
              aria-label={t("social.streamVolumeLabel")}
              onInput={(e) => setStreamVolume(Number((e.target as HTMLInputElement).value) / 100)}
            />
            <span class="t-num">{audioOff ? "0%" : `${volPct}%`}</span>
          </label>
          <Button
            id="st:vol-up"
            group="stream-bar"
            icon={Plus}
            label={t("common.increase")}
            onConfirm={() => stepStreamVolume(0.1)}
          />
          <Button
            id="st:mic"
            group="stream-bar"
            icon={vc.muted ? MicOff : Mic}
            label={vc.muted ? t("social.unmuteMicShort") : t("social.muteMicShort")}
            onConfirm={() => void toggleMute()}
          />
          <Button
            id="st:hide"
            group="stream-bar"
            icon={EyeOff}
            label={t("social.hideBar")}
            onConfirm={() => setControlsOpen(false)}
          />
          <Button
            id="st:stop"
            group="stream-bar"
            icon={PhoneOff}
            label={t("social.stopWatching")}
            onConfirm={stopAndClose}
          />
        </div>
      ) : (
        <div class="stream-controls-peek">
          <Button
            id="st:show"
            group="stream-bar"
            icon={Eye}
            label={t("social.controls")}
            onConfirm={() => {
              setControlsOpen(true);
              focusAfterRender("st:mute-stream");
            }}
          />
        </div>
      )}
    </div>
  );
}

// ---------------------------------------------------------------------------
// Friends (LT)
// ---------------------------------------------------------------------------
const PIN_KEY = "fl_pinned_friends_v1";
function loadPins(): string[] {
  try {
    return JSON.parse(localStorage.getItem(PIN_KEY) ?? "[]") as string[];
  } catch {
    return [];
  }
}

export function FriendsScreen() {
  const [pins, setPins] = useState<string[]>(loadPins);
  const lang = locale.value;
  useHints([{ action: "back", label: t("common.back") }]);
  const togglePin = (id: string) => {
    const next = pins.includes(id) ? pins.filter((x) => x !== id) : [...pins, id];
    setPins(next);
    localStorage.setItem(PIN_KEY, JSON.stringify(next));
  };
  const all = friends.value;
  const groups = useMemo(() => {
    const rank = (f: FriendEntry) => (f.presence === "offline" || f.presence === "invisible" ? 1 : 0);
    const sorted = [...all].sort((a, b) => rank(a) - rank(b) || compareLocale(a.displayName, b.displayName));
    return [
      { id: "pinned", title: t("social.group.pinned"), list: sorted.filter((f) => pins.includes(f.id)) },
      { id: "playing", title: t("social.group.playing"), list: sorted.filter((f) => !pins.includes(f.id) && f.playingGameTitle && rank(f) === 0) },
      { id: "online", title: t("social.group.online"), list: sorted.filter((f) => !pins.includes(f.id) && !f.playingGameTitle && rank(f) === 0) },
      { id: "offline", title: t("social.group.offline"), list: sorted.filter((f) => !pins.includes(f.id) && rank(f) === 1) },
    ].filter((g) => g.list.length > 0);
  }, [all, pins, lang]);

  if (!connected.value && api.isTauriRuntime()) {
    return (
      <Page kicker={t("nav.voice")} title={t("nav.friends")}>
        <NotConnected />
      </Page>
    );
  }
  let first = true;
  return (
    <Page kicker={t("nav.voice")} title={t("nav.friends")} aside={<span class="t-caption t-num">{t("home.onlineCount", { count: friendsOnline.value.length })}</span>}>
      <CallBar group="friends-call" />
      {groups.length === 0 && (
        // Something must hold the focus, or the controller has nothing to press.
        <section class="empty glass">
          <p class="t-body" style={{ margin: 0 }}>
            {t("social.friendsEmpty")}
          </p>
          <div class="hero-actions">
            <Button
              id="fr:open-app"
              label={t("social.openFriendoVoice")}
              icon={Headphones}
              variant="primary"
              autoFocus
              onConfirm={() => api.openExternalUrl("friendo://").catch((e) => pushToast({ kind: "error", title: t("social.couldNotOpenVoice"), body: localizeError(e) }))}
            />
          </div>
        </section>
      )}
      {groups.map((g) => (
        <div key={g.id}>
          <h2 class="shelf-title list-head">{g.title}</h2>
          <div class="list">
            {g.list.map((f) => {
              const af = first;
              first = false;
              const pinned = pins.includes(f.id);
              return (
                <Row
                  key={f.id}
                  id={`fr:${f.id}`}
                  group="friends"
                  autoFocus={af}
                  thumb={<Avatar url={f.avatarUrl} name={f.displayName} presence={f.presence} />}
                  title={f.displayName}
                  sub={friendSub(f)}
                  end={pinned ? <Pin strokeWidth={iconStroke()} /> : undefined}
                  hint={t("social.chatHint")}
                  onConfirm={() => openChat(dmChannel(f), f.displayName)}
                  onOptions={() =>
                    openMenu({
                      kicker: t("social.friendKicker"),
                      title: f.displayName,
                      items: [
                        { id: "chat", label: t("social.chatHint"), icon: MessageSquare, onConfirm: () => openChat(dmChannel(f), f.displayName) },
                        { id: "play", label: t("social.inviteToPlay"), icon: Gamepad2, onConfirm: () => pushScreen("netplay", { channelId: dmChannel(f), channelTitle: f.displayName }) },
                        { id: "pin", label: pinned ? t("social.unpin") : t("social.pinTop"), icon: pinned ? PinOff : Pin, onConfirm: () => togglePin(f.id) },
                      ],
                    })
                  }
                />
              );
            })}
          </div>
        </div>
      ))}
    </Page>
  );
}

// ---------------------------------------------------------------------------
// Profile + notifications (RT)
// ---------------------------------------------------------------------------
function presenceOptions(): Array<{ id: PresenceMode; label: string }> {
  return [
    { id: "online", label: t("common.online") },
    { id: "away", label: t("common.away") },
    { id: "busy", label: t("common.busy") },
    { id: "invisible", label: t("common.invisible") },
  ];
}

function ChirperCard(p: { c: ChirperMascot; active: boolean; onPick: () => void }) {
  const { ref, props } = useFocusable<HTMLButtonElement>({
    id: `chirp:${p.c.id}`,
    group: "chirpers",
    onConfirm: () => { soundEngine.playChirper(p.c.id); p.onPick(); },
  });
  return (
    <button ref={ref} {...props} type="button" class="chirper-card" aria-pressed={p.active} data-hint-confirm={p.active ? t("social.listenHint") : t("social.listenAndUseHint")} style={{ "--chirp": p.c.accentColor }}>
      <span class="chirper-glyph">{p.active ? <CheckCheck /> : <Volume2 />}</span>
      <span class="chirper-name">{chirperName(p.c)}</span>
      <span class="t-caption">{chirperTagline(p.c)}</span>
    </button>
  );
}

/** Removes notifications from the list and from the database. */
async function deleteNotifs(ids: string[]): Promise<void> {
  if (ids.length === 0) return;
  notifications.value = notifications.value.filter((n) => !ids.includes(n.id));
  await api.deleteNotifications(ids).catch(() => 0);
}

/**
 * Notifications are read here and then go away: opening the tab marks them read
 * (the dot stays while the tab is open) and leaving it deletes the ones seen.
 * A deletes one, "Apagar todas" clears the list.
 */
function NotificationsSection() {
  useEffect(() => {
    const seen = notifications.value.map((n) => n.id);
    void api.markAllNotificationsRead().catch(() => {});
    return () => void deleteNotifs(seen);
  }, []);
  const list = notifications.value;
  return (
    <>
      <div class="hero-actions" style={{ marginBottom: "1rem" }}>
        <Button id="nt:clear" label={t("social.deleteAll")} icon={CheckCheck} disabled={list.length === 0} onConfirm={() => void deleteNotifs(list.map((n) => n.id))} />
      </div>
      <p class="t-caption" style={{ marginBottom: "0.75rem" }}>{t("social.notifsAutoClear")}</p>
      <div class="list">
        {list.length === 0 && <p class="t-body">{t("common.nothingAroundHere")}</p>}
        {list.map((n) => (
          <NotifRow key={n.id} n={n} />
        ))}
      </div>
    </>
  );
}

function NotifRow({ n }: { n: (typeof notifications.value)[number] }) {
  return (
    <Row
      id={`nt:${n.id}`}
      group="notifs"
      hint={t("social.deleteHint")}
      onConfirm={() => void deleteNotifs([n.id])}
      class={n.read ? "" : "unread"}
      thumb={
        <span class="list-thumb round">
          <Bell strokeWidth={iconStroke()} />
        </span>
      }
      title={localizeBackendText(n.title)}
      sub={localizeBackendText(n.body)}
      end={<span class="t-caption t-num">{time(n.timestamp)}</span>}
    />
  );
}

function PlatformGamesSection() {
  const [busy, setBusy] = useState(false);
  const { report, refresh, busy: loading } = usePlayer();
  const top = useMemo(() => recentLines(games.value, report?.voice?.library?.items || []).slice(0, 6), [games.value, report]);
  const sync = async () => {
    setBusy(true);
    const r = await syncPlatformStats(true);
    refresh();
    setBusy(false);
    pushToast(
      r.error
        ? { kind: "error", title: t("social.syncFailed"), body: localizeError(r.error) }
        : { kind: "info", title: t("social.platformsSynced"), body: t("social.platformsSyncedBody", { count: r.matched, providers: r.providers.map((p) => platformDisplayName(p)).join(", ") }) },
    );
  };
  return (
    <FormSection title={t("home.recentGames")} desc={t("social.recentGamesDesc")}>
      {!top.length && <p class="t-caption">{loading ? t("common.loading") : t("playerHub.noDatedGames")}</p>}
      {top.map(g => (
        <ActionRow key={g.key} id={"pf:top:" + g.key} icon={Gamepad2}
          label={g.name} desc={recentInfo(g)} value={recentTime(g)}
          onConfirm={() => g.local
            ? pushScreen("game", { gameId:g.local.id }, { single:false })
            : pushScreen("achievements", { owner:report?.voice?.player.id, voiceKey:g.key }, { single:false })} />
      ))}
      {profile.value.connectedFriendoVoice && <ActionRow id="pf:sync" icon={RefreshCw} label={busy ? t("social.syncing") : t("social.syncVoicePlatforms")} hint={t("social.syncHint")} disabled={busy || loading} onConfirm={() => void sync()} />}
    </FormSection>
  );
}

export function ProfileScreen({ entry }: ScreenProps) {
  const [section, setSection] = useState<string>((entry.params.section as string) ?? "perfil");
  const [chirpers, setChirpers] = useState<ChirperMascot[]>([]);
  const p = profile.value;
  const unread = notifications.value.filter((n) => !n.read).length;

  useEffect(() => {
    // One list of Chirpers: the backend's catalog (the browser preview uses its mirror).
    void api.listChirpers().then(setChirpers);
  }, []);
  useHints([{ action: "back", label: t("common.back") }]);

  const save = async (patch: Partial<{ status: string; presence: PresenceMode }>) => {
    try {
      const updated = await api.updateProfileStatus(patch.status ?? p.customStatus, patch.presence ?? p.presence, settings.peek().profileChirperId);
      profile.value = updated;
      settings.value = { ...settings.peek(), profileCustomStatus:updated.customStatus, presenceMode:updated.presence };
    } catch (e) {
      pushToast({ kind: "error", title: t("common.couldNotSave"), body: localizeError(e) });
    }
  };

  return (
    <SplitPage
      kicker={t("nav.voice")}
      title={t("social.you")}
      nav={[
        { id: "perfil", label: t("nav.profile"), icon: UserRound },
        { id: "notificacoes", label: t("nav.notifications"), icon: Bell, badge: unread || undefined },
      ]}
      active={section}
      onSelect={setSection}
    >
      {section === "perfil" && (
        <>
          <section class="profile-card glass">
            <Avatar url={p.avatarUrl} name={p.displayName} presence={p.presence} big />
            <div>
              <div class="t-section">{p.displayName}</div>
              <div class="t-caption">@{p.username}</div>
              <div class="t-body">{p.customStatus || t("social.noStatus")}</div>
            </div>
            <div class="stat-row">
              <span class="stat">
                <span class="stat-num t-num">{p.gamesCount}</span>{t("social.statGames")}
              </span>
              <span class="stat">
                <span class="stat-num t-num">{p.achievementsCount}</span>{t("social.statAchievements")}
              </span>
              <span class="stat">
                <span class="stat-num t-num">{p.friendsCount}</span>{t("social.statFriends")}
              </span>
            </div>
          </section>
          <FormSection title={t("social.statusSection")}>
            <ActionRow id="pf:trophies" icon={Trophy} label={t("social.trophiesGamesActivity")} onConfirm={() => pushScreen("achievements")} />
            <ActionRow id="pf:history" icon={Clock3} label={t("playerHub.mySessionsOnPc")} onConfirm={() => pushScreen("session-history", {}, { single: false })} />
            <TextRow id="pf:status" label={t("social.customStatus")} value={p.customStatus} placeholder={t("social.customStatusPlaceholder")} onChange={(v) => void save({ status: v.trim() })} />
            <PickerRow id="pf:presence" label={t("social.presence")} value={p.presence} options={presenceOptions()} onChange={(v) => void save({ presence: v })} />
            {!p.connectedFriendoVoice && <ActionRow id="pf:login" icon={LogIn} label={t("home.signInFriendoVoice")} onConfirm={() => pushScreen("settings", { section: "contas" })} />}
          </FormSection>
          <PlatformGamesSection />
          <FormSection title={t("social.chirperSection")} desc={t("social.chirperDesc")}>
            {(!settings.value.notificationSoundEnabled || !settings.value.notificationsEnabled || settings.value.doNotDisturb || !settings.value.sfxVolume) &&
              <p class="t-caption">{t("social.alertsMutedNote")}</p>}
            <div class="chirper-grid">
              {chirpers.map((c) => (
                <ChirperCard key={c.id} c={c} active={c.id === settings.value.profileChirperId} onPick={() => {
                  if (c.id === settings.peek().profileChirperId) return;
                  void updateSettingsPatch({ profileChirperId:c.id }).then(saved => {
                    if (saved.profileChirperId === c.id && settings.peek().profileChirperId === c.id)
                      profile.value = { ...profile.peek(), chirperId:c.id };
                  });
                }} />
              ))}
            </div>
          </FormSection>
        </>
      )}
      {section === "notificacoes" && <NotificationsSection />}
    </SplitPage>
  );
}

