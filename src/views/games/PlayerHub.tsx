import type { ComponentChildren } from "preact";
import { useMemo, useState } from "preact/hooks";
import {
  Activity,
  ChevronRight,
  Clock3,
  Gamepad2,
  Layers3,
  Link2,
  RefreshCw,
  Search,
  Trophy,
  UserRound,
  X,
} from "lucide-preact";
import { focusById, useFocusable } from "../../nav/focus";
import { compareLocale, formatDate, formatNumber, formatTime, t, toLowerLocale, type TranslationKey } from "../../i18n";
import { pushScreen } from "../../nav/router";
import { achievements, games, profile, resolveGameArtwork } from "../../state/appStore";
import {
  activityDays, recentLines, recentTime, recentInfo,
  localLines,
  platformDisplayName,
  platformLines,
  platforms,
  summarize,
  usePlayer,
  type GameLine,
  type PlayerSnapshot,
} from "../../state/player";
import { askText } from "../../ui/keyboard";
import { fold } from "../../state/search";
import { openGameDetails } from "./gameActions";
import "../../ui/player.css";

const TAB_IDS = ["overview", "trophies", "games", "activity", "connections"] as const;
type TabId = (typeof TAB_IDS)[number];
const TAB_LABEL_KEYS: Record<TabId, TranslationKey> = {
  overview: "playerHub.tab.overview",
  trophies: "playerHub.tab.trophies",
  games: "playerHub.tab.games",
  activity: "playerHub.tab.activity",
  connections: "playerHub.tab.connections",
};
type Voice = PlayerSnapshot["voice"];
const number = (n: number) => formatNumber(n);
export function duration(ms: number) {
  if (ms <= 0) return t("sessions.zeroMin");
  if (ms < 3_600_000) return t("common.minutesShort", { count: number(Math.max(1, Math.round(ms / 60_000))) });
  return t("common.hoursSpaceShort", { value: formatNumber(ms / 3_600_000, { maximumFractionDigits: ms >= 36_000_000 ? 0 : 1 }) });
}
const dayLabel = (at: number) => formatDate(at, { day: "2-digit", month: "short" });
const percent = (earned: number, total: number) =>
  total ? Math.min(earned < total ? 99 : 100, Math.round((100 * earned) / total)) : 0;
const settingsPage = () => pushScreen("settings", { section: "contas" });

function Action(p: {
  id: string;
  group?: string;
  run: () => void;
  children: ComponentChildren;
  style?: string;
  label?: string;
  hint?: string;
  active?: boolean;
  initial?: boolean;
}) {
  const { ref, props } = useFocusable<HTMLButtonElement>({
    id: "ph:" + p.id,
    group: "ph:" + (p.group || "navigation"),
    autoFocus: p.initial,
    onConfirm: p.run,
  });
  return (
    <button
      ref={ref}
      {...props}
      type="button"
      class={"ph-action " + (p.style || "")}
      aria-label={p.label}
      aria-pressed={p.active}
      data-hint-confirm={p.hint || p.label || t("common.open")}
    >
      {p.children}
    </button>
  );
}

function Image(p: { src?: string | null; backup?: string | null; style?: string; lazy?: boolean }) {
  if (!p.src) return null;
  return (
    <img
      key={p.src}
      src={p.src}
      class={p.style}
      alt=""
      decoding="async"
      referrerPolicy="no-referrer"
      loading={p.lazy ? "lazy" : "eager"}
      onLoad={(event) => {
        const img = event.currentTarget;
        if (p.lazy) img.classList.toggle("ph-mini", img.naturalWidth < 80);
      }}
      onError={(e) => {
        const el = e.currentTarget;
        if (p.backup && el.getAttribute("src") !== p.backup) el.src = p.backup;
        else el.hidden = true;
      }}
    />
  );
}

