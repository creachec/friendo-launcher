import { useEffect, useMemo, useRef, useState } from "preact/hooks";
import { CalendarDays, ChevronLeft, ChevronRight, Clock3, Gamepad2, Images, RefreshCw } from "lucide-preact";
import * as api from "../../api/tauri";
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

const periods = [
  { id: "7", label: "Últimos 7 dias" },
  { id: "30", label: "Últimos 30 dias" },
  { id: "90", label: "Últimos 90 dias" },
  { id: "all", label: "Tudo" },
] as const;
type Period = typeof periods[number]["id"];

export function localPeriodStart(period: Period, now = new Date()): number | null {
  if (period === "all") return null;
  // Local calendar days, including today. Subtracting 24h would drift across DST.
  return +new Date(now.getFullYear(), now.getMonth(), now.getDate() - Number(period) + 1);
}

const endedLabel = (timestamp: number): string =>
  new Date(timestamp).toLocaleString("pt-BR", { dateStyle: "medium", timeStyle: "short" });
const countLabel = (n: number, singular: string, plural: string): string =>
  `${n.toLocaleString("pt-BR")} ${n === 1 ? singular : plural}`;
const duration = (ms: number) => ms > 0 ? formatSessionShort(ms) : "0 min";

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

  useHints([{ action: "back", label: "Voltar" }]);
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
        pushToast({ kind: "info", title: "Capturas indisponíveis", body: "Os arquivos foram movidos/removidos ou não estão na pasta da Galeria." });
        return;
      }
      pushScreen("viewer", {
        images,
        captions: images.map((_, i) => `${session.gameTitle} · ${i + 1} de ${images.length}`),
        index: 0,
      }, { overlay: true, single: false });
    } catch {
      if (topScreen.peek().key === entry.key) pushToast({ kind: "error", title: "Não deu para ler as capturas", body: "Tente de novo ou confira a pasta da Galeria." });
    } finally {
      openingCaptures.current = false;
      setCaptureLoading(false);
    }
  }

  function openSession(session: LocalSessionSummary) {
    const libraryGame = games.peek().find(g => g.id === session.gameId);
    const items = [];
    if (session.captureCount) items.push({
      id: "captures", icon: Images, label: `Ver capturas (${session.captureCount})`,
      onConfirm: () => void viewCaptures(session),
    });
    if (libraryGame) items.push({
      id: "game", icon: Gamepad2, label: "Abrir ficha do jogo",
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
      kicker="Registrado neste PC"
      title={title ? `Minhas sessões · ${title}` : "Minhas sessões"}
      aside={gameId ? <Button id="sh:all" label="Todos os jogos" icon={Gamepad2} onConfirm={() => pushScreen("session-history", {}, { single: false })} /> : undefined}
    >
      <FormSection title="Período" desc="Sessões encerradas pelo Friendo Launcher. Não inclui o tempo sincronizado de outras plataformas.">
        <PickerRow id="sh:period" icon={CalendarDays} label="Período" autoFocus value={period} options={[...periods]} onChange={value => {
          setNow(Date.now());
          setCursors([]);
          setPeriod(value);
        }} />
        <ActionRow id="sh:refresh" icon={RefreshCw} label="Recarregar histórico" disabled={!current} onConfirm={refresh} />
      </FormSection>
      {!current ? (
        <p class="t-body" role="status">Carregando o histórico local…</p>
      ) : "error" in current ? (
        <p class="t-body" role="alert">Não foi possível ler o histórico deste PC. Selecione “Recarregar histórico” para tentar de novo.</p>
      ) : page && (
        <>
          <div class="stat-row" role="status" aria-label="Resumo do período">
            <span class="stat"><span class="stat-num t-num">{page.sessionCount.toLocaleString("pt-BR")}</span>sessões</span>
            <span class="stat"><span class="stat-num t-num">{duration(page.durationMs)}</span>tempo registrado</span>
            <span class="stat"><span class="stat-num t-num">{page.gameCount.toLocaleString("pt-BR")}</span>jogos</span>
          </div>
          <FormSection title="Sessões" desc="Da mais recente para a mais antiga. A data indica quando a sessão terminou.">
            {!page.sessions.length && <p class="t-body">Nenhuma sessão registrada neste período.</p>}
            {page.sessions.map(session => {
              const hasActions = session.captureCount > 0 || games.value.some(g => g.id === session.gameId);
              const desc = [
                endedLabel(session.endedAt), session.platformLabel,
                session.trophyCount ? countLabel(session.trophyCount, "conquista", "conquistas") : "",
                session.captureCount ? countLabel(session.captureCount, "captura registrada", "capturas registradas") : "",
              ].filter(Boolean).join(" · ");
              return (
                <ActionRow
                  key={session.sessionId} id={`sh:s:${session.sessionId}`} group="sh:sessions"
                  label={session.gameTitle} desc={desc} icon={Clock3} value={duration(session.durationMs)}
                  disabled={!hasActions || captureLoading} hint="Ver opções da sessão" onConfirm={() => openSession(session)}
                />
              );
            })}
          </FormSection>
          {(cursors.length > 0 || page.nextCursor) && (
            <div class="hero-actions" role="navigation" aria-label="Páginas do histórico">
              <Button id="sh:previous" icon={ChevronLeft} label="Página anterior" disabled={!cursors.length} onConfirm={() => changePage(cursors.slice(0, -1))} />
              <span class="t-caption">Página {cursors.length + 1}</span>
              <Button id="sh:next" icon={ChevronRight} label="Próxima página" disabled={!page.nextCursor} onConfirm={() => {
                if (page.nextCursor) changePage([...cursors, page.nextCursor]);
              }} />
            </div>
          )}
        </>
      )}
    </Page>
  );
}
