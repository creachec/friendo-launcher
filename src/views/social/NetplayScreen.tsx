import { useEffect, useMemo, useRef, useState } from "preact/hooks";
import { ClipboardPaste, Copy, Download, DoorOpen, Gamepad2, Play, Search, Send, Wifi, WifiOff } from "lucide-preact";
import type { GameRecord, NetplayRoom } from "../../types";
import type { ScreenProps } from "../../shell/Outlet";
import * as api from "../../api/tauri";
import { createLocalizedError, localizeError, t } from "../../i18n";
import { useScreenActions } from "../../nav/dispatch";
import { useFocusable } from "../../nav/focus";
import { topScreen } from "../../nav/router";
import { activeSession, friends, libraryGames, netplayRoom, profile, resolveGameArtwork } from "../../state/appStore";
import { fold, searchGames } from "../../state/search";
import { currentRoom, roomMembers, send } from "../../social/socialService";
import { emulatorHint, inviteTargets, matchesRoom, parsePlayInvite, type PlayInvite } from "../../social/netplay";
import { Button } from "../../ui/controls";
import { ActionRow, FormSection } from "../../ui/form";
import { useHints } from "../../ui/hints";
import { askText } from "../../ui/keyboard";
import { openMenu } from "../../ui/MenuSheet";
import { Page } from "../../ui/Page";
import { pushToast } from "../../ui/toast";
import { askConfirm } from "../system/ConfirmDialog";
import { dmChannel } from "./SocialScreens";

interface InviteTarget {
  channelId: string;
  title: string;
  shared?: boolean;
}

const PAGE_SIZE = 40;
let netplayRoomEpoch = 0;

/** Focusable fallback when WebView2 blocks automatic clipboard writes. */
function InviteCodeFallback({ code }: { code: string }) {
  const codeRef = useRef<HTMLElement>(null);
  const { ref, props } = useFocusable<HTMLElement>({
    id: "np:code",
    group: "np-room",
    onConfirm: () => {
      const el = codeRef.current;
      if (!el) return;
      const range = document.createRange();
      range.selectNodeContents(el);
      const sel = window.getSelection();
      sel?.removeAllRanges();
      sel?.addRange(range);
    },
  });
  return (
    <code
      ref={(el) => {
        codeRef.current = el;
        ref(el);
      }}
      {...props}
      class="np-invite-code"
      data-hint-confirm={t("netplay.selectCodeHint")}
    >
      {code}
    </code>
  );
}

/** A title is a hint, not a ROM identifier. Keep other versions accessible. */
function GamePicker(p: {
  games: GameRecord[];
  preferredId?: string;
  inviteTitle?: string | null;
  joining: boolean;
  disabled: boolean;
  onPick: (g: GameRecord) => void;
}) {
  const [query, setQuery] = useState("");
  const [limit, setLimit] = useState(PAGE_SIZE);
  const list = useMemo(() => {
    if (query) return searchGames(p.games, query);
    const title = fold(p.inviteTitle ?? "");
    const match = (g: GameRecord) => p.joining ? Boolean(title && fold(g.title) === title) : g.id === p.preferredId;
    return [...p.games.filter(match), ...p.games.filter((g) => !match(g))];
  }, [query, p.games, p.preferredId, p.inviteTitle, p.joining]);
  const search = async () => {
    const q = await askText({ title: t("library.searchGame"), initial: query, placeholder: t("netplay.searchPlaceholder"), submitLabel: t("common.search") });
    if (q !== null) {
      setQuery(q.trim());
      setLimit(PAGE_SIZE);
    }
  };

  return (
    <FormSection
      title={p.joining ? t("netplay.chooseCopy") : t("netplay.chooseGame")}
      desc={p.joining ? t("netplay.chooseCopyDesc") : t("netplay.chooseGameDesc")}
    >
      {p.games.length === 0 && <p class="t-body">{t("netplay.noEmulatorGames")}</p>}
      {p.games.length > 1 && (
        <ActionRow id="np:search" icon={Search} label={t("library.searchGame")} value={query || t("common.gamesCount", { count: p.games.length })} onConfirm={() => void search()} />
      )}
      {query && (
        <ActionRow id="np:clear" label={t("playerHub.clearSearch")} onConfirm={() => { setQuery(""); setLimit(PAGE_SIZE); }} />
      )}
      {query && !list.length && <p class="t-body">{t("netplay.noResults")}</p>}
      {list.slice(0, limit).map((g, i) => {
        const cover = resolveGameArtwork(g, "card");
        return (
          <ActionRow
            key={g.id}
            id={`np:g:${g.id}`}
            group="np-games"
            autoFocus={i === 0}
            disabled={p.disabled}
            icon={Gamepad2}
            label={g.title}
            desc={[g.platformLabel, g.emulatorId].filter(Boolean).join(" · ")}
            value={cover ? <img class="np-cover-mini" src={cover} alt="" /> : undefined}
            hint={p.joining ? t("netplay.joinWithThis") : t("netplay.openRoom")}
            onConfirm={() => p.onPick(g)}
          />
        );
      })}
      {list.length > limit && (
        <ActionRow id="np:more" label={t("netplay.showMoreGames")} value={t("common.xOfY", { current: limit, total: list.length })} onConfirm={() => setLimit(limit + PAGE_SIZE)} />
      )}
    </FormSection>
  );
}

