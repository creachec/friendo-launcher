import { useEffect, useState } from "preact/hooks";
import { playModeBadges } from "../../state/playModes";
import { Clock3, Download, Heart, HeartOff, Image as ImageIcon, MoreHorizontal, Play, Star, Trophy, Users, Video } from "lucide-preact";
import type { GameInsights, GameRecord } from "../../types";
import type { ScreenProps } from "../../shell/Outlet";
import * as api from "../../api/tauri";
import { useFocusable } from "../../nav/focus";
import { pushScreen } from "../../nav/router";
import { stageGameId } from "../../shell/stage";
import { formatPlayTime, games, settings, providerDisplayName, resolveGameArtwork, toggleFavoriteGame } from "../../state/appStore";
import { downloadSources } from "../../state/downloads";
import { useHints } from "../../ui/hints";
import { launchingGameId, openEditMedia, openGameOptions, playGame } from "./gameActions";
import { achievements, lastPlayed as statLastPlayed, playTime } from "../../state/gameStats";

const PLATFORM_NAME: Record<string, string> = { steam: "Steam", xbox: "Xbox", nintendo: "Nintendo" };

function lastPlayed(ts?: number | null): string {
  if (!ts) return "Nunca jogado";
  const days = Math.floor((Date.now() - ts) / 86_400_000);
  if (days <= 0) return "Jogado hoje";
  if (days === 1) return "Jogado ontem";
  if (days < 30) return `Jogado há ${days} dias`;
  return `Jogado em ${new Date(ts).toLocaleDateString("pt-BR")}`;
}

/** A block of text the D-pad can land on (so long descriptions scroll into view). */
export function ReadBlock(p: { id: string; title: string; children: preact.ComponentChildren; group?: string }) {
  const { ref, props } = useFocusable<HTMLElement>({ id: p.id, group: p.group ?? "game-info" });
  return (
    <section ref={ref} {...props} class="read-block glass" data-hint-confirm="">
      <h2 class="t-label">{p.title}</h2>
      <div class="t-body">{p.children}</div>
    </section>
  );
}

function Shot(p: { id: string; src: string; onOpen: () => void }) {
  const { ref, props } = useFocusable<HTMLButtonElement>({ id: p.id, group: "game-shots", onConfirm: p.onOpen });
  return (
    <button ref={ref} {...props} type="button" class="shot" data-hint-confirm="Ampliar">
      <img src={p.src} alt="" loading="lazy" draggable={false} />
    </button>
  );
}

