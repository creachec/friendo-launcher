import { useEffect, useMemo, useRef, useState } from "preact/hooks";
import { CalendarDays, ChevronLeft, ChevronRight, Clock3, Gamepad2, Images, RefreshCw } from "lucide-preact";
import * as api from "../../api/tauri";
import { formatDateTime, formatNumber, t, type TranslationKey } from "../../i18n";
import { focusById } from "../../nav/focus";
import { pushScreen, topScreen } from "../../nav/router";
import type { ScreenProps } from "../../shell/Outlet";
import { formatSessionShort, games } from "../../state/appStore";
import type { LocalSessionCursor, LocalSessionPage, LocalSessionSummary } from "../../types";
import { Button } from "../../ui/controls";
import { ActionRow, FormSection, PickerRow } from "../../ui/form";
import { useHints } from "../../ui/hints";
import { openMenu } from "../../ui/MenuSheet";
import { Page } from "../../ui/Page";
import { pushToast } from "../../ui/toast";
import { openGameDetails } from "./gameActions";

const PERIOD_DEFS: ReadonlyArray<{ id: "7" | "30" | "90" | "all"; labelKey: TranslationKey }> = [
  { id: "7", labelKey: "sessions.period.7" },
  { id: "30", labelKey: "sessions.period.30" },
  { id: "90", labelKey: "sessions.period.90" },
  { id: "all", labelKey: "sessions.period.all" },
];
type Period = (typeof PERIOD_DEFS)[number]["id"];

export function localPeriodStart(period: Period, now = new Date()): number | null {
  if (period === "all") return null;
  // Local calendar days, including today. Subtracting 24h would drift across DST.
  return +new Date(now.getFullYear(), now.getMonth(), now.getDate() - Number(period) + 1);
}

const endedLabel = (timestamp: number): string =>
  formatDateTime(timestamp, { dateStyle: "medium", timeStyle: "short" });
const duration = (ms: number) => ms > 0 ? formatSessionShort(ms) : t("sessions.zeroMin");

type HistoryQuery = Parameters<typeof api.listLocalSessions>[0];
type Result =
  | { query: HistoryQuery; page: LocalSessionPage }
  | { query: HistoryQuery; error: true };