export function NetplayScreen({ entry }: ScreenProps) {
  const params = entry.params as {
    gameId?: string; invite?: string; gameTitle?: string | null;
    channelId?: string; channelTitle?: string; sharedChannel?: boolean;
  };
  const target: InviteTarget | null = params.channelId
    ? { channelId: params.channelId, title: params.channelTitle || t("netplay.thisChat"), shared: params.sharedChannel }
    : null;
  const [ts, setTs] = useState<api.TailscaleStatus | null>(null);
  const [checked, setChecked] = useState(false);
  const [busy, setBusy] = useState(false);
  const pending = useRef(false);
  const mounted = useRef(true);
  const [pasted, setPasted] = useState<PlayInvite | null>(null);
  const [visibleCode, setVisibleCode] = useState<string | null>(null);
  const room = netplayRoom.value;
  const emuGames = useMemo(() => libraryGames.value.filter((g) => g.provider === "emulator"), [libraryGames.value]);
  const invite = params.invite ? parsePlayInvite(params.invite) : pasted;
  const tsOk = Boolean(ts?.connected && ts.selfIp);
  const ready = checked && tsOk && !busy;

  useHints([{ action: "back", label: t("common.back") }]);
  useScreenActions((action) => {
    if (action !== "back" || !pasted || room) return false;
    setPasted(null);
    return true;
  });

  const run = async (title: string, fn: () => Promise<void>) => {
    // A second controller event can arrive before Preact paints the busy state.
    if (pending.current) return;
    pending.current = true;
    setBusy(true);
    try {
      await fn();
    } catch (e) {
      pushToast({ kind: "error", title, body: localizeError(e) });
    } finally {
      pending.current = false;
      setBusy(false);
    }
  };

  const refresh = () => run(t("netplay.connectionCheckFailed"), async () => {
    const epoch = ++netplayRoomEpoch;
    setChecked(false);
    setTs(null);
    const [status, current] = await Promise.all([api.detectTailscale(), api.getNetplayRoom()]);
    if (epoch === netplayRoomEpoch) netplayRoom.value = current;
    if (mounted.current) {
      setTs(status);
      setChecked(true);
    }
  });
  useEffect(() => {
    mounted.current = true;
    void refresh();
    return () => { mounted.current = false; };
  }, []);

  const shareCode = async (expected: NetplayRoom) => {
    const [raw, status] = await Promise.all([api.netplayInviteCode(), api.detectTailscale()]);
    setTs(status);
    const parsed = raw ? parsePlayInvite(raw) : null;
    if (!parsed || !matchesRoom(parsed, expected) || expected.status !== "hosting" || !api.isTauriRuntime()) {
      throw createLocalizedError("netplay.roomUnavailable");
    }
    if (!status.connected || status.selfIp !== parsed.ip) {
      throw createLocalizedError("netplay.hostIpChanged");
    }
    return parsed.full;
  };

  const confirmInvite = (r: NetplayRoom, dest: InviteTarget) => {
    askConfirm({
      title: t("netplay.inviteTitle", { target: dest.title }),
      body: dest.shared
        ? t("netplay.inviteSharedBody", { game: r.gameTitle })
        : t("netplay.invitePrivateBody", { game: r.gameTitle }),
      confirmLabel: t("netplay.sendInvite"),
      onConfirm: () => run(t("netplay.inviteUnconfirmedTitle"), async () => {
        const code = await shareCode(r);
        await send(dest.channelId, t("netplay.inviteMessage", { game: r.gameTitle }), { netplayCode: code, netplayGame: r.gameTitle });
        pushToast({ kind: "social", title: t("netplay.inviteSent"), body: `${dest.title} · ${r.gameTitle}` });
      }),
    });
  };

  const pickFriend = (r: NetplayRoom) => {
    const call = currentRoom.value;
    const here = new Set(call ? roomMembers(call.channelId).map((m) => m.userId) : []);
    const targets = inviteTargets(friends.value, profile.value.userId, here);
    if (!targets.length) {
      pushToast({ kind: "info", title: t("netplay.noFriendsTitle"), body: t("netplay.noFriendsBody") });
      return;
    }
    openMenu({
      kicker: t("netplay.dmKicker"),
      title: t("netplay.whoIsPlaying"),
      items: targets.map(({ friend, status }) => {
        const title = friend.username && friend.username !== friend.displayName
          ? `${friend.displayName} (@${friend.username})` : friend.displayName;
        return {
          id: friend.id,
          label: `${title} · ${status}`,
          onConfirm: () => confirmInvite(r, { channelId: dmChannel(friend), title }),
        };
      }),
    });
  };

  const copy = (r: NetplayRoom) => run(t("netplay.copyFailed"), async () => {
    const code = await shareCode(r);
    try {
      await navigator.clipboard.writeText(code);
      setVisibleCode(null);
      pushToast({ kind: "success", title: t("netplay.copiedTitle"), body: t("netplay.copiedBody") });
    } catch {
      // Some WebView2 installations block clipboard writes. No external sharing.
      setVisibleCode(code);
      pushToast({ kind: "info", title: t("netplay.autoCopyUnavailableTitle"), body: t("netplay.autoCopyUnavailableBody") });
    }
  });

  const paste = async () => {
    const raw = await askText({ title: t("netplay.pasteTitle"), placeholder: "ABCD-1234@100.64.0.7:55435", submitLabel: t("netplay.verifyBtn") });
    if (raw === null) return;
    const parsed = parsePlayInvite(raw);
    if (parsed) setPasted(parsed);
    else pushToast({ kind: "error", title: t("netplay.invalidInviteTitle"), body: t("netplay.invalidInviteBody") });
  };

  const create = (g: GameRecord) => run(t("netplay.createRoomFailed"), async () => {
    const created = await api.createNetplayRoom(g.id);
    netplayRoomEpoch++;
    netplayRoom.value = created;
    if (target && topScreen.peek().key === entry.key) confirmInvite(created, target);
  });

  const join = (code: PlayInvite, g: GameRecord) => run(t("netplay.joinRoomFailed"), async () => {
    const joined = await api.joinNetplayRoom(code.full, g.id);
    netplayRoomEpoch++;
    netplayRoom.value = joined;
    setPasted(null);
  });

  const tsBlock = (
    <FormSection title={t("netplay.connectionSection")} desc={t("netplay.connectionDesc")}>
      <ActionRow
        id="np:ts"
        icon={tsOk ? Wifi : WifiOff}
        label={!ts ? busy ? t("netplay.checkingTailscale") : t("netplay.checkConnection") : tsOk ? t("netplay.tailscaleConnected") : ts.installed ? t("netplay.tailscaleDisconnected") : t("netplay.tailscaleNotInstalled")}
        value={tsOk ? <span class="t-num">{ts?.selfIp}</span> : undefined}
        hint={t("netplay.checkAgain")}
        disabled={busy}
        onConfirm={() => void refresh()}
      />
      {ts && !ts.installed && (
        <ActionRow id="np:ts:get" icon={Download} label={t("netplay.downloadTailscale")} hint={t("common.openSite")} onConfirm={() => void api.openExternalUrl("https://tailscale.com/download/windows")} />
      )}
    </FormSection>
  );

  if (room) {
    const hosting = room.status === "hosting";
    const changed = hosting && tsOk && ts?.selfIp !== room.hostVirtualIp;
    return (
      <Page kicker={t("game.playWithFriends")} title={room.gameTitle} aside={<span class="t-label">{t("netplay.roomBadge", { code: room.roomCode })}</span>}>
        <section class="netplay-room glass">
          <div>
            <span class="t-label">{hosting ? t("netplay.youAreHost") : t("netplay.roomReadyLocal")}</span>
            <p class="t-body">
              {hosting
                ? t("netplay.hostInstructions")
                : t("netplay.guestInstructions")}
            </p>
            <p class="t-caption">{emulatorHint(room)}</p>
            {changed && <p class="t-body">{t("netplay.ipChangedNote")}</p>}
            {invite && !matchesRoom(invite, room) && <p class="t-body">{t("netplay.leaveToOpenOther")}</p>}
          </div>
          <div class="hero-actions">
            <Button
              id="np:play" group="np-room" label={activeSession.value ? t("netplay.gameOpen") : t("common.play")} icon={Play} variant="primary" autoFocus
              disabled={!ready || changed || Boolean(activeSession.value)}
              onConfirm={() => void run(t("netplay.launchGameFailed"), async () => { activeSession.value = await api.launchNetplayGame(); })}
            />
            {hosting && (
              <>
                {target && (
                  <Button id="np:target" group="np-room" label={t("netplay.inviteTarget", { target: target.title })} icon={Send} disabled={!ready || changed} onConfirm={() => confirmInvite(room, target)} />
                )}
                <Button id="np:invite" group="np-room" label={target ? t("netplay.otherFriend") : t("netplay.invite")} icon={Send} disabled={!ready || changed} onConfirm={() => pickFriend(room)} />
                <Button id="np:copy" group="np-room" label={t("netplay.copyInvite")} icon={Copy} disabled={!ready || changed} onConfirm={() => void copy(room)} />
              </>
            )}
            <Button
              id="np:leave" group="np-room" label={t("netplay.leaveRoom")} icon={DoorOpen} disabled={busy}
              onConfirm={() => void run(t("netplay.leaveRoomFailed"), async () => {
                await api.leaveNetplayRoom();
                netplayRoomEpoch++;
                netplayRoom.value = null;
                setVisibleCode(null);
              })}
            />
          </div>
          {hosting && visibleCode && <InviteCodeFallback code={visibleCode} />}
        </section>
        <div class="stat-row">
          <span class="stat"><span class="stat-num">{room.emulatorId || "—"}</span>{t("netplay.statEmulator")}</span>
          <span class="stat"><span class="stat-num t-num">{room.hostVirtualIp}</span>{t("netplay.statHost")}</span>
          <span class="stat"><span class="stat-num t-num">{room.port}</span>{t("netplay.statPort")}</span>
        </div>
        {tsBlock}
      </Page>
    );
  }

  if (params.invite || pasted) {
    const self = invite && invite.ip === ts?.selfIp;
    const peer = invite && ts?.peers.find((p) => p.virtualIp === invite.ip);
    return (
      <Page kicker={t("netplay.inviteKicker")} title={params.gameTitle || t("organizer.playTogether")}>
        {!invite ? (
          <p class="t-body">{t("netplay.invalidInvitePage")}</p>
        ) : self ? (
          <p class="t-body">{t("netplay.selfInvitePage")}</p>
        ) : (
          <>
            <p class="t-body">{t("netplay.roomLine", { code: invite.code, ip: invite.ip, port: invite.port })}</p>
            {tsOk && <p class="t-caption">{peer ? t("netplay.tailscalePeer", { name: peer.name }) : t("netplay.hostNotOnline")}</p>}
            <GamePicker key={invite.full} games={emuGames} inviteTitle={params.gameTitle} joining disabled={!ready} onPick={(g) => void join(invite, g)} />
          </>
        )}
        {tsBlock}
      </Page>
    );
  }

  const preferred = emuGames.find((g) => g.id === params.gameId);
  return (
    <Page kicker={t("game.playWithFriends")} title={preferred?.title || t("netplay.openRoomTitle")}>
      <ActionRow
        id="np:paste" icon={ClipboardPaste} label={t("netplay.joinWithInvite")}
        desc={t("netplay.joinWithInviteDesc")} hint={t("netplay.pasteOrType")} onConfirm={() => void paste()}
      />
      {tsBlock}
      <GamePicker games={emuGames} preferredId={preferred?.id} joining={false} disabled={!ready} onPick={(g) => void create(g)} />
    </Page>
  );
}
