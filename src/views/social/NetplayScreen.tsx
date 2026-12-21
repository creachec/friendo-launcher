import { useEffect, useMemo, useRef, useState } from "preact/hooks";
import { ClipboardPaste, Copy, Download, DoorOpen, Gamepad2, Play, Search, Send, Wifi, WifiOff } from "lucide-preact";
import type { GameRecord, NetplayRoom } from "../../types";
import type { ScreenProps } from "../../shell/Outlet";
import * as api from "../../api/tauri";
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
      data-hint-confirm="Selecionar código"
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
    const q = await askText({ title: "Buscar jogo", initial: query, placeholder: "Título ou plataforma", submitLabel: "Buscar" });
    if (q !== null) {
      setQuery(q.trim());
      setLimit(PAGE_SIZE);
    }
  };

  return (
    <FormSection
      title={p.joining ? "Escolha a sua cópia" : "Escolha o jogo"}
      desc={p.joining ? "Confirme com o anfitrião o jogo, a versão e o emulador antes de entrar." : "Abra a sala e depois escolha quem convidar."}
    >
      {p.games.length === 0 && <p class="t-body">Nenhum jogo com emulador configurado na biblioteca.</p>}
      {p.games.length > 1 && (
        <ActionRow id="np:search" icon={Search} label="Buscar jogo" value={query || `${p.games.length} jogos`} onConfirm={() => void search()} />
      )}
      {query && (
        <ActionRow id="np:clear" label="Limpar busca" onConfirm={() => { setQuery(""); setLimit(PAGE_SIZE); }} />
      )}
      {query && !list.length && <p class="t-body">Nenhum resultado. Tente outro título ou plataforma.</p>}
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
            hint={p.joining ? "Entrar com este" : "Abrir sala"}
            onConfirm={() => p.onPick(g)}
          />
        );
      })}
      {list.length > limit && (
        <ActionRow id="np:more" label="Mostrar mais jogos" value={`${limit} de ${list.length}`} onConfirm={() => setLimit(limit + PAGE_SIZE)} />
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
    ? { channelId: params.channelId, title: params.channelTitle || "esta conversa", shared: params.sharedChannel }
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

  useHints([{ action: "back", label: "Voltar" }]);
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
      pushToast({ kind: "error", title, body: String(e instanceof Error ? e.message : e) });
    } finally {
      pending.current = false;
      setBusy(false);
    }
  };

  const refresh = () => run("Não foi possível verificar a conexão", async () => {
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
      throw new Error("A sala não está disponível. Verifique a conexão e abra a sala de novo.");
    }
    if (!status.connected || status.selfIp !== parsed.ip) {
      throw new Error("O endereço do anfitrião mudou ou o Tailscale desconectou. Confira a conexão antes de convidar.");
    }
    return parsed.full;
  };

  const confirmInvite = (r: NetplayRoom, dest: InviteTarget) => {
    askConfirm({
      title: `Convidar ${dest.title} para jogar?`,
      body: dest.shared
        ? `Todos com acesso ao canal verão o convite de ${r.gameTitle}, incluindo seu endereço do Tailscale. Para convidar só um amigo, use uma conversa privada.`
        : `O convite de ${r.gameTitle} inclui o endereço do seu PC no Tailscale. Envie apenas para quem você conhece.`,
      confirmLabel: "Enviar convite",
      onConfirm: () => run("Convite sem confirmação", async () => {
        const code = await shareCode(r);
        await send(dest.channelId, `Bora jogar ${r.gameTitle}?`, { netplayCode: code, netplayGame: r.gameTitle });
        pushToast({ kind: "social", title: "Convite enviado", body: `${dest.title} · ${r.gameTitle}` });
      }),
    });
  };

  const pickFriend = (r: NetplayRoom) => {
    const call = currentRoom.value;
    const here = new Set(call ? roomMembers(call.channelId).map((m) => m.userId) : []);
    const targets = inviteTargets(friends.value, profile.value.userId, here);
    if (!targets.length) {
      pushToast({ kind: "info", title: "Nenhum amigo disponível", body: "Entre no Friendo Voice ou copie o convite da sala." });
      return;
    }
    openMenu({
      kicker: "Friendo Voice · Mensagem privada",
      title: "Quem vai jogar?",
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

  const copy = (r: NetplayRoom) => run("Não foi possível copiar o convite", async () => {
    const code = await shareCode(r);
    try {
      await navigator.clipboard.writeText(code);
      setVisibleCode(null);
      pushToast({ kind: "success", title: "Convite copiado", body: "Inclui seu endereço do Tailscale. Compartilhe só com pessoas de confiança." });
    } catch {
      // Some WebView2 installations block clipboard writes. No external sharing.
      setVisibleCode(code);
      pushToast({ kind: "info", title: "Cópia automática indisponível", body: "Copie o código completo exibido na sala." });
    }
  });

  const paste = async () => {
    const raw = await askText({ title: "Cole o convite completo", placeholder: "ABCD-1234@100.64.0.7:55435", submitLabel: "Conferir" });
    if (raw === null) return;
    const parsed = parsePlayInvite(raw);
    if (parsed) setPasted(parsed);
    else pushToast({ kind: "error", title: "Convite inválido", body: "Peça o convite completo com o código, o endereço do Tailscale e a porta." });
  };

  const create = (g: GameRecord) => run("Não foi possível abrir a sala", async () => {
    const created = await api.createNetplayRoom(g.id);
    netplayRoomEpoch++;
    netplayRoom.value = created;
    if (target && topScreen.peek().key === entry.key) confirmInvite(created, target);
  });

  const join = (code: PlayInvite, g: GameRecord) => run("Não foi possível entrar na sala", async () => {
    const joined = await api.joinNetplayRoom(code.full, g.id);
    netplayRoomEpoch++;
    netplayRoom.value = joined;
    setPasted(null);
  });

  const tsBlock = (
    <FormSection title="Conexão" desc="Os dois PCs precisam se enxergar no Tailscale. O convite não dá acesso à rede nem transfere o jogo.">
      <ActionRow
        id="np:ts"
        icon={tsOk ? Wifi : WifiOff}
        label={!ts ? busy ? "Verificando o Tailscale…" : "Verificar conexão" : tsOk ? "Tailscale conectado" : ts.installed ? "Tailscale desconectado" : "Tailscale não instalado"}
        value={tsOk ? <span class="t-num">{ts?.selfIp}</span> : undefined}
        hint="Verificar de novo"
        disabled={busy}
        onConfirm={() => void refresh()}
      />
      {ts && !ts.installed && (
        <ActionRow id="np:ts:get" icon={Download} label="Baixar o Tailscale" hint="Abrir site" onConfirm={() => void api.openExternalUrl("https://tailscale.com/download/windows")} />
      )}
    </FormSection>
  );

  if (room) {
    const hosting = room.status === "hosting";
    const changed = hosting && tsOk && ts?.selfIp !== room.hostVirtualIp;
    return (
      <Page kicker="Jogar com amigos" title={room.gameTitle} aside={<span class="t-label">Sala {room.roomCode}</span>}>
        <section class="netplay-room glass">
          <div>
            <span class="t-label">{hosting ? "Você é o anfitrião" : "Sala preparada neste PC"}</span>
            <p class="t-body">
              {hosting
                ? "Convide um amigo e abra o jogo. A conexão acontece no emulador."
                : "Quando o anfitrião abrir o jogo, aperte Jogar. A conexão acontece no emulador."}
            </p>
            <p class="t-caption">{emulatorHint(room)}</p>
            {changed && <p class="t-body">Seu endereço mudou. Saia e abra uma nova sala.</p>}
            {invite && !matchesRoom(invite, room) && <p class="t-body">Saia da sala atual para abrir o outro convite.</p>}
          </div>
          <div class="hero-actions">
            <Button
              id="np:play" group="np-room" label={activeSession.value ? "Jogo aberto" : "Jogar"} icon={Play} variant="primary" autoFocus
              disabled={!ready || changed || Boolean(activeSession.value)}
              onConfirm={() => void run("Não foi possível abrir o jogo", async () => { activeSession.value = await api.launchNetplayGame(); })}
            />
            {hosting && (
              <>
                {target && (
                  <Button id="np:target" group="np-room" label={`Convidar ${target.title}`} icon={Send} disabled={!ready || changed} onConfirm={() => confirmInvite(room, target)} />
                )}
                <Button id="np:invite" group="np-room" label={target ? "Outro amigo" : "Convidar"} icon={Send} disabled={!ready || changed} onConfirm={() => pickFriend(room)} />
                <Button id="np:copy" group="np-room" label="Copiar convite" icon={Copy} disabled={!ready || changed} onConfirm={() => void copy(room)} />
              </>
            )}
            <Button
              id="np:leave" group="np-room" label="Sair da sala" icon={DoorOpen} disabled={busy}
              onConfirm={() => void run("Não foi possível sair da sala", async () => {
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
          <span class="stat"><span class="stat-num">{room.emulatorId || "—"}</span>emulador</span>
          <span class="stat"><span class="stat-num t-num">{room.hostVirtualIp}</span>anfitrião</span>
          <span class="stat"><span class="stat-num t-num">{room.port}</span>porta</span>
        </div>
        {tsBlock}
      </Page>
    );
  }

  if (params.invite || pasted) {
    const self = invite && invite.ip === ts?.selfIp;
    const peer = invite && ts?.peers.find((p) => p.virtualIp === invite.ip);
    return (
      <Page kicker="Convite para jogar" title={params.gameTitle || "Jogar junto"}>
        {!invite ? (
          <p class="t-body">Este convite é inválido ou incompleto. Peça ao anfitrião um novo convite com o endereço e a porta.</p>
        ) : self ? (
          <p class="t-body">Este convite aponta para o seu próprio PC. Peça o convite ao anfitrião.</p>
        ) : (
          <>
            <p class="t-body">Sala {invite.code} · {invite.ip}:{invite.port}</p>
            {tsOk && <p class="t-caption">{peer ? `PC no Tailscale: ${peer.name}` : "O anfitrião ainda não aparece online no Tailscale. Confirme a rede e verifique de novo."}</p>}
            <GamePicker key={invite.full} games={emuGames} inviteTitle={params.gameTitle} joining disabled={!ready} onPick={(g) => void join(invite, g)} />
          </>
        )}
        {tsBlock}
      </Page>
    );
  }

  const preferred = emuGames.find((g) => g.id === params.gameId);
  return (
    <Page kicker="Jogar com amigos" title={preferred?.title || "Abrir uma sala"}>
      <ActionRow
        id="np:paste" icon={ClipboardPaste} label="Entrar com convite"
        desc="Cole o código completo que o anfitrião compartilhou." hint="Colar ou digitar" onConfirm={() => void paste()}
      />
      {tsBlock}
      <GamePicker games={emuGames} preferredId={preferred?.id} joining={false} disabled={!ready} onPick={(g) => void create(g)} />
    </Page>
  );
}
