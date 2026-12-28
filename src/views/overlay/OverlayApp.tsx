import { signal } from "@preact/signals";
import { useEffect, useLayoutEffect, useState } from "preact/hooks";
import { AppWindow, Camera, ChevronLeft, CircleDot, CircleStop, Clapperboard, Gamepad2, HeadphoneOff, Headphones, Home, Lock, MessageCircle, Mic, MicOff, Pause, Play, PhoneOff, Power, Radio, RefreshCw, SkipBack, SkipForward, Trophy, Users, Video, Volume2, VolumeX, Monitor, PenLine } from "lucide-preact";
import type { AchievementRecord, ActiveGameSession, DashNotification, DirectMessage, FriendEntry, GuildChannel, GuildSummary, ShellSettings, SocialProfile, VoiceCallState, VoiceMember } from "../../types";
import type { ScreenProps } from "../../shell/Outlet";
import { Outlet, type ScreenRegistry } from "../../shell/Outlet";
import * as api from "../../api/tauri";
import { applyLanguageSetting, localizeBackendText, setSystemLocale } from "../../i18n";
import { soundEngine } from "../../audio/soundEngine";
import { dispatchAction, useScreenActions } from "../../nav/dispatch";
import { focusById, onFocusMoved, setPointerModeProbe } from "../../nav/focus";
import { installInput, inputSource } from "../../nav/input";
import { initRouter } from "../../nav/router";
import { achievements, padBindings, resolvedTheme, settings, smtc } from "../../state/appStore";
import { applyTheme } from "../../theme/manifest";
import { Button, iconStroke, MenuRow } from "../../ui/controls";
import { Glyph } from "../../ui/Glyph";
import { SliderRow, ToggleRow } from "../../ui/form";
import { HintBar } from "../../ui/HintBar";
import { useHints } from "../../ui/hints";
import { Toasts } from "../../ui/Toasts";
import { pushToast } from "../../ui/toast";
import { askConfirm, ConfirmDialog } from "../system/ConfirmDialog";
import { KeyboardScreen } from "../system/KeyboardScreen";
import { askText } from "../../ui/keyboard";
import { startControllerBattery } from "../../input/battery";
import { PadBattery } from "../../ui/PadBattery";

// ============================================================================
// In-game overlay (its own transparent window, opened by the Guide button
// while a game runs). Everything here acts for real: Windows volume, the
// Friendo Voice room, the music playing on the PC, screenshot, end the game.
// ============================================================================

const session = signal<ActiveGameSession | null>(null);
const call = signal<VoiceCallState>({ connected: false, muted: false, deafened: false, participants: [] });
const volume = signal<api.SystemVolume | null>(null);
const now = signal(Date.now());
const friendsHud = signal<FriendEntry[]>([]);
const profileHud = signal<Partial<SocialProfile>>({});
let volSeq = 0;
/**
 * Is this window on screen? Controller events reach every window, and the
 * hidden overlay used to act on them: navigating the launcher moved its focus
 * and could change the Windows volume or mute it.
 */
const shown = signal(!api.isTauriRuntime());

async function syncShown(): Promise<void> {
  if (!api.isTauriRuntime()) return;
  try {
    const { getCurrentWindow } = await import("@tauri-apps/api/window");
    shown.value = await getCurrentWindow().isVisible();
  } catch {
    // Keep the last known state.
  }
}

async function refresh(): Promise<void> {
  const [osLocale, s, sess, social, vol, med, rep, st] = await Promise.all([
    api.getSystemLocale().catch(() => ""),
    api.getSettings(),
    api.getActiveSession(),
    api.getSocialState(),
    api.getSystemVolume().catch(() => null),
    api.getSmtcState(),
    api.nvidiaStatus().catch(() => null),
    api.getGameStream().catch(() => null),
  ]);
  if (osLocale) setSystemLocale(osLocale);
  applyLanguageSetting(s.language, osLocale || undefined);
  settings.value = s;
  session.value = sess;
  call.value = social.voiceCall;
  friendsHud.value = social.friends;
  profileHud.value = social.profile;
  volume.value = vol;
  smtc.value = med;
  if (rep) nvidia.value = rep;
  if (st) stream.value = st;
}

const pauseStatus = signal<"paused" | "failed" | null>(null);
let closing: Promise<boolean> | null = null;

function close(): Promise<boolean> {
  if (!closing) closing = api.toggleQuickOverlay().finally(() => { closing = null; });
  return closing;
}

function clock(ms: number): string {
  const min = Math.floor(ms / 60000);
  return min < 60 ? `${min} min` : `${Math.floor(min / 60)}h ${String(min % 60).padStart(2, "0")}`;
}

// ----------------------------------------------------------------------------
// The HUD is a guide on the left (like the Xbox Series guide): tabs across the
// top (LB / RB), one vertical list per tab, the game visible on the right.
// ----------------------------------------------------------------------------

export type HudTab = "inicio" | "voz" | "mensagens" | "capturar" | "transmitir" | "conquistas" | "som";

export const HUD_TABS: Array<{ id: HudTab; label: string; icon: typeof Volume2 }> = [
  { id: "inicio", label: "Início", icon: Home },
  { id: "voz", label: "Friendo Voice", icon: Headphones },
  { id: "mensagens", label: "Mensagens", icon: MessageCircle },
  { id: "capturar", label: "Capturar", icon: Camera },
  { id: "transmitir", label: "Transmitir", icon: Radio },
  { id: "conquistas", label: "Conquistas", icon: Trophy },
  { id: "som", label: "Som", icon: Volume2 },
];

export const hudTab = signal<HudTab>("inicio");

/** LB / RB move between tabs (wrapping), like the Xbox guide. */
export function nextHudTab(current: HudTab, dir: 1 | -1): HudTab {
  const i = HUD_TABS.findIndex((t) => t.id === current);
  return HUD_TABS[(i + dir + HUD_TABS.length) % HUD_TABS.length].id;
}

const stream = signal<api.GameStreamState>({ live: false, status: "idle", audio: false });
/** What the next stream sends: only the game window, or the whole screen. */
const streamWhole = signal(false);
const streamAudio = signal(true);
const recentMessages = signal<DirectMessage[]>([]);
/** Friendo Voice servers, the voice rooms of each one, and who is in each room. */
const guildsHud = signal<GuildSummary[]>([]);
const guildVoiceRooms = signal<Record<string, GuildChannel[]>>({});
const liveRooms = signal<Record<string, VoiceMember[]>>({});
/** Server open in the Friendo Voice tab (null = the server list). */
const vozGuild = signal<string | null>(null);
/** Conversation open in the Mensagens tab (null = the list of conversations). */
const dmOpen = signal<FriendEntry | null>(null);
const dmThread = signal<DirectMessage[]>([]);
const nvidia = signal<api.NvidiaStatus | null>(null);
const gameVolume = signal<api.SystemVolume | null>(null);
let gameVolSeq = 0;
const replayBusy = signal(false);
const QUICK_REPLIES = ["Já vou!", "Tô jogando, já falo", "GG!"];

