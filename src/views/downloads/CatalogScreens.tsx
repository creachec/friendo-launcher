import { useEffect, useRef, useState } from "preact/hooks";
import { Download, Library, RefreshCw, Search, ShoppingCart, Star } from "lucide-preact";
import * as api from "../../api/tauri";
import { isTranslationKey, locale, t } from "../../i18n";
import { useFocusable } from "../../nav/focus";
import { pushScreen } from "../../nav/router";
import type { ScreenProps } from "../../shell/Outlet";
import { libraryGames } from "../../state/appStore";
import { downloadSources } from "../../state/downloads";
import type { CatalogDetails, CatalogGame, CatalogShelf, DownloadOption, GameRecord } from "../../types";
import { Button } from "../../ui/controls";
import { ActionRow, FormSection } from "../../ui/form";
import { useHints } from "../../ui/hints";
import { askText } from "../../ui/keyboard";
import { Page } from "../../ui/Page";
import { openGameDetails } from "../games/gameActions";
import { ReadBlock } from "../games/GamePage";
import { OptionRows } from "./DownloadsScreen";

const plainTitle = (t: string) => t.toLowerCase().replace(/[^\p{L}\p{N}]+/gu, "");

/** The same game in the library, by Steam id or by name. */
export function ownedGame(game: { appId: number; title: string }, library: GameRecord[]): GameRecord | undefined {
  const title = plainTitle(game.title);
  return library.find((g) => g.provider === "steam" && g.providerGameId === String(game.appId)) ?? library.find((g) => title !== "" && plainTitle(g.title) === title);
}

function CatalogTile({ game, group }: { game: CatalogGame; group: string }) {
  const { ref, props } = useFocusable<HTMLButtonElement>({
    id: `cat:${group}:${game.appId}`,
    group: `cat:${group}`,
    onConfirm: () => pushScreen("catalog-game", { appId: game.appId, title: game.title, image: game.image }, { single: false }),
  });
  const [failed, setFailed] = useState(false);
  const owned = ownedGame(game, libraryGames.value);
  return (
    <button ref={ref} {...props} type="button" class="cat-tile" data-hint-confirm={t("organizer.viewGame")}>
      <span class="cat-art">{failed ? <span class="cat-name">{game.title}</span> : <img src={game.image} alt="" loading="lazy" draggable={false} onError={() => setFailed(true)} />}</span>
      <span class="cat-title">{game.title}</span>
      <span class="t-caption">{owned ? t("downloads.inYourLibrary") : [game.price, game.discount ? `-${game.discount}%` : ""].filter(Boolean).join(" · ") || t("catalog.noPrice")}</span>
    </button>
  );
}

/** Games to discover, inside Downloads. */
export function Discover() {
  const [shelves, setShelves] = useState<CatalogShelf[] | "error" | null>(null);
  const [query, setQuery] = useState("");
  const [found, setFound] = useState<CatalogGame[] | "error" | null>(null);
  const latest = useRef("");
  const shelvesGen = useRef(0);
  const lang = locale.value;
  const load = () => {
    const gen = ++shelvesGen.current;
    setShelves(null);
    api.catalogShelves().then(
      (list) => {
        if (shelvesGen.current === gen) setShelves(list);
      },
      () => {
        if (shelvesGen.current === gen) setShelves("error");
      },
    );
  };
  useEffect(() => {
    load();
    return () => {
      shelvesGen.current += 1;
    };
  }, [lang]);
  const edit = async () => {
    const next = (await askText({ title: t("catalog.searchTitle"), initial: query, placeholder: t("playerHub.gameNamePlaceholder"), submitLabel: t("common.search") }))?.trim();
    if (next === undefined) return;
    latest.current = next;
    setQuery(next);
    setFound(null);
    if (!next) return;
    const result = await api.catalogSearch(next).catch(() => "error" as const);
    if (latest.current === next) setFound(result);
  };
  return (
    <>
      <FormSection title={t("search.discoverGames")} desc={t("catalog.discoverDesc")}>
        <ActionRow id="cat:query" icon={Search} label={query || t("catalog.searchTitle")} hint={t("common.type")} onConfirm={() => void edit()} />
      </FormSection>
      {query ? (
        <>
          {!found && <p class="t-body" role="status">{t("editMedia.searching")}</p>}
          {found === "error" && <p class="t-body" role="alert">{t("catalog.storeError")}</p>}
          {Array.isArray(found) && !found.length && <p class="t-body" role="status">{t("search.noResults", { query })}</p>}
          {Array.isArray(found) && <div class="cat-grid">{found.map((g) => <CatalogTile key={g.appId} game={g} group="found" />)}</div>}
        </>
      ) : (
        <>
          {!shelves && <p class="t-body" role="status">{t("catalog.loadingLists")}</p>}
          {shelves === "error" && <ActionRow id="cat:retry" icon={RefreshCw} label={t("catalog.loadListsRetry")} hint={t("catalog.tryHint")} onConfirm={load} />}
          {Array.isArray(shelves) && shelves.map((s) => {
            const key = `catalog.shelf.${s.id}`;
            const shelfTitle = isTranslationKey(key) ? t(key) : s.title;
            return (
              <section key={s.id} class="cat-shelf">
                <h2 class="t-title">{shelfTitle}</h2>
                <div class="cat-grid">{s.games.map((g) => <CatalogTile key={g.appId} game={g} group={s.id} />)}</div>
              </section>
            );
          })}
        </>
      )}
    </>
  );
}