/** This screen only reads completed sessions stored by this copy of the launcher. */
export function SessionHistoryScreen({ entry }: ScreenProps) {
  const gameId = typeof entry.params.gameId === "string" ? entry.params.gameId : undefined;
  const game = games.value.find(g => g.id === gameId);
  const title = game?.title || (typeof entry.params.gameTitle === "string" ? entry.params.gameTitle : null);
  const [period, setPeriod] = useState<Period>("30");
  const [now, setNow] = useState(() => Date.now());
  const [attempt, retry] = useState(0);
  const [cursors, setCursors] = useState<LocalSessionCursor[]>([]);
  const [result, setResult] = useState<Result | null>(null);
  const [captureLoading, setCaptureLoading] = useState(false);
  const openingCaptures = useRef(false);
  const query = useMemo(() => ({
    gameId,
    endedSince: localPeriodStart(period, new Date(now)),
    before: cursors.at(-1) ?? null,
  }), [gameId, period, now, cursors, attempt]);

  useHints([{ action: "back", label: t("common.back") }]);
  useEffect(() => {
    let alive = true;
    api.listLocalSessions(query).then(
      page => { if (alive) setResult({ query, page }); },
      () => { if (alive) setResult({ query, error: true }); },
    );
    return () => { alive = false; };
  }, [query]);

  const current = result?.query === query ? result : null;
  const page = current && "page" in current ? current.page : null;

  async function viewCaptures(session: LocalSessionSummary) {
    if (openingCaptures.current) return;
    openingCaptures.current = true;
    setCaptureLoading(true);
    try {
      const files = await api.localSessionCaptures(session.sessionId);
      if (topScreen.peek().key !== entry.key) return;
      const images = files.flatMap(path => {
        const local = api.toAssetUrl(path);
        return local ? [local] : [];
      });
      if (!images.length) {
        pushToast({ kind: "info", title: t("sessions.capturesUnavailableTitle"), body: t("sessions.capturesUnavailableBody") });
        return;
      }
      pushScreen("viewer", {
        images,
        captions: images.map((_, i) => `${session.gameTitle} · ${t("common.xOfY", { current: i + 1, total: images.length })}`),
        index: 0,
      }, { overlay: true, single: false });
    } catch {
      if (topScreen.peek().key === entry.key) pushToast({ kind: "error", title: t("sessions.capturesReadErrorTitle"), body: t("sessions.capturesReadErrorBody") });
    } finally {
      openingCaptures.current = false;
      setCaptureLoading(false);
    }
  }

  function openSession(session: LocalSessionSummary) {
    const libraryGame = games.peek().find(g => g.id === session.gameId);
    const items = [];
    if (session.captureCount) items.push({
      id: "captures", icon: Images, label: t("sessions.viewCaptures", { count: session.captureCount }),
      onConfirm: () => void viewCaptures(session),
    });
    if (libraryGame) items.push({
      id: "game", icon: Gamepad2, label: t("sessions.openGamePage"),
      onConfirm: () => openGameDetails(libraryGame),
    });
    if (items.length) openMenu({ kicker: endedLabel(session.endedAt), title: session.gameTitle, items });
  }

  function changePage(next: LocalSessionCursor[]) {
    setCursors(next);
    focusById("sh:period", { silent: true });
  }
  function refresh() {
    setNow(Date.now());
    setCursors([]);
    retry(attempt + 1);
  }

  return (
    <Page
      kicker={t("sessions.kicker")}
      title={title ? t("sessions.titleForGame", { title }) : t("sessions.title")}
      aside={gameId ? <Button id="sh:all" label={t("library.collection.all")} icon={Gamepad2} onConfirm={() => pushScreen("session-history", {}, { single: false })} /> : undefined}
    >
      <FormSection title={t("sessions.periodSection")} desc={t("sessions.periodDesc")}>
        <PickerRow id="sh:period" icon={CalendarDays} label={t("sessions.periodSection")} autoFocus value={period} options={PERIOD_DEFS.map((p) => ({ id: p.id, label: t(p.labelKey) }))} onChange={value => {
          setNow(Date.now());
          setCursors([]);
          setPeriod(value);
        }} />
        <ActionRow id="sh:refresh" icon={RefreshCw} label={t("sessions.reload")} disabled={!current} onConfirm={refresh} />
      </FormSection>
      {!current ? (
        <p class="t-body" role="status">{t("sessions.loading")}</p>
      ) : "error" in current ? (
        <p class="t-body" role="alert">{t("sessions.loadError")}</p>
      ) : page && (
        <>
          <div class="stat-row" role="status" aria-label={t("sessions.summaryAria")}>
            <span class="stat"><span class="stat-num t-num">{formatNumber(page.sessionCount)}</span>{t("sessions.statSessions")}</span>
            <span class="stat"><span class="stat-num t-num">{duration(page.durationMs)}</span>{t("sessions.statRecordedTime")}</span>
            <span class="stat"><span class="stat-num t-num">{formatNumber(page.gameCount)}</span>{t("sessions.statGames")}</span>
          </div>
          <FormSection title={t("playerHub.sessions")} desc={t("sessions.listDesc")}>
            {!page.sessions.length && <p class="t-body">{t("sessions.empty")}</p>}
            {page.sessions.map(session => {
              const hasActions = session.captureCount > 0 || games.value.some(g => g.id === session.gameId);
              const desc = [
                endedLabel(session.endedAt), session.platformLabel,
                session.trophyCount ? t("game.achievementsEarned", { count: session.trophyCount }) : "",
                session.captureCount ? t("sessions.capturesRecorded", { count: session.captureCount }) : "",
              ].filter(Boolean).join(" · ");
              return (
                <ActionRow
                  key={session.sessionId} id={`sh:s:${session.sessionId}`} group="sh:sessions"
                  label={session.gameTitle} desc={desc} icon={Clock3} value={duration(session.durationMs)}
                  disabled={!hasActions || captureLoading} hint={t("sessions.sessionOptionsHint")} onConfirm={() => openSession(session)}
                />
              );
            })}
          </FormSection>
          {(cursors.length > 0 || page.nextCursor) && (
            <div class="hero-actions" role="navigation" aria-label={t("sessions.paginationAria")}>
              <Button id="sh:previous" icon={ChevronLeft} label={t("sessions.prevPage")} disabled={!cursors.length} onConfirm={() => changePage(cursors.slice(0, -1))} />
              <span class="t-caption">{t("nav.pageNumber", { page: cursors.length + 1 })}</span>
              <Button id="sh:next" icon={ChevronRight} label={t("sessions.nextPage")} disabled={!page.nextCursor} onConfirm={() => {
                if (page.nextCursor) changePage([...cursors, page.nextCursor]);
              }} />
            </div>
          )}
        </>
      )}
    </Page>
  );
}
