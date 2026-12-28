import { Bookmark, CloudUpload, BadgeCheck, Clock3, SlidersHorizontal, Sofa, Star, EyeOff, Eye, Heart, HeartOff, Image, Info, Play } from "lucide-preact";
import type { ScreenProps } from "../../shell/Outlet";
import { closeScreen, pushScreen } from "../../nav/router";
import { games, saveGameRecord, toggleFavoriteGame, settings, updateSettingsPatch } from "../../state/appStore";
import { supportsOptions } from "../../state/organizer";
import { askText } from "../../ui/keyboard";
import { PickerRow, ToggleRow } from "../../ui/form";
import { MenuRow } from "../../ui/controls";
import { useHints } from "../../ui/hints";
import * as api from "../../api/tauri";
import { localizeError, t } from "../../i18n";
import { pushToast } from "../../ui/toast";
import { openEditMedia, openGameDetails, playGame } from "./gameActions";

/** X on a game: what you can do with it. */
export function GameOptionsSheet({ entry }: ScreenProps) {
  const game = games.value.find((g) => g.id === entry.params.gameId);
  const s = settings.value;
  const pausedGames = settings.value.hudPauseGameIds ?? [];
  const close = () => closeScreen(entry.key);
  useHints([]);
  if (!game) {
    return (
      <>
        <div class="screen-overlay" onClick={close} />
        <aside class="sheet panel-strong">
          <div class="t-title">{t("common.gameNotFound")}</div>
        </aside>
      </>
    );
  }
  const later = s.playLater.includes(game.id);
  const done = s.completedGames.includes(game.id);
  const args = s.launchOptions[game.id] || "";
  const editOptions = async () => {
    const raw = await askText({ title: t("gameOptions.launchOptionsTitle"), initial:args, placeholder: t("gameOptions.launchOptionsPlaceholder"), maxLength:512, submitLabel: t("common.save") });
    if (raw === null) return;
    const value = raw.trim();
    if (new TextEncoder().encode(value).length > 512 || value.split('"').length % 2 === 0 || /[\x00-\x1f]/.test(value)) {
      pushToast({kind:"error",title:t("gameOptions.invalidOptionsTitle"),body:t("gameOptions.invalidOptionsBody")});
      return;
    }
    const launchOptions = { ...settings.peek().launchOptions };
    if (value) launchOptions[game.id] = value; else delete launchOptions[game.id];
    await updateSettingsPatch({launchOptions});
  };
  return (
    <>
      <div class="screen-overlay" onClick={close} />
      <aside class="sheet panel-strong" aria-label={t("gameOptions.ariaLabel", { title: game.title })}>
        <div class="menu-title">
          <div class="t-label">{game.platformLabel}</div>
          <div class="t-title">{game.title}</div>
        </div>
        <MenuRow
          id="go:play"
          icon={Play}
          label={t("common.play")}
          autoFocus
          onConfirm={() => {
            close();
            void playGame(game);
          }}
        />
        <MenuRow
          id="go:details"
          icon={Info}
          label={t("common.details")}
          onConfirm={() => {
            close();
            openGameDetails(game);
          }}
        />
        <MenuRow
          id="go:fav"
          icon={game.favorite ? HeartOff : Heart}
          label={game.favorite ? t("gameOptions.removeFavorite") : t("game.addFavorite")}
          onConfirm={() => void toggleFavoriteGame(game.id)}
        />
        {game.provider !== "windows_app" && <>
          <MenuRow id="go:history" icon={Clock3} label={t("gameOptions.sessionHistory")} onConfirm={() => {
            close();
            pushScreen("session-history", { gameId: game.id, gameTitle: game.title }, { single: false });
          }} />
          <MenuRow id="go:saves" icon={CloudUpload} label={t("gameOptions.saveBackups")} onConfirm={() => {
            close();
            pushScreen("game-saves", { gameId: game.id }, { single: false });
          }} />
          <MenuRow id="go:later" icon={Bookmark} label={later ? t("gameOptions.removePlayLater") : t("tile.playLater")}
            value={later ? t("organizer.inQueue") : undefined}
            onConfirm={() => void updateSettingsPatch({ playLater: later ? s.playLater.filter(id => id !== game.id) : [...s.playLater,game.id] })} />
          <MenuRow id="go:done" icon={BadgeCheck} label={done ? t("gameOptions.unmarkCompleted") : t("gameOptions.markCompleted")}
            value={done ? t("tile.completed") : undefined}
            onConfirm={() => void updateSettingsPatch({ completedGames:done ? s.completedGames.filter(id=>id !== game.id) : [...s.completedGames,game.id] })} />
          <PickerRow id="go:couch" group="menu" label={t("organizer.couchPlayers")} icon={Sofa}
            value={
              game.maxLocalPlayers && game.maxLocalPlayers >= 2
                ? String(game.maxLocalPlayers)
                : (game.playModes ?? []).some((m) => m === "coop_local" || m === "pvp_local" || m === "shared_screen")
                  ? "2"
                  : (game.playModes ?? []).includes("single") && game.playModesCheckedAt
                    ? "1"
                    : "auto"
            }
            options={[
              { id: "auto", label: t("common.auto") },
              { id: "1", label: t("gameOptions.couchOnlyOne") },
              ...Array.from(
                new Set([
                  2,
                  4,
                  6,
                  8,
                  ...(game.maxLocalPlayers && game.maxLocalPlayers >= 2 ? [game.maxLocalPlayers] : []),
                ]),
              )
                .sort((a, b) => a - b)
                .map((n) => ({ id: String(n), label: t("gameOptions.couchUpTo", { count: n }) })),
            ]}
            onChange={(v) => {
              const max = v === "auto" ? null : Number(v);
              void api.setGameCouchPlayers(game.id, max).then((updated) => {
                games.value = games.peek().map((item) => (item.id === updated.id ? updated : item));
                if (max === null) {
                  void api.fillPlayModes(false).then(async (changed) => {
                    if (changed > 0) {
                      const fresh = await api.listGames().catch(() => null);
                      if (fresh) games.value = fresh;
                    }
                  }).catch(() => {});
                }
                pushToast({
                  kind: "success",
                  title: t("gameOptions.couchUpdatedTitle"),
                  body: max === null
                    ? t("gameOptions.couchUpdatedAuto")
                    : max === 1
                      ? t("gameOptions.couchUpdatedOne", { title: game.title })
                      : t("gameOptions.couchUpdatedMany", { title: game.title, count: max }),
                });
              }).catch((err) => {
                pushToast({ kind: "error", title: t("common.couldNotSave"), body: localizeError(err) });
              });
            }} />
          <PickerRow id="go:rating" group="menu" label={t("tile.myRating")} icon={Star}
            value={String(s.gameRatings[game.id] || 0)} options={Array.from({length:6},(_,i)=>({id:String(i),label:i ? "★".repeat(i) : t("gameOptions.noRating")}))}
            onChange={v => {
              const gameRatings = {...s.gameRatings};
              if (+v) gameRatings[game.id] = +v; else delete gameRatings[game.id];
              void updateSettingsPatch({gameRatings});
            }} />
          {supportsOptions(game) && <MenuRow id="go:args" icon={SlidersHorizontal} label={t("gameOptions.launch")}
            hint={t("gameOptions.editOptions")} value={args ? t("common.customFem") : t("common.default")} onConfirm={() => void editOptions()} />}
          {supportsOptions(game) && <p class="t-caption" style={{padding:"0 1rem",overflowWrap:"anywhere"}}>
            {args && <b>{args} · </b>}
            {game.provider === "steam" ? t("gameOptions.steamArgsNote") : t("gameOptions.directArgsNote")} {t("gameOptions.clearToReset")}
          </p>}
        </>}
        <MenuRow
          id="go:media"
          icon={Image}
          label={t("tile.editMedia")}
          onConfirm={() => {
            close();
            openEditMedia(game);
          }}
        />
        {game.provider !== "windows_app" && game.provider !== "emulator" && (
          <ToggleRow
            id="go:hud-pause"
            group="menu"
            label={t("gameOptions.hudPause")}
            desc={t("gameOptions.hudPauseDesc")}
            value={pausedGames.includes(game.id)}
            onChange={(on) => void updateSettingsPatch({
              hudPauseGameIds: on ? [...pausedGames, game.id] : pausedGames.filter(id => id !== game.id),
            })}
          />
        )}
        <div class="menu-sep" />
        <MenuRow
          id="go:hide"
          icon={game.hidden ? Eye : EyeOff}
          label={game.hidden ? t("gameOptions.showInLibrary") : t("gameOptions.hideFromLibrary")}
          onConfirm={() => {
            close();
            void saveGameRecord({ ...game, hidden: !game.hidden }).then(() =>
              pushToast({ kind: "success", title: game.hidden ? t("gameOptions.unhiddenToast") : t("gameOptions.hiddenToast"), body: game.title }),
            );
          }}
        />
      </aside>
    </>
  );
}
