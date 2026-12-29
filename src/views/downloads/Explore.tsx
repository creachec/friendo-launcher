import { signal, useComputed } from "@preact/signals";
import type { ComponentChildren } from "preact";
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "preact/hooks";
import {
  ArrowDownWideNarrow, Building2, CalendarDays, Check, ChevronDown, Cpu, Dices, Gamepad2, Languages, Layers, ListFilter, Monitor, Plus, RefreshCw, Sofa, Sparkles, Store, Tags, X,
} from "lucide-preact";
import { formatNumber, t, type TranslationKey } from "../../i18n";
import { useScreenActions } from "../../nav/dispatch";
import { focusById, useFocusable } from "../../nav/focus";
import { pushScreen } from "../../nav/router";
import {
  activeFilterCount, catalogFacets, catalogFilters, catalogItems, catalogState, catalogTotal, clearFilters, loadMore, NO_FILTERS, openCatalog, reloadCatalog,
  setCatalogMode, setFilters, surprise, toggleFilter,
} from "../../state/catalog";
import { downloadSources } from "../../state/downloads";
import type { CatalogCount, CatalogFilters, CatalogSort } from "../../types";
import { Button, iconStroke } from "../../ui/controls";
import { useHints } from "../../ui/hints";
import { openMenu } from "../../ui/MenuSheet";
import { TextField } from "../../ui/TextField";
import { CatalogTile, clipAfter, openCatalogGame } from "./catalogUi";

type Icon = typeof Tags;

const SORTS: Array<{ id: CatalogSort; label: TranslationKey; pcOnly?: boolean }> = [
  { id: "popular", label: "explore.sort.popular" },
  { id: "newest", label: "explore.sort.newest" },
  { id: "oldest", label: "explore.sort.oldest" },
  { id: "az", label: "explore.sort.az" },
  { id: "za", label: "explore.sort.za" },
  { id: "bestRated", label: "explore.sort.bestRated", pcOnly: true },
  { id: "worstRated", label: "explore.sort.worstRated", pcOnly: true },
];

const FEATURE_LABEL: Record<string, TranslationKey> = {
  coopLocal: "explore.feature.coopLocal", pvpLocal: "explore.feature.pvpLocal", coopOnline: "explore.feature.coopOnline", pvpOnline: "explore.feature.pvpOnline",
  single: "explore.feature.single", controller: "explore.feature.controller", ptBr: "explore.feature.ptBr", ptBrAudio: "explore.feature.ptBrAudio", free: "explore.feature.free",
};

const thisYear = new Date().getFullYear();

/** Searches people make every day, one press away. */
const PRESETS: Array<{ id: string; label: TranslationKey; patch: () => Partial<CatalogFilters> | null }> = [
  { id: "popular", label: "explore.preset.popular", patch: () => ({}) },
  { id: "new", label: "explore.preset.new", patch: () => ({ yearFrom: thisYear, sort: "popular" }) },
  { id: "best", label: "explore.preset.best", patch: () => ({ sort: "bestRated" }) },
  { id: "couch", label: "explore.preset.couch", patch: () => ({ players: 2 }) },
  { id: "ptbr", label: "explore.preset.ptbr", patch: () => ({ features: ["ptBr"] }) },
  { id: "free", label: "explore.preset.free", patch: () => ({ features: ["free"] }) },
  { id: "ready", label: "explore.preset.ready", patch: () => (downloadSources.value.length ? { sources: downloadSources.value.map((s) => s.id) } : null) },
];

/** Cards of the panel the user closed or opened, and how many options each shows. */
const opened = signal<Record<string, boolean>>({ years: true, genres: true, platforms: true, features: true, sources: true });
const PAGE = 8;

function FilterCard(p: { id: string; icon: Icon; color: string; title: string; note?: string; active?: number; onClear?: () => void; children: ComponentChildren }) {
  const open = opened.value[p.id] ?? false;
  const { ref, props } = useFocusable<HTMLButtonElement>({
    id: `ff:${p.id}`,
    group: "ff",
    onConfirm: () => (opened.value = { ...opened.peek(), [p.id]: !open }),
    onOptions: p.active ? p.onClear : undefined,
  });
  const I = p.icon;
  return (
    <section class="ff-card" data-open={open ? "" : undefined} style={{ "--dot": p.color }}>
      <button ref={ref} {...props} type="button" class="ff-head" aria-expanded={open} data-hint-confirm={open ? t("explore.collapse") : t("common.open")} data-hint-options={p.active ? t("common.clear") : undefined}>
        <I strokeWidth={iconStroke()} />
        <span class="ff-title">{p.title}</span>
        {p.active ? <span class="ff-count">{p.active}</span> : p.note ? <span class="ff-note">{p.note}</span> : null}
        <ChevronDown class="ff-chev" />
      </button>
      {open && <div class="ff-body">{p.children}</div>}
    </section>
  );
}

