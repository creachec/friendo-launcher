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
import { pushScreen } from "../../nav/router";
import { achievements, games, profile, resolveGameArtwork } from "../../state/appStore";
import {
  activityDays, recentLines, recentTime, recentInfo,
  localLines,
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

const tabs = ["Visão geral", "Troféus", "Jogos", "Atividade", "Conexões"] as const;
type Tab = (typeof tabs)[number];
type Voice = PlayerSnapshot["voice"];
const number = (n: number) => n.toLocaleString("pt-BR");
export function duration(ms: number) {
  if (ms <= 0) return "0 min";
  if (ms < 3_600_000) return number(Math.max(1, Math.round(ms / 60_000))) + " min";
  return (ms / 3_600_000).toLocaleString("pt-BR", { maximumFractionDigits: ms >= 36_000_000 ? 0 : 1 }) + " h";
}
const dayLabel = (at: number) => new Date(at).toLocaleDateString("pt-BR", { day: "2-digit", month: "short" });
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
      data-hint-confirm={p.hint || p.label || "Abrir"}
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
  const name = p?.name || me.displayName || "Jogador";
  const status = voice?.current ? "Jogando " + voice.current : p?.bio || me.customStatus;
  const progress = percent(earned, total);
  const presence = { online: "Online", busy: "Ocupado", away: "Ausente", invisible: "Invisível" }[me.presence];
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
          {p?.username ? "@" + p.username : "Perfil local"}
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
          <span class="ph-caption">Troféus · {source}</span>
          <strong>
            {number(earned)}
            {total > 0 && <small> de {number(total)}</small>}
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
      hint={trophies ? "Ver troféus" : "Ver jogo"}
    >
      {rank && <span class="ph-rank">{rank}</span>}
      <GameArt line={line} />
      <span class="ph-title">
        <b>{line.name}</b>
        <small>
          {rank ? recentInfo(line) : line.local && !line.remote
            ? line.local.platformLabel || platforms[line.provider]
            : platforms[line.provider] || line.provider}
          {line.mastered ? " · Dominado" : line.points ? " · " + number(line.points) + " pts" : ""}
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
        <span class="ph-time">{earned ? number(earned) + " desbloqueados" : "Consultar troféus"}</span>
      ) : (
        <span class="ph-time">
          {rank ? recentTime(line) : line.ms
            ? duration(line.ms)
            : trophySet
              ? "Troféus"
              : line.remote && line.remote.total_ms == null
                ? "Sem tempo informado"
                : "Não jogado"}
        </span>
      )}
      <ChevronRight />
    </Action>
  );
}

