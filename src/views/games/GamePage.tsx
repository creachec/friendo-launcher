import { useEffect, useState } from "preact/hooks";
import { playModeBadges } from "../../state/playModes";
import {
  Clock3, CloudUpload, Download, Gamepad2, HardDrive, Heart, HeartOff, Image as ImageIcon,
  MoreHorizontal, PauseCircle, Play, SlidersHorizontal, Star, Trophy, Users, Video,
} from "lucide-preact";
import type { GameInsights, GameRecord, SavesState } from "../../types";
import type { ScreenProps } from "../../shell/Outlet";
import * as api from "../../api/tauri";
import { formatDate, t } from "../../i18n";
import { useFocusable } from "../../nav/focus";
import { pushScreen, topScreen } from "../../nav/router";
import { stageGameId } from "../../shell/stage";
import { emulators, formatPlayTime, games, settings, providerDisplayName, resolveGameArtwork, toggleFavoriteGame } from "../../state/appStore";
import { downloadSources } from "../../state/downloads";
import { sizeLabel } from "../../state/organizer";
import { useHints } from "../../ui/hints";
import { Clip, useGameClip } from "../downloads/catalogUi";
import { launchingGameId, openEditMedia, openGameOptions, playedWhen, playGame } from "./gameActions";
import { readableBackupDate } from "./GameSavesScreen";
import { achievements, lastPlayed as statLastPlayed, playTime } from "../../state/gameStats";

const PLATFORM_NAME: Record<string, string> = { steam: "Steam", xbox: "Xbox", nintendo: "Nintendo" };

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
    <button ref={ref} {...props} type="button" class="shot" data-hint-confirm={t("game.zoom")}>
      <img src={p.src} alt="" loading="lazy" draggable={false} />
    </button>
  );
}

function BeforePlayAction(p: {
  id: string;
  icon: typeof Play;
  label: string;
  value: string;
  hint: string;
  onConfirm: () => void;
}) {
  const { ref, props } = useFocusable<HTMLButtonElement>({ id: p.id, group: "game-before", onConfirm: p.onConfirm });
  const I = p.icon;
  return (
    <button ref={ref} {...props} type="button" class="before-item before-action" data-hint-confirm={p.hint}>
      <I aria-hidden="true" />
      <span class="before-copy">
        <span class="before-label">{p.label}</span>
        <span class="before-value">{p.value}</span>
      </span>
    </button>
  );
}

function BeforePlayStat(p: { icon: typeof Play; label: string; value: string }) {
  const I = p.icon;
  return (
    <div class="before-item">
      <I aria-hidden="true" />
      <span class="before-copy">
        <span class="before-label">{p.label}</span>
        <span class="before-value">{p.value}</span>
      </span>
    </div>
  );
}

