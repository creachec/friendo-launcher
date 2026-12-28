import { useEffect, useState } from "preact/hooks";
import { Lock, Medal, Trophy } from "lucide-preact";
import type { AchievementRecord, GameAchievementsSummary, RaFriendComparison } from "../../types";
import type { ScreenProps } from "../../shell/Outlet";
import * as api from "../../api/tauri";
import { formatDate, formatNumber, localizeError, t } from "../../i18n";
import { useFocusable } from "../../nav/focus";
import { popScreen, pushScreen } from "../../nav/router";
import { stageGameId } from "../../shell/stage";
import { achievements, games, settings } from "../../state/appStore";
import { Button, Chip } from "../../ui/controls";
import { duration, PlayerHub } from "./PlayerHub";
import {
  cachedVoice,
  gameKey,
  linkedGame,
  platformDisplayName,
  usePlayer,
  type VoiceGame,
  type VoiceTrophy,
} from "../../state/player";
import { Page } from "../../ui/Page";
import { useHints } from "../../ui/hints";

function pct(s: { unlocked: number; total: number }): number {
  return s.total > 0 ? Math.round((s.unlocked / s.total) * 100) : 0;
}

export function AchievementsOverview(p: { embedded?: boolean }) {
  const [friends, setFriends] = useState<RaFriendComparison[]>([]);
  useEffect(() => {
    if (!settings.value.raEnabled || !settings.value.raUsername) return;
    api
      .fetchRaFriends()
      .then(setFriends)
      .catch(() => {});
  }, []);

  return (
    <PlayerHub embedded={p.embedded}>
      {friends.length > 0 && (
        <>
          <h2 class="shelf-title" style={{ margin: "2.5rem 0 1rem" }}>
            {t("achievements.raFriends")}
          </h2>
          <div class="list">
            {friends.map((f) => (
              <FriendRow key={f.username} friend={f} />
            ))}
          </div>
        </>
      )}
    </PlayerHub>
  );
}

function FriendRow({ friend }: { friend: RaFriendComparison }) {
  const { ref, props } = useFocusable<HTMLDivElement>({ id: `raf:${friend.username}`, group: "ra-friends" });
  return (
    <div ref={ref} {...props} class="list-row" data-hint-confirm="">
      <span class="list-thumb round">{friend.avatarUrl ? <img src={friend.avatarUrl} alt="" loading="lazy" decoding="async" /> : <Medal />}</span>
      <span class="list-main">
        <span class="list-title">{friend.username}</span>
        <span class="list-sub">
          {t("achievements.raFriendSub", { unlocked: friend.unlockedCount, mastered: friend.masteredTitles.length })}
        </span>
      </span>
      <span class="list-end t-num">{t("common.pointsShort", { count: friend.points })}</span>
    </div>
  );
}

function AchievementRow({
  a,
  autoFocus,
}: {
  a: Pick<
    AchievementRecord,
    "id" | "title" | "unlocked" | "unlockedAt" | "description" | "iconUrl" | "iconLockedUrl" | "points" | "rarityPct"
  >;
  autoFocus?: boolean;
}) {
  const { ref, props } = useFocusable<HTMLDivElement>({ id: `ach:${a.id}`, group: "ach-list", autoFocus });
  const icon = a.unlocked ? a.iconUrl : a.iconLockedUrl || a.iconUrl;
  return (
    <div ref={ref} {...props} class={`list-row ${a.unlocked ? "" : "locked"}`} data-hint-confirm="">
      <span class="list-thumb">
        {icon ? <img src={icon} alt="" loading="lazy" /> : a.unlocked ? <Trophy /> : <Lock />}
      </span>
      <span class="list-main">
        <span class="list-title">{a.title}</span>
        <span class="list-sub">{a.description || t("achievements.secret")}</span>
      </span>
      <span class="list-end">
        {a.points > 0 && <span class="t-num">{t("common.pointsShort", { count: a.points })}</span>}
        {a.rarityPct != null && (
          <span class="t-caption t-num">
            {t("achievements.rarity", { pct: formatNumber(a.rarityPct, { maximumFractionDigits: 1, minimumFractionDigits: 1 }) })}
          </span>
        )}
        {a.unlocked && a.unlockedAt ? (
          <span class="t-caption">{formatDate(a.unlockedAt)}</span>
        ) : !a.unlocked ? (
          <span class="t-caption">{t("achievements.locked")}</span>
        ) : null}
      </span>
    </div>
  );
}

type Filter = "all" | "unlocked" | "locked";