async function loadRooms(): Promise<void> {
  try {
    const [live, guilds] = await Promise.all([api.getVoiceRooms(), api.listGuilds()]);
    liveRooms.value = live;
    guildsHud.value = guilds;
    const lists = await Promise.all(guilds.map((g) => api.listGuildChannels(g.id).catch(() => [] as GuildChannel[])));
    const out: Record<string, GuildChannel[]> = {};
    guilds.forEach((g, i) => (out[g.id] = lists[i].filter((c) => c.kind === "voice")));
    guildVoiceRooms.value = out;
  } catch {
    guildsHud.value = [];
  }
}

/** Who is in a room: the live list, else what the channel list brought. */
export function roomPeople(room: Pick<GuildChannel, "id" | "members">, live: Record<string, VoiceMember[]>): VoiceMember[] {
  return live[room.id] ?? room.members ?? [];
}

/** How many people are in a server's voice rooms. */
export function guildPeople(rooms: GuildChannel[] | undefined, live: Record<string, VoiceMember[]>): number {
  return (rooms ?? []).reduce((n, r) => n + roomPeople(r, live).length, 0);
}

/** Conversations for the HUD: the ones with new messages first, then online friends, then the rest. */
export function dmConversations(friends: FriendEntry[], recent: DirectMessage[]): FriendEntry[] {
  const lastAt = new Map<string, number>();
  for (const m of recent) lastAt.set(m.channelId, Math.max(lastAt.get(m.channelId) ?? 0, m.timestamp));
  const online = (f: FriendEntry) => (f.presence !== "offline" && f.presence !== "invisible" ? 1 : 0);
  return friends
    .filter((f) => f.channelId)
    .sort(
      (a, b) =>
        (lastAt.get(b.channelId!) ?? 0) - (lastAt.get(a.channelId!) ?? 0) ||
        online(b) - online(a) ||
        a.displayName.localeCompare(b.displayName, "pt-BR"),
    );
}

const cleanText = (t: string) => t.replace(/\[FRIENDO_NETPLAY:[^\]]*\]/g, "").trim();

export function socialMessageToastBody(m: Pick<DirectMessage, "content" | "netplayRoomCode">): string | null {
  // The native dash-notification already sends a redacted toast for an invite.
  // Don't preview the separate social-message, which can carry the room address.
  if (m.netplayRoomCode || m.content.includes("[FRIENDO_NETPLAY:ROOM=")) return null;
  return cleanText(m.content) || "Enviou um desenho";
}

function GuideRow(p: { id: string; icon?: typeof Volume2; avatar?: { src?: string | null }; label: string; value?: string; autoFocus?: boolean; disabled?: boolean; danger?: boolean; hint?: string; onConfirm: () => void }) {
  return <MenuRow id={p.id} icon={p.icon} avatar={p.avatar} label={p.label} value={p.value} autoFocus={p.autoFocus} disabled={p.disabled} danger={p.danger} hint={p.hint} onConfirm={p.onConfirm} />;
}

async function shoot(sess: ActiveGameSession | null): Promise<void> {
  await close();
  // Rust waits for the DWM frame after HUD hide (no hidden-WebView2 setTimeout throttling).
  api
    .captureScreenshot(sess?.gameId)
    .then((item) => {
      if (!api.isTauriRuntime()) {
        soundEngine.playConfirm();
        pushToast({
          id: "capture-toast:photo",
          kind: "info",
          title: "Captura salva",
          body: item.folderLabel,
        });
      }
    })
    .catch((e) => {
      if (!api.isTauriRuntime()) {
        pushToast({ id: "capture-toast:photo", kind: "error", title: "Captura falhou", body: String(e) });
      }
    });
}

/** Compact provider badge shown on HUD replay/record rows (NVIDIA, AMD, Game Bar). */
export function replayProviderBadge(st: api.NvidiaStatus | null): string {
  if (!st) return "Gravador";
  switch (st.provider) {
    case "nvidia":
      return "NVIDIA";
    case "amd":
      return "AMD Adrenalin";
    case "gamebar":
      return "Game Bar";
    case "none":
      return "indisponível";
    default:
      return st.running || st.mcp ? "NVIDIA" : "indisponível";
  }
}

/** Guidance caption shown below the capture buttons in the HUD Capturar tab. */
export function replayTabNote(st: api.NvidiaStatus | null): string {
  if (!st) {
    return "Tudo vai para Imagens › Friendo Screenshots, numa pasta com o nome do jogo.";
  }
  if (!st.running && !st.mcp) {
    return "Nenhum gravador ativo. Abra o AMD Adrenalin, o NVIDIA App ou ative a Xbox Game Bar em Configurações › Jogos › Capturas.";
  }
  if (st.provider === "amd") {
    const save = st.saveShortcut ?? "Ctrl+Shift+S";
    const rec = st.recordShortcut ?? "Ctrl+Shift+R";
    return `Usando AMD Adrenalin (${save} salva replay · ${rec} grava). Ative a Repetição Instantânea em Alt+R › Gravar e Transmitir.`;
  }
  if (st.provider === "gamebar") {
    return st.instantReplayOn === false
      ? "Usando Xbox Game Bar. Para salvar os últimos minutos, ative \"Gravar o que aconteceu\" em Configurações › Jogos › Capturas."
      : "Usando Xbox Game Bar (Win+Alt+G salva replay · Win+Alt+R grava). Os clipes entram automaticamente na Galeria.";
  }
  return "Usando NVIDIA App. Tudo vai para Imagens › Friendo Screenshots, numa pasta com o nome do jogo.";
}