function CheckRow(p: { id: string; label: string; count?: number; on: boolean; onConfirm: () => void }) {
  const { ref, props } = useFocusable<HTMLButtonElement>({ id: p.id, group: "ff", onConfirm: p.onConfirm });
  return (
    <button ref={ref} {...props} type="button" class="ff-row" role="checkbox" aria-checked={p.on} data-hint-confirm={p.on ? t("common.remove") : t("common.filter")}>
      <span class="ff-box" aria-hidden="true">{p.on && <Check strokeWidth={3.5} />}</span>
      <span class="ff-label">{p.label}</span>
      {p.count !== undefined && <span class="ff-n">{formatNumber(p.count)}</span>}
    </button>
  );
}

function MoreRow(p: { id: string; label: string; onConfirm: () => void }) {
  const { ref, props } = useFocusable<HTMLButtonElement>({ id: p.id, group: "ff", onConfirm: p.onConfirm });
  return <button ref={ref} {...props} type="button" class="ff-more" data-hint-confirm={p.label}>{p.label}</button>;
}

const fold = (s: string) => s.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();

/** Options with a box to find one. The chosen ones stay on top, even with no game left. */
function CheckList<T extends string | number>(p: {
  id: string;
  list: CatalogCount<T>[];
  chosen: T[];
  name?: (o: CatalogCount<T>) => string;
  search?: boolean;
  /** Controlled search query when `onSearch` filters outside. */
  searchValue?: string;
  /** The list is searched outside (thousands of studios). */
  onSearch?: (text: string) => void;
  onToggle: (id: T) => void;
}) {
  const [text, setText] = useState("");
  const [shown, setShown] = useState(PAGE);
  const query = p.onSearch ? (p.searchValue ?? text) : text;
  const name = p.name ?? ((o) => o.name);
  const list = useMemo(() => {
    const term = p.onSearch ? "" : fold(query.trim());
    const found = term ? p.list.filter((o) => fold(name(o)).includes(term)) : p.list;
    const missing = p.chosen.filter((id) => !p.list.some((o) => o.id === id)).map((id) => ({ id, name: String(id), count: 0 }));
    const on = (o: CatalogCount<T>) => (p.chosen.includes(o.id) ? 0 : 1);
    return [...missing, ...found].sort((a, b) => on(a) - on(b));
  }, [p.list, p.chosen, query]);
  const visible = list.slice(0, Math.max(shown, p.chosen.length));
  return (
    <>
      {p.search !== false && (p.onSearch || p.list.length > PAGE) && (
        <TextField id={`ff:${p.id}:find`} group="ff" class="ff-find" value={query} placeholder={t("explore.find")} onInput={(v) => {
          setText(v);
          setShown(PAGE);
          p.onSearch?.(v);
        }} />
      )}
      {visible.map((o) => <CheckRow key={o.id} id={`ff:${p.id}:${o.id}`} label={name(o)} count={o.count} on={p.chosen.includes(o.id)} onConfirm={() => p.onToggle(o.id)} />)}
      {!list.length && <p class="ff-empty">{t("explore.nothingHere")}</p>}
      {list.length > visible.length && <MoreRow id={`ff:${p.id}:more`} label={t("explore.showMore", { count: list.length - visible.length })} onConfirm={() => setShown(visible.length + 20)} />}
    </>
  );
}

function CouchPick(p: { value: number; now: number; label: string; count?: number }) {
  const { ref, props } = useFocusable<HTMLButtonElement>({ id: `ff:players:${p.value}`, group: "ff-players", onConfirm: () => setFilters({ players: p.value }) });
  return (
    <button ref={ref} {...props} type="button" class="couch-pick" role="radio" aria-checked={p.now === p.value} aria-label={p.value ? t("explore.couchAria", { label: p.label }) : t("explore.couchAny")} data-hint-confirm={t("common.filter")}>
      <span>{p.label}</span>
      {p.count !== undefined && <small>{formatNumber(p.count)}</small>}
    </button>
  );
}