/** Game page: big art, Jogar first, then everything else about the game. */
export function GamePage({ entry }: ScreenProps) {
  const game = games.value.find((g) => g.id === entry.params.gameId) as GameRecord | undefined;
  const [insights, setInsights] = useState<GameInsights | null>(null);
  const [downloadCount, setDownloadCount] = useState(0);
  const sources = downloadSources.value;

  // Only with sources the user added; the button shows up when one of them has the game.
  useEffect(() => {
    setDownloadCount(0);
    if (!game || !sources.length) return;
    let alive = true;
    void api.gameDownloadOptions(game.id).then((o) => alive && setDownloadCount(o.length));
    return () => {
      alive = false;
    };
  }, [game?.id, sources]);

  useEffect(() => {
    if (!game) return;
    stageGameId.value = game.id;
    let alive = true;
    api
      .fetchGameInsights(game.id)
      .then((r) => alive && setInsights(r))
      .catch(() => {});
    if (api.isTauriRuntime() && game.provider !== "windows_app" && game.scrapeState !== "scraped") {
      api
        .scrapeGameMedia(game.id, "auto")
        .then((next) => {
          // Always sync global store when backend persists merged metadata (even if user left GamePage).
          if (next) {
            games.value = games.value.map((g) => (g.id === next.id ? next : g));
          }
        })
        .catch(() => {});
    }
    return () => {
      alive = false;
    };
  }, [game?.id]);

  useHints([
    { action: "options", label: "Opções" },
    { action: "select", label: "Editar mídia" },
  ]);

  if (!game) {
    return (
      <div class="page">
        <div class="empty glass">
          <h1 class="t-section">Jogo não encontrado</h1>
        </div>
      </div>
    );
  }

  const hero = resolveGameArtwork(game, "hero");
  const logo = resolveGameArtwork(game, "logo");
  const shots = game.screenshots.map((s) => api.toAssetUrl(s)).filter(Boolean) as string[];
  const ach = achievements(game);
  const pct = ach && ach.total > 0 ? Math.round((ach.earned / ach.total) * 100) : null;
  const time = playTime(game);
  const facts = [game.developer, game.releaseYear, ...game.genres.slice(0, 3)].filter(Boolean);
  const modes = playModeBadges(game, 4);
  const canNetplay = game.provider === "emulator";
  const isLaunchingThis = launchingGameId.value === game.id;
  const anyLaunching = launchingGameId.value !== null;
  const description = game.description || insights?.wikipediaSummary;
  const common = { onOptions: () => openGameOptions(game), onSelect: () => openEditMedia(game) };

  return (
    <div class="page game-page">
      {hero && <div class="game-page-art" style={{ backgroundImage: `url("${hero}")` }} />}
      <div class="game-page-scrim" />
      <div class="page-body game-page-body" data-focus-region="content" data-scroll-pad-y="4rem">
        <header class="game-head">
          <span class="t-label">
            {game.platformLabel || providerDisplayName(game.provider)}
            {game.provider !== "emulator" && game.platformLabel !== providerDisplayName(game.provider) ? ` · ${providerDisplayName(game.provider)}` : ""}
          </span>
          {logo ? <img class="game-logo" src={logo} alt={game.title} /> : <h1 class="t-hero">{game.title}</h1>}
          <div class="hero-meta">
            <span>
              <Clock3 class="inline-icon" /> {time > 0 ? `${formatPlayTime(time)} jogadas` : "Ainda não jogado"}
              {game.platformProvider && game.platformPlayTimeMs ? <small class="t-dim"> · {PLATFORM_NAME[game.platformProvider] ?? game.platformProvider}</small> : null}
            </span>
            <span>{lastPlayed(statLastPlayed(game))}</span>
            {settings.value.playLater.includes(game.id) && <span>Jogar depois</span>}
            {settings.value.completedGames.includes(game.id) && <span>Zerado</span>}
            {!!settings.value.gameRatings[game.id] && <span>Minha nota · {"★".repeat(Math.min(5, settings.value.gameRatings[game.id]))}</span>}
            {modes.length > 0 && (
              <span>
                <Users class="inline-icon" /> {modes.join(" · ")}
              </span>
            )}
            {typeof game.igdbRating === "number" && game.igdbRating > 0 && (
              <span>
                <Star class="inline-icon" /> {game.igdbRating}/100
                <small class="t-dim"> · IGDB</small>
              </span>
            )}
            {pct !== null && (
              <span>
                <Trophy class="inline-icon" /> {ach?.earned}/{ach?.total} ({pct}%)
                {ach && ach.source !== "local" ? <small class="t-dim"> · {PLATFORM_NAME[ach.source] ?? ach.source}</small> : null}
              </span>
            )}
            {ach && pct === null && ach.earned > 0 && (
              <span>
                <Trophy class="inline-icon" /> {ach.earned} conquistas
                <small class="t-dim"> · {PLATFORM_NAME[ach.source] ?? ach.source}</small>
              </span>
            )}
          </div>
          <div class="hero-actions" role="toolbar" aria-label="Ações">
            <GameButton
              id="gp:play"
              label={isLaunchingThis ? "Abrindo…" : "Jogar"}
              icon={isLaunchingThis ? Clock3 : Play}
              primary
              autoFocus
              disabled={anyLaunching}
              onConfirm={() => {
                if (!anyLaunching) void playGame(game);
              }}
              {...common}
            />
            {pct !== null && (
              <GameButton id="gp:ach" label="Conquistas" icon={Trophy} onConfirm={() => pushScreen("achievements", { gameId: game.id }, { single: false })} {...common} />
            )}
            {canNetplay && (
              <GameButton id="gp:netplay" label="Jogar com amigos" icon={Users} onConfirm={() => pushScreen("netplay", { gameId: game.id })} {...common} />
            )}
            {downloadCount > 0 && (
              <GameButton
                id="gp:download"
                label={`Baixar (${downloadCount})`}
                icon={Download}
                onConfirm={() => pushScreen("download-options", { gameId: game.id }, { single: false })}
                {...common}
              />
            )}
            <GameButton
              id="gp:fav"
              label={game.favorite ? "Favorito" : "Favoritar"}
              icon={game.favorite ? HeartOff : Heart}
              onConfirm={() => void toggleFavoriteGame(game.id)}
              {...common}
            />
            {game.trailerUrl && /^https:\/\//i.test(game.trailerUrl) && (
              <GameButton
                id="gp:trailer"
                label="Trailer"
                icon={Video}
                onConfirm={() => void api.openExternalUrl(game.trailerUrl!)}
                {...common}
              />
            )}
            <GameButton id="gp:media" label="Mídia" icon={ImageIcon} onConfirm={() => openEditMedia(game)} {...common} />
            <GameButton id="gp:more" label="Mais" icon={MoreHorizontal} onConfirm={() => openGameOptions(game)} {...common} />
          </div>
          {pct !== null && (
            <div class="progress" aria-label={`${pct}% das conquistas`}>
              <span style={{ width: `${pct}%` }} />
            </div>
          )}
        </header>

        {shots.length > 0 && (
          <section class="shelf">
            <header class="shelf-head">
              <h2 class="shelf-title">Capturas</h2>
              <span class="t-caption t-num">{shots.length}</span>
            </header>
            <div class="shelf-row">
              {shots.map((src, i) => (
                <Shot key={src} id={`shot:${i}`} src={src} onOpen={() => pushScreen("viewer", { images: shots, index: i }, { overlay: true })} />
              ))}
            </div>
          </section>
        )}

        <div class="game-info">
          {description && (
            <ReadBlock id="gp:about" title="Sobre o jogo">
              <p class="clamp-text">{description}</p>
              {facts.length > 0 && <p class="t-caption">{facts.join(" · ")}</p>}
            </ReadBlock>
          )}
          {insights && insights.speedruns.length > 0 && (
            <ReadBlock id="gp:speed" title="Recordes de speedrun">
              <ul class="plain-list">
                {insights.speedruns.slice(0, 4).map((r) => (
                  <li key={r.category}>
                    <strong class="t-num">{r.timeFormatted}</strong> · {r.category} · {r.runner}
                  </li>
                ))}
              </ul>
            </ReadBlock>
          )}
          <ReadBlock id="gp:files" title="Instalação">
            <ul class="plain-list">
              <li>Loja: {providerDisplayName(game.provider)}</li>
              {game.installDir && <li class="break">Pasta: {game.installDir}</li>}
              {game.playCount > 0 && <li>Aberto {game.playCount} vezes</li>}
              <li>Adicionado em {new Date(game.addedAt).toLocaleDateString("pt-BR")}</li>
            </ul>
          </ReadBlock>
        </div>
      </div>
    </div>
  );
}

function GameButton(p: {
  id: string;
  label: string;
  icon: typeof Play;
  primary?: boolean;
  autoFocus?: boolean;
  disabled?: boolean;
  onConfirm: () => void;
  onOptions: () => void;
  onSelect: () => void;
}) {
  const { ref, props } = useFocusable<HTMLButtonElement>({
    id: p.id,
    group: "game-actions",
    autoFocus: p.autoFocus,
    disabled: p.disabled,
    onConfirm: p.onConfirm,
    onOptions: p.onOptions,
    onSelect: p.onSelect,
  });
  const I = p.icon;
  return (
    <button ref={ref} {...props} type="button" class={`btn ${p.primary ? "btn-primary" : ""}`} data-hint-confirm={p.label}>
      <I aria-hidden="true" />
      {p.label}
    </button>
  );
}