async function replay(action: "save" | "toggle" | "record", sess: ActiveGameSession | null): Promise<void> {
  if (replayBusy.value) return;
  replayBusy.value = true;
  try {
    if (action === "save" || action === "record") {
      await close();
      // Give Windows a brief moment to return foreground focus to the game window
      // (essential for Xbox Game Bar Win+Alt+G/R and prevents Ctrl+Shift+R hitting WebView2).
      await new Promise((resolve) => window.setTimeout(resolve, 160));
    }
    const r = await api.nvidiaReplay(action, sess?.gameId);
    nvidia.value = {
      ...(nvidia.value ?? { mcp: false, recording: null }),
      provider: r.provider ?? nvidia.value?.provider,
      providerLabel: r.providerLabel ?? nvidia.value?.providerLabel,
      running: r.running,
      instantReplayOn: r.instantReplayOn,
      recording: r.recording ?? nvidia.value?.recording ?? null,
      notificationsEnabled: r.notificationsEnabled ?? nvidia.value?.notificationsEnabled ?? null,
      supportsToggle: r.supportsToggle ?? nvidia.value?.supportsToggle,
      supportsRecord: r.supportsRecord ?? nvidia.value?.supportsRecord,
    };
    const providerName = r.providerLabel || replayProviderBadge(nvidia.value);
    if (action === "save" || action === "record") {
      // Backend emits a single toast over the game (or stays silent when the provider notifies).
      if (!api.isTauriRuntime()) {
        if (!r.running) {
          pushToast({
            id: "capture-toast:clip",
            kind: "error",
            title: "Gravador indisponível",
            body: r.message ?? "Abra o AMD Adrenalin, o NVIDIA App ou ative a Xbox Game Bar.",
          });
        } else if (r.message) {
          pushToast({
            id: "capture-toast:clip",
            kind: "error",
            title: action === "record" ? "Gravação de vídeo" : "Repetição instantânea",
            body: r.message,
          });
        } else if (action === "record" && r.friendoShouldNotify !== false) {
          soundEngine.playConfirm();
          pushToast({
            id: "capture-toast:clip",
            kind: "info",
            title: r.recording === true ? "Gravação iniciada" : r.recording === false ? "Gravação parada" : "Gravação alternada",
            body: providerName,
          });
        } else if (r.item && r.friendoShouldNotify !== false) {
          soundEngine.playConfirm();
          pushToast({ id: "capture-toast:clip", kind: "info", title: "Clipe salvo", body: r.item.folderLabel });
        }
      }
      return;
    }
    if (!r.running) {
      pushToast({
        kind: "error",
        title: "Gravador indisponível",
        body: r.message ?? "Abra o AMD Adrenalin, o NVIDIA App ou ative a Xbox Game Bar.",
      });
    } else if (r.message) {
      pushToast({ kind: "error", title: "Repetição instantânea", body: r.message });
    } else {
      pushToast({ kind: "info", title: r.instantReplayOn === false ? "Repetição desligada" : "Repetição ligada", body: providerName });
    }
  } catch (e) {
    if (action === "toggle" || !api.isTauriRuntime()) {
      pushToast({ kind: "error", title: action === "record" ? "Gravação falhou" : "Repetição falhou", body: String(e) });
    }
  } finally {
    replayBusy.value = false;
  }
}

function endGame(sess: ActiveGameSession | null): void {
  askConfirm({
    title: `Encerrar ${sess?.gameTitle ?? "o jogo"}?`,
    body: "O jogo será fechado. Salve antes, se ele não salva sozinho.",
    confirmLabel: "Encerrar",
    onConfirm: async () => {
      try {
        await close();
        await api.endGame();
      } catch (e) {
        pushToast({ kind: "error", title: "Não foi possível encerrar o jogo", body: String(e) });
      }
    },
  });
}

function TabInicio({ sess, elapsed }: { sess: ActiveGameSession | null; elapsed: number }) {
  const media = smtc.value;
  return (
    <>
      <div class="guide-hero">
        <span class="t-label">{pauseStatus.value === "paused" ? "Jogo pausado" : "Jogando agora"}</span>
        {pauseStatus.value === "failed" && (
          <span class="t-caption" role="status">Não foi possível pausar. O jogo ainda pode receber comandos.</span>
        )}
        <h2 class="t-title">{sess?.gameTitle ?? "Nenhum jogo aberto"}</h2>
        {sess && (
          <span class="t-caption t-num">
            Há {clock(elapsed)} · {sess.achievementsNow - sess.achievementsAtStart} conquistas nesta sessão
          </span>
        )}
      </div>
      <GuideRow id="ov:back" icon={Gamepad2} label="Voltar ao jogo" autoFocus onConfirm={close} />
      <GuideRow id="ov:shot" icon={Camera} label="Capturar tela" disabled={!sess} onConfirm={() => shoot(sess)} />
      <GuideRow
        id="ov:replay"
        icon={Clapperboard}
        label="Salvar últimos minutos"
        value={nvidia.value?.instantReplayOn === false ? "repetição desligada" : replayProviderBadge(nvidia.value)}
        disabled={!sess || replayBusy.value || nvidia.value?.instantReplayOn === false || (nvidia.value !== null && !nvidia.value.running && !nvidia.value.mcp)}
        onConfirm={() => void replay("save", sess)}
      />
      {media.available && (
        <GuideRow
          id="ov:play"
          icon={media.playing ? Pause : Play}
          label={media.title ?? "Música"}
          value={media.playing ? "Pausar" : "Tocar"}
          onConfirm={async () => (smtc.value = await api.smtcCommand("play_pause"))}
        />
      )}
      <GuideRow id="ov:end" icon={Power} label="Encerrar jogo" danger disabled={!sess} onConfirm={() => endGame(sess)} />
    </>
  );
}

function joinRoom(r: GuildChannel, guildName: string): void {
  // The main window owns the voice audio: it joins, the HUD only asks.
  void api.emitEvent("hud-join-room", { id: r.id, name: r.name, guildId: r.guildId });
  pushToast({ kind: "social", title: "Entrando na sala", body: `${r.name} · ${guildName}` });
}

