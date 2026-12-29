import { signal, useComputed } from "@preact/signals";
import { useEffect, useRef, useState } from "preact/hooks";
import { ArrowRight, Info, Library, Search, ShoppingCart, Sofa, Users } from "lucide-preact";
import * as api from "../../api/tauri";
import { t } from "../../i18n";
import { useFocusable } from "../../nav/focus";
import { pushScreen } from "../../nav/router";
import { libraryGames, settings } from "../../state/appStore";
import { coverFallback, presetFilters, storeCards } from "../../state/catalog";
import type { CatalogCard, CatalogGame, GameRecord } from "../../types";
import { openMenu, type MenuItem } from "../../ui/MenuSheet";
import { openGameDetails } from "../games/gameActions";

// ============================================================================
// A game of the catalogue on screen: its tile, its clip, its menu.
// ============================================================================

const plainTitle = (s: string) => s.toLowerCase().replace(/[^\p{L}\p{N}]+/gu, "");

/** The same game in the library, by Steam id or by name. */
export function ownedGame(game: { appId: number | null; title: string }, library: GameRecord[]): GameRecord | undefined {
  const title = plainTitle(game.title);
  return library.find((g) => game.appId !== null && g.provider === "steam" && g.providerGameId === String(game.appId)) ?? library.find((g) => title !== "" && plainTitle(g.title) === title);
}

/** A game of the store lists as a card of the catalogue. */
export function cardOf(g: CatalogGame): CatalogCard {
  return {
    key: `s${g.appId}`, appId: g.appId, title: g.title, year: null, image: g.image, platform: null, platformName: null,
    players: 0, score: null, reviews: 0, features: [], genres: [], developer: null, publisher: null, sources: [],
  };
}

export const openCatalogGame = (card: CatalogCard) => pushScreen("catalog-game", { card }, { single: false });

/** Which tile shows its clip: the one that stayed in focus for a moment. */
const clipKey = signal<string | null>(null);
let clipTimer: ReturnType<typeof setTimeout> | undefined;
export function clipAfter(key: string | null, delay = 450): void {
  clearTimeout(clipTimer);
  clipKey.value = null;
  if (key && !settings.peek().reduceMotion) clipTimer = setTimeout(() => (clipKey.value = key), delay);
}

/** Whether this tile shows its clip now. Only the tile that starts or stops draws again. */
export function usePlaying(key: string): boolean {
  return useComputed(() => clipKey.value === key).value;
}

/** A few seconds of the game, with no sound, over its picture. Fades in only when it can play. */
export function Clip({ src, class: cls = "" }: { src: string; class?: string }) {
  const [on, setOn] = useState(false);
  const ref = useRef<HTMLVideoElement>(null);
  useEffect(() => {
    const v = ref.current;
    if (!v) return;
    // The `muted` attribute alone does not count for autoplay when it is set by script.
    v.muted = true;
    void v.play?.()?.catch?.(() => {});
    return () => {
      v.pause?.();
      v.removeAttribute("src");
      v.load?.();
    };
  }, [src]);
  return <video ref={ref} class={`clip ${cls}`} data-on={on ? "" : undefined} src={src} muted loop playsInline disablePictureInPicture aria-hidden="true" onPlaying={() => setOn(true)} onError={() => setOn(false)} />;
}

export function CoverArt({ card }: { card: CatalogCard }) {
  const store = card.appId !== null ? storeCards.value.get(card.appId) : undefined;
  const wanted = store?.image ?? card.image;
  const [step, setStep] = useState<{ of: string | null; src: string | null }>({ of: wanted, src: wanted });
  const src = step.of === wanted ? step.src : wanted;
  if (!src) {
    let hue = 0;
    for (const c of card.title) hue = (hue * 31 + c.charCodeAt(0)) % 360;
    return <span class="cat-blank" style={{ "--hue": String(hue) }}><b aria-hidden="true">{card.title.slice(0, 1)}</b><span>{card.title}</span></span>;
  }
  return (
    <>
      {card.appId === null && <img class="cat-blur" src={src} alt="" loading="lazy" draggable={false} aria-hidden="true" />}
      <img src={src} alt="" loading="lazy" decoding="async" draggable={false} onError={() => {
        const next = src === wanted && src !== card.image && card.image ? card.image : coverFallback(src);
        setStep({ of: wanted, src: next });
      }} />
    </>
  );
}