export function CatalogGameScreen({ entry }: ScreenProps) {
  const appId = Number(entry.params.appId);
  const title = String(entry.params.title ?? "");
  const [details, setDetails] = useState<CatalogDetails | null | "loading">("loading");
  const [options, setOptions] = useState<DownloadOption[] | "error" | null>(null);
  const sources = downloadSources.value;
  const lang = locale.value;
  useHints([]);
  useEffect(() => {
    let alive = true;
    api.catalogDetails(appId).then((d) => alive && setDetails(d), () => alive && setDetails(null));
    return () => {
      alive = false;
    };
  }, [appId, lang]);
  const [optionsAttempt, setOptionsAttempt] = useState(0);
  useEffect(() => {
    let alive = true;
    setOptions(null);
    api.catalogDownloadOptions(appId, title).then(
      (o) => alive && setOptions(o),
      () => alive && setOptions("error"),
    );
    return () => {
      alive = false;
    };
  }, [appId, title, sources, optionsAttempt]);
  const d = details === "loading" ? null : details;
  const owned = ownedGame({ appId, title }, libraryGames.value);
  const facts = [d?.developer, d?.release, ...(d?.genres ?? [])].filter(Boolean).join(" · ");
  return (
    <Page class="cat-page" kicker={t("catalog.kicker")} title={title}>
      <div class="cat-head">
        <img class="cat-hero" src={String(entry.params.image ?? "")} alt="" draggable={false} />
        <div>
          {facts && <p class="t-caption">{facts}</p>}
          <p class="t-body">{d?.price ?? (details === "loading" ? t("common.loading") : t("catalog.priceUnavailable"))}{d?.score ? <> · <Star class="inline-icon" /> {d.score}/100 Metacritic</> : null}</p>
          <div class="hero-actions">
            {owned && <Button id="cg:owned" icon={Library} variant="primary" autoFocus label={t("catalog.openInLibrary")} onConfirm={() => openGameDetails(owned)} />}
            <Button id="cg:store" icon={ShoppingCart} autoFocus={!owned} label={t("catalog.viewOnSteam")} onConfirm={() => void api.openExternalUrl(`https://store.steampowered.com/app/${appId}/`)} />
            {!sources.length && <Button id="cg:sources" icon={Download} label={t("downloads.addOneSource")} onConfirm={() => pushScreen("downloads", { section: "sources" }, { single: false })} />}
          </div>
        </div>
      </div>
      {sources.length > 0 && (
        <FormSection title={t("downloads.inYourSources")} desc={Array.isArray(options) && options.length ? t("downloads.optionsDesc") : undefined}>
          {!options && <p class="t-body" role="status">{t("editMedia.searching")}</p>}
          {options === "error" && (
            <ActionRow id="cg:retry-sources" icon={RefreshCw} label={t("catalog.querySourcesError")} hint={t("catalog.tryHint")} onConfirm={() => setOptionsAttempt((n) => n + 1)} />
          )}
          {Array.isArray(options) && !options.length && <p class="t-body" role="status">{t("downloads.noSourceHasGame")}</p>}
          {Array.isArray(options) && <OptionRows options={options} gameId={null} />}
        </FormSection>
      )}
      {d?.description && <ReadBlock id="cg:about" title={t("game.about")}>{d.description}</ReadBlock>}
      {d && d.screenshots.length > 0 && (
        <FormSection title={t("catalog.imagesSection")}>
          <ActionRow id="cg:shots" label={t("catalog.viewImages", { count: d.screenshots.length })} onConfirm={() => pushScreen("viewer", { images: d.screenshots, index: 0 }, { overlay: true })} />
        </FormSection>
      )}
    </Page>
  );
}