/** Friends on the same sofa: at least 2, 3 or 4 players on one PC. */
function Couch() {
  const { players } = catalogFilters.value;
  const counts = catalogFacets.value?.players;
  return (
    <section class="couch" aria-label={t("explore.couch")}>
      <div class="couch-title"><Sofa strokeWidth={iconStroke()} /><span>{t("explore.couch")}</span></div>
      <div class="couch-picks" role="radiogroup" aria-label={t("explore.couch")}>
        <CouchPick value={0} now={players} label={t("explore.couchOff")} />
        <CouchPick value={2} now={players} label="2" count={counts?.[0]} />
        <CouchPick value={3} now={players} label="3" count={counts?.[1]} />
        <CouchPick value={4} now={players} label="4+" count={counts?.[2]} />
      </div>
      <p class="ff-help">{players === 0 ? t("explore.couchHelp") : t("explore.couchHelpOn", { count: players })}</p>
    </section>
  );
}

function YearStep(p: { id: string; label: string; value: number; min: number; max: number; onChange: (year: number) => void }) {
  const move = (d: number) => {
    const next = Math.min(p.max, Math.max(p.min, p.value + d));
    if (next !== p.value) p.onChange(next);
    return true;
  };
  const { ref, props } = useFocusable<HTMLButtonElement>({ id: p.id, group: "ff", onConfirm: () => {}, onAdjust: move });
  return (
    <button ref={ref} {...props} type="button" class="year-step" role="spinbutton" aria-label={p.label} aria-valuenow={p.value} aria-valuemin={p.min} aria-valuemax={p.max} data-hint-confirm="← →"
      onWheel={(e) => { e.preventDefault(); move(e.deltaY < 0 ? 1 : -1); }}>
      <small>{p.label}</small><span class="t-num">{p.value}</span>
    </button>
  );
}

/** Games per year. Drag over it to choose the years, or use the two boxes. */
function Years() {
  const { yearFrom, yearTo } = catalogFilters.value;
  const years = catalogFacets.value?.years ?? [];
  const box = useRef<HTMLDivElement>(null);
  const start = useRef<number | null>(null);
  const [drag, setDrag] = useState<[number, number] | null>(null);
  const first = 1970;
  const last = Math.max(thisYear, ...years.map(([y]) => y));
  const count = new Map(years);
  const top = Math.max(1, ...years.map(([, n]) => n));
  const [from, to] = drag ?? [yearFrom ?? first, yearTo ?? last];
  const set = (a: number, b: number) => {
    const lo = Math.min(a, b);
    const hi = Math.max(a, b);
    setFilters({ yearFrom: lo <= first ? null : lo, yearTo: hi >= last ? null : hi }, true);
  };
  const at = (e: PointerEvent) => {
    const r = box.current!.getBoundingClientRect();
    return Math.min(last, Math.max(first, first + Math.floor(((e.clientX - r.left) / r.width) * (last - first + 1))));
  };
  return (
    <>
      <div
        ref={box}
        class="years"
        aria-hidden="true"
        onPointerDown={(e) => {
          e.currentTarget.setPointerCapture(e.pointerId);
          start.current = at(e);
          setDrag([start.current, start.current]);
        }}
        onPointerMove={(e) => {
          if (start.current === null) return;
          const y = at(e);
          setDrag([Math.min(start.current, y), Math.max(start.current, y)]);
        }}
        onPointerUp={() => {
          if (start.current === null || !drag) return;
          start.current = null;
          set(drag[0], drag[1]);
          setDrag(null);
        }}
        onPointerCancel={() => {
          start.current = null;
          setDrag(null);
        }}
      >
        {Array.from({ length: last - first + 1 }, (_, i) => first + i).map((y) => (
          <i key={y} data-on={y >= from && y <= to ? "" : undefined} style={{ height: `${Math.max(4, Math.sqrt((count.get(y) ?? 0) / top) * 100)}%` }} />
        ))}
      </div>
      <div class="year-steps">
        <YearStep id="ff:years:from" label={t("explore.yearFrom")} value={from} min={first} max={to} onChange={(y) => set(y, to)} />
        <YearStep id="ff:years:to" label={t("explore.yearTo")} value={to} min={from} max={last} onChange={(y) => set(from, y)} />
      </div>
    </>
  );
}