function GameAchievements({ gameId }: { gameId: string }) {
  const game = games.value.find((g) => g.id === gameId);
  // What was saved last time shows at once (and offline); the fresh list replaces it.
  const cached = achievements.value.find((s) => s.gameId === gameId) ?? null;
  const [data, setData] = useState<GameAchievementsSummary | null>(cached);
  const [error, setError] = useState<string | null>(null);
  const [filter, setFilter] = useState<Filter>("all");
  useEffect(() => {
    stageGameId.value = gameId;
    setError(null);
    let active = true;
    setData(cached);
    void (async () => {
      const [local] = await api.listAllAchievements(gameId).catch(() => []);
      if (!active) return;
      if (local) setData(local);
      try {
        const fresh = await api.fetchGameAchievements(gameId);
        if (!active || (!fresh.total && (local?.total || cached?.total))) return;
        if (fresh.achievements.length || !local?.achievements.length) setData(fresh);
        const summary = { ...fresh, achievements: [] };
        achievements.value = achievements.value.some((s) => s.gameId === gameId)
          ? achievements.value.map((s) => (s.gameId === gameId ? summary : s))
          : [...achievements.value, summary];
      } catch (e) {
        if (active) setError(localizeError(e));
      }
    })();
    return () => {
      active = false;
    };
  }, [gameId]);

  const { report } = usePlayer();
  const voice = report?.voice;
  const linked = game && voice?.library && linkedGame(game, voice.library.items);
  if (voice && linked && linked.provider !== "nintendo" && !data?.achievements?.length) {
    return <VoiceDetails key={voice.player.id + gameKey(linked)} owner={voice.player.id} game={linked} />;
  }
  const list = (data?.achievements ?? []).filter((a) =>
    filter === "all" ? true : filter === "unlocked" ? a.unlocked : !a.unlocked,
  );
  const sorted = [...list].sort(
    (a, b) => Number(b.unlocked) - Number(a.unlocked) || (b.unlockedAt ?? 0) - (a.unlockedAt ?? 0),
  );
  return (
    <Page
      kicker={t("nav.achievements")}
      title={game?.title ?? data?.gameTitle ?? t("common.gameFallback")}
      aside={
        data ? (
          <span class="t-num">
            {data.unlocked}/{data.total} · {pct(data)}%
          </span>
        ) : undefined
      }
    >
      {error && (
        <p class="t-body">
          {data
            ? t("achievements.offlineCachedError", { error })
            : t("achievements.loadError", { error })}
        </p>
      )}
      {!data && !error && <p class="t-body">{t("achievements.loading")}</p>}
      {data && (
        <>
          <div class="progress" style={{ marginBottom: "1.5rem" }}>
            <span style={{ width: `${pct(data)}%` }} />
          </div>
          <div class="chip-row" role="toolbar" aria-label={t("achievements.filterAria")}>
            {(
              [
                ["all", t("achievements.filter.all"), data.total],
                ["unlocked", t("achievements.filter.unlocked"), data.unlocked],
                ["locked", t("achievements.filter.locked"), data.total - data.unlocked],
              ] as Array<[Filter, string, number]>
            ).map(([id, label, count]) => (
              <Chip
                key={id}
                id={`af:${id}`}
                group="ach-filter"
                label={label}
                count={count}
                pressed={filter === id}
                onConfirm={() => setFilter(id)}
              />
            ))}
          </div>
          <div class="list">
            {sorted.map((a, i) => (
              <AchievementRow key={a.id} a={a} autoFocus={i === 0} />
            ))}
            {sorted.length === 0 && <p class="t-caption">{t("common.nothingHere")}</p>}
          </div>
        </>
      )}
    </Page>
  );
}

