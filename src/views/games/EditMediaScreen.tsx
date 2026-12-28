import { useEffect, useState } from "preact/hooks";
import { Music, Download, Image as ImageIcon, RotateCcw, Type, Video } from "lucide-preact";
import type { ArtworkSlot, GameRecord } from "../../types";
import type { ScreenProps } from "../../shell/Outlet";
import * as api from "../../api/tauri";
import { localizeError, t, type TranslationKey } from "../../i18n";
import { useScreenActions } from "../../nav/dispatch";
import { focusedId } from "../../nav/focus";
import { pushScreen } from "../../nav/router";
import { games, resolveGameArtwork, saveGameRecord } from "../../state/appStore";
import { ActionRow, FormSection, SliderRow, TextRow } from "../../ui/form";
import { useHints } from "../../ui/hints";
import { Page } from "../../ui/Page";
import { pushToast } from "../../ui/toast";

type Slot = "boxArtPath" | "heroPath" | "logoPath" | "bannerPath" | "iconPath";

const SLOT_DEFS: Array<{ key: Slot; apiSlot: ArtworkSlot; labelKey: TranslationKey; descKey: TranslationKey }> = [
  { key: "boxArtPath", apiSlot: "cover", labelKey: "editMedia.slot.cover.label", descKey: "editMedia.slot.cover.desc" },
  { key: "heroPath", apiSlot: "hero", labelKey: "editMedia.slot.hero.label", descKey: "editMedia.slot.hero.desc" },
  { key: "logoPath", apiSlot: "logo", labelKey: "editMedia.slot.logo.label", descKey: "editMedia.slot.logo.desc" },
  { key: "bannerPath", apiSlot: "banner", labelKey: "editMedia.slot.banner.label", descKey: "editMedia.slot.banner.desc" },
  { key: "iconPath", apiSlot: "icon", labelKey: "editMedia.slot.icon.label", descKey: "editMedia.slot.icon.desc" },
];

const imageFilter = () => [{ name: t("editMedia.imageFilter"), extensions: ["png", "jpg", "jpeg", "webp", "gif"] }];