function Panel() {
  const f = catalogFilters.value;
  const facets = catalogFacets.value;
  const pc = f.mode === "pc";
  const makers = useMemo(() => [...new Set((facets?.platforms ?? []).map((x) => x.maker))], [facets?.platforms]);
  const [maker, setMaker] = useState<string | null>(null);
  const available = (n: number | undefined) => (n ? t("explore.available", { count: formatNumber(n) }) : undefined);
  return (
    <aside class="ff" data-focus-region="filters" data-scroll-pad-y="3rem" aria-label={t("library.filters")}>
      <div class="ff-mode" role="radiogroup" aria-label={t("explore.where")}>
        <ModeButton mode="pc" icon={Monitor} label={t("explore.pc")} on={pc} />
        <ModeButton mode="consoles" icon={Gamepad2} label={t("explore.classics")} on={!pc} />
      </div>
      <Couch />
      {!pc && (
        <FilterCard id="platforms" icon={Cpu} color="#4aa3ff" title={t("explore.platforms")} note={available(facets?.platforms.length)} active={f.platforms.length} onClear={() => setFilters({ platforms: [] })}>
          <div class="ff-makers">
            {makers.map((m) => <MakerChip key={m} maker={m} on={maker === m} onConfirm={() => setMaker(maker === m ? null : m)} />)}
          </div>
          <CheckList id="platforms" list={(facets?.platforms ?? []).filter((x) => !maker || x.maker === maker || f.platforms.includes(x.id))} chosen={f.platforms} search={false} onToggle={(id) => toggleFilter("platforms", id)} />
        </FilterCard>
      )}
      <FilterCard id="genres" icon={Sparkles} color="#d8304b" title={t("explore.genres")} note={available(facets?.genres.length)} active={f.genres.length} onClear={() => setFilters({ genres: [] })}>
        <CheckList id="genres" list={facets?.genres ?? []} chosen={f.genres} onToggle={(id) => toggleFilter("genres", id)} />
      </FilterCard>
      {pc && (
        <FilterCard id="features" icon={Languages} color="#4fe0b0" title={t("explore.features")} active={f.features.length} onClear={() => setFilters({ features: [] })}>
          <CheckList id="features" list={facets?.features ?? []} chosen={f.features} search={false} name={(o) => t(FEATURE_LABEL[o.id] ?? "explore.features")} onToggle={(id) => toggleFilter("features", id)} />
        </FilterCard>
      )}
      <FilterCard id="sources" icon={Layers} color="#ffb000" title={t("explore.sources")} note={available(downloadSources.value.length)} active={f.sources.length} onClear={() => setFilters({ sources: [] })}>
        {downloadSources.value.length
          ? <CheckList id="sources" list={facets?.sources ?? []} chosen={f.sources} name={(o) => downloadSources.value.find((s) => s.id === o.id)?.name ?? o.name} onToggle={(id) => toggleFilter("sources", id)} />
          : <><p class="ff-empty">{t("downloads.noSourcesYet")}</p><MoreRow id="ff:sources:add" label={t("downloads.addOneSource")} onConfirm={() => focusById("nav:sources")} /></>}
      </FilterCard>
      <FilterCard id="years" icon={CalendarDays} color="#ff8a3d" title={t("explore.year")} active={Number(f.yearFrom !== null || f.yearTo !== null)} onClear={() => setFilters({ yearFrom: null, yearTo: null })}>
        <Years />
      </FilterCard>
      {pc && (
        <FilterCard id="tags" icon={Tags} color="#b06bff" title={t("explore.tags")} note={available(facets?.tags.length)} active={f.tags.length} onClear={() => setFilters({ tags: [] })}>
          <CheckList id="tags" list={facets?.tags ?? []} chosen={f.tags} onToggle={(id) => toggleFilter("tags", id)} />
        </FilterCard>
      )}
      <FilterCard id="developers" icon={Building2} color="#38c99a" title={t("explore.developers")} note={available(facets?.developersTotal)} active={f.developers.length} onClear={() => setFilters({ developers: [], developerText: "" })}>
        <CheckList id="developers" list={facets?.developers ?? []} chosen={f.developers} searchValue={f.developerText} onSearch={(v) => setFilters({ developerText: v }, true)} onToggle={(id) => toggleFilter("developers", id)} />
      </FilterCard>
      <FilterCard id="publishers" icon={Store} color="#6c7bff" title={t("explore.publishers")} note={available(facets?.publishersTotal)} active={f.publishers.length} onClear={() => setFilters({ publishers: [], publisherText: "" })}>
        <CheckList id="publishers" list={facets?.publishers ?? []} chosen={f.publishers} searchValue={f.publisherText} onSearch={(v) => setFilters({ publisherText: v }, true)} onToggle={(id) => toggleFilter("publishers", id)} />
      </FilterCard>
    </aside>
  );
}

