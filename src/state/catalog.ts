import { computed, signal } from "@preact/signals";
import * as api from "../api/tauri";
import type { CatalogCard, CatalogFacets, CatalogFilters, CatalogMode, StoreCard } from "../types";

// ============================================================================
// "Baixar jogos": the filters, the games they bring and what the store says of
// the ones on screen. Module state, so leaving the screen and coming back finds
// the same search, the same games and the same place.
// ============================================================================

export const NO_FILTERS: CatalogFilters = {
  mode: "pc", text: "", sort: "popular", yearFrom: null, yearTo: null, genres: [], tags: [], features: [], platforms: [],
  developers: [], publishers: [], sources: [], players: 0, page: 0, developerText: "", publisherText: "",
};

export const catalogFilters = signal<CatalogFilters>(NO_FILTERS);
export const catalogItems = signal<CatalogCard[]>([]);
export const catalogTotal = signal<number | null>(null);
export const catalogFacets = signal<CatalogFacets | null>(null);
export const catalogState = signal<"idle" | "loading" | "error">("idle");
export const storeCards = signal<ReadonlyMap<number, StoreCard>>(new Map());

/** The lists a game must match; the text and the order are not "filters" to clear. */
export const activeFilterCount = computed(() => {
  const f = catalogFilters.value;
  return (
    f.genres.length + f.tags.length + f.features.length + f.platforms.length + f.developers.length + f.publishers.length + f.sources.length +
    Number(f.players > 1) + Number(f.yearFrom !== null || f.yearTo !== null)
  );
});

let run = 0;
let timer: ReturnType<typeof setTimeout> | undefined;

async function askStore(items: CatalogCard[]): Promise<void> {
  const known = storeCards.peek();
  const missing = items.flatMap((c) => (c.appId !== null && !known.has(c.appId) ? [c.appId] : []));
  if (!missing.length) return;
  const cards = await api.catalogCards(missing);
  if (!cards.length) return;
  const next = new Map(storeCards.peek());
  for (const c of cards) next.set(c.appId, c);
  storeCards.value = next;
}

async function load(page: number): Promise<void> {
  const mine = ++run;
  catalogState.value = "loading";
  try {
    const found = await api.catalogBrowse({ ...catalogFilters.peek(), page });
    if (mine !== run) return;
    catalogItems.value = page ? [...catalogItems.peek(), ...found.items] : found.items;
    catalogTotal.value = found.total;
    catalogFacets.value = found.facets;
    catalogState.value = "idle";
    void askStore(found.items);
  } catch {
    // The reason is already on screen.
    if (mine === run) catalogState.value = "error";
  }
}

export function reloadCatalog(): Promise<void> {
  if (catalogFilters.peek().page !== 0) {
    catalogFilters.value = { ...catalogFilters.peek(), page: 0 };
  }
  return load(0);
}

/** Changes the filters and searches again. Typing waits for a pause. */
export function setFilters(patch: Partial<CatalogFilters>, typing = false): void {
  catalogFilters.value = { ...catalogFilters.peek(), ...patch, page: 0 };
  clearTimeout(timer);
  if (typing) timer = setTimeout(() => void load(0), 140);
  else void load(0);
}

export function loadMore(): void {
  if (catalogState.peek() !== "idle") return;
  const have = catalogItems.peek().length;
  if (!have || have >= (catalogTotal.peek() ?? 0)) return;
  const page = catalogFilters.peek().page + 1;
  catalogFilters.value = { ...catalogFilters.peek(), page };
  void load(page);
}

type ListKey = "genres" | "tags" | "features" | "platforms" | "developers" | "publishers" | "sources";

export function toggleFilter(key: ListKey, id: string | number): void {
  const list = catalogFilters.peek()[key] as Array<string | number>;
  setFilters({ [key]: list.includes(id) ? list.filter((x) => x !== id) : [...list, id] });
}

export function clearFilters(): void {
  const { mode, sort, text } = catalogFilters.peek();
  setFilters({ ...NO_FILTERS, mode, sort, text });
}

/** PC and consoles share the genres, the players and the search. The rest belongs to one of them. */
export function setCatalogMode(mode: CatalogMode): void {
  const f = catalogFilters.peek();
  if (f.mode === mode) return;
  setFilters({
    mode, tags: [], features: [], platforms: [], developers: [], publishers: [], yearFrom: null, yearTo: null,
    sort: f.sort === "bestRated" || f.sort === "worstRated" ? "popular" : f.sort,
  });
}

/** Opens the catalogue already filtered (home shelves, "more from this studio"...). */
export function presetFilters(patch: Partial<CatalogFilters>): void {
  setFilters({ ...NO_FILTERS, ...patch });
}

/** A game the current filters bring, any of them. */
export async function surprise(): Promise<CatalogCard | null> {
  const total = catalogTotal.peek() ?? 0;
  if (!total) return null;
  // Deep in the list there are games nobody played: the draw stays near the top.
  const reach = Math.min(total, 1500);
  const found = await api.catalogBrowse({ ...catalogFilters.peek(), page: Math.floor(Math.random() * reach), pageSize: 1 });
  void askStore(found.items);
  return found.items[0] ?? null;
}

let refreshed = false;
/** First visit of the session: shows the games, then adds what the store has new. */
export function openCatalog(): void {
  if (catalogTotal.peek() === null) void load(0);
  if (refreshed) return;
  refreshed = true;
  void api.catalogRefresh().then((changed) => {
    // Not under the user's feet: only when still at the top of the list.
    if (changed && catalogFilters.peek().page === 0) void load(0);
  });
}

/** The console covers have a second home, for the ones the first does not answer. */
export function coverFallback(url: string): string | null {
  const m = /^https:\/\/thumbnails\.libretro\.com\/([^/]+)\/(.+)$/.exec(url);
  return m ? `https://raw.githubusercontent.com/libretro-thumbnails/${m[1].replaceAll("%20", "_")}/master/${m[2]}` : null;
}

const artOf = signal<ReadonlyMap<string, CatalogCard | null>>(new Map());
/**
 * The catalogue's picture for a game known only by its name (a download, a
 * recomp). Asks once per name; null while it is not known.
 */
export function cardByName(title: string, platform: string | null = null): CatalogCard | null {
  const key = `${platform ?? "pc"}:${title}`;
  const known = artOf.value.get(key);
  if (known !== undefined) return known;
  if (!asked.has(key)) {
    asked.add(key);
    void api
      .catalogBrowse({ ...NO_FILTERS, mode: platform ? "consoles" : "pc", platforms: platform ? [platform] : [], text: title, pageSize: 12 })
      .then((found) => {
        // "Hollow Knight" is not its sequel, even when the sequel sells more.
        const card = found.items.find((c) => plain(c.title) === plain(title)) ?? found.items[0] ?? null;
        artOf.value = new Map(artOf.peek()).set(key, card);
        if (card) void askStore([card]);
      })
      .catch(() => {});
  }
  return null;
}
const asked = new Set<string>();
const plain = (s: string) => s.toLowerCase().replace(/[^\p{L}\p{N}]+/gu, "");

/** The store's art for games the catalogue did not bring (the Steam library). */
export const askStoreFor = (appIds: number[]): Promise<void> => askStore(appIds.map((appId) => ({ appId }) as CatalogCard));
