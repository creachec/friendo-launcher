import { signal } from "@preact/signals";
import { useEffect, useMemo, useState } from "preact/hooks";
import { Download, Headphones, Images, Music, Newspaper, Search, Settings, Trophy, UserRound } from "lucide-preact";
import type { ScreenProps } from "../../shell/Outlet";
import type { GameRecord } from "../../types";
import { soundEngine } from "../../audio/soundEngine";
import { useScreenActions } from "../../nav/dispatch";
import { focusById, useFocusable } from "../../nav/focus";
import { pushScreen } from "../../nav/router";
import { libraryGames, profile, recentGames, resolveGameArtwork } from "../../state/appStore";
import { lastPlayed } from "../../state/gameStats";
import { stageGameId } from "../../shell/stage";
import { iconStroke } from "../../ui/controls";
import { PadBattery } from "../../ui/PadBattery";
import { useHints } from "../../ui/hints";
import { openEditMedia, openGameOptions, playGame } from "./gameActions";

/** Bubbles per page: two rows of five, like the Vita home on a TV. */
export const BUBBLES_PER_PAGE = 10;

type Icon = typeof Trophy;
export type Bubble =
  | { kind: "app"; id: string; label: string; icon: Icon; color: string; open: () => void }
  | { kind: "game"; id: string; label: string; game: GameRecord };

const APPS: Array<Extract<Bubble, { kind: "app" }>> = [
  { kind: "app", id: "voice", label: "Friendo Voice", icon: Headphones, color: "#6c7bff", open: () => pushScreen("friends") },
  { kind: "app", id: "downloads", label: "Downloads", icon: Download, color: "#22a6b3", open: () => pushScreen("downloads") },
  { kind: "app", id: "trofeus", label: "Troféus", icon: Trophy, color: "#3b8de0", open: () => pushScreen("achievements") },
  { kind: "app", id: "galeria", label: "Galeria", icon: Images, color: "#e0478f", open: () => pushScreen("gallery") },
  { kind: "app", id: "musica", label: "Música", icon: Music, color: "#2fb6c9", open: () => pushScreen("music") },
  { kind: "app", id: "noticias", label: "Notícias", icon: Newspaper, color: "#f08a24", open: () => pushScreen("news") },
  { kind: "app", id: "perfil", label: "Perfil", icon: UserRound, color: "#8b5cf6", open: () => pushScreen("profile") },
  { kind: "app", id: "buscar", label: "Buscar", icon: Search, color: "#4caf7a", open: () => pushScreen("search") },
  { kind: "app", id: "ajustes", label: "Ajustes", icon: Settings, color: "#7b8794", open: () => pushScreen("settings") },
];

/** Pages of bubbles: the system apps first (like the Vita's first page), then every game, most recent first. */
export function bubblePages(games: GameRecord[], perPage = BUBBLES_PER_PAGE): Bubble[][] {
  const sorted = [...games].sort((a, b) => (lastPlayed(b) ?? 0) - (lastPlayed(a) ?? 0) || a.sortKey.localeCompare(b.sortKey));
  const all: Bubble[] = [...APPS, ...sorted.map((g) => ({ kind: "game" as const, id: g.id, label: g.title, game: g }))];
  const pages: Bubble[][] = [];
  for (let i = 0; i < all.length; i += perPage) pages.push(all.slice(i, i + perPage));
  return pages.length ? pages : [[]];
}

/** Current page, kept while the user goes into a game page and comes back. */
export const bubblePage = signal(0);

function BubbleItem({ b, index, page }: { b: Bubble; index: number; page: number }) {
  const [failed, setFailed] = useState(false);
  const isGame = b.kind === "game";
  const { ref, props } = useFocusable<HTMLDivElement>({
    id: `bub:${b.id}`,
    group: "bubbles",
    autoFocus: index === 0 && page === 0,
    onConfirm: () => (isGame ? void playGame(b.game) : b.open()),
    onOptions: isGame ? () => openGameOptions(b.game) : undefined,
    onSelect: isGame ? () => openEditMedia(b.game) : undefined,
    onFocus: isGame ? () => (stageGameId.value = b.game.id) : undefined,
  });
  const art = isGame ? resolveGameArtwork(b.game, "bubble") ?? resolveGameArtwork(b.game, "card") : null;
  const Icon = !isGame ? b.icon : null;
  return (
    <div
      ref={ref}
      {...props}
      class="bubble-item"
      role="button"
      aria-label={b.label}
      data-hint-confirm={isGame ? "Jogar" : "Abrir"}
      data-hint-options={isGame ? "Opções" : undefined}
      style={{ "--i": index } as preact.JSX.CSSProperties}
    >
      <div class="bubble-disc" style={!isGame ? { background: `radial-gradient(circle at 35% 30%, #ffffffcc, ${b.color} 62%)` } : undefined}>
        {art && !failed ? (
          <img src={art} alt="" draggable={false} loading="lazy" onError={() => setFailed(true)} />
        ) : Icon ? (
          <Icon strokeWidth={iconStroke()} />
        ) : (
          <span class="bubble-initial">{b.label.slice(0, 2)}</span>
        )}
        <i class="bubble-shine" />
      </div>
      <span class="bubble-label">{b.label}</span>
    </div>
  );
}

/** PS Vita style home: round bubbles in pages, LB/RB or the dots change page. */
export function BubbleHome(_: ScreenProps) {
  const pages = useMemo(() => bubblePages(libraryGames.value), [libraryGames.value]);
  const page = Math.min(bubblePage.value, pages.length - 1);
  const [now, setNow] = useState(() => new Date());
  useEffect(() => {
    const t = window.setInterval(() => setNow(new Date()), 15_000);
    return () => window.clearInterval(t);
  }, []);

  const goPage = (next: number) => {
    const n = (next + pages.length) % pages.length;
    if (n === page) return;
    bubblePage.value = n;
    soundEngine.playCategory();
    window.requestAnimationFrame(() => {
      const first = pages[n][0];
      if (first) focusById(`bub:${first.id}`, { silent: true });
    });
  };

  useScreenActions((action) => {
    if (action === "lb" || action === "rb") {
      goPage(page + (action === "rb" ? 1 : -1));
      return true;
    }
    if (action === "back" && page !== 0) {
      goPage(0);
      return true;
    }
    return false;
  });
  useHints([
    { action: "lb", label: "Páginas" },
    { action: "search", label: "Buscar" },
    { action: "start", label: "Menu" },
  ]);

  const cont = recentGames.value[0];
  return (
    <div class="bubble-home" data-focus-region="content">
      <header class="bubble-status">
        <span class="t-caption">{profile.value.displayName}</span>
        {cont && <span class="t-caption bubble-cont">Continuar: {cont.title}</span>}
        <PadBattery />
        <span class="t-num bubble-clock">{now.toLocaleTimeString("pt-BR", { hour: "2-digit", minute: "2-digit" })}</span>
      </header>
      <div class="bubble-page" key={page}>
        {pages[page].map((b, i) => (
          <BubbleItem key={b.id} b={b} index={i} page={page} />
        ))}
      </div>
      <nav class="bubble-dots" aria-label="Páginas">
        {pages.map((_, i) => (
          <button key={i} type="button" tabIndex={-1} class={`bubble-dot${i === page ? " on" : ""}`} aria-label={`Página ${i + 1}`} onClick={() => goPage(i)} />
        ))}
      </nav>
    </div>
  );
}