function ModeButton(p: { mode: "pc" | "consoles"; icon: Icon; label: string; on: boolean }) {
  const { ref, props } = useFocusable<HTMLButtonElement>({ id: `ff:mode:${p.mode}`, group: "ff-mode", onConfirm: () => setCatalogMode(p.mode) });
  const I = p.icon;
  return <button ref={ref} {...props} type="button" class="ff-mode-btn" role="radio" aria-checked={p.on} data-hint-confirm={t("common.select")}><I strokeWidth={iconStroke()} />{p.label}</button>;
}

function MakerChip(p: { maker: string; on: boolean; onConfirm: () => void }) {
  const { ref, props } = useFocusable<HTMLButtonElement>({ id: `ff:maker:${p.maker}`, group: "ff-makers", onConfirm: p.onConfirm });
  return <button ref={ref} {...props} type="button" class="ff-chip" aria-pressed={p.on} data-hint-confirm={t("common.filter")}>{p.maker}</button>;
}

function Pill(p: { id: string; label: string; on?: boolean; icon?: Icon; onConfirm: () => void }) {
  const { ref, props } = useFocusable<HTMLButtonElement>({ id: p.id, group: "ex-pills", onConfirm: p.onConfirm });
  const I = p.icon;
  return <button ref={ref} {...props} type="button" class="ex-pill" aria-pressed={p.on ?? false} data-hint-confirm={p.label}>{I && <I strokeWidth={iconStroke()} />}{p.label}</button>;
}

interface Active { id: string; label: string; remove: () => void }

/** What is filtering now, each one a press away from going. */
function activeList(f: CatalogFilters): Active[] {
  const facets = catalogFacets.value;
  const list: Active[] = [];
  const named = (key: "genres" | "tags" | "features" | "platforms" | "developers" | "publishers" | "sources", names: Array<{ id: string | number; name: string }>) => {
    for (const id of f[key]) {
      const label = key === "features" ? t(FEATURE_LABEL[id as string] ?? "explore.features") : names.find((n) => n.id === id)?.name ?? String(id);
      list.push({ id: `${key}:${id}`, label, remove: () => toggleFilter(key, id) });
    }
  };
  if (f.players > 1) list.push({ id: "players", label: t("explore.couchChip", { count: f.players >= 4 ? "4+" : String(f.players) }), remove: () => setFilters({ players: 0 }) });
  if (f.yearFrom !== null || f.yearTo !== null) list.push({ id: "years", label: `${f.yearFrom ?? "…"} – ${f.yearTo ?? "…"}`, remove: () => setFilters({ yearFrom: null, yearTo: null }) });
  named("platforms", facets?.platforms ?? []);
  named("genres", facets?.genres ?? []);
  named("features", []);
  named("tags", facets?.tags ?? []);
  named("developers", []);
  named("publishers", []);
  named("sources", downloadSources.value);
  return list;
}

const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);
let place = 0;
let lastExploreFocus: string | null = null;