export function openCardMenu(card: CatalogCard): void {
  const owned = ownedGame(card, libraryGames.peek());
  const items: MenuItem[] = [{ id: "open", icon: Info, label: t("organizer.viewGame"), onConfirm: () => openCatalogGame(card) }];
  if (owned) items.push({ id: "library", icon: Library, label: t("catalog.openInLibrary"), onConfirm: () => openGameDetails(owned) });
  if (card.appId !== null) items.push({ id: "store", icon: ShoppingCart, label: t("catalog.viewOnSteam"), onConfirm: () => void api.openExternalUrl(`https://store.steampowered.com/app/${card.appId}/`) });
  const { developer } = card;
  if (developer) items.push({ id: "studio", icon: Search, label: t("explore.moreFrom", { name: developer }), onConfirm: () => {
    presetFilters({ mode: card.appId === null ? "consoles" : "pc", developers: [developer] });
    pushScreen("downloads", { section: "discover" });
  } });
  openMenu({ kicker: card.platformName ?? "PC", title: card.title, items });
}

export function CatalogTile({ card, group, index = 0, autoFocus, onFocus }: { card: CatalogCard; group: string; index?: number; autoFocus?: boolean; onFocus?: (index: number) => void }) {
  const key = `${group}:${card.key}`;
  const { ref, props } = useFocusable<HTMLButtonElement>({
    id: `cat:${group}:${card.appId ?? card.key}`,
    group: `cat:${group}`,
    autoFocus,
    onConfirm: () => openCatalogGame(card),
    onOptions: () => openCardMenu(card),
    onFocus: () => {
      clipAfter(card.appId !== null ? key : null);
      onFocus?.(index);
    },
  });
  const playing = usePlaying(key);
  const store = card.appId !== null ? storeCards.value.get(card.appId) : undefined;
  const owned = ownedGame(card, libraryGames.value);
  const free = card.features.includes("free");
  const meta = [card.platformName, card.year, card.genres[0]].filter(Boolean).join(" · ");
  return (
    <button ref={ref} {...props} type="button" class="cat-tile" data-console={card.appId === null ? "" : undefined} data-hint-confirm={t("organizer.viewGame")} data-hint-options={t("common.options")}>
      <span class="cat-art">
        <CoverArt card={card} />
        {playing && store?.clip && <Clip src={store.clip} />}
        <span class="cat-badges">
          {card.players > 1 && <span class="cat-badge" title={t("explore.couchUpTo", { count: card.players })}><Sofa />{card.players >= 4 ? "4+" : card.players}</span>}
          {store?.discount ? <span class="cat-badge sale">-{store.discount}%</span> : null}
        </span>
      </span>
      <span class="cat-title">{card.title}</span>
      <span class="cat-meta">
        {owned ? <span class="cat-own"><Library />{t("downloads.inYourLibrary")}</span>
          : card.sources.length ? <span class="cat-own"><Users />{card.sources.length === 1 ? card.sources[0] : t("explore.inSources", { count: card.sources.length })}</span>
          : <span>{meta}</span>}
        {!owned && (store?.price || free) && <span class="cat-price">{free ? t("explore.free") : store?.price}</span>}
      </span>
    </button>
  );
}

/** A picture with a title that opens a part of "Baixar jogos". */
export function DoorCard(p: { id: string; art: string; title: string; text: string; badge?: string | number; autoFocus?: boolean; big?: boolean; onConfirm: () => void }) {
  const { ref, props } = useFocusable<HTMLButtonElement>({ id: p.id, group: "doors", autoFocus: p.autoFocus, onConfirm: p.onConfirm });
  return (
    <button ref={ref} {...props} type="button" class={`door ${p.big ? "door-big" : ""}`} data-hint-confirm={t("common.open")}>
      <img src={`/art/${p.art}.webp`} alt="" draggable={false} />
      <span class="door-text">
        <span class="door-title">{p.title}{p.badge !== undefined && <span class="nav-badge">{p.badge}</span>}</span>
        <span class="door-desc">{p.text}</span>
      </span>
      <ArrowRight class="door-go" aria-hidden="true" />
    </button>
  );
}
