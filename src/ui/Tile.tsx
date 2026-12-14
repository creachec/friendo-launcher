import type { ComponentChildren } from "preact";
import { useState } from "preact/hooks";
import { Bookmark, BadgeCheck, Star, Trophy } from "lucide-preact";
import type { GameRecord } from "../types";
import { useFocusable } from "../nav/focus";
import { settings, resolveGameArtwork, resolvedTheme } from "../state/appStore";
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

function initials(title: string): string {
  return title.length > 28 ? `${title.slice(0, 26)}…` : title;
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
  const landscape = resolvedTheme.value.manifest.tiles === "landscape";
  const art = resolveGameArtwork(p.game, landscape ? "banner" : "card");
  const g = p.game;
  const rating = settings.value.gameRatings[g.id];
  const later = settings.value.playLater.includes(g.id);
  const done = settings.value.completedGames.includes(g.id);
  const ach = achievements(g);
  const mastered = ach !== null && ach.total > 0 && ach.earned >= ach.total;

  return (
    <div
      ref={ref}
      {...props}
      class="tile"
      role="button"
      aria-label={g.title}
      data-hint-confirm={p.hintConfirm ?? "Abrir"}
      data-hint-options={p.onOptions ? "Opções" : undefined}
      data-hint-select={p.onSelect ? "Editar mídia" : undefined}
    >
      <div class="tile-art">
        {art && failed !== art ? (
          <img src={art} alt="" loading="lazy" decoding="async" draggable={false} onError={() => setFailed(art)} />
        ) : (
          <div class="tile-fallback" data-source={g.provider}><span>{initials(g.title)}</span></div>
        )}
      </div>
      {(g.favorite || mastered || rating || later || done) && (
        <div class="tile-badges">
          {!!rating && <span class="tile-badge" title="Minha nota" style={{display:"flex",alignItems:"center",width:"auto",borderRadius:"1.2rem",padding:"0 .5rem",gap:".2rem"}}><Star />{rating}</span>}
          {later && <span class="tile-badge" title="Jogar depois"><Bookmark /></span>}
          {done && <span class="tile-badge" title="Zerado"><BadgeCheck /></span>}
          {g.favorite && (
            <span class="tile-badge" title="Favorito">
              <Star fill="currentColor" />
            </span>
          )}
          {mastered && (
            <span class="tile-badge" title="Todas as conquistas">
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