function TabVoz() {
  const vc = call.value;
  const online = friendsHud.value.filter((f) => f.presence !== "offline" && f.presence !== "invisible");
  const live = liveRooms.value;
  const gid = vozGuild.value;
  const guild = gid ? guildsHud.value.find((g) => g.id === gid) : undefined;
  const voiceRooms = gid ? guildVoiceRooms.value[gid] ?? [] : [];
  return (
    <>
      <div class="t-label guide-sub">Sala de voz</div>
      {vc.connected ? (
        <>
          <div class="guide-room">
            <div class="t-title">{vc.channelName ?? "Sala de voz"}</div>
            <ul class="guide-people">
              {vc.participants.map((p) => (
                <li key={p.id} data-speaking={p.speaking ? "" : undefined}>
                  {p.muted ? <MicOff /> : <Mic />} {p.name}
                </li>
              ))}
            </ul>
          </div>
          <GuideRow id="ov:vmute" icon={vc.muted ? MicOff : Mic} label={vc.muted ? "Ligar microfone" : "Mutar microfone"} autoFocus={!guild} onConfirm={async () => (call.value = await api.toggleVoiceMute())} />
          <GuideRow id="ov:vdeaf" icon={vc.deafened ? HeadphoneOff : Headphones} label={vc.deafened ? "Voltar a ouvir" : "Ensurdecer"} onConfirm={async () => (call.value = await api.toggleVoiceDeafen())} />
          <GuideRow id="ov:vleave" icon={PhoneOff} label="Sair da sala" danger onConfirm={async () => (call.value = await api.leaveVoiceChannel())} />
        </>
      ) : (
        <p class="t-caption guide-note">Você não está numa sala. Escolha um servidor e depois a sala.</p>
      )}

      {!guild ? (
        <>
          <div class="t-label guide-sub">{vc.connected ? "Trocar de sala · servidores" : "Servidores"}</div>
          {guildsHud.value.length === 0 && <p class="t-caption guide-note">Carregando servidores…</p>}
          {guildsHud.value.map((g, i) => {
            const n = guildPeople(guildVoiceRooms.value[g.id], live);
            return (
              <GuideRow
                key={g.id}
                id={`ov:guild:${g.id}`}
                avatar={{ src: g.iconUrl }}
                label={g.name}
                value={n ? `${n} em voz` : undefined}
                autoFocus={!vc.connected && i === 0}
                hint="Abrir"
                onConfirm={() => {
                  vozGuild.value = g.id;
                  soundEngine.playCategory();
                }}
              />
            );
          })}
        </>
      ) : (
        <>
          <GuideRow id="ov:guild-back" avatar={{ src: guild.iconUrl }} label={guild.name} value="Servidores" hint="Voltar" onConfirm={() => (vozGuild.value = null)} />
          <div class="t-label guide-sub">Salas de voz</div>
          {voiceRooms.length === 0 && <p class="t-caption guide-note">Este servidor não tem salas de voz.</p>}
          {voiceRooms.map((r, i) => {
            const people = roomPeople(r, live);
            const here = vc.connected && vc.roomName === r.id;
            return (
              <div key={r.id} class="guide-roomrow">
                <GuideRow
                  id={`ov:room:${r.id}`}
                  icon={Users}
                  label={r.name}
                  value={here ? "Você está aqui" : people.length ? `${people.length} na sala` : "vazia"}
                  autoFocus={i === 0}
                  disabled={here}
                  hint="Entrar"
                  onConfirm={() => joinRoom(r, guild.name)}
                />
                {people.length > 0 && (
                  <ul class="guide-people guide-people-sm">
                    {people.map((p) => (
                      <li key={p.userId}>
                        {p.muted ? <MicOff /> : <Mic />} {p.name}
                      </li>
                    ))}
                  </ul>
                )}
              </div>
            );
          })}
        </>
      )}

      {online.length > 0 && <div class="t-label guide-sub">Amigos online · {online.length}</div>}
      <ul class="guide-friends">
        {online.slice(0, 6).map((f) => (
          <li key={f.id}>
            <span class="guide-dot" data-presence={f.presence} />
            <span>{f.displayName}</span>
            <span class="t-caption">{f.playingGameTitle ? `Jogando ${f.playingGameTitle}` : f.activityText ?? ""}</span>
          </li>
        ))}
      </ul>
    </>
  );
}

async function openDm(f: FriendEntry): Promise<void> {
  dmOpen.value = f;
  dmThread.value = [];
  soundEngine.playCategory();
  try {
    const list = await api.getMessages(f.channelId!);
    if (dmOpen.value?.id === f.id) dmThread.value = list.slice(-8);
  } catch {
    dmThread.value = [];
  }
}

async function sendDm(f: FriendEntry, text: string): Promise<void> {
  const body = text.trim();
  if (!body) return;
  try {
    const m = await api.sendMessage(f.channelId!, body);
    soundEngine.playChatSend();
    if (dmOpen.value?.id === f.id) dmThread.value = [...dmThread.value.filter((x) => x.id !== m.id), m].slice(-8);
    recentMessages.value = recentMessages.value.filter((x) => x.channelId !== f.channelId);
  } catch (e) {
    pushToast({ kind: "error", title: "Mensagem não enviada", body: String(e) });
  }
}

function TabMensagens() {
  const f = dmOpen.value;
  const me = profileHud.value.userId;
  if (f) {
    return (
      <>
        <GuideRow id="ov:dm-back" icon={ChevronLeft} label={f.displayName} value="Conversas" hint="Voltar" onConfirm={() => (dmOpen.value = null)} />
        <div class="guide-thread">
          {dmThread.value.length === 0 && <p class="t-caption guide-note">Nenhuma mensagem ainda.</p>}
          {dmThread.value.map((m) => (
            <div key={m.id} class="guide-bubble" data-mine={m.authorId === me ? "" : undefined}>
              <span class="t-caption">{m.authorId === me ? "Você" : m.authorName}</span>
              <span>{cleanText(m.content) || (m.sketchDataUrl ? "Enviou um desenho" : m.netplayGameTitle ? `Convite: ${m.netplayGameTitle}` : "")}</span>
            </div>
          ))}
        </div>
        <GuideRow
          id="ov:dm-write"
          icon={PenLine}
          label="Escrever mensagem"
          autoFocus
          hint="Escrever"
          onConfirm={async () => {
            const text = await askText({ title: `Mensagem para ${f.displayName}`, submitLabel: "Enviar", maxLength: 2000 });
            if (text) await sendDm(f, text);
          }}
        />
        <div class="guide-quick">
          {QUICK_REPLIES.map((q, i) => (
            <Button key={q} id={`ov:dmq:${i}`} group="ov-dm-quick" label={q} onConfirm={() => void sendDm(f, q)} />
          ))}
        </div>
      </>
    );
  }
  const convs = dmConversations(friendsHud.value, recentMessages.value);
  const unreadBy = new Map(recentMessages.value.map((m) => [m.channelId, m]));
  return (
    <>
      {convs.length === 0 && <p class="t-caption guide-note">Nenhuma conversa. Faça amigos no Friendo Voice para conversar daqui.</p>}
      {convs.slice(0, 10).map((c, i) => {
        const last = unreadBy.get(c.channelId!);
        return (
          <GuideRow
            key={c.id}
            id={`ov:dm:${c.id}`}
            icon={MessageCircle}
            label={c.displayName}
            value={last ? cleanText(last.content).slice(0, 28) || "Nova mensagem" : c.playingGameTitle ? `Jogando ${c.playingGameTitle}` : c.presence === "offline" ? "offline" : "online"}
            autoFocus={i === 0}
            hint="Abrir"
            onConfirm={() => void openDm(c)}
          />
        );
      })}
    </>
  );
}

