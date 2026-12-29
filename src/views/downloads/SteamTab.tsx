import { signal } from "@preact/signals";
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "preact/hooks";
import { ArrowDownWideNarrow, CloudDownload, HardDrive, Info, Play, RefreshCw, ShoppingCart } from "lucide-preact";
import * as api from "../../api/tauri";
import { compareLocale, t, type TranslationKey } from "../../i18n";
import { focusById, useFocusable } from "../../nav/focus";
import { formatPlayTime, libraryGames } from "../../state/appStore";
import { askStoreFor, storeCards } from "../../state/catalog";
import { formatBytes } from "../../state/downloads";

import { isSteamBusy, loadSteam, steamLibrary, steamPercent } from "../../state/steam";
import type { SteamGame } from "../../types";
import { Button, Chip } from "../../ui/controls";
import { openMenu, type MenuItem } from "../../ui/MenuSheet";
import { TextField } from "../../ui/TextField";
import { pushToast } from "../../ui/toast";
import { openGameDetails, playGame } from "../games/gameActions";
import { cardOf, Clip, clipAfter, CoverArt, openCatalogGame, usePlaying } from "./catalogUi";
import { Banner } from "./Banner";

type Show = "notInstalled" | "installed" | "busy" | "all";
type Sort = "title" | "time" | "recent";
const SHOWS: Array<{ id: Show; label: TranslationKey }> = [
  { id: "notInstalled", label: "steam.show.toInstall" },
  { id: "busy", label: "steam.show.busy" },
  { id: "installed", label: "steam.show.installed" },
  { id: "all", label: "common.all" },
];
const SORTS: Sort[] = ["recent", "time", "title"];
const SORT_LABEL: Record<Sort, TranslationKey> = { title: "explore.sort.az", time: "steam.sort.time", recent: "steam.sort.recent" };
const inShow = (g: SteamGame, show: Show) => show === "all" || (show === "busy" ? isSteamBusy(g) : g.state === show);
const local = (g: SteamGame) => libraryGames.peek().find((x) => x.provider === "steam" && x.providerGameId === String(g.appId));

function installFromSteam(g: SteamGame): void {
  api.installSteamGame(g.appId).then(
    () => pushToast({ id: `steam-${g.appId}`, kind: "info", title: t("steam.askedTitle", { title: g.title }), body: t("steam.askedBody") }),
    () => {},
  );
}

function open(g: SteamGame): void {
  const game = local(g);
  const items: MenuItem[] = [];
  if (g.state === "installed") {
    if (game) items.push({ id: "play", icon: Play, label: t("common.play"), onConfirm: () => void playGame(game) }, { id: "page", icon: Info, label: t("sessions.openGamePage"), onConfirm: () => openGameDetails(game) });
  } else items.push({ id: "install", icon: CloudDownload, label: isSteamBusy(g) ? t("steam.openInSteam") : t("steam.install"), onConfirm: () => installFromSteam(g) });
  items.push(
    { id: "about", icon: Info, label: t("steam.aboutGame"), onConfirm: () => openCatalogGame(cardOf({ appId: g.appId, title: g.title, image: storeCards.peek().get(g.appId)?.image ?? steamHeader(g.appId), price: null, discount: 0 })) },
    { id: "store", icon: ShoppingCart, label: t("catalog.viewOnSteam"), onConfirm: () => void api.openExternalUrl(`https://store.steampowered.com/app/${g.appId}/`) },
  );
  openMenu({ kicker: "Steam", title: g.title, items });
}

export const steamHeader = (appId: number) => `https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/${appId}/header.jpg`;

function SteamTile({ g, index, onFocus }: { g: SteamGame; index: number; onFocus: (i: number) => void }) {
  const key = `steam:${g.appId}`;
  const { ref, props } = useFocusable<HTMLButtonElement>({
    id: key, group: "steam-grid",
    onConfirm: () => (g.state === "notInstalled" ? installFromSteam(g) : open(g)),
    onOptions: () => open(g),
    onFocus: () => {
      clipAfter(key);
      onFocus(index);
    },
  });
  const playing = usePlaying(key);
  const busy = isSteamBusy(g);
  const pct = busy ? steamPercent(g) : null;
  const clip = storeCards.value.get(g.appId)?.clip;
  const status = busy
    ? [t(`steam.state.${g.state}` as TranslationKey), pct !== null ? `${pct}%` : t("steam.calculating")].join(" · ")
    : g.state === "installed" ? t("steam.state.installed") : g.playTimeMs ? t("home.playedTime", { time: formatPlayTime(g.playTimeMs) }) : t("home.notPlayedYet");
  return (
    <button ref={ref} {...props} type="button" class="cat-tile" data-state={g.state} data-hint-confirm={g.state === "notInstalled" ? t("steam.install") : t("common.options")} data-hint-options={t("common.options")}>
      <span class="cat-art" data-filling={busy ? "" : undefined} style={busy ? { "--fill": `${pct ?? 0}%` } : undefined}>
        <CoverArt card={cardOf({ appId: g.appId, title: g.title, image: steamHeader(g.appId), price: null, discount: 0 })} />
        {playing && clip && !busy && <Clip src={clip} />}
        <span class="cat-badges">{g.state === "notInstalled" && <span class="cat-badge"><CloudDownload /></span>}</span>
      </span>
      <span class="cat-title">{g.title}</span>
      <span class="cat-meta"><span>{status}</span>{g.sizeOnDisk > 0 && !busy && <span class="cat-price">{formatBytes(g.sizeOnDisk)}</span>}{busy && g.totalBytes > 0 && <span class="cat-price">{formatBytes(g.totalBytes)}</span>}</span>
    </button>
  );
}

