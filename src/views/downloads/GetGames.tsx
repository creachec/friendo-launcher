import { useEffect, useState } from "preact/hooks";
import { Compass, Dices, Download, RefreshCw } from "lucide-preact";
import * as api from "../../api/tauri";
import { isTranslationKey, locale, t } from "../../i18n";
import { pushScreen } from "../../nav/router";
import { askStoreFor, catalogTotal, openCatalog, presetFilters, surprise } from "../../state/catalog";
import { activeDownloadsCount, downloads } from "../../state/downloads";
import { loadSteam, steamActive, steamLibrary } from "../../state/steam";
import type { CatalogShelf } from "../../types";
import { Button } from "../../ui/controls";
import { ActionRow } from "../../ui/form";
import { Shelf } from "../../ui/Tile";
import { Banner } from "./Banner";
import { cardOf, CatalogTile, clipAfter, DoorCard, openCatalogGame } from "./catalogUi";
import { QueueRow } from "./DownloadsScreen";
import "../../ui/downloads.css";

const open = (section: string) => pushScreen("downloads", { section });
const explore = (patch: Parameters<typeof presetFilters>[0]) => {
  presetFilters(patch);
  open("discover");
};

/** The store lists, kept so that coming back to the section does not blink. */
let shelvesOf = "";
let kept: CatalogShelf[] = [];

/** "Baixar jogos": the section of the home screen where games come from. */
export function GetGames() {
  const lang = locale.value;
  const [shelves, setShelves] = useState<CatalogShelf[] | "error" | null>(shelvesOf === lang ? kept : null);
  const [attempt, setAttempt] = useState(0);
  useEffect(() => {
    openCatalog();
    if (!steamLibrary.peek()) void loadSteam().catch(() => {});
    return () => clipAfter(null);
  }, []);
  useEffect(() => {
    if (shelvesOf === lang && kept.length) {
      setShelves(kept);
      return;
    }
    let alive = true;
    setShelves(null);
    api.catalogShelves().then(
      (list) => {
        kept = list;
        shelvesOf = lang;
        if (alive) setShelves(list);
        void askStoreFor(list.flatMap((s) => s.games.map((g) => g.appId))).catch(() => {});
      },
      () => alive && setShelves("error"),
    );
    return () => {
      alive = false;
    };
  }, [lang, attempt]);
  const active = downloads.value.items.filter((i) => i.status !== "completed").slice(0, 3);
  const running = activeDownloadsCount.value + steamActive.value.length;
  const steam = steamLibrary.value;
  const waiting = steam?.games.filter((g) => g.state === "notInstalled").length ?? 0;
  const total = catalogTotal.value;
  return (
    <div class="get-games">
      <Banner tall art="discover" title={t("getGames.title")} text={total ? t("getGames.bodyCount", { count: total }) : t("getGames.body")}>
        <Button id="gg:explore" group="gg" variant="primary" autoFocus icon={Compass} label={t("getGames.explore")} onConfirm={() => open("discover")} />
        <Button id="gg:surprise" group="gg" icon={Dices} label={t("explore.surprise")} onConfirm={() => void surprise().then((c) => c && openCatalogGame(c)).catch(() => {})} />
        <Button id="gg:queue" group="gg" icon={Download} label={running ? t("home.downloadsCount", { count: running }) : t("downloads.nav.queue")} onConfirm={() => open("queue")} />
      </Banner>
      <div class="doors">
        <DoorCard id="gg:couch" art="couch" title={t("explore.couch")} text={t("getGames.couch")} onConfirm={() => explore({ players: 2 })} />
        <DoorCard id="gg:steam" art="steam" title={t("getGames.steamTitle")} text={waiting ? t("getGames.steamCount", { count: waiting }) : t("getGames.steam")} onConfirm={() => open("steam")} />
        <DoorCard id="gg:recomp" art="recomp" title={t("recomp.title")} text={t("getGames.recomp")} onConfirm={() => open("recomps")} />
        <DoorCard id="gg:classics" art="classics" title={t("getGames.classicsTitle")} text={t("getGames.classics")} onConfirm={() => explore({ mode: "consoles" })} />
      </div>
      {active.length > 0 && (
        <section class="gg-active">
          <h2 class="shelf-title">{t("downloads.inProgress")}</h2>
          <div class="form-list">{active.map((i) => <QueueRow key={i.id} item={i} />)}</div>
        </section>
      )}
      {shelves === "error" && <div class="section-pad"><ActionRow id="gg:retry" icon={RefreshCw} label={t("catalog.loadListsRetry")} hint={t("catalog.tryHint")} onConfirm={() => setAttempt((n) => n + 1)} /></div>}
      {Array.isArray(shelves) && shelves.map((s) => {
        const key = `catalog.shelf.${s.id}`;
        return (
          <Shelf key={s.id} title={isTranslationKey(key) ? t(key) : s.title}>
            {s.games.map((g) => <CatalogTile key={g.appId} card={cardOf(g)} group={s.id} />)}
          </Shelf>
        );
      })}
    </div>
  );
}