function Identity({ voice, earned, total, source }: { voice: Voice; earned: number; total: number; source: string }) {
  const me = profile.value;
  const p = voice?.player;
  const name = p?.name || me.displayName || t("common.playerDefault");
  const status = voice?.current ? t("playerHub.playingGame", { game: voice.current }) : p?.bio || me.customStatus;
  const progress = percent(earned, total);
  const presence = {
    online: t("common.online"),
    busy: t("common.busy"),
    away: t("common.away"),
    invisible: t("common.invisible"),
  }[me.presence];
  return (
    <header class="ph-hero">
      <div class="ph-art" aria-hidden="true">
        <Image src={p?.banner} style="ph-banner" />
        <Image src={p?.effect} style="ph-effect" />
        <Image src={p?.frameTop} style="ph-frame ph-top" />
        <Image src={p?.frameBottom} style="ph-frame ph-bottom" />
      </div>
      <div class="ph-avatar">
        <span>{Array.from(name)[0]}</span>
        <Image src={p?.avatar || me.avatarUrl} style="ph-photo" />
        <Image src={p?.decoration} style="ph-decoration" />
        {p && <i data-state={me.presence} title={presence} aria-label={presence} />}
      </div>
      <div class="ph-person">
        <div class="ph-handle">
          {p?.username ? "@" + p.username : t("playerHub.localProfile")}
          {p && (
            <>
              <span>·</span>
              {presence}
            </>
          )}
        </div>
        <div class="ph-name">
          <h1>{name}</h1>
          {p?.tag && (
            <span class="ph-tag" style={{ "--tag": p.tagColor || "var(--accent)" }}>
              <Image src={p.tagIcon} />
              {p.tag}
            </span>
          )}
        </div>
        {status && <div class="ph-status">{status}</div>}
      </div>
      <div class="ph-score">
        <div>
          <span class="ph-caption">{t("playerHub.trophiesSource", { source })}</span>
          <strong>
            {number(earned)}
            {total > 0 && <small>{t("playerHub.ofTotal", { total: number(total) })}</small>}
          </strong>
        </div>
        <div class="ph-ring" style={{ "--pct": progress + "%" }}>
          <Trophy />
          {total > 0 && <b>{progress}%</b>}
        </div>
      </div>
    </header>
  );
}

function GameArt({ line }: { line: GameLine }) {
  const g = line.remote;
  const steam =
    g?.provider === "steam" && /^\d+$/.test(g.external_id)
      ? "https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/" + g.external_id + "/header.jpg"
      : null;
  return (
    <span class="ph-thumb">
      <Gamepad2 />
      <Image
        lazy
        src={resolveGameArtwork(line.local, "banner") || steam || g?.icon || resolveGameArtwork(line.local, "card")}
        backup={g?.icon}
      />
    </span>
  );
}
function GameRow({
  line,
  owner,
  rank,
  trophies,
}: {
  line: GameLine;
  owner?: string;
  rank?: number;
  trophies?: boolean;
}) {
  const total = line.total,
    earned = line.earned;
  const progress = total && earned != null ? percent(earned, total) : null;
  const trophySet = line.remote?.provider === "playstation" && line.remote.external_id.startsWith("trophy:");
  const open = () => {
    if (line.remote && owner) pushScreen("achievements", { owner, voiceKey: line.key }, { single: false });
    else if (line.local && trophies) pushScreen("achievements", { gameId: line.local.id }, { single: false });
    else if (line.local) openGameDetails(line.local);
  };
  return (
    <Action
      style="ph-game"
      id={"game:" + line.key}
      group="games"
      run={open}
      hint={trophies ? t("playerHub.viewTrophies") : t("organizer.viewGame")}
    >
      {rank && <span class="ph-rank">{rank}</span>}
      <GameArt line={line} />
      <span class="ph-title">
        <b>{line.name}</b>
        <small>
          {rank ? recentInfo(line) : line.local && !line.remote
            ? line.local.platformLabel || platformDisplayName(line.provider)
            : platformDisplayName(line.provider)}
          {line.mastered ? t("playerHub.mastered") : line.points ? " · " + t("common.pointsShort", { count: number(line.points) }) : ""}
        </small>
      </span>
      {trophies && progress != null ? (
        <span class="ph-earned">
          <span>
            {number(earned!)} / {number(total!)} <b>{progress}%</b>
          </span>
          <span class="ph-meter">
            <i style={{ width: progress + "%" }} />
          </span>
        </span>
      ) : trophies ? (
        <span class="ph-time">{earned ? t("playerHub.unlockedCount", { count: number(earned) }) : t("playerHub.checkTrophies")}</span>
      ) : (
        <span class="ph-time">
          {rank ? recentTime(line) : line.ms
            ? duration(line.ms)
            : trophySet
              ? t("nav.trophies")
              : line.remote && line.remote.total_ms == null
                ? t("playerHub.noTimeReported")
                : t("playerHub.notPlayed")}
        </span>
      )}
      <ChevronRight />
    </Action>
  );
}