function fileName(p?: string | null): string {
  if (!p) return "";
  if (p.startsWith("http")) return t("common.fromInternet");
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
    if (gameId) void api.getGameTheme(gameId).then(tr => { if (live) setTheme(tr); }).catch(() => {});
    return () => { live = false; };
  }, [gameId]);

  const save = async (patch: Partial<GameRecord>, msg?: string) => {
    if (!game) return;
    try {
      const latest = games.value.find((g) => g.id === game.id) ?? game;
      await saveGameRecord({ ...latest, ...patch });
      if (msg) pushToast({ kind: "success", title: msg, body: latest.title });
    } catch (e) {
      pushToast({ kind: "error", title: t("common.couldNotSave"), body: localizeError(e) });
    }
  };

  // X on an art row clears it.
  useScreenActions((a) => {
    if (!game) return false;
    const slot = SLOT_DEFS.find((s) => focusedId.value === `em:${s.key}`);
    if (a === "select" && slot) {
      void pick(slot.key, t(slot.labelKey));
      return true;
    }
    if (a !== "options") return false;
    if (focusedId.value === "em:music" && game.soundbitePath) {
      void save({ soundbitePath: null }, t("editMedia.autoMusicRestored"));
      return true;
    }
    if (!slot || !game[slot.key]) return false;
    void save({ [slot.key]: null } as Partial<GameRecord>, t("editMedia.artRemoved", { label: t(slot.labelKey) }));
    return true;
  });
  const onArtRow = SLOT_DEFS.some((s) => focusedId.value === `em:${s.key}`);
  useHints([
    { action: "options", label: focusedId.value === "em:music" ? t("editMedia.restoreAutoHint") : t("editMedia.removeArtHint") },
    ...(onArtRow ? [{ action: "select" as const, label: t("editMedia.pcFileHint") }] : []),
  ]);

  if (!game) {
    return (
      <Page title={t("editMedia.title")}>
        <p class="t-body">{t("common.gameNotFoundDot")}</p>
      </Page>
    );
  }

  const pick = async (slot: Slot, label: string) => {
    const path = await api.pickFile(imageFilter());
    if (path) await save({ [slot]: path } as Partial<GameRecord>, t("editMedia.artUpdated", { label }));
    else if (!api.isTauriRuntime()) pushToast({ kind: "info", title: t("common.filePickerDesktopOnly") });
  };

  const findMusic = async () => {
    if (finding) return;
    setFinding(true);
    try {
      const track = await api.getGameTheme(game.id,true,true);
      setTheme(track);
      pushToast(track
        ? { kind:"success", title:t("editMedia.musicOfflineTitle"), body:track.title }
        : { kind:"info", title:t("editMedia.noMusicConfirmedTitle"), body:t("editMedia.noMusicConfirmedBody") });
    } catch {
      pushToast({kind:"error", title:t("editMedia.musicSearchError")});
    } finally { setFinding(false); }
  };

  const scrape = async () => {
    setBusy(true);
    try {
      const next = await api.scrapeGameMedia(game.id, "auto");
      if (next) {
        games.value = games.value.map((g) => (g.id === next.id ? next : g));
        pushToast({ kind: "success", title: t("editMedia.mediaDownloadedTitle"), body: t("editMedia.mediaDownloadedBody") });
      } else {
        pushToast({ kind: "info", title: t("editMedia.nothingNewTitle"), body: game.title });
      }
    } catch (e) {
      pushToast({ kind: "error", title: t("editMedia.scrapeFailedTitle"), body: localizeError(e) });
    } finally {
      setBusy(false);
    }
  };

  const card = resolveGameArtwork(game, "card");
  const hero = resolveGameArtwork(game, "hero");
  const logo = resolveGameArtwork(game, "logo");

  return (
    <Page kicker={t("editMedia.title")} title={game.title}>
      <div class="editor">
        <div class="editor-form">
          <FormSection title={t("editMedia.artSection")} desc={t("editMedia.artSectionDesc")}>
            <ActionRow
              id="em:scrape"
              icon={Download}
              label={busy ? t("editMedia.searching") : t("editMedia.downloadAuto")}
              desc={t("editMedia.downloadAutoDesc")}
              disabled={busy}
              autoFocus
              hint={t("common.download")}
              onConfirm={() => void scrape()}
            />
            {SLOT_DEFS.map((s) => {
              const label = t(s.labelKey);
              return (
                <ActionRow
                  key={s.key}
                  id={`em:${s.key}`}
                  icon={ImageIcon}
                  label={label}
                  desc={t(s.descKey)}
                  value={fileName(game[s.key]) || t("common.none")}
                  hint={t("editMedia.onlineGalleryHint")}
                  onConfirm={() =>
                    pushScreen("artwork-picker", {
                      gameId: game.id,
                      slotKey: s.key,
                      apiSlot: s.apiSlot,
                      label,
                    })
                  }
                />
              );
            })}
          </FormSection>
          {game.provider !== "windows_app" && <FormSection title={t("editMedia.gameMusicSection")} desc={t("editMedia.gameMusicDesc")}>
            <ActionRow id="em:music" icon={Music} label={t("editMedia.chooseMusic")} hint={t("common.chooseFile")}
              desc={fileName(game.soundbitePath) || theme?.title || t("editMedia.musicFetchedOnSelect")}
              onConfirm={async () => {
                const path = await api.pickFile([{name:t("editMedia.audioFilter"),extensions:["mp3","ogg","m4a","wav","flac","opus"]}]);
                if (path) await save({soundbitePath:path}, t("editMedia.musicUpdated"));
              }} />
            {!game.soundbitePath && !theme && <ActionRow id="em:download" icon={Download}
              label={finding ? t("editMedia.searchingMusic") : t("editMedia.downloadGameMusic")} disabled={finding}
              desc={t("editMedia.downloadGameMusicDesc")}
              onConfirm={() => void findMusic()} />}
          </FormSection>}
          <FormSection title={t("editMedia.framingSection")}>
            <SliderRow
              id="em:zoom"
              label={t("editMedia.zoom")}
              value={game.artZoom || 1}
              min={1}
              max={2}
              step={0.05}
              format={(v) => `${Math.round(v * 100)}%`}
              onChange={(v) => void save({ artZoom: v })}
            />
            <SliderRow
              id="em:x"
              label={t("editMedia.horizontal")}
              value={game.artAlignX ?? 50}
              min={0}
              max={100}
              step={5}
              format={(v) => `${v}%`}
              onChange={(v) => void save({ artAlignX: v })}
            />
            <SliderRow
              id="em:y"
              label={t("editMedia.vertical")}
              value={game.artAlignY ?? 50}
              min={0}
              max={100}
              step={5}
              format={(v) => `${v}%`}
              onChange={(v) => void save({ artAlignY: v })}
            />
            <ActionRow id="em:reset" icon={RotateCcw} label={t("editMedia.recenter")} hint={t("editMedia.recenterHint")} onConfirm={() => void save({ artZoom: 1, artAlignX: 50, artAlignY: 50 })} />
          </FormSection>
          <FormSection title={t("editMedia.infoSection")}>
            <TextRow id="em:title" icon={Type} label={t("editMedia.titleField")} value={game.title} onChange={(v) => v.trim() && void save({ title: v.trim(), sortKey: v.trim().toLowerCase() }, t("editMedia.titleUpdated"))} />
            <TextRow
              id="em:trailer"
              icon={Video}
              label={t("editMedia.trailerField")}
              value={game.trailerUrl ?? ""}
              placeholder={t("common.auto")}
              onChange={(v) => void save({ trailerUrl: v.trim() || null }, t("editMedia.trailerUpdated"))}
            />
          </FormSection>
        </div>
        <aside class="editor-preview" aria-label={t("editMedia.previewAria")}>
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
