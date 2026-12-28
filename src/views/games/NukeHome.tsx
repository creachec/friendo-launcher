import { useEffect, useMemo, useRef, useState } from "preact/hooks";
import { Info, Play } from "lucide-preact";
import type { GameRecord } from "../../types";
import { compareLocale, formatDate, locale, t } from "../../i18n";
import { useScreenActions } from "../../nav/dispatch";
import { focusById, focusedId } from "../../nav/focus";
import { stageGameId } from "../../shell/stage";
import { formatPlayTime, launchedAt, libraryGames, providerDisplayName, resolveGameArtwork } from "../../state/appStore";
import { achievementPct, achievements, lastPlayed, playTime } from "../../state/gameStats";
import { Button } from "../../ui/controls";
import { Tile } from "../../ui/Tile";
import { openEditMedia, openGameDetails, openGameOptions, playGame } from "./gameActions";

/** Covers drawn before and after the selected one. The rest of the library costs nothing. */
const BEHIND = 2;
const AHEAD = 8;

/** Where a cover stands, `d` places from the selected one: the line recedes into the blast. */
export function slotStyle(d: number): { transform: string; opacity: number; zIndex: number; "--shade"?: number } {
  if (d < 0) {
    return { transform: `translate3d(${d * 12}rem, 0, 0) rotateY(16deg)`, opacity: d === -1 ? 0.55 : 0, zIndex: 20 + d };
  }
  if (d === 0) return { transform: "translate3d(0, 0, 0)", opacity: 1, zIndex: 40 };
  return {
    transform: `translate3d(${(1.5 + d * 6.4).toFixed(1)}rem, 0, ${(-d * 7.5).toFixed(1)}rem) rotateY(-22deg)`,
    opacity: d >= AHEAD ? 0 : d === AHEAD - 1 ? 0.5 : 1,
    "--shade": +(d * 0.09).toFixed(2),
    zIndex: 30 - d,
  };
}

const DAY = 86_400_000;
export function lastPlayedLabel(at: number | null, now = Date.now()): string {
  if (!at) return t("nuke.never");
  const midnight = (ts: number) => new Date(ts).setHours(0, 0, 0, 0);
  const days = Math.round((midnight(now) - midnight(at)) / DAY);
  if (days <= 0) return t("nuke.today");
  if (days === 1) return t("nuke.yesterday");
  return days < 30 ? t("nuke.daysAgo", { days }) : formatDate(at);
}

function Title({ game }: { game: GameRecord }) {
  const logo = resolveGameArtwork(game, "logo");
  const [failed, setFailed] = useState<string>();
  if (logo && logo !== failed) return <img class="nuke-logo" src={logo} alt={game.title} onError={() => setFailed(logo)} />;
  return <h1 class="nuke-title" data-long={game.title.length > 18}>{game.title}</h1>;
}

function Gauges({ game }: { game: GameRecord }) {
  const pct = achievementPct(game);
  const count = achievements(game);
  const time = playTime(game);
  return (
    <dl class="nuke-gauges">
      <div>
        <dt>{t("nuke.playTime")}</dt>
        <dd>{time > 0 ? formatPlayTime(time) : t("nuke.none")}</dd>
      </div>
      <div>
        <dt>{t("nuke.lastPlayed")}</dt>
        <dd>{lastPlayedLabel(lastPlayed(game))}</dd>
      </div>
      {count && (
        <div class="nuke-ach">
          {pct !== null && (
            <svg viewBox="0 0 36 36" aria-hidden="true">
              <circle cx="18" cy="18" r="15.5" />
              <circle class="on" cx="18" cy="18" r="15.5" pathLength={100} stroke-dasharray={`${pct} 100`} />
            </svg>
          )}
          <span>
            <dt>{t("nav.achievements")}</dt>
            <dd>{count.earned}{count.total > 0 && <small> / {count.total}</small>}</dd>
          </span>
        </div>
      )}
    </dl>
  );
}