function Chart({ days }: { days: ReturnType<typeof activityDays> }) {
  const max = Math.max(...days.bars.map((d) => d.ms), 1);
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
          <small>{"DSTQQSS"[date.getDay()]}</small>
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
      <div class="ph-caption">{voice ? "Contas do Friendo Voice" : "Acesso ao Friendo Voice"}</div>
      <div class="ph-accounts">
        {voice?.accounts.map((account) => {
          const count = voice.library?.items.filter((g) => g.provider === account.provider).length;
          const needsAuth = /expired|reauth|error|invalid/.test(account.state);
          const info = needsAuth
            ? "Revise no Friendo Voice"
            : account.state === "listed"
              ? "No perfil"
              : count
                ? number(count) + (count === 1 ? " jogo" : " jogos")
                : "Sem jogos importados";
          return (
            <Action
              key={account.provider}
              id={"account:" + account.provider}
              group="accounts"
              style="ph-account"
              hint={count ? "Ver jogos" : "Ver perfil"}
              run={() => (count ? browse(account.provider) : pushScreen("profile"))}
            >
              <Link2 />
              <span class="ph-title">
                <b>{platforms[account.provider] || account.provider}</b>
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
            ? "Gerencie os vínculos no Friendo Voice. A foto, os efeitos e as contas acompanham seu perfil."
            : "Entre com sua conta Friendo Voice para ver a foto, os jogos e os troféus das plataformas já vinculadas."}
        </span>
        <Action id="settings" group="connect" run={settingsPage}>
          {voice ? "Ajustes de conta" : "Entrar no Friendo Voice"}
          <ChevronRight />
        </Action>
      </div>
    </>
  );
}

export function PlayerHub({ embedded, children }: { embedded?: boolean; children?: ComponentChildren }) {
  const { report, busy, refresh } = usePlayer();
  const [tab, setTab] = useState<Tab>("Visão geral");
  const [provider, setProvider] = useState("");
  const [search, setSearch] = useState("");
  const [page, setPage] = useState(0);
  const voice = report?.voice ?? null;
  const player = voice?.player;
  const library = voice?.library;
  const local = useMemo(() => localLines(games.value, achievements.value), [games.value, achievements.value]);
  const remote = useMemo(() => platformLines(library?.items || [], games.value), [library, games.value]);
  const fromVoice = remote.length > 0 && provider !== "local";
  const source = fromVoice ? "Plataformas" : "Neste PC";
  const filter = fromVoice && remote.some((g) => g.provider === provider) ? provider : "";
  const list = useMemo(() => {
    const lines = fromVoice ? remote : local;
    return lines
      .filter((g) => !filter || g.provider === filter)
      .sort((a, b) => b.ms - a.ms || b.last - a.last || a.name.localeCompare(b.name));
  }, [remote, local, fromVoice, filter]);
  const stats = useMemo(
    () => (fromVoice && !filter && library?.summary) || summarize(list),
    [fromVoice, filter, library, list],
  );
  const totals = fromVoice && !filter ? library!.total : list.length;
  const history = voice ? voice.history : report?.local;
  const days = useMemo(() => activityDays(history || []), [history]);
  const summary = voice?.stats;
  const trophies = tab === "Troféus";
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
      title: "Buscar em " + tab.toLocaleLowerCase("pt-BR"),
      initial: search,
      placeholder: "Nome do jogo",
      submitLabel: "Buscar",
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
  const select = (next: Tab, id = "") => {
    setProvider(id);
    setPage(0);
    setSearch("");
    setTab(next);
    focusById("ph:" + tabs.indexOf(next), { silent: true });
  };
  const changePage = (step: number) => {
    setPage(current + step);
    focusById("ph:source:" + (fromVoice ? provider || "all" : "local"), { silent: true });
  };
  const note = report?.offline
    ? "Friendo Voice indisponível. Mostrando os dados deste PC."
    : voice?.partial
      ? "Alguns dados do Friendo Voice estão indisponíveis."
      : !voice && !busy && report
        ? "Perfil local. Abra Conexões para entrar no Friendo Voice."
        : "";
  const activityUnavailable = voice?.hidden
    ? "Histórico privado"
    : !history
      ? "Histórico indisponível"
      : "Nenhuma sessão nos últimos 14 dias";
  const content = (
    <section
      class="ph"
      aria-label="Troféus e perfil"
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
        source={filter ? platforms[filter] || filter : source}
      />
      <nav class="ph-nav" aria-label="Perfil do jogador">
        {tabs.map((item, i) => (
          <Action
            key={item}
            id={String(i)}
            run={() => select(item)}
            active={tab === item}
            initial={tab === item}
            hint={item}
          >
            {item}
          </Action>
        ))}
        <span class="ph-spacer" role="status">
          {busy ? "Atualizando…" : note}
        </span>
        {(trophies || tab === "Jogos") && (
          <Action id="search" label="Buscar jogo" style="ph-icon" run={() => void findGame()}>
            <Search />
          </Action>
        )}
        <Action id="refresh" label="Atualizar perfil" style="ph-icon" run={refresh}>
          <RefreshCw />
        </Action>
        <Action id="profile" label="Meu perfil" style="ph-icon" run={() => pushScreen("profile")}>
          <UserRound />
        </Action>
      </nav>
      {!report ? (
        <div class="ph-message">Carregando perfil…</div>
      ) : tab === "Visão geral" ? (
        <>
          <div class="ph-metrics">
            <Metric caption="Na biblioteca">
              <Gamepad2 />
              {number(totals)}
              <small>{number(stats.played)} jogados</small>
            </Metric>
            <Metric caption={fromVoice ? "Nas plataformas" : "Tempo neste PC"}>
              <Clock3 />
              {duration(stats.total_ms)}
            </Metric>
            {summary ? (
              <Metric caption="No Friendo Voice">
                <Activity />
                {duration(summary.ms)}
              </Metric>
            ) : (
              <Metric caption="Jogos completos">
                <Trophy />
                {number(finished)}
              </Metric>
            )}
            <Metric caption={summary ? "Sessões no Friendo" : "Sessões em 14 dias"}>
              <Layers3 />
              {summary ? number(summary.sessions) : history ? number(days.recent.length) : "—"}
            </Metric>
          </div>
          <div class="ph-overview">
            <section class="ph-block">
              <div class="ph-heading">
                <h2>Jogos recentes</h2>
                <span>Tempo total por jogo</span>
              </div>
              {top.map((line, i) => (
                <GameRow key={line.key} line={line} rank={i + 1} owner={player?.id} />
              ))}
              {!top.length && <div class="ph-message">Nenhum jogo com data de partida registrada.</div>}
            </section>
            <Action
              id="activity"
              group="overview"
              style="ph-block ph-chart"
              hint="Ver atividade"
              run={() => select("Atividade")}
            >
              <span class="ph-heading">
                <b>Últimos 14 dias</b>
                <span>
                  {voice ? "Friendo Voice" : "Neste PC"} <ChevronRight />
                </span>
              </span>
              {days.recent.length ? (
                <>
                  <span class="ph-daily">
                    <b>{duration(days.total)}</b> · {days.active} {days.active === 1 ? "dia ativo" : "dias ativos"}
                  </span>
                  <Chart days={days} />
                </>
              ) : (
                <span class="ph-message">{activityUnavailable}</span>
              )}
            </Action>
          </div>
        </>
      ) : tab === "Atividade" ? (
        <>
          <Action
            id="local-sessions"
            group="sessions"
            style="ph-game"
            hint="Abrir histórico local"
            run={() => pushScreen("session-history", {}, { single: false })}
          >
            <Clock3 />
            <span class="ph-title">
              <b>Minhas sessões neste PC</b>
              <small>Filtrar por período e ver capturas salvas pelo launcher</small>
            </span>
            <ChevronRight />
          </Action>
          <div class="ph-metrics">
            <Metric caption={voice ? "Friendo · 14 dias" : "Neste PC · 14 dias"}>
              {history ? duration(days.total) : "—"}
            </Metric>
            <Metric caption="Sessões">{history ? days.recent.length : "—"}</Metric>
            <Metric caption="Dias ativos">{history ? days.active + " de 14" : "—"}</Metric>
            {voice && (
              <Metric caption="Plataformas · 14 dias">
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
                <h2>Sessões recentes</h2>
                <span>{voice ? "Friendo Voice" : "Neste PC"}</span>
              </div>
              {days.recent.map((item, i) => (
                <SessionRow key={i} index={i} name={item.name} ms={item.ms} at={item.at} icon={item.icon} />
              ))}
            </>
          ) : (
            <p class="ph-message">{activityUnavailable}</p>
          )}
        </>
      ) : tab === "Conexões" ? (
        <Accounts voice={voice} browse={(id) => select("Jogos", id)} />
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
                  {platforms[id] || id || "Plataformas"}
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
              Neste PC
            </Action>
            {search && (
              <Action
                id="clear"
                group="source"
                style="ph-clear"
                hint="Limpar busca"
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
              {number(collection.length)} {collection.length === 1 ? "jogo" : "jogos"}
              {trophies
                ? " · " + finished + (finished === 1 ? " completo" : " completos")
                : " · " + duration(search ? summarize(collection).total_ms : stats.total_ms)}
            </span>
          </div>
          {collection.slice(current * size, (current + 1) * size).map((line) => (
            <GameRow key={line.key} line={line} owner={player?.id} trophies={trophies} />
          ))}
          {!collection.length && (
            <div class="ph-message">
              {search
                ? "Nenhum jogo encontrado para esta busca."
                : trophies
                  ? "Nenhum troféu informado para esta seleção."
                  : "Nenhum jogo nesta seleção."}
            </div>
          )}
          {pages > 1 && (
            <div class="ph-pages">
              {current > 0 && (
                <Action id="previous" group="pages" run={() => changePage(-1)}>
                  Anterior
                </Action>
              )}
              <span>
                {current + 1} / {pages}
              </span>
              {current + 1 < pages && (
                <Action id="next" group="pages" run={() => changePage(1)}>
                  Próxima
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
        <b>{p.name || "Jogo"}</b>
        <small>
          {dayLabel(p.at)} · {new Date(p.at).toLocaleTimeString("pt-BR", { hour: "2-digit", minute: "2-digit" })}
        </small>
      </span>
      <span>{duration(p.ms)}</span>
    </div>
  );
}