function VoiceDetails({ owner, game }: { owner: string; game: VoiceGame }) {
  const [rows, setRows] = useState<VoiceTrophy[] | null | undefined>(undefined);
  const [filter, setFilter] = useState<Filter>("all");
  const isPlayedTitle = game.provider === "playstation" && game.external_id.startsWith("title:");
  const related = isPlayedTitle
    ? cachedVoice.value?.library?.items.filter(
        (other) =>
          other.provider === "playstation" && other.external_id.startsWith("trophy:") && other.name === game.name,
      )
    : null;
  const canQuery =
    !isPlayedTitle && game.provider !== "nintendo" && (game.achievements?.total !== 0 || !!game.achievements?.earned);
  const total = rows?.length || game.achievements?.total;
  const earned = rows?.length ? rows.filter((a) => a.unlocked).length : game.achievements?.earned;
  useEffect(() => {
    let active = true;
    if (canQuery)
      void api
        .playerTrophies(owner, game.provider, game.external_id)
        .catch(() => null)
        .then((items) => {
          if (active) setRows(items);
        });
    return () => {
      active = false;
    };
  }, [owner, game.provider, game.external_id, canQuery]);
  const items = (rows || [])
    .filter((a) => filter === "all" || (filter === "unlocked") === a.unlocked)
    .sort((a, b) => Number(b.unlocked) - Number(a.unlocked) || (b.date || 0) - (a.date || 0));
  const progress = total && earned != null ? pct({ unlocked: earned, total }) : null;
  return (
    <Page
      kicker={`${t("nav.voice")} · ${platformDisplayName(game.provider)}`}
      title={game.name}
      aside={
        progress != null && (
          <span>
            {earned}/{total} · {progress}%
          </span>
        )
      }
    >
      {progress != null && (
        <div class="progress">
          <span style={{ width: progress + "%" }} />
        </div>
      )}
      <p class="t-body">
        {[
          game.total_ms != null ? t("achievements.playTime", { duration: duration(game.total_ms) }) : "",
          game.recent_ms ? t("achievements.recent14Days", { duration: duration(game.recent_ms) }) : "",
          game.last_played_at ? t("achievements.lastSessionOn", { date: formatDate(game.last_played_at) }) : "",
        ]
          .filter(Boolean)
          .join(" · ")}
      </p>
      {rows?.length ? (
        <>
          <div class="chip-row" role="toolbar" aria-label={t("achievements.filterAria")}>
            {(
              [
                ["all", t("achievements.filter.all")],
                ["unlocked", t("achievements.filter.unlocked")],
                ["locked", t("achievements.filter.locked")],
              ] as const
            ).map(([id, label]) => (
              <Chip
                key={id}
                id={"af:" + id}
                group="ach-filter"
                pressed={filter === id}
                label={label}
                onConfirm={() => setFilter(id)}
              />
            ))}
          </div>
          <div class="list">
            {items.map((a, i) => (
              <AchievementRow
                key={i}
                autoFocus={i === 0}
                a={{
                  id: "linked:" + i,
                  title: a.title || t("achievements.secretTrophy"),
                  unlocked: a.unlocked,
                  unlockedAt: a.date,
                  iconUrl: a.icon,
                  description: a.description || "",
                  points: 0,
                }}
              />
            ))}
            {!items.length && <p class="t-body">{t("achievements.noTrophiesInFilter")}</p>}
          </div>
        </>
      ) : isPlayedTitle ? (
        <>
          <p class="t-body">{t("achievements.psSeparateNote")}</p>
          {related?.map((set, i) => (
            <Button
              key={set.external_id}
              id={"ach:set:" + i}
              icon={Trophy}
              label={t("achievements.viewTrophiesCount", { earned: set.achievements?.earned ?? 0, total: set.achievements?.total ?? "?" })}
              onConfirm={() => pushScreen("achievements", { owner, voiceKey: gameKey(set) }, { single: false })}
            />
          ))}
        </>
      ) : (
        <p class="t-body">
          {!canQuery
            ? t("achievements.platformNoTrophies")
            : rows === undefined
              ? t("achievements.loadingTrophies")
              : rows === null
                ? t("achievements.detailsUnavailable")
                : total
                  ? t("achievements.platformTotalOnly")
                  : t("achievements.platformNoList")}
        </p>
      )}
      <Button id="ach:hub" label={t("common.back")} onConfirm={() => popScreen()} />
    </Page>
  );
}

function LinkedDetails({ owner, id }: { owner: string; id: string }) {
  const { report, busy } = usePlayer();
  const voice = report?.voice;
  const game = voice?.player.id === owner && voice.library?.items.find((g) => gameKey(g) === id);
  return game ? (
    <VoiceDetails key={owner + id} owner={owner} game={game} />
  ) : (
    <Page title={t("nav.trophies")}>
      <p class="t-body">{busy ? t("common.loading") : t("achievements.gameUnavailableForProfile")}</p>
    </Page>
  );
}

/** "achievements" screen: one game (params.gameId) or the overview. */
export function AchievementsScreen({ entry }: ScreenProps) {
  useHints([]);
  const gameId = entry.params.gameId as string | undefined;
  if (gameId) return <GameAchievements gameId={gameId} />;
  if (entry.params.voiceKey)
    return <LinkedDetails owner={String(entry.params.owner)} id={String(entry.params.voiceKey)} />;
  return <AchievementsOverview />;
}