/** The whole catalogue, with the filters at the left. */
export function Explore() {
  const f = catalogFilters.value;
  const items = catalogItems.value;
  const total = catalogTotal.value;
  const state = catalogState.value;
  const grid = useRef<HTMLDivElement>(null);
  const active = useComputed(() => activeFilterCount.value);
  const sort = SORTS.find((s) => s.id === f.sort) ?? SORTS[0];

  useEffect(() => {
    openCatalog();
    return () => clipAfter(null);
  }, []);
  // Coming back to the place and focus the user left; a new search starts at the top.
  useLayoutEffect(() => {
    if (grid.current) grid.current.scrollTop = place;
    if (lastExploreFocus) {
      const target = lastExploreFocus;
      window.requestAnimationFrame(() => focusById(target, { silent: true, scroll: false }));
    }
  }, []);
  const searched = useRef(items);
  useEffect(() => {
    if (searched.current !== items && f.page === 0) {
      place = 0;
      lastExploreFocus = null;
      grid.current?.scrollTo?.({ top: 0 });
    }
    searched.current = items;
  }, [items]);
  const sources = downloadSources.value.length;
  const hadSources = useRef(sources);
  useEffect(() => {
    if (hadSources.current !== sources) void reloadCatalog();
    hadSources.current = sources;
  }, [sources]);

  const toResults = () => {
    const first = catalogItems.peek()[0];
    if (first) focusById(`cat:grid:${first.appId ?? first.key}`);
  };
  useScreenActions((a) => {
    if (a !== "search") return false;
    focusById("ex:search");
    grid.current?.closest(".explore")?.querySelector<HTMLElement>("[data-focus-id='ex:search']")?.click();
    return true;
  });
  useHints([{ action: "search", label: t("common.search") }, { action: "lb", label: t("explore.tabs") }]);

  const pickSort = () => openMenu({
    kicker: t("explore.orderBy"),
    title: t(sort.label),
    items: SORTS.filter((s) => !s.pcOnly || f.mode === "pc").map((s) => ({ id: s.id, icon: s.id === f.sort ? Check : ArrowDownWideNarrow, label: t(s.label), onConfirm: () => setFilters({ sort: s.id }) })),
  });
  const draw = () => void surprise().then((card) => card && openCatalogGame(card)).catch(() => {});
  const chips = activeList(f);
  const base = { ...NO_FILTERS, mode: f.mode };
  return (
    <div class="explore">
      <Panel />
      <div class="ex-main">
        <div class="ex-tools" data-focus-region="tools">
          <TextField id="ex:search" group="ex-tools" autoFocus value={f.text} keys="Y" placeholder={f.mode === "pc" ? t("explore.searchPc") : t("explore.searchConsoles")} onInput={(text) => setFilters({ text }, true)} onEnter={toResults} />
          <Pill id="ex:sort" icon={ArrowDownWideNarrow} label={t(sort.label)} onConfirm={pickSort} />
          <Pill id="ex:surprise" icon={Dices} label={t("explore.surprise")} onConfirm={draw} />
        </div>
        <div class="ex-pills" data-focus-region="pills">
          {f.mode === "pc" && PRESETS.map((x) => {
            const patch = x.patch();
            if (!patch) return null;
            const wanted = { ...base, ...patch };
            const on = same({ ...f, page: 0, text: "" }, wanted);
            return <Pill key={x.id} id={`ex:p:${x.id}`} label={t(x.label)} on={on} onConfirm={() => setFilters(on ? { ...base, text: f.text } : { ...wanted, text: f.text })} />;
          })}
        </div>
        <div class="ex-status">
          <span class="t-num" role="status">{total === null ? t("common.loading") : t("explore.total", { count: total })}</span>
          {chips.map((c) => <ActiveChip key={c.id} {...c} />)}
          {active.value > 1 && <ActiveChip id="all" label={t("explore.clearAll")} remove={clearFilters} strong />}
        </div>
        <div
          ref={grid}
          class="ex-grid-wrap"
          data-focus-region="content"
          data-scroll-pad-y="1.5rem"
          data-busy={state === "loading" ? "" : undefined}
          onScroll={(e) => {
            const el = e.currentTarget;
            place = el.scrollTop;
            if (el.scrollHeight - el.scrollTop - el.clientHeight < el.clientHeight) loadMore();
          }}
        >
          <div class="cat-grid" data-mode={f.mode}>
            {items.map((c, i) => (
              <CatalogTile
                key={c.key}
                card={c}
                group="grid"
                index={i}
                onFocus={(at) => {
                  lastExploreFocus = `cat:grid:${c.appId ?? c.key}`;
                  if (at > catalogItems.peek().length - 13) loadMore();
                }}
              />
            ))}
          </div>
          {state === "error" && <div class="ex-empty"><p>{t("explore.error")}</p><Button id="ex:retry" icon={RefreshCw} label={t("common.retry")} onConfirm={() => void reloadCatalog()} /></div>}
          {state === "idle" && total === 0 && (
            <div class="ex-empty">
              <ListFilter strokeWidth={iconStroke()} />
              <p>{t("explore.empty")}</p>
              <div class="hero-actions">
                {active.value > 0 && <Button id="ex:reset" icon={X} label={t("explore.clearAll")} onConfirm={clearFilters} />}
                {f.text && <Button id="ex:in-sources" icon={Plus} label={t("downloads.searchMySources")} onConfirm={() => pushScreen("downloads", { section: "sources" })} />}
              </div>
            </div>
          )}
        </div>
      </div>
    </div>
  );
}

function ActiveChip(p: Active & { strong?: boolean }) {
  const { ref, props } = useFocusable<HTMLButtonElement>({ id: `ex:a:${p.id}`, group: "ex-active", onConfirm: p.remove });
  return <button ref={ref} {...props} type="button" class={`ex-active ${p.strong ? "strong" : ""}`} data-hint-confirm={t("common.remove")}>{p.label}<X /></button>;
}