function TabCapturar({ sess }: { sess: ActiveGameSession | null }) {
  const nv = nvidia.value;
  const on = nv?.instantReplayOn;
  const rec = nv?.recording;
  const available = !nv || nv.running || nv.mcp;
  const canToggle = nv ? nv.supportsToggle !== false : true;
  const canRecord = nv ? nv.supportsRecord !== false && available : true;
  const badge = replayProviderBadge(nv);
  return (
    <>
      <GuideRow id="ov:cap-shot" icon={Camera} label="Capturar tela" autoFocus disabled={!sess} onConfirm={() => shoot(sess)} />
      <GuideRow
        id="ov:cap-save"
        icon={Clapperboard}
        label="Salvar últimos minutos"
        value={on === false ? "repetição desligada" : badge}
        disabled={replayBusy.value || on === false || !available}
        onConfirm={() => void replay("save", sess)}
      />
      <GuideRow
        id="ov:cap-record"
        icon={rec === true ? CircleStop : Video}
        label={rec === true ? "Parar gravação" : rec === false ? "Gravar vídeo" : "Iniciar / parar gravação"}
        value={rec === true ? "Gravando" : nv?.recordShortcut ?? badge}
        disabled={replayBusy.value || !canRecord}
        danger={rec === true}
        onConfirm={() => void replay("record", sess)}
      />
      {canToggle && (
        <GuideRow
          id="ov:cap-toggle"
          icon={CircleDot}
          label={on === true ? "Desligar repetição instantânea" : on === false ? "Ligar repetição instantânea" : "Ligar ou desligar a repetição"}
          value={on === true ? "Ligada" : on === false ? "Desligada" : undefined}
          disabled={replayBusy.value || !available}
          onConfirm={() => void replay("toggle", sess)}
        />
      )}
      <p class="t-caption guide-note">{replayTabNote(nv)}</p>
    </>
  );
}

/** Canonical lifecycle phase for a stream state (handles legacy states without `status`). */
export function streamPhase(st: api.GameStreamState): api.GameStreamPhase {
  if (st.status) return st.status;
  if (st.starting) return "connecting";
  if (st.live) return "live";
  if (st.error) return "error";
  return "idle";
}

/** Human-readable status badge for the HUD Transmitir tab. */
export function streamStatusLabel(st: api.GameStreamState): string {
  switch (streamPhase(st)) {
    case "connecting":
      return "Conectando…";
    case "live":
      return st.firstFrameSent ? "Ao vivo" : "Conectando · aguardando 1º quadro";
    case "reconnecting":
      return "Reconectando…";
    case "error":
      return "Erro na transmissão";
    case "idle":
    default:
      return "Aguardando";
  }
}

function formatStreamBitrate(kbps: number, configured: boolean): string {
  const suffix = configured ? " config." : "";
  if (kbps >= 1000) {
    const mbps = Number((kbps / 1000).toFixed(1));
    return `${mbps} Mbps${suffix}`;
  }
  return `${Math.round(kbps)} kbps${suffix}`;
}

/** Concise telemetry line (resolution, FPS, bitrate, encoder and first-frame confirmation). */
export function streamTelemetrySummary(st: api.GameStreamState): string {
  const parts: string[] = [];
  if (st.width && st.height) {
    parts.push(`${st.width}×${st.height}`);
  } else if (st.sourceResolution) {
    parts.push(st.sourceResolution.replace(/x/i, "×"));
  }
  if (st.fps != null && st.fps > 0) {
    parts.push(`${st.fps} FPS`);
  } else if (st.configuredFps != null && st.configuredFps > 0) {
    parts.push(`${st.configuredFps} FPS config.`);
  }
  if (st.bitrateKbps != null && st.bitrateKbps > 0) {
    parts.push(formatStreamBitrate(st.bitrateKbps, false));
  } else if (st.configuredBitrateKbps != null && st.configuredBitrateKbps > 0) {
    parts.push(formatStreamBitrate(st.configuredBitrateKbps, true));
  }
  if (st.encoder) {
    parts.push(st.encoder.replace(/^h264_/i, "").toUpperCase());
  }
  const phase = streamPhase(st);
  if (st.firstFrameSent) {
    parts.push("1º quadro enviado");
  } else if (phase === "live" || phase === "connecting" || phase === "reconnecting") {
    parts.push("aguardando 1º quadro");
  }
  return parts.join(" · ");
}

async function startStream(channelId: string, channelName: string): Promise<void> {
  const audio = streamAudio.value;
  try {
    stream.value = await api.startGameStream({ channelId, channelName, audio, wholeScreen: streamWhole.value });
    if (stream.value.error) {
      pushToast({ kind: "error", title: "Transmissão não começou", body: stream.value.error });
      return;
    }
    soundEngine.playConfirm();
    if (audio && !stream.value.audio) {
      pushToast({ kind: "info", title: "Transmitindo sem som", body: "O som precisa do app do Friendo Voice instalado neste PC." });
    }
  } catch (e) {
    const msg = String(e);
    stream.value = {
      live: false,
      status: "error",
      starting: false,
      channelId,
      channelName,
      audio,
      wholeScreen: streamWhole.value,
      error: msg,
    };
    pushToast({ kind: "error", title: "Transmissão não começou", body: msg });
  }
}

