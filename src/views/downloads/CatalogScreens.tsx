import { useEffect, useState } from "preact/hooks";
import { Building2, Download, Gamepad2, Languages, Library, RefreshCw, ShoppingCart, Sofa, Star, ThumbsUp, WandSparkles } from "lucide-preact";
import * as api from "../../api/tauri";
import { locale, t } from "../../i18n";
import { pushScreen } from "../../nav/router";
import type { ScreenProps } from "../../shell/Outlet";
import { libraryGames, settings } from "../../state/appStore";
import { askStoreFor, presetFilters, storeCards } from "../../state/catalog";
import { downloadSources } from "../../state/downloads";
import { loadRecomps, recomps } from "../../state/steam";
import type { CatalogCard, CatalogDetails, DownloadOption } from "../../types";
import { Button } from "../../ui/controls";
import { ActionRow, FormSection } from "../../ui/form";
import { useHints } from "../../ui/hints";
import { Page } from "../../ui/Page";
import { openGameDetails } from "../games/gameActions";
import { ReadBlock } from "../games/GamePage";
import { Clip, CoverArt, ownedGame } from "./catalogUi";
import { OptionRows } from "./DownloadsScreen";

/** A game of the catalogue: what it is, and every way of getting it. */
export function CatalogGameScreen({ entry }: ScreenProps) {
  const card = entry.params.card as CatalogCard;
  const { appId, title, platform } = card;
  const pc = appId !== null;
  const [details, setDetails] = useState<CatalogDetails | null | "loading">("loading");
  const [options, setOptions] = useState<DownloadOption[] | "error" | null>(null);
  const sources = downloadSources.value;
  const lang = locale.value;
  useHints([]);
  useEffect(() => {
    if (!recomps.peek()) void loadRecomps().catch(() => {});
  }, []);
  useEffect(() => {
    if (appId === null) return setDetails(null);
    let alive = true;
    void askStoreFor([appId]).catch(() => {});
    api.catalogDetails(appId).then((d) => alive && setDetails(d), () => alive && setDetails(null));
    return () => {
      alive = false;
    };
  }, [appId, lang]);
  const [optionsAttempt, setOptionsAttempt] = useState(0);
  useEffect(() => {
    let alive = true;
    setOptions(null);
    api.catalogDownloadOptions(appId, title, platform).then(
      (o) => alive && setOptions(o),
      () => alive && setOptions("error"),
    );
    return () => {
      alive = false;
    };
  }, [appId, title, platform, sources, optionsAttempt]);
  const d = details === "loading" ? null : details;
  const owned = ownedGame({ appId, title }, libraryGames.value);
  const store = appId !== null ? storeCards.value.get(appId) : undefined;
  const recomp = recomps.value?.find((r) => plain(r.game) === plain(title) && (pc ? r.steamAppId === appId : true));
  const facts = [card.platformName, d?.developer ?? card.developer, d?.release ?? card.year, ...(d?.genres ?? card.genres)].filter(Boolean).join(" · ");
  const studio = card.developer;
  return (
    <>
      <div class="cg-back" aria-hidden="true">
        {pc && <img src={store?.hero ?? d?.hero ?? store?.image ?? card.image ?? ""} alt="" onError={(e) => (e.currentTarget.style.display = "none")} />}
        {store?.clip && !settings.value.reduceMotion && <Clip key={store.clip} src={store.clip} />}
      </div>
      <Page class="cat-page" kicker={card.platformName ?? t("catalog.kicker")} title={title}>
        <div class="cat-head" data-console={pc ? undefined : ""}>
          <div class="cat-art"><CoverArt card={card} /></div>
          <div class="cg-facts">
            {facts && <p class="t-body">{facts}</p>}
            <div class="cg-tags">
              {card.players > 0 && <span><Sofa />{card.players > 1 ? t("explore.couchUpTo", { count: card.players }) : t("explore.couch")}</span>}
              {card.features.includes("controller") && <span><Gamepad2 />{t("explore.feature.controller")}</span>}
              {card.features.includes("ptBr") && <span><Languages />{t(card.features.includes("ptBrAudio") ? "explore.feature.ptBrAudio" : "explore.feature.ptBr")}</span>}
              {(card.score ?? 0) > 0 && <span><ThumbsUp />{t("catalog.liked", { pct: card.score! })}</span>}
              {d?.score ? <span><Star />{d.score}/100 Metacritic</span> : null}
            </div>
            {pc && <p class="cg-price">{d?.price ?? store?.price ?? (details === "loading" ? t("common.loading") : t("catalog.priceUnavailable"))}{store?.discount ? <b>-{store.discount}%</b> : null}</p>}
            <div class="hero-actions">
              {owned && <Button id="cg:owned" icon={Library} variant="primary" autoFocus label={t("catalog.openInLibrary")} onConfirm={() => openGameDetails(owned)} />}
              {recomp && <Button id="cg:recomp" icon={WandSparkles} variant={owned ? undefined : "primary"} autoFocus={!owned} label={t("catalog.hasRecomp")} onConfirm={() => pushScreen("recomp", { id: recomp.id }, { single: false })} />}
              {pc && <Button id="cg:store" icon={ShoppingCart} autoFocus={!owned && !recomp} label={t("catalog.viewOnSteam")} onConfirm={() => void api.openExternalUrl(`https://store.steampowered.com/app/${appId}/`)} />}
              {!sources.length && <Button id="cg:sources" icon={Download} label={t("downloads.addOneSource")} onConfirm={() => pushScreen("downloads", { section: "sources" }, { single: false })} />}
              {studio && <Button id="cg:studio" icon={Building2} label={t("explore.moreFrom", { name: studio })} onConfirm={() => {
                presetFilters({ mode: pc ? "pc" : "consoles", developers: [studio] });
                pushScreen("downloads", { section: "discover" });
              }} />}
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
    </>
  );
}

const plain = (s: string) => s.toLowerCase().replace(/[^\p{L}\p{N}]+/gu, "");