/** Game page: big art, Jogar first, then everything else about the game. */
export function GamePage({ entry }: ScreenProps) {
  const game = games.value.find((g) => g.id === entry.params.gameId) as GameRecord | undefined;
  const active = topScreen.value.key === entry.key;
  const [insights, setInsights] = useState<GameInsights | null>(null);
  const [downloadCount, setDownloadCount] = useState(0);
  const [savesInfo, setSavesInfo] = useState<{ of: string; state: SavesState } | null>(null);
  const [storageInfo, setStorageInfo] = useState<{ of: string; info: api.InstallInfo | null } | null>(null);
  const sources = downloadSources.value;
  const clip = useGameClip(game, { active, delayMs: 250 });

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
    if (game.provider !== "windows_app") {
      void api
        .savesState(game.id)
        .then((st) => alive && setSavesInfo({ of: game.id, state: st }))
        .catch(() => {});
      void api
        .gameStorage(game.id)
        .then((info) => alive && setStorageInfo({ of: game.id, info }))
        .catch(() => {});
    }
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

  // Refresh save summary when returning to GamePage (e.g. right after backing up saves).
  useEffect(() => {
    if (!active || !game || game.provider === "windows_app") return;
    let alive = true;
    void api
      .savesState(game.id)
      .then((st) => alive && setSavesInfo({ of: game.id, state: st }))
      .catch(() => {});
    return () => {
      alive = false;
    };
  }, [active, game?.id]);

  useHints([
    { action: "options", label: t("common.options") },
    { action: "select", label: t("tile.editMedia") },
  ]);

  if (!game) {
    return (
      <div class="page">
        <div class="empty glass">
          <h1 class="t-section">{t("common.gameNotFound")}</h1>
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

  // Real pre-play facts ("Antes de jogar"): only show values backed by real local data.
  const currentSaves = savesInfo?.of === game.id ? savesInfo.state : null;
  const backupCount = currentSaves?.backups.length ?? 0;
  const latestBackup = currentSaves?.backups.reduce((m, b) => Math.max(m, b.createdAt), 0) || null;
  const savesValue = currentSaves
    ? backupCount > 0
      ? [
          t("game.beforePlayBackups", { count: backupCount }),
          latestBackup ? readableBackupDate(latestBackup) : null,
          currentSaves.auto ? t("game.beforePlayBackupAuto") : null,
        ]
          .filter(Boolean)
          .join(" · ")
      : currentSaves.auto && currentSaves.folders.length > 0
        ? t("game.beforePlayBackupAuto")
        : t("game.beforePlayNoBackup")
    : null;
  const currentStorage = storageInfo?.of === game.id ? storageInfo.info : null;
  const installBytes = currentStorage && !currentStorage.shared && currentStorage.bytes ? sizeLabel(currentStorage.bytes) : null;
  const emulatorName =
    game.provider === "emulator" && game.emulatorId
      ? emulators.value.find((e) => e.id === game.emulatorId)?.name ?? null
      : null;
  const launchArgs = (settings.value.launchOptions[game.id] ?? "").trim();
  const hudPauseOn = (settings.value.hudPauseGameIds ?? []).includes(game.id);
  const remainingAch = ach && ach.total > 0 ? Math.max(0, ach.total - ach.earned) : null;
  const hasBeforePlay = Boolean(savesValue || installBytes || emulatorName || launchArgs || hudPauseOn || remainingAch !== null);

  return (
    <div class="page game-page">
      <div class="game-page-media" aria-hidden="true">
        {hero && <div class="game-page-art" style={{ backgroundImage: `url("${hero}")` }} />}
        {clip && <Clip key={`${game.id}:${clip}`} src={clip} paused={!active} class="game-page-clip" />}
      </div>
      <div class="game-page-scrim" data-video={clip ? "" : undefined} />
      <div class="page-body game-page-body" data-focus-region="content" data-scroll-pad-y="4rem">
        <header class="game-head">
          <span class="t-label">
            {game.platformLabel || providerDisplayName(game.provider)}
            {game.provider !== "emulator" && game.platformLabel !== providerDisplayName(game.provider) ? ` · ${providerDisplayName(game.provider)}` : ""}
          </span>
          {logo ? <img class="game-logo" src={logo} alt={game.title} /> : <h1 class="t-hero">{game.title}</h1>}
          <div class="hero-meta">
            <span>
              <Clock3 class="inline-icon" /> {time > 0 ? t("home.playedTime", { time: formatPlayTime(time) }) : t("home.notPlayedYet")}
              {game.platformProvider && game.platformPlayTimeMs ? <small class="t-dim"> · {PLATFORM_NAME[game.platformProvider] ?? game.platformProvider}</small> : null}
            </span>
            <span>{playedWhen(statLastPlayed(game))}</span>
            {settings.value.playLater.includes(game.id) && <span>{t("tile.playLater")}</span>}
            {settings.value.completedGames.includes(game.id) && <span>{t("tile.completed")}</span>}
            {!!settings.value.gameRatings[game.id] && <span>{t("tile.myRating")} · {"★".repeat(Math.min(5, settings.value.gameRatings[game.id]))}</span>}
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
                <Trophy class="inline-icon" /> {t("game.achievementsEarned", { count: ach.earned })}
                <small class="t-dim"> · {PLATFORM_NAME[ach.source] ?? ach.source}</small>
              </span>
            )}
          </div>
          <div class="hero-actions" role="toolbar" aria-label={t("game.actions")}>
            <GameButton
              id="gp:play"
              label={isLaunchingThis ? t("game.opening") : t("common.play")}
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
              <GameButton id="gp:ach" label={t("nav.achievements")} icon={Trophy} onConfirm={() => pushScreen("achievements", { gameId: game.id }, { single: false })} {...common} />
            )}
            {canNetplay && (
              <GameButton id="gp:netplay" label={t("game.playWithFriends")} icon={Users} onConfirm={() => pushScreen("netplay", { gameId: game.id })} {...common} />
            )}
            {downloadCount > 0 && (
              <GameButton
                id="gp:download"
                label={t("game.downloadCount", { count: downloadCount })}
                icon={Download}
                onConfirm={() => pushScreen("download-options", { gameId: game.id }, { single: false })}
                {...common}
              />
            )}
            <GameButton
              id="gp:fav"
              label={game.favorite ? t("game.favorite") : t("game.addFavorite")}
              icon={game.favorite ? HeartOff : Heart}
              onConfirm={() => void toggleFavoriteGame(game.id)}
              {...common}
            />
            {game.trailerUrl && /^https:\/\//i.test(game.trailerUrl) && (
              <GameButton
                id="gp:trailer"
                label={t("game.trailer")}
                icon={Video}
                onConfirm={() => void api.openExternalUrl(game.trailerUrl!)}
                {...common}
              />
            )}
            <GameButton id="gp:media" label={t("nav.media")} icon={ImageIcon} onConfirm={() => openEditMedia(game)} {...common} />
            <GameButton id="gp:more" label={t("common.more")} icon={MoreHorizontal} onConfirm={() => openGameOptions(game)} {...common} />
          </div>
          {pct !== null && (
            <div class="progress" aria-label={t("home.achievementsPct", { pct })}>
              <span style={{ width: `${pct}%` }} />
            </div>
          )}
          {hasBeforePlay && (
            <section class="before-play" aria-label={t("game.beforePlay")}>
              <span class="before-kicker t-label">{t("game.beforePlay")}</span>
              <div class="before-grid">
                {savesValue && (
                  <BeforePlayAction
                    id="gp:saves"
                    icon={CloudUpload}
                    label={t("gameOptions.saveBackups")}
                    value={savesValue}
                    hint={t("common.open")}
                    onConfirm={() => pushScreen("game-saves", { gameId: game.id }, { single: false })}
                  />
                )}
                {remainingAch !== null && (
                  <BeforePlayStat
                    icon={Trophy}
                    label={t("nav.achievements")}
                    value={remainingAch === 0 ? t("game.beforePlayAllAch") : t("game.beforePlayRemainingAch", { count: remainingAch })}
                  />
                )}
                {installBytes && <BeforePlayStat icon={HardDrive} label={t("game.beforePlaySize")} value={installBytes} />}
                {emulatorName && <BeforePlayStat icon={Gamepad2} label={t("game.beforePlayEmulator")} value={emulatorName} />}
                {launchArgs && <BeforePlayStat icon={SlidersHorizontal} label={t("game.beforePlayLaunchArgs")} value={launchArgs} />}
                {hudPauseOn && <BeforePlayStat icon={PauseCircle} label={t("game.beforePlayHudPause")} value={t("game.beforePlayHudPauseOn")} />}
              </div>
            </section>
          )}
        </header>

        {shots.length > 0 && (
          <section class="shelf">
            <header class="shelf-head">
              <h2 class="shelf-title">{t("game.captures")}</h2>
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
            <ReadBlock id="gp:about" title={t("game.about")}>
              <p class="clamp-text">{description}</p>
              {facts.length > 0 && <p class="t-caption">{facts.join(" · ")}</p>}
            </ReadBlock>
          )}
          {insights && insights.speedruns.length > 0 && (
            <ReadBlock id="gp:speed" title={t("game.speedrunRecords")}>
              <ul class="plain-list">
                {insights.speedruns.slice(0, 4).map((r) => (
                  <li key={r.category}>
                    <strong class="t-num">{r.timeFormatted}</strong> · {r.category} · {r.runner}
                  </li>
                ))}
              </ul>
            </ReadBlock>
          )}
          <ReadBlock id="gp:files" title={t("game.installation")}>
            <ul class="plain-list">
              <li>{t("game.storeLabel", { store: providerDisplayName(game.provider) })}</li>
              {game.installDir && <li class="break">{t("game.folderLabel", { folder: game.installDir })}</li>}
              {game.playCount > 0 && <li>{t("game.openedTimes", { count: game.playCount })}</li>}
              <li>{t("game.addedOn", { date: formatDate(game.addedAt) })}</li>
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
    <button ref={ref} {...props} type="button" class={`btn ${p.primary ? "btn-primary gp-play" : ""}`} data-hint-confirm={p.label}>
      <I aria-hidden="true" />
      {p.label}
    </button>
  );
}