function TabTransmitir() {
  const vc = call.value;
  const st = stream.value;
  const phase = streamPhase(st);
  const active = phase === "connecting" || phase === "live" || phase === "reconnecting";
  const statusLabel = streamStatusLabel(st);
  const telemetry = streamTelemetrySummary(st);
  const sourceDetail = [
    st.source || (st.wholeScreen ? "Tela inteira" : null),
    st.audio ? (st.wholeScreen ? "com som do PC (sem vozes)" : "com som do jogo") : "sem som",
  ].filter(Boolean).join(" · ");
  const reconnectLabel = (st.reconnectCount ?? 0) > 0
    ? (st.reconnectCount === 1 ? "1 reconexão" : `${st.reconnectCount} reconexões`)
    : null;

  if (active) {
    const isConfirmedLive = phase === "live" && Boolean(st.firstFrameSent);
    const badgeClass = isConfirmedLive ? "t-label guide-live" : "t-label guide-wait";
    return (
      <>
        <div class="guide-hero">
          <span class={badgeClass} role={phase === "reconnecting" ? "alert" : "status"} data-stream-phase={phase}>
            {statusLabel}
          </span>
          <h2 class="t-title">{st.channelName ?? "Sala de voz"}</h2>
          <span class="t-caption">{sourceDetail}</span>
          {telemetry && <span class="t-caption t-num">{telemetry}</span>}
        </div>
        {st.connectionNote && (
          <p class="t-caption guide-note" role={phase === "reconnecting" ? "alert" : "status"}>
            {st.connectionNote}
          </p>
        )}
        {st.lastWarning && st.lastWarning !== st.connectionNote && (
          <p class="t-caption guide-note" role="status">
            {[st.lastWarning, reconnectLabel].filter(Boolean).join(" · ")}
          </p>
        )}
        <GuideRow id="ov:st-stop" icon={CircleStop} label="Parar transmissão" autoFocus danger onConfirm={async () => (stream.value = await api.stopGameStream())} />
      </>
    );
  }

  if (phase === "error") {
    return (
      <>
        <div class="guide-hero" role="alert">
          <span class="t-label guide-live" data-stream-phase="error">{statusLabel}</span>
          <h2 class="t-title">{st.channelName ?? vc.channelName ?? "Transmissão interrompida"}</h2>
          <span class="t-caption">{st.error ?? "Não foi possível manter a transmissão."}</span>
          {telemetry && <span class="t-caption t-num">{telemetry}</span>}
        </div>
        {st.lastWarning && (
          <p class="t-caption guide-note" role="status">
            {[st.lastWarning, reconnectLabel].filter(Boolean).join(" · ")}
          </p>
        )}
        {vc.connected && vc.roomName ? (
          <>
            <GuideRow
              id="ov:st-retry"
              icon={RefreshCw}
              label="Tentar novamente"
              value={vc.channelName ?? "Sala atual"}
              autoFocus
              onConfirm={() => void startStream(vc.roomName!, vc.channelName ?? "Sala")}
            />
            <GuideRow
              id="ov:st-what"
              icon={streamWhole.value ? Monitor : AppWindow}
              label="O que transmitir"
              value={streamWhole.value ? "Tela inteira" : "Só o jogo"}
              hint="Trocar"
              onConfirm={() => (streamWhole.value = !streamWhole.value)}
            />
            <GuideRow
              id="ov:st-audio"
              icon={streamAudio.value ? Volume2 : VolumeX}
              label="Som"
              value={streamAudio.value ? (streamWhole.value ? "Som do PC, sem as vozes" : "Som do jogo") : "Sem som"}
              hint="Trocar"
              onConfirm={() => (streamAudio.value = !streamAudio.value)}
            />
          </>
        ) : (
          <GuideRow id="ov:st-rooms" icon={Headphones} label="Escolher servidor e sala" autoFocus onConfirm={() => (hudTab.value = "voz")} />
        )}
      </>
    );
  }

  if (vc.connected && vc.roomName) {
    return (
      <>
        <GuideRow
          id="ov:st-go"
          icon={Radio}
          label={`Transmitir em ${vc.channelName ?? "sala atual"}`}
          autoFocus
          onConfirm={() => void startStream(vc.roomName!, vc.channelName ?? "Sala")}
        />
        <GuideRow
          id="ov:st-what"
          icon={streamWhole.value ? Monitor : AppWindow}
          label="O que transmitir"
          value={streamWhole.value ? "Tela inteira" : "Só o jogo"}
          hint="Trocar"
          onConfirm={() => (streamWhole.value = !streamWhole.value)}
        />
        <GuideRow
          id="ov:st-audio"
          icon={streamAudio.value ? Volume2 : VolumeX}
          label="Som"
          value={streamAudio.value ? (streamWhole.value ? "Som do PC, sem as vozes" : "Som do jogo") : "Sem som"}
          hint="Trocar"
          onConfirm={() => (streamAudio.value = !streamAudio.value)}
        />
      </>
    );
  }

  return (
    <>
      <div class="guide-hero">
        <span class="t-label guide-wait">{statusLabel}</span>
        <h2 class="t-title">Entre numa sala de voz</h2>
        <span class="t-caption">A transmissão fica pronta assim que você entrar numa sala do Friendo Voice.</span>
      </div>
      <GuideRow id="ov:st-rooms" icon={Headphones} label="Escolher servidor e sala" autoFocus onConfirm={() => (hudTab.value = "voz")} />
    </>
  );
}

function TabConquistas({ sess }: { sess: ActiveGameSession | null }) {
  const game = sess ? achievements.value.find((a) => a.gameId === sess.gameId) : undefined;
  if (!game || game.total === 0) return <p class="t-caption guide-note">Este jogo não tem conquistas registradas.</p>;
  const unlocked = game.achievements.filter((a) => a.unlocked).sort((a, b) => (b.unlockedAt ?? 0) - (a.unlockedAt ?? 0));
  const locked = game.achievements.filter((a) => !a.unlocked);
  return (
    <>
      <div class="guide-hero">
        <div class="t-title t-num">
          {game.unlocked} de {game.total}
        </div>
        <span class="progress">
          <span style={{ width: `${Math.round((game.unlocked / game.total) * 100)}%` }} />
        </span>
      </div>
      {[...unlocked.slice(0, 3), ...locked.slice(0, 4)].map((a, i) => (
        <GuideRow key={a.id} id={`ov:ach:${a.id}`} icon={a.unlocked ? Trophy : Lock} label={a.title} value={a.unlocked ? "Desbloqueada" : a.description ?? ""} autoFocus={i === 0} hint="Ver" onConfirm={() => {}} />
      ))}
    </>
  );
}

async function setGameVol(level: number): Promise<void> {
  const mine = ++gameVolSeq;
  try {
    const v = await api.setGameVolume({ level });
    if (mine === gameVolSeq) gameVolume.value = v;
  } catch (e) {
    pushToast({ kind: "error", title: "Volume do jogo indisponível", body: String(e) });
  }
}

