import { useEffect, useState } from "preact/hooks";
import { Music, Download, Image as ImageIcon, RotateCcw, Type, Video } from "lucide-preact";
import type { ArtworkSlot, GameRecord } from "../../types";
import type { ScreenProps } from "../../shell/Outlet";
import * as api from "../../api/tauri";
import { useScreenActions } from "../../nav/dispatch";
import { focusedId } from "../../nav/focus";
import { pushScreen } from "../../nav/router";
import { games, resolveGameArtwork, saveGameRecord } from "../../state/appStore";
import { ActionRow, FormSection, SliderRow, TextRow } from "../../ui/form";
import { useHints } from "../../ui/hints";
import { Page } from "../../ui/Page";
import { pushToast } from "../../ui/toast";

type Slot = "boxArtPath" | "heroPath" | "logoPath" | "bannerPath" | "iconPath";

const SLOTS: Array<{ key: Slot; apiSlot: ArtworkSlot; label: string; desc: string }> = [
  { key: "boxArtPath", apiSlot: "cover", label: "Capa", desc: "A arte das grades e fileiras" },
  { key: "heroPath", apiSlot: "hero", label: "Arte de fundo", desc: "Tela cheia atrás do jogo" },
  { key: "logoPath", apiSlot: "logo", label: "Logo", desc: "PNG transparente no lugar do título" },
  { key: "bannerPath", apiSlot: "banner", label: "Banner", desc: "Formato paisagem" },
  { key: "iconPath", apiSlot: "icon", label: "Ícone", desc: "Quadrado pequeno" },
];

const IMAGE_FILTER = [{ name: "Imagens", extensions: ["png", "jpg", "jpeg", "webp", "gif"] }];

function fileName(p?: string | null): string {
  if (!p) return "";
  if (p.startsWith("http")) return "Da internet";
  return p.split(/[\\/]/).pop() ?? p;
}