/** Início of the Nuke theme: covers queue up on the reactor floor, the selected one in front. */
export function NukeInicio() {
  const lang = locale.value;
  const list = useMemo(
    () => [...libraryGames.value].sort((a, b) => (lastPlayed(b) ?? 0) - (lastPlayed(a) ?? 0) || compareLocale(a.sortKey, b.sortKey)),
    [libraryGames.value, lang],
  );
  const index = Math.max(0, list.findIndex((g) => g.id === stageGameId.value));
  const game = list[index];
  useEffect(() => {
    if (game && stageGameId.peek() !== game.id) stageGameId.value = game.id;
  }, [game?.id]);

  // The covers scatter with the detonation, then come back if the game did not open.
  const press = launchedAt.value;
  const seen = useRef(press);
  const [blasting, setBlasting] = useState(false);
  useEffect(() => {
    if (press === seen.current) return;
    seen.current = press;
    setBlasting(true);
    const timer = window.setTimeout(() => setBlasting(false), 2200);
    return () => window.clearTimeout(timer);
  }, [press]);

  const step = (by: number, dir: "left" | "right") => {
    const next = list[index + by];
    return next ? focusById(`nuke:${next.id}`, { dir, scroll: false }) : false;
  };
  useScreenActions((action) => {
    const id = focusedId.peek() ?? "";
    if (id.startsWith("nuke:")) {
      // The line is one row in perspective: neighbours come from the list, not from the picture.
      if (action === "left" || action === "right") {
        step(action === "left" ? -1 : 1, action);
        return true;
      }
      if (action === "up") return focusById("nuke-play", { dir: "up" });
    }
    if ((id === "nuke-play" || id === "nuke-details") && action === "down" && game) {
      return focusById(`nuke:${game.id}`, { dir: "down", scroll: false });
    }
    return false;
  });

  const wheel = useRef(0);
  const onWheel = (e: WheelEvent) => {
    const now = performance.now();
    const by = Math.sign(e.deltaY || e.deltaX);
    if (!by || now - wheel.current < 90) return;
    wheel.current = now;
    step(by, by < 0 ? "left" : "right");
  };

  if (!game) return null;
  const from = Math.max(0, index - BEHIND);
  return (
    <div class="nuke-home" data-blasting={blasting}>
      <section class="nuke-info" key={game.id}>
        <span class="t-label nuke-tag">
          <b class="t-num">{String(index + 1).padStart(3, "0")}</b> {t("playerHub.ofTotal", { total: list.length }).trim()}
          <i />
          {game.platformLabel || providerDisplayName(game.provider)}
          {game.genres[0] && <><i />{game.genres[0]}</>}
        </span>
        <Title game={game} />
        <Gauges game={game} />
      </section>
      <div class="hero-actions nuke-actions">
        <Button id="nuke-play" group="nuke-actions" label={t("common.play")} icon={Play} variant="primary" onConfirm={() => void playGame(game)} />
        <Button id="nuke-details" group="nuke-actions" label={t("common.details")} icon={Info} onConfirm={() => openGameDetails(game)} />
      </div>
      <div class="nuke-line" role="list" aria-label={t("home.yourGames")} onWheel={onWheel}>
        {list.slice(from, index + AHEAD + 1).map((g, i) => {
          const d = from + i - index;
          return (
            <div
              key={g.id}
              class="nuke-slot"
              role="listitem"
              data-current={d === 0}
              style={slotStyle(d)}
              // The mouse brings a cover to the front first; only the front one starts the game.
              onClick={d === 0 ? undefined : () => focusById(`nuke:${g.id}`, { scroll: false })}
            >
              <Tile
                id={`nuke:${g.id}`}
                group="nuke-line"
                game={g}
                autoFocus={d === 0}
                hintConfirm={t("common.play")}
                onConfirm={() => (d === 0 ? void playGame(g) : void focusById(`nuke:${g.id}`, { scroll: false }))}
                onOptions={() => openGameOptions(g)}
                onSelect={() => openEditMedia(g)}
                onFocus={() => {
                  stageGameId.value = g.id;
                }}
              />
            </div>
          );
        })}
      </div>
      <div class="nuke-scale" aria-hidden="true">
        <span style={{ transform: `scaleX(${list.length > 1 ? index / (list.length - 1) : 1})` }} />
      </div>
    </div>
  );
}