function TabSom({ setVol }: { setVol: (level: number) => void }) {
  const vol = volume.value;
  const gv = gameVolume.value;
  const media = smtc.value;
  return (
    <>
      <div class="t-label guide-sub">Só o jogo</div>
      {gv ? (
        <>
          <SliderRow id="ov:gvol" group="menu" label="Volume do jogo" value={Math.round(gv.level * 100)} min={0} max={100} step={5} autoFocus format={(v) => `${v}%`} onChange={(v) => void setGameVol(v / 100)} />
          <ToggleRow id="ov:gmute" group="menu" label="Jogo sem som" value={gv.muted} onChange={async (m) => (gameVolume.value = await api.setGameVolume({ muted: m }))} />
        </>
      ) : (
        <p class="t-caption guide-note">O jogo ainda não abriu som no Windows.</p>
      )}
      <div class="t-label guide-sub">Tudo no PC</div>
      {vol ? (
        <>
          <SliderRow id="ov:vol" group="menu" label="Volume do PC" value={Math.round(vol.level * 100)} min={0} max={100} step={5} autoFocus={!gv} format={(v) => `${v}%`} onChange={(v) => void setVol(v / 100)} />
          <ToggleRow id="ov:mute" group="menu" label="PC sem som" value={vol.muted} onChange={async (m) => (volume.value = await api.setSystemMute(m))} />
        </>
      ) : (
        <p class="t-caption guide-note">Volume do Windows indisponível.</p>
      )}
      {media.available ? (
        <>
          <div class="t-label guide-sub">Música · {[media.artist, media.sourceApp].filter(Boolean).join(" · ")}</div>
          <GuideRow id="ov:mprev" icon={SkipBack} label="Anterior" onConfirm={async () => (smtc.value = await api.smtcCommand("prev"))} />
          <GuideRow id="ov:mplay" icon={media.playing ? Pause : Play} label={media.title ?? "Sem título"} value={media.playing ? "Pausar" : "Tocar"} onConfirm={async () => (smtc.value = await api.smtcCommand("play_pause"))} />
          <GuideRow id="ov:mnext" icon={SkipForward} label="Próxima" onConfirm={async () => (smtc.value = await api.smtcCommand("next"))} />
        </>
      ) : (
        <p class="t-caption guide-note">Nenhuma música tocando no PC.</p>
      )}
    </>
  );
}

function OverlayMain(_: ScreenProps) {
  const sess = session.value;
  const tab = hudTab.value;
  const elapsed = sess ? now.value - sess.startedAt : 0;
  const prof = profileHud.value;

  useEffect(() => {
    if (!shown.value || tab !== "conquistas" || !sess?.gameId) return;
    let active = true;
    void api.listAllAchievements(sess.gameId).then((all) => {
      if (active) achievements.value = all;
    });
    return () => { active = false; achievements.value = []; };
  }, [shown.value, tab, sess?.gameId]);

  // Each tab starts on its first row.
  useEffect(() => {
    if (!shown.value) return;
    window.requestAnimationFrame(() => {
      const root = document.querySelector(".guide-body");
      const first = root?.querySelector<HTMLElement>("[data-autofocus]") ?? root?.querySelector<HTMLElement>("[data-focus-id]:not([data-disabled])");
      if (first?.dataset.focusId) focusById(first.dataset.focusId, { silent: true });
    });
    if (tab === "voz") void loadRooms();
    if (tab === "capturar") void api.nvidiaStatus().then((st) => (nvidia.value = st)).catch(() => {});
    if (tab === "som") void api.getGameVolume().then((v) => (gameVolume.value = v)).catch(() => (gameVolume.value = null));
    if (tab === "transmitir") void api.getGameStream().then((s) => (stream.value = s));
  }, [tab, shown.value, vozGuild.value, dmOpen.value?.id]);

  // Restore controller focus when Transmitir switches action groups (active / error / idle).
  const streamStPhase = streamPhase(stream.value);
  const streamActionGroup =
    streamStPhase === "connecting" || streamStPhase === "live" || streamStPhase === "reconnecting"
      ? "active"
      : streamStPhase;
  useEffect(() => {
    if (!shown.value || tab !== "transmitir") return;
    window.requestAnimationFrame(() => {
      const root = document.querySelector(".guide-body");
      const first = root?.querySelector<HTMLElement>("[data-autofocus]") ?? root?.querySelector<HTMLElement>("[data-focus-id]:not([data-disabled])");
      if (first?.dataset.focusId) focusById(first.dataset.focusId, { silent: true });
    });
  }, [shown.value, tab, streamActionGroup]);

  useScreenActions((a) => {
    if (a === "back") {
      // B first goes back inside the tab (server → list, conversation → list).
      if (hudTab.value === "voz" && vozGuild.value) vozGuild.value = null;
      else if (hudTab.value === "mensagens" && dmOpen.value) dmOpen.value = null;
      else close();
      return true;
    }
    if (a === "lb" || a === "rb") {
      hudTab.value = nextHudTab(hudTab.value, a === "rb" ? 1 : -1);
      soundEngine.playCategory();
      return true;
    }
    return false;
  });
  useHints([
    { action: "lb", label: "Abas" },
    { action: "back", label: "Voltar ao jogo" },
  ]);

  const setVol = async (level: number) => {
    // Fast slider moves send several requests: only the last answer counts.
    const mine = ++volSeq;
    try {
      const v = await api.setSystemVolume({ level });
      if (mine === volSeq) volume.value = v;
    } catch (e) {
      pushToast({ kind: "error", title: "Volume indisponível", body: String(e) });
    }
  };

  return (
    <aside class="guide panel-strong" aria-label="Guia do jogo">
      <header class="guide-top">
        <div class="guide-me">
          {prof.avatarUrl ? <img src={prof.avatarUrl} alt="" /> : <span class="guide-avatar">{(prof.displayName || "?").slice(0, 1)}</span>}
          <span class="t-body">{prof.displayName || "Friendo"}</span>
        </div>
        <PadBattery class="guide-battery" />
        <span class="guide-clock t-num">{new Date(now.value).toLocaleTimeString("pt-BR", { hour: "2-digit", minute: "2-digit" })}</span>
      </header>
      <nav class="guide-tabs" role="tablist">
        <Glyph action="lb" />
        {HUD_TABS.map((t) => {
          const I = t.icon;
          const st = stream.value;
          const stPhase = streamPhase(st);
          const streamActive = stPhase === "connecting" || stPhase === "live" || stPhase === "reconnecting";
          const tabLabel = t.id === "transmitir" && stPhase !== "idle" ? `${t.label} (${streamStatusLabel(st)})` : t.label;
          return (
            <button
              key={t.id}
              type="button"
              role="tab"
              class="guide-tab"
              aria-selected={t.id === tab}
              aria-label={tabLabel}
              data-live={t.id === "transmitir" && streamActive ? stPhase : undefined}
              tabIndex={-1}
              onClick={() => (hudTab.value = t.id)}
            >
              <I strokeWidth={iconStroke()} />
            </button>
          );
        })}
        <Glyph action="rb" />
      </nav>
      <div class="guide-title t-label">{HUD_TABS.find((t) => t.id === tab)?.label}</div>
      <div class="guide-body" key={`${tab}:${vozGuild.value ?? ""}:${dmOpen.value?.id ?? ""}`}>
        {tab === "inicio" && <TabInicio sess={sess} elapsed={elapsed} />}
        {tab === "voz" && <TabVoz />}
        {tab === "mensagens" && <TabMensagens />}
        {tab === "capturar" && <TabCapturar sess={sess} />}
        {tab === "transmitir" && <TabTransmitir />}
        {tab === "conquistas" && <TabConquistas sess={sess} />}
        {tab === "som" && <TabSom setVol={setVol} />}
      </div>
    </aside>
  );
}