/** SELECT on a game: choose its art, fine-tune the framing, fix the title. */
export function EditMediaScreen({ entry }: ScreenProps) {
  const game = games.value.find((g) => g.id === entry.params.gameId) as GameRecord | undefined;
  const [busy, setBusy] = useState(false);
  const [finding, setFinding] = useState(false);
  const [theme, setTheme] = useState<api.GameTheme | null>(null);
  const gameId = game?.id;
  useEffect(() => {
    let live = true;
    setTheme(null);
    if (gameId) void api.getGameTheme(gameId).then(t => { if (live) setTheme(t); }).catch(() => {});
    return () => { live = false; };
  }, [gameId]);

  const save = async (patch: Partial<GameRecord>, msg?: string) => {
    if (!game) return;
    try {
      const latest = games.value.find((g) => g.id === game.id) ?? game;
      await saveGameRecord({ ...latest, ...patch });
      if (msg) pushToast({ kind: "success", title: msg, body: latest.title });
    } catch (e) {
      pushToast({ kind: "error", title: "Não foi possível salvar", body: String(e) });
    }
  };

  // X on an art row clears it.
  useScreenActions((a) => {
    if (!game) return false;
    const slot = SLOTS.find((s) => focusedId.value === `em:${s.key}`);
    if (a === "select" && slot) {
      void pick(slot.key, slot.label);
      return true;
    }
    if (a !== "options") return false;
    if (focusedId.value === "em:music" && game.soundbitePath) {
      void save({ soundbitePath: null }, "Seleção automática restaurada");
      return true;
    }
    if (!slot || !game[slot.key]) return false;
    void save({ [slot.key]: null } as Partial<GameRecord>, `${slot.label} removida`);
    return true;
  });
  const onArtRow = SLOTS.some((s) => focusedId.value === `em:${s.key}`);
  useHints([
    { action: "options", label: focusedId.value === "em:music" ? "Restaurar automática" : "Remover arte" },
    ...(onArtRow ? [{ action: "select" as const, label: "Arquivo do PC" }] : []),
  ]);

  if (!game) {
    return (
      <Page title="Editar mídia">
        <p class="t-body">Jogo não encontrado.</p>
      </Page>
    );
  }

  const pick = async (slot: Slot, label: string) => {
    const path = await api.pickFile(IMAGE_FILTER);
    if (path) await save({ [slot]: path } as Partial<GameRecord>, `${label} atualizada`);
    else if (!api.isTauriRuntime()) pushToast({ kind: "info", title: "Escolher arquivo só funciona no app instalado" });
  };

  const findMusic = async () => {
    if (finding) return;
    setFinding(true);
    try {
      const track = await api.getGameTheme(game.id,true,true);
      setTheme(track);
      pushToast(track
        ? { kind:"success", title:"Música disponível offline", body:track.title }
        : { kind:"info", title:"Nenhuma faixa confirmada", body:"Escolha um arquivo de áudio ou tente de novo mais tarde." });
    } catch {
      pushToast({kind:"error", title:"Não foi possível buscar a música"});
    } finally { setFinding(false); }
  };

  const scrape = async () => {
    setBusy(true);
    try {
      const next = await api.scrapeGameMedia(game.id, "auto");
      if (next) {
        games.value = games.value.map((g) => (g.id === next.id ? next : g));
        pushToast({ kind: "success", title: "Mídia baixada", body: "Capa, arte, logo e descrição atualizadas." });
      } else {
        pushToast({ kind: "info", title: "Nada novo encontrado", body: game.title });
      }
    } catch (e) {
      pushToast({ kind: "error", title: "Busca de mídia falhou", body: String(e) });
    } finally {
      setBusy(false);
    }
  };

  const card = resolveGameArtwork(game, "card");
  const hero = resolveGameArtwork(game, "hero");
  const logo = resolveGameArtwork(game, "logo");

  return (
    <Page kicker="Editar mídia" title={game.title}>
      <div class="editor">
        <div class="editor-form">
          <FormSection title="Artes" desc="A abre a galeria online (SteamGridDB e IGDB) ou arquivo local. X remove.">
            <ActionRow
              id="em:scrape"
              icon={Download}
              label={busy ? "Procurando…" : "Baixar mídia automaticamente"}
              desc="SteamGridDB, IGDB e Steam (funciona sem precisar configurar chaves)"
              disabled={busy}
              autoFocus
              hint="Baixar"
              onConfirm={() => void scrape()}
            />
            {SLOTS.map((s) => (
              <ActionRow
                key={s.key}
                id={`em:${s.key}`}
                icon={ImageIcon}
                label={s.label}
                desc={s.desc}
                value={fileName(game[s.key]) || "Nenhuma"}
                hint="Galeria online"
                onConfirm={() =>
                  pushScreen("artwork-picker", {
                    gameId: game.id,
                    slotKey: s.key,
                    apiSlot: s.apiSlot,
                    label: s.label,
                  })
                }
              />
            ))}
          </FormSection>
          {game.provider !== "windows_app" && <FormSection title="Música do jogo" desc="Um arquivo escolhido por você tem prioridade. X restaura a seleção automática.">
            <ActionRow id="em:music" icon={Music} label="Escolher música" hint="Escolher arquivo"
              desc={fileName(game.soundbitePath) || theme?.title || "Buscada ao selecionar o jogo"}
              onConfirm={async () => {
                const path = await api.pickFile([{name:"Áudio",extensions:["mp3","ogg","m4a","wav","flac","opus"]}]);
                if (path) await save({soundbitePath:path}, "Música atualizada");
              }} />
            {!game.soundbitePath && !theme && <ActionRow id="em:download" icon={Download}
              label={finding ? "Procurando música…" : "Baixar música do jogo"} disabled={finding}
              desc="Busca o tema principal pelo nome e guarda uma prévia neste computador."
              onConfirm={() => void findMusic()} />}
          </FormSection>}
          <FormSection title="Enquadramento da arte de fundo">
            <SliderRow
              id="em:zoom"
              label="Zoom"
              value={game.artZoom || 1}
              min={1}
              max={2}
              step={0.05}
              format={(v) => `${Math.round(v * 100)}%`}
              onChange={(v) => void save({ artZoom: v })}
            />
            <SliderRow
              id="em:x"
              label="Horizontal"
              value={game.artAlignX ?? 50}
              min={0}
              max={100}
              step={5}
              format={(v) => `${v}%`}
              onChange={(v) => void save({ artAlignX: v })}
            />
            <SliderRow
              id="em:y"
              label="Vertical"
              value={game.artAlignY ?? 50}
              min={0}
              max={100}
              step={5}
              format={(v) => `${v}%`}
              onChange={(v) => void save({ artAlignY: v })}
            />
            <ActionRow id="em:reset" icon={RotateCcw} label="Centralizar de novo" hint="Centralizar" onConfirm={() => void save({ artZoom: 1, artAlignX: 50, artAlignY: 50 })} />
          </FormSection>
          <FormSection title="Informações">
            <TextRow id="em:title" icon={Type} label="Título" value={game.title} onChange={(v) => v.trim() && void save({ title: v.trim(), sortKey: v.trim().toLowerCase() }, "Título atualizado")} />
            <TextRow
              id="em:trailer"
              icon={Video}
              label="Trailer (link do YouTube)"
              value={game.trailerUrl ?? ""}
              placeholder="Automático"
              onChange={(v) => void save({ trailerUrl: v.trim() || null }, "Trailer atualizado")}
            />
          </FormSection>
        </div>
        <aside class="editor-preview" aria-label="Prévia">
          <div class="editor-hero glass">
            {hero && (
              <div
                class="editor-hero-art"
                style={{
                  backgroundImage: `url("${hero}")`,
                  backgroundPosition: `${game.artAlignX ?? 50}% ${game.artAlignY ?? 50}%`,
                  transform: `scale(${game.artZoom || 1})`,
                }}
              />
            )}
            {logo ? <img class="editor-logo" src={logo} alt="" /> : <span class="t-title editor-logo">{game.title}</span>}
          </div>
          <div class="tile editor-tile">
            <div class="tile-art">{card ? <img src={card} alt="" /> : <div class="tile-fallback">{game.title}</div>}</div>
          </div>
        </aside>
      </div>
    </Page>
  );
}
