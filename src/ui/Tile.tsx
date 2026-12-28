import type { ComponentChildren } from "preact";
import { computed } from "@preact/signals";
import { useMemo, useState } from "preact/hooks";
import { Bookmark, BadgeCheck, Star, Trophy } from "lucide-preact";
import { t } from "../i18n";
import type { GameRecord } from "../types";
import { useFocusable } from "../nav/focus";
import { completedIds, gameRatings, playLaterIds, resolveGameArtwork, resolvedTheme } from "../state/appStore";
import { achievements } from "../state/gameStats";

export interface TileProps {
  id: string;
  game: GameRecord;
  group?: string;
  autoFocus?: boolean;
  hintConfirm?: string;
  onConfirm: () => void;
  onOptions?: () => void;
  onSelect?: () => void;
  onFocus?: () => void;
}

function shortTitle(title: string): string {
  return title.length > 28 ? `${title.slice(0, 26)}…` : title;
}

/** Up to two letters for the cover of a game without art: "Tricky Towers" → "TT". */
export function monogram(title: string): string {
  const words = title.match(/[\p{L}\p{N}]+/gu) ?? [];
  // Spread by code point: indexing would cut characters outside the basic plane in half.
  const letters = words.length > 1 ? words.slice(0, 2).map((w) => [...w][0]) : [...(words[0] ?? "")].slice(0, 2);
  return letters.join("").toUpperCase();
}

/** A stable hue per title, so covers without art are told apart at a glance. */
export function titleHue(title: string): number {
  let h = 0;
  for (const c of title) h = (h * 31 + c.codePointAt(0)!) >>> 0;
  return h % 360;
}

/** A game cover. Its shape (square / 2:3 / 16:9) comes from the theme. */
export function Tile(p: TileProps) {
  const { ref, props } = useFocusable<HTMLDivElement>({
    id: p.id,
    group: p.group,
    autoFocus: p.autoFocus,
    onConfirm: p.onConfirm,
    onOptions: p.onOptions,
    onSelect: p.onSelect,
    onFocus: p.onFocus,
  });
  const [failed, setFailed] = useState<string>();
  const g = p.game;
  // Computed per tile: a change elsewhere in the library redraws only the tile it touches.
  // Rebuilt with the game record, which is a plain object: signals cannot see it change.
  const view = useMemo(() => ({
    art: computed(() => resolveGameArtwork(g, resolvedTheme.value.manifest.tiles === "landscape" ? "banner" : "card")),
    rating: computed(() => gameRatings.value[g.id]),
    later: computed(() => playLaterIds.value.has(g.id)),
    done: computed(() => completedIds.value.has(g.id)),
  }), [g]);
  const art = view.art.value;
  const rating = view.rating.value;
  const later = view.later.value;
  const done = view.done.value;
  const ach = achievements(g);
  const mastered = ach !== null && ach.total > 0 && ach.earned >= ach.total;

  return (
    <div
      ref={ref}
      {...props}
      class="tile"
      role="button"
      aria-label={g.title}
      data-hint-confirm={p.hintConfirm ?? t("common.open")}
      data-hint-options={p.onOptions ? t("common.options") : undefined}
      data-hint-select={p.onSelect ? t("tile.editMedia") : undefined}
    >
      <div class="tile-art">
        {art && failed !== art ? (
          <img src={art} alt="" loading="lazy" decoding="async" draggable={false} onError={() => setFailed(art)} />
        ) : (
          <div class="tile-fallback" data-source={g.provider} style={{ "--hue": titleHue(g.title) }}>
            <b aria-hidden="true">{monogram(g.title)}</b><span>{shortTitle(g.title)}</span>
          </div>
        )}
      </div>
      {(g.favorite || mastered || rating || later || done) && (
        <div class="tile-badges">
          {!!rating && <span class="tile-badge" title={t("tile.myRating")} style={{display:"flex",alignItems:"center",width:"auto",borderRadius:"1.2rem",padding:"0 .5rem",gap:".2rem"}}><Star />{rating}</span>}
          {later && <span class="tile-badge" title={t("tile.playLater")}><Bookmark /></span>}
          {done && <span class="tile-badge" title={t("tile.completed")}><BadgeCheck /></span>}
          {g.favorite && (
            <span class="tile-badge" title={t("tile.favorite")}>
              <Star fill="currentColor" />
            </span>
          )}
          {mastered && (
            <span class="tile-badge" title={t("tile.allAchievements")}>
              <Trophy />
            </span>
          )}
        </div>
      )}
      <div class="tile-title">{g.title}</div>
    </div>
  );
}

export function Shelf(p: { title: string; count?: number; empty?: ComponentChildren; children?: ComponentChildren }) {
  const items = Array.isArray(p.children) ? p.children.filter(Boolean) : p.children ? [p.children] : [];
  return (
    <section class="shelf">
      <header class="shelf-head">
        <h2 class="shelf-title">{p.title}</h2>
        {p.count !== undefined && <span class="t-caption t-num">{p.count}</span>}
      </header>
      {items.length > 0 ? <div class="shelf-row">{p.children}</div> : <div class="shelf-empty">{p.empty}</div>}
    </section>
  );
}