const SCREENS: ScreenRegistry = {
  overlay: OverlayMain,
  confirm: ConfirmDialog,
  keyboard: KeyboardScreen,
};

/** The overlay window's root: its own router, input and theme. */
export function OverlayApp() {
  const theme = resolvedTheme.value;
  const s = settings.value;
  const [ready, setReady] = useState(false);
  // The router must point at the overlay before the first paint.
  useState(() => initRouter("overlay"));

  useLayoutEffect(() => {
    applyTheme(theme, { safeAreaPercent: 0, reduceMotion: s.reduceMotion, layoutOverride: s.layoutOverride });
    document.documentElement.dataset.window = "overlay";
    soundEngine.setVolumes(s.sfxVolume, 0);
    soundEngine.setSoundPack(theme.manifest.sounds, false);
  }, [theme, s.reduceMotion, s.sfxVolume]);

  useEffect(() => {
    if (!shown.value) return;
    now.value = Date.now();
    let active = true;
    void refresh().then(() => {
      if (!active) return;
      setReady(true);
      soundEngine.setVolumes(settings.peek().sfxVolume, 0);
      soundEngine.setSoundPack(resolvedTheme.peek().manifest.sounds, false);
      soundEngine.playOverlay();
    });
    const tick = window.setInterval(() => (now.value = Date.now()), 15_000);
    return () => { active = false; window.clearInterval(tick); };
  }, [shown.value]);

  useEffect(() => {
    void api.getSystemLocale().then((loc) => { if (loc) setSystemLocale(loc); }).catch(() => {});
    setPointerModeProbe(() => inputSource.peek() === "pointer");
    const offInput = installInput({
      isTauri: api.isTauriRuntime(),
      subscribeGamepad: (cb) => api.subscribeEvent("gamepad-event", cb),
      subscribeSuppressed: (cb) => api.subscribeEvent<boolean>("pad-suppressed", cb),
      rustXInput: true,
      swapConfirmBack: () => settings.value.swapConfirmBack,
      bindings: () => padBindings.value,
      onToggleFullscreen: () => {},
      onAction: (a) => {
        if (!shown.value) return;
        dispatchAction(a);
        if (a === "confirm") soundEngine.playConfirm();
      },
    });
    const offTick = onFocusMoved((_el, dir) => {
      if (dir) soundEngine.playTick(0);
    });
    const unsubs: Array<Promise<() => void>> = [
      api.subscribeEvent<ShellSettings>("settings-changed", (next) => {
        const normalized = api.normalizeLoadedSettings(next as Partial<ShellSettings> & Record<string, unknown>);
        settings.value = normalized;
        applyLanguageSetting(normalized.language);
      }),
      api.subscribeEvent<boolean>("overlay-toggled", (open) => {
        shown.value = open;
        if (!open) {
          setReady(false);
          pauseStatus.value = null;
        }
      }),
      api.subscribeEvent<[boolean, boolean]>("hud-pause-status", ([requested, paused]) => {
        pauseStatus.value = paused ? "paused" : requested ? "failed" : null;
      }),
      api.subscribeEvent<VoiceCallState>("social-voice-state", (vc) => (call.value = vc)),
      api.subscribeEvent<Record<string, VoiceMember[]>>("social-voice-rooms", (r) => (liveRooms.value = r)),
      api.subscribeEvent<DirectMessage>("social-message", (m) => {
        if (m.authorId === profileHud.value.userId) return;
        recentMessages.value = [m, ...recentMessages.value.filter((x) => x.id !== m.id)].slice(0, 12);
        if (dmOpen.value?.channelId === m.channelId) dmThread.value = [...dmThread.value.filter((x) => x.id !== m.id), m].slice(-8);
        const body = socialMessageToastBody(m);
        if (body !== null) pushToast({ kind: "social", title: m.authorName, body });
      }),
      api.subscribeEvent<FriendEntry>("social-presence", (f) => {
        const list = friendsHud.value;
        friendsHud.value = list.some((x) => x.id === f.id) ? list.map((x) => (x.id === f.id ? f : x)) : [...list, f];
      }),
      api.subscribeEvent<api.GameStreamState>("game-stream-state", (st) => (stream.value = st)),
      api.subscribeEvent<AchievementRecord>("achievement-unlocked", (a) => {
        pushToast({ kind: "achievement", title: a.title, body: a.gameTitle });
      }),
      api.subscribeEvent<DashNotification>("dash-notification", (n) => {
        if (!shown.peek()) return;
        pushToast({ id: n.id, kind: "info", title: localizeBackendText(n.title), body: localizeBackendText(n.body) });
      }),
      api.subscribeEvent<DashNotification>("quick-toast", (n) => {
        if (!shown.peek()) return;
        pushToast({ id: n.id, kind: n.isError ? "error" : "info", title: localizeBackendText(n.title), body: localizeBackendText(n.body) || undefined });
      }),
    ];
    // Shown or hidden by a path that sends no event: the window gains or loses focus.
    void syncShown();
    const onWinFocus = () => void syncShown();
    window.addEventListener("focus", onWinFocus);
    window.addEventListener("blur", onWinFocus);
    const offBattery = startControllerBattery();
    return () => {
      window.removeEventListener("focus", onWinFocus);
      window.removeEventListener("blur", onWinFocus);
      offBattery();
      offInput();
      offTick();
      unsubs.forEach((p) => void p.then((off) => off()));
    };
  }, []);

  return (
    <div class="tv ov-root" data-ready={ready ? "" : undefined}>
      <div class="ov-scrim" onClick={close} />
      <Outlet screens={SCREENS} />
      <HintBar />
      <Toasts />
    </div>
  );
}