function Chart({ days }: { days: ReturnType<typeof activityDays> }) {
  const max = Math.max(...days.bars.map((d) => d.ms), 1);
  const weekdays = t("playerHub.weekdays");
  return (
    <span
      class="ph-graph"
      role="img"
      aria-label={days.bars.map((d) => dayLabel(+d.date) + " " + duration(d.ms)).join(", ")}
    >
      {days.bars.map(({ date, ms }) => (
        <span key={+date} title={dayLabel(+date) + " · " + duration(ms)}>
          <span>
            <i style={{ height: ms ? Math.max((ms / max) * 100, 4) + "%" : 0 }} />
          </span>
          <small>{weekdays[date.getDay()] ?? ""}</small>
        </span>
      ))}
    </span>
  );
}
function Metric({ caption, children }: { caption: string; children: ComponentChildren }) {
  return (
    <div class="ph-metric">
      <small>{caption}</small>
      <strong>{children}</strong>
    </div>
  );
}

function Accounts({ voice, browse }: { voice: Voice; browse: (id: string) => void }) {
  return (
    <>
      <div class="ph-caption">{voice ? t("playerHub.voiceAccounts") : t("playerHub.voiceAccess")}</div>
      <div class="ph-accounts">
        {voice?.accounts.map((account) => {
          const count = voice.library?.items.filter((g) => g.provider === account.provider).length;
          const needsAuth = /expired|reauth|error|invalid/.test(account.state);
          const info = needsAuth
            ? t("playerHub.reviewInVoice")
            : account.state === "listed"
              ? t("playerHub.onProfile")
              : count
                ? t("common.gamesCount", { count })
                : t("playerHub.noImportedGames");
          return (
            <Action
              key={account.provider}
              id={"account:" + account.provider}
              group="accounts"
              style="ph-account"
              hint={count ? t("playerHub.viewGames") : t("playerHub.viewProfile")}
              run={() => (count ? browse(account.provider) : pushScreen("profile"))}
            >
              <Link2 />
              <span class="ph-title">
                <b>{platformDisplayName(account.provider)}</b>
                <small>{[account.name, info].filter(Boolean).join(" · ")}</small>
              </span>
              <ChevronRight />
            </Action>
          );
        })}
      </div>
      <div class="ph-explain">
        <span>
          {voice
            ? t("playerHub.voiceLinkedHelp")
            : t("playerHub.voiceUnlinkedHelp")}
        </span>
        <Action id="settings" group="connect" run={settingsPage}>
          {voice ? t("playerHub.accountSettings") : t("home.signInFriendoVoice")}
          <ChevronRight />
        </Action>
      </div>
    </>
  );
}

