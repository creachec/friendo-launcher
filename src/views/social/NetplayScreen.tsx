import { useEffect, useMemo, useState } from "preact/hooks";
import { Download, DoorOpen, Gamepad2, Play, Send, Wifi, WifiOff } from "lucide-preact";
import type { GameRecord } from "../../types";
import type { ScreenProps } from "../../shell/Outlet";
import * as api from "../../api/tauri";
import { activeSession, friends, libraryGames, netplayRoom, resolveGameArtwork } from "../../state/appStore";
import { send } from "../../social/socialService";
import { Button, iconStroke } from "../../ui/controls";
import { ActionRow, FormSection } from "../../ui/form";
import { useHints } from "../../ui/hints";
import { openMenu } from "../../ui/MenuSheet";
import { Page } from "../../ui/Page";
import { pushToast } from "../../ui/toast";
import { dmChannel } from "./SocialScreens";

// ============================================================================
// Jogar com amigos (netplay). The room lives on Tailscale: the host's address
// goes inside the invite sent on Friendo Voice, the friend joins from it and
// both start the emulator with its netplay options. No made-up addresses.
// ============================================================================

const fold = (s: string) => s.normalize("NFD").replace(/[̀-ͯ]/g, "").toLowerCase().trim();

function GameRowPick(p: { g: GameRecord; autoFocus?: boolean; onPick: () => void; label?: string }) {
  const cover = resolveGameArtwork(p.g, "card");
  return (
    <ActionRow
      id={`np:g:${p.g.id}`}
      group="np-games"
      autoFocus={p.autoFocus}
      icon={Gamepad2}
      label={p.g.title}
      desc={p.g.platformLabel}
      value={cover ? <img class="np-cover-mini" src={cover} alt="" /> : undefined}
      hint={p.label ?? "Abrir sala"}
      onConfirm={p.onPick}
    />
  );
}