const steamText = signal("");
const steamShow = signal<Show>("notInstalled");
const steamSort = signal<Sort>("recent");
let steamShown = 48;
let steamScroll = 0;
let steamFocus: string | null = null;

/** Everything the user already owns on Steam. The Steam client does the download. */
export function SteamTab() {
  const lib = steamLibrary.value;
  const text = steamText.value;
  const show = steamShow.value;
  const sort = steamSort.value;
  const [shown, setShown] = useState(steamShown);
  const [busy, setBusy] = useState(false);
  const wrap = useRef<HTMLDivElement>(null);
  const refresh = () => {
    setBusy(true);
    void loadSteam().catch(() => {}).finally(() => setBusy(false));
  };
  useEffect(() => {
    refresh();
    return () => clipAfter(null);
  }, []);
  useLayoutEffect(() => {
    const el = wrap.current;
    if (el) el.scrollTop = steamScroll;
    if (steamFocus) {
      const target = steamFocus;
      window.requestAnimationFrame(() => focusById(target, { silent: true, scroll: false }));
    }
    return () => {
      if (el) steamScroll = el.scrollTop;
    };
  }, []);
  const list = useMemo(() => {
    const term = text.trim().toLowerCase();
    return (lib?.games ?? [])
      .filter((g) => inShow(g, show) && (!term || g.title.toLowerCase().includes(term)))
      .sort((a, b) => Number(isSteamBusy(b)) - Number(isSteamBusy(a))
        || (sort === "time" ? b.playTimeMs - a.playTimeMs : sort === "recent" ? (b.lastPlayedAt ?? 0) - (a.lastPlayedAt ?? 0) : 0)
        || compareLocale(a.title, b.title));
  }, [lib, show, text, sort]);
  const visible = list.slice(0, shown);
  const ids = visible.map((g) => g.appId).join();
  const asked = useRef("");
  useEffect(() => {
    if (!ids || asked.current === ids) return;
    asked.current = ids;
    void askStoreFor(visible.map((g) => g.appId)).catch(() => {});
  }, [ids]);
  const filterKey = `${show}|${text}|${sort}`;
  const lastFilterKey = useRef(filterKey);
  useEffect(() => {
    if (lastFilterKey.current === filterKey) return;
    lastFilterKey.current = filterKey;
    steamShown = 48;
    steamScroll = 0;
    steamFocus = null;
    setShown(48);
    if (wrap.current) wrap.current.scrollTop = 0;
  }, [filterKey]);
  const count = (s: Show) => lib?.games.filter((g) => inShow(g, s)).length ?? 0;
  const grow = () => {
    setShown((n) => {
      const next = Math.min(list.length, n + 48) || 48;
      steamShown = next;
      return next;
    });
  };

  if (lib && !lib.available) {
    return (
      <div class="tab-scroll" data-focus-region="content">
        <Banner art="steam" title={t("steam.missingTitle")} text={t("steam.missingBody")}>
          <Button id="steam:get" variant="primary" icon={CloudDownload} label={t("steam.getSteam")} onConfirm={() => void api.openExternalUrl("https://store.steampowered.com/about/")} />
          <Button id="steam:again" icon={RefreshCw} label={t("common.retry")} onConfirm={refresh} />
        </Banner>
      </div>
    );
  }
  return (
    <div
      ref={wrap}
      class="tab-scroll"
      data-focus-region="content"
      data-scroll-pad-y="3rem"
      onScroll={(e) => {
        const el = e.currentTarget;
        steamScroll = el.scrollTop;
        if (el.scrollHeight - el.scrollTop < el.clientHeight * 2) grow();
      }}
    >
      <Banner art="steam" title={t("steam.title")} text={t("steam.body")} />
      <div class="ex-tools">
        <TextField id="steam:find" group="steam-tools" value={text} placeholder={t("steam.find")} onInput={(v) => (steamText.value = v)} />
        {SHOWS.map((s) => (s.id === "busy" && !count("busy") ? null : <Chip key={s.id} id={`steam:show:${s.id}`} group="steam-tools" label={t(s.label)} count={count(s.id)} pressed={show === s.id} onConfirm={() => (steamShow.value = s.id)} />))}
        <Button id="steam:sort" group="steam-tools" icon={ArrowDownWideNarrow} label={t(SORT_LABEL[sort])} onConfirm={() => (steamSort.value = SORTS[(SORTS.indexOf(sort) + 1) % SORTS.length])} />
        <Button id="steam:refresh" group="steam-tools" icon={RefreshCw} disabled={busy} label={busy ? t("playerHub.updating") : t("common.refresh")} onConfirm={refresh} />
      </div>
      {!lib && <p class="t-body" role="status">{t("steam.reading")}</p>}
      {lib && !list.length && <div class="ex-empty"><HardDrive /><p>{text ? t("search.noResults", { query: text }) : show === "notInstalled" ? t("steam.nothingToInstall") : t("steam.nothing")}</p></div>}
      <div class="cat-grid">
        {visible.map((g, i) => (
          <SteamTile
            key={g.appId}
            g={g}
            index={i}
            onFocus={(at) => {
              steamFocus = `steam:${g.appId}`;
              if (at > shown - 9) grow();
            }}
          />
        ))}
      </div>
    </div>
  );
}