export function PlayerHub({ embedded, children }: { embedded?: boolean; children?: ComponentChildren }) {
  const { report, busy, refresh } = usePlayer();
  const [tab, setTab] = useState<TabId>("overview");
  const [provider, setProvider] = useState("");
  const [search, setSearch] = useState("");
  const [page, setPage] = useState(0);
  const voice = report?.voice ?? null;
  const player = voice?.player;
  const library = voice?.library;
  const local = useMemo(() => localLines(games.value, achievements.value), [games.value, achievements.value]);
  const remote = useMemo(() => platformLines(library?.items || [], games.value), [library, games.value]);
  const fromVoice = remote.length > 0 && provider !== "local";
  const source = fromVoice ? t("common.platforms") : t("common.thisPc");
  const filter = fromVoice && remote.some((g) => g.provider === provider) ? provider : "";
  const list = useMemo(() => {
    const lines = fromVoice ? remote : local;
    return lines
      .filter((g) => !filter || g.provider === filter)
      .sort((a, b) => b.ms - a.ms || b.last - a.last || compareLocale(a.name, b.name));
  }, [remote, local, fromVoice, filter]);
  const stats = useMemo(
    () => (fromVoice && !filter && library?.summary) || summarize(list),
    [fromVoice, filter, library, list],
  );
  const totals = fromVoice && !filter ? library!.total : list.length;
  const history = voice ? voice.history : report?.local;
  const days = useMemo(() => activityDays(history || []), [history]);
  const summary = voice?.stats;
  const trophies = tab === "trophies";
  // The Voice catalog also carries separate PlayStation time records (title:)
  // and trophy sets (trophy:). Only sets can answer a trophy query.
  const candidates = useMemo(
    () =>
      trophies
        ? list
            .filter(
              (g) =>
                g.total ||
                g.earned ||
                (g.remote && g.ms > 0 && (g.provider === "steam" || g.provider === "xbox") && !g.remote.achievements),
            )
            .sort((a, b) => (b.earned ?? -1) - (a.earned ?? -1) || b.ms - a.ms)
        : list,
    [list, trophies],
  );
  const collection = useMemo(() => {
    const words = fold(search).split(" ");
    return search
      ? candidates.filter((g) => {
          const title = fold(g.name);
          return words.every((word) => title.includes(word));
        })
      : candidates;
  }, [candidates, search]);
  const findGame = async () => {
    const term = await askText({
      title: t("playerHub.searchInTab", { tab: toLowerLocale(t(TAB_LABEL_KEYS[tab])) }),
      initial: search,
      placeholder: t("playerHub.gameNamePlaceholder"),
      submitLabel: t("common.search"),
    });
    if (term !== null) {
      setSearch(term.trim());
      setPage(0);
    }
  };
  const top = useMemo(() => recentLines(games.value, library?.items || []).slice(0, 3), [games.value, library]);
  const finished = collection.filter((g) => g.mastered || (g.total && g.earned === g.total)).length;
  const size = 20;
  const pages = Math.max(1, Math.ceil(collection.length / size));
  const current = Math.min(page, pages - 1);
  const select = (next: TabId, id = "") => {
    setProvider(id);
    setPage(0);
    setSearch("");
    setTab(next);
    focusById("ph:" + TAB_IDS.indexOf(next), { silent: true });
  };
  const changePage = (step: number) => {
    setPage(current + step);
    focusById("ph:source:" + (fromVoice ? provider || "all" : "local"), { silent: true });
  };
  const note = report?.offline
    ? t("playerHub.voiceOfflineNote")
    : voice?.partial
      ? t("playerHub.voicePartialNote")
      : !voice && !busy && report
        ? t("playerHub.localOnlyNote")
        : "";
  const activityUnavailable = voice?.hidden
    ? t("playerHub.historyPrivate")
    : !history
      ? t("playerHub.historyUnavailable")
      : t("playerHub.noRecentSessions14");
  const content = (
    <section
      class="ph"
      aria-label={t("playerHub.sectionAria")}
      style={{
        "--accent": player?.accent || player?.border || "var(--focus)",
        "--outline": player?.border || "var(--accent)",
        "--glow": player?.glow || "var(--accent)",
      }}
    >
      <Identity
        voice={voice}
        earned={stats.achievements_earned}
        total={stats.achievements_total}
        source={filter ? platformDisplayName(filter) : source}
      />
      <nav class="ph-nav" aria-label={t("playerHub.navAria")}>
        {TAB_IDS.map((tabId, i) => {
          const label = t(TAB_LABEL_KEYS[tabId]);
          return (
            <Action
              key={tabId}
              id={String(i)}
              run={() => select(tabId)}
              active={tab === tabId}
              initial={tab === tabId}
              hint={label}
            >
              {label}
            </Action>
          );
        })}
        <span class="ph-spacer" role="status">
          {busy ? t("playerHub.updating") : note}
        </span>
        {(trophies || tab === "games") && (
          <Action id="search" label={t("library.searchGame")} style="ph-icon" run={() => void findGame()}>
            <Search />
          </Action>
        )}
        <Action id="refresh" label={t("playerHub.refreshProfile")} style="ph-icon" run={refresh}>
          <RefreshCw />
        </Action>
        <Action id="profile" label={t("playerHub.myProfile")} style="ph-icon" run={() => pushScreen("profile")}>
          <UserRound />
        </Action>
      </nav>
      {!report ? (
        <div class="ph-message">{t("playerHub.loadingProfile")}</div>
      ) : tab === "overview" ? (
        <>
          <div class="ph-metrics">
            <Metric caption={t("playerHub.inLibrary")}>
              <Gamepad2 />
              {number(totals)}
              <small>{t("playerHub.playedCount", { count: number(stats.played) })}</small>
            </Metric>
            <Metric caption={fromVoice ? t("playerHub.onPlatforms") : t("playerHub.timeOnPc")}>
              <Clock3 />
              {duration(stats.total_ms)}
            </Metric>
            {summary ? (
              <Metric caption={t("playerHub.onFriendoVoice")}>
                <Activity />
                {duration(summary.ms)}
              </Metric>
            ) : (
              <Metric caption={t("playerHub.completedGames")}>
                <Trophy />
                {number(finished)}
              </Metric>
            )}
            <Metric caption={summary ? t("playerHub.voiceSessions") : t("playerHub.sessions14Days")}>
              <Layers3 />
              {summary ? number(summary.sessions) : history ? number(days.recent.length) : "—"}
            </Metric>
          </div>
          <div class="ph-overview">
            <section class="ph-block">
              <div class="ph-heading">
                <h2>{t("home.recentGames")}</h2>
                <span>{t("playerHub.totalTimePerGame")}</span>
              </div>
              {top.map((line, i) => (
                <GameRow key={line.key} line={line} rank={i + 1} owner={player?.id} />
              ))}
              {!top.length && <div class="ph-message">{t("playerHub.noDatedGames")}</div>}
            </section>
            <Action
              id="activity"
              group="overview"
              style="ph-block ph-chart"
              hint={t("playerHub.viewActivity")}
              run={() => select("activity")}
            >
              <span class="ph-heading">
                <b>{t("playerHub.last14Days")}</b>
                <span>
                  {voice ? t("nav.voice") : t("common.thisPc")} <ChevronRight />
                </span>
              </span>
              {days.recent.length ? (
                <>
                  <span class="ph-daily">
                    <b>{duration(days.total)}</b> · {t("common.activeDaysCount", { count: days.active })}
                  </span>
                  <Chart days={days} />
                </>
              ) : (
                <span class="ph-message">{activityUnavailable}</span>
              )}
            </Action>
          </div>
        </>
      ) : tab === "activity" ? (
        <>
          <Action
            id="local-sessions"
            group="sessions"
            style="ph-game"
            hint={t("playerHub.openLocalHistory")}
            run={() => pushScreen("session-history", {}, { single: false })}
          >
            <Clock3 />
            <span class="ph-title">
              <b>{t("playerHub.mySessionsOnPc")}</b>
              <small>{t("playerHub.mySessionsDesc")}</small>
            </span>
            <ChevronRight />
          </Action>
          <div class="ph-metrics">
            <Metric caption={voice ? t("playerHub.friendo14Days") : t("playerHub.pc14Days")}>
              {history ? duration(days.total) : "—"}
            </Metric>
            <Metric caption={t("playerHub.sessions")}>{history ? days.recent.length : "—"}</Metric>
            <Metric caption={t("playerHub.activeDays")}>{history ? t("playerHub.activeDaysOf14", { active: days.active }) : "—"}</Metric>
            {voice && (
              <Metric caption={t("playerHub.platforms14Days")}>
                {library?.summary ? duration(library.summary.recent_ms) : "—"}
              </Metric>
            )}
          </div>
          {days.recent.length ? (
            <>
              <div class="ph-block ph-full">
                <Chart days={days} />
              </div>
              <div class="ph-heading">
                <h2>{t("playerHub.recentSessions")}</h2>
                <span>{voice ? t("nav.voice") : t("common.thisPc")}</span>
              </div>
              {days.recent.map((item, i) => (
                <SessionRow key={i} index={i} name={item.name} ms={item.ms} at={item.at} icon={item.icon} />
              ))}
            </>
          ) : (
            <p class="ph-message">{activityUnavailable}</p>
          )}
        </>
      ) : tab === "connections" ? (
        <Accounts voice={voice} browse={(id) => select("games", id)} />
      ) : (
        <>
          <div class="ph-filters">
            {remote.length > 0 &&
              [
                "",
                ...Object.keys(platforms).filter(
                  (id) => remote.some((g) => g.provider === id) && !(trophies && id === "nintendo"),
                ),
              ].map((id) => (
                <Action
                  key={id}
                  id={"source:" + (id || "all")}
                  group="source"
                  active={fromVoice && filter === id}
                  run={() => {
                    setProvider(id);
                    setPage(0);
                  }}
                >
                  {id ? platformDisplayName(id) : t("common.platforms")}
                </Action>
              ))}
            <Action
              id="source:local"
              active={!fromVoice}
              group="source"
              run={() => {
                setProvider("local");
                setPage(0);
              }}
            >
              {t("common.thisPc")}
            </Action>
            {search && (
              <Action
                id="clear"
                group="source"
                style="ph-clear"
                hint={t("playerHub.clearSearch")}
                run={() => {
                  setPage(0);
                  setSearch("");
                }}
              >
                <span>{search}</span>
                <X />
              </Action>
            )}
            <span>
              {t("common.gamesCount", { count: collection.length })}
              {trophies
                ? " · " + t("common.completedCount", { count: finished })
                : " · " + duration(search ? summarize(collection).total_ms : stats.total_ms)}
            </span>
          </div>
          {collection.slice(current * size, (current + 1) * size).map((line) => (
            <GameRow key={line.key} line={line} owner={player?.id} trophies={trophies} />
          ))}
          {!collection.length && (
            <div class="ph-message">
              {search
                ? t("playerHub.noSearchResults")
                : trophies
                  ? t("playerHub.noTrophiesInSelection")
                  : t("playerHub.noGamesInSelection")}
            </div>
          )}
          {pages > 1 && (
            <div class="ph-pages">
              {current > 0 && (
                <Action id="previous" group="pages" run={() => changePage(-1)}>
                  {t("common.previous")}
                </Action>
              )}
              <span>
                {current + 1} / {pages}
              </span>
              {current + 1 < pages && (
                <Action id="next" group="pages" run={() => changePage(1)}>
                  {t("playerHub.nextPage")}
                </Action>
              )}
            </div>
          )}
          {trophies && !fromVoice && children}
        </>
      )}
    </section>
  );
  return embedded ? (
    content
  ) : (
    <div class="ph-page" data-focus-region="content">
      {content}
    </div>
  );
}

function SessionRow(p: { index: number; name: string; ms: number; at: number; icon?: string }) {
  const { ref, props } = useFocusable<HTMLDivElement>({ id: "ph:session:" + p.index, group: "ph:sessions" });
  return (
    <div ref={ref} {...props} class="ph-action ph-game" data-hint-confirm="">
      <span class="ph-thumb">
        <Gamepad2 />
        <Image src={p.icon} lazy />
      </span>
      <span class="ph-title">
        <b>{p.name || t("common.gameFallback")}</b>
        <small>
          {dayLabel(p.at)} · {formatTime(p.at, { hour: "2-digit", minute: "2-digit" })}
        </small>
      </span>
      <span>{duration(p.ms)}</span>
    </div>
  );
}