export function NetplayScreen({ entry }: ScreenProps) {
  const params = entry.params as { gameId?: string; invite?: string; gameTitle?: string | null; channelId?: string; channelTitle?: string };
  const [ts, setTs] = useState<api.TailscaleStatus | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const room = netplayRoom.value;
  const emuGames = useMemo(() => libraryGames.value.filter((g) => g.provider === "emulator"), [libraryGames.value]);
  const inviteGame = useMemo(() => {
    if (!params.gameTitle) return null;
    const t = fold(params.gameTitle);
    return emuGames.find((g) => fold(g.title) === t) ?? emuGames.find((g) => fold(g.title).includes(t) || t.includes(fold(g.title))) ?? null;
  }, [params.gameTitle, emuGames]);

  useEffect(() => {
    void api.detectTailscale().then(setTs);
    void api.getNetplayRoom().then((r) => (netplayRoom.value = r));
  }, []);
  useHints([{ action: "back", label: "Voltar" }]);

  const run = async (key: string, fn: () => Promise<void>) => {
    setBusy(key);
    try {
      await fn();
    } catch (e) {
      pushToast({ kind: "error", title: "Não deu certo", body: String(e instanceof Error ? e.message : e) });
    } finally {
      setBusy(null);
    }
  };

  const create = (g: GameRecord) =>
    run("create", async () => {
      netplayRoom.value = await api.createNetplayRoom(g.id);
      if (params.channelId) await invite(params.channelId);
    });

  const join = (g: GameRecord) =>
    run("join", async () => {
      netplayRoom.value = await api.joinNetplayRoom(params.invite!, g.id);
    });

  const invite = async (channelId: string) => {
    const code = await api.netplayInviteCode();
    const r = netplayRoom.value;
    if (!code || !r) return;
    await send(channelId, `Bora jogar ${r.gameTitle}?`, { netplayCode: code, netplayGame: r.gameTitle });
    pushToast({ kind: "social", title: "Convite enviado", body: r.gameTitle });
  };

  const pickInviteTarget = () => {
    if (params.channelId) {
      void run("invite", () => invite(params.channelId!));
      return;
    }
    const online = friends.value.filter((f) => f.presence !== "invisible");
    if (online.length === 0) {
      pushToast({ kind: "info", title: "Nenhum amigo na lista", body: "Entre no Friendo Voice para convidar alguém." });
      return;
    }
    openMenu({
      kicker: "Convidar",
      title: "Para quem?",
      items: online.slice(0, 12).map((f) => ({ id: f.id, label: f.displayName, onConfirm: () => void run("invite", () => invite(dmChannel(f))) })),
    });
  };

  const tsOk = ts?.connected && ts.selfIp;
  const tsBlock = (
    <FormSection title="Conexão" desc="Jogar online usa o Tailscale (gratuito): os dois PCs precisam estar conectados nele.">
      <ActionRow
        id="np:ts"
        icon={tsOk ? Wifi : WifiOff}
        label={ts === null ? "Verificando o Tailscale…" : tsOk ? "Tailscale conectado" : ts.installed ? "Tailscale desconectado" : "Tailscale não instalado"}
        value={tsOk ? <span class="t-num">{ts!.selfIp}</span> : undefined}
        hint="Verificar de novo"
        onConfirm={() => void api.detectTailscale().then(setTs)}
      />
      {ts && !ts.installed && (
        <ActionRow id="np:ts:get" icon={Download} label="Baixar o Tailscale" hint="Abrir site" onConfirm={() => void api.openExternalUrl("https://tailscale.com/download/windows")} />
      )}
    </FormSection>
  );

  // ---- In a room --------------------------------------------------------------
  if (room) {
    const hosting = room.status !== "joined";
    return (
      <Page kicker="Jogar com amigos" title={room.gameTitle} aside={<span class="t-label">Sala {room.roomCode}</span>}>
        <section class="netplay-room glass">
          <div>
            <span class="t-label">{hosting ? "Você é o anfitrião" : "Você entrou na sala"}</span>
            <p class="t-body">
              {hosting
                ? "Envie o convite e aperte Jogar. Seu amigo entra pelo convite no Friendo Voice."
                : `Conectando ao anfitrião em ${room.hostVirtualIp}:${room.port}. Aperte Jogar quando ele abrir o jogo.`}
            </p>
          </div>
          <div class="hero-actions">
            <Button
              id="np:play"
              group="np-room"
              label={activeSession.value ? "Jogo aberto" : "Jogar"}
              icon={Play}
              variant="primary"
              autoFocus
              disabled={busy !== null || Boolean(activeSession.value)}
              onConfirm={() => void run("play", async () => void (await api.launchNetplayGame()))}
            />
            {hosting && (
              <Button id="np:invite" group="np-room" label={params.channelTitle ? `Convidar ${params.channelTitle}` : "Convidar"} icon={Send} disabled={busy !== null} onConfirm={pickInviteTarget} />
            )}
            <Button
              id="np:leave"
              group="np-room"
              label="Sair da sala"
              icon={DoorOpen}
              onConfirm={() =>
                void run("leave", async () => {
                  await api.leaveNetplayRoom();
                  netplayRoom.value = null;
                })
              }
            />
          </div>
        </section>
        <div class="stat-row">
          <span class="stat">
            <span class="stat-num">{room.emulatorId || "—"}</span>emulador
          </span>
          <span class="stat">
            <span class="stat-num t-num">{room.hostVirtualIp}</span>anfitrião
          </span>
          <span class="stat">
            <span class="stat-num t-num">{room.port}</span>porta
          </span>
        </div>
        {tsBlock}
      </Page>
    );
  }

  // ---- Joining from an invite ---------------------------------------------------
  if (params.invite) {
    const noHost = !params.invite.includes("@");
    return (
      <Page kicker="Convite para jogar" title={params.gameTitle ?? "Jogar junto"}>
        {noHost ? (
          <p class="t-body">Este convite foi feito por uma versão antiga do launcher e não traz o endereço do anfitrião. Peça um convite novo.</p>
        ) : inviteGame ? (
          <FormSection title="Entrar na sala">
            <GameRowPick g={inviteGame} autoFocus label="Entrar" onPick={() => void join(inviteGame)} />
          </FormSection>
        ) : (
          <FormSection title="Qual é o jogo?" desc={`Não encontrei "${params.gameTitle ?? ""}" nos seus jogos de emulador. Escolha a sua cópia:`}>
            {emuGames.length === 0 && <p class="t-body">Nenhum jogo de emulador na biblioteca.</p>}
            {emuGames.map((g, i) => (
              <GameRowPick key={g.id} g={g} autoFocus={i === 0} label="Entrar com este" onPick={() => void join(g)} />
            ))}
          </FormSection>
        )}
        {tsBlock}
      </Page>
    );
  }

  // ---- Opening a room -------------------------------------------------------------
  const preferred = emuGames.find((g) => g.id === params.gameId);
  const rest = emuGames.filter((g) => g.id !== params.gameId);
  return (
    <Page kicker="Jogar com amigos" title={preferred ? preferred.title : "Abrir uma sala"}>
      {tsBlock}
      <FormSection title={preferred ? "Abrir sala" : "Escolha o jogo"} desc="Funciona com RetroArch, PPSSPP, Dolphin, Azahar e Ryujinx.">
        {emuGames.length === 0 && (
          <p class="t-body">
            <Gamepad2 strokeWidth={iconStroke()} /> Jogar online funciona com jogos de emulador, e não há nenhum na biblioteca.
          </p>
        )}
        {preferred && <GameRowPick g={preferred} autoFocus onPick={() => void create(preferred)} />}
        {rest.slice(0, 40).map((g, i) => (
          <GameRowPick key={g.id} g={g} autoFocus={!preferred && i === 0} onPick={() => void create(g)} />
        ))}
      </FormSection>
    </Page>
  );
}

