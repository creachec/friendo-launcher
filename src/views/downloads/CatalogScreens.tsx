import { useEffect, useRef, useState } from "preact/hooks";
import { Download, Library, RefreshCw, Search, ShoppingCart, Star } from "lucide-preact";
import * as api from "../../api/tauri";
import { useFocusable } from "../../nav/focus";
import { pushScreen } from "../../nav/router";
import type { ScreenProps } from "../../shell/Outlet";
import { libraryGames } from "../../state/appStore";
import { downloadSources } from "../../state/downloads";
import type { CatalogDetails, CatalogGame, CatalogShelf, DownloadOption, GameRecord } from "../../types";
import { Button } from "../../ui/controls";
import { ActionRow, FormSection } from "../../ui/form";
import { useHints } from "../../ui/hints";
import { askText } from "../../ui/keyboard";
import { Page } from "../../ui/Page";
import { openGameDetails } from "../games/gameActions";
import { ReadBlock } from "../games/GamePage";
import { OptionRows } from "./DownloadsScreen";

const plainTitle = (t: string) => t.toLowerCase().replace(/[^\p{L}\p{N}]+/gu, "");

/** The same game in the library, by Steam id or by name. */
export function ownedGame(game: { appId: number; title: string }, library: GameRecord[]): GameRecord | undefined {
  const title = plainTitle(game.title);
  return library.find((g) => g.provider === "steam" && g.providerGameId === String(game.appId)) ?? library.find((g) => title !== "" && plainTitle(g.title) === title);
}

function CatalogTile({ game, group }: { game: CatalogGame; group: string }) {
  const { ref, props } = useFocusable<HTMLButtonElement>({
    id: `cat:${group}:${game.appId}`,
    group: `cat:${group}`,
    onConfirm: () => pushScreen("catalog-game", { appId: game.appId, title: game.title, image: game.image }, { single: false }),
  });
  const [failed, setFailed] = useState(false);
  const owned = ownedGame(game, libraryGames.value);
  return (
    <button ref={ref} {...props} type="button" class="cat-tile" data-hint-confirm="Ver jogo">
      <span class="cat-art">{failed ? <span class="cat-name">{game.title}</span> : <img src={game.image} alt="" loading="lazy" draggable={false} onError={() => setFailed(true)} />}</span>
      <span class="cat-title">{game.title}</span>
      <span class="t-caption">{owned ? "Na sua biblioteca" : [game.price, game.discount ? `-${game.discount}%` : ""].filter(Boolean).join(" · ") || "Sem preço"}</span>
    </button>
  );
}

/** Games to discover, inside Downloads. */
export function Discover() {
  const [shelves, setShelves] = useState<CatalogShelf[] | "error" | null>(null);
  const [query, setQuery] = useState("");
  const [found, setFound] = useState<CatalogGame[] | "error" | null>(null);
  const latest = useRef("");
  const load = () => {
    setShelves(null);
    api.catalogShelves().then(setShelves, () => setShelves("error"));
  };
  useEffect(load, []);
  const edit = async () => {
    const next = (await askText({ title: "Buscar no catálogo", initial: query, placeholder: "Nome do jogo", submitLabel: "Buscar" }))?.trim();
    if (next === undefined) return;
    latest.current = next;
    setQuery(next);
    setFound(null);
    if (!next) return;
    const result = await api.catalogSearch(next).catch(() => "error" as const);
    if (latest.current === next) setFound(result);
  };
  return (
    <>
      <FormSection title="Descobrir jogos" desc="Listas públicas da loja Steam. Baixar depende das fontes que você adicionou.">
        <ActionRow id="cat:query" icon={Search} label={query || "Buscar no catálogo"} hint="Digitar" onConfirm={() => void edit()} />
      </FormSection>
      {query ? (
        <>
          {!found && <p class="t-body" role="status">Procurando…</p>}
          {found === "error" && <p class="t-body" role="alert">Não deu para falar com a loja agora.</p>}
          {Array.isArray(found) && !found.length && <p class="t-body" role="status">Nada encontrado para “{query}”.</p>}
          {Array.isArray(found) && <div class="cat-grid">{found.map((g) => <CatalogTile key={g.appId} game={g} group="found" />)}</div>}
        </>
      ) : (
        <>
          {!shelves && <p class="t-body" role="status">Carregando as listas…</p>}
          {shelves === "error" && <ActionRow id="cat:retry" icon={RefreshCw} label="Não deu para carregar. Tentar de novo" hint="Tentar" onConfirm={load} />}
          {Array.isArray(shelves) && shelves.map((s) => (
            <section key={s.id} class="cat-shelf">
              <h2 class="t-title">{s.title}</h2>
              <div class="cat-grid">{s.games.map((g) => <CatalogTile key={g.appId} game={g} group={s.id} />)}</div>
            </section>
          ))}
        </>
      )}
    </>
  );
}

export function CatalogGameScreen({ entry }: ScreenProps) {
  const appId = Number(entry.params.appId);
  const title = String(entry.params.title ?? "");
  const [details, setDetails] = useState<CatalogDetails | null | "loading">("loading");
  const [options, setOptions] = useState<DownloadOption[] | "error" | null>(null);
  const sources = downloadSources.value;
  useHints([]);
  useEffect(() => {
    let alive = true;
    api.catalogDetails(appId).then((d) => alive && setDetails(d), () => alive && setDetails(null));
    return () => {
      alive = false;
    };
  }, [appId]);
  const [optionsAttempt, setOptionsAttempt] = useState(0);
  useEffect(() => {
    let alive = true;
    setOptions(null);
    api.catalogDownloadOptions(appId, title).then(
      (o) => alive && setOptions(o),
      () => alive && setOptions("error"),
    );
    return () => {
      alive = false;
    };
  }, [appId, title, sources, optionsAttempt]);
  const d = details === "loading" ? null : details;
  const owned = ownedGame({ appId, title }, libraryGames.value);
  const facts = [d?.developer, d?.release, ...(d?.genres ?? [])].filter(Boolean).join(" · ");
  return (
    <Page class="cat-page" kicker="Catálogo" title={title}>
      <div class="cat-head">
        <img class="cat-hero" src={String(entry.params.image ?? "")} alt="" draggable={false} />
        <div>
          {facts && <p class="t-caption">{facts}</p>}
          <p class="t-body">{d?.price ?? (details === "loading" ? "Carregando…" : "Preço indisponível")}{d?.score ? <> · <Star class="inline-icon" /> {d.score}/100 Metacritic</> : null}</p>
          <div class="hero-actions">
            {owned && <Button id="cg:owned" icon={Library} variant="primary" autoFocus label="Abrir na biblioteca" onConfirm={() => openGameDetails(owned)} />}
            <Button id="cg:store" icon={ShoppingCart} autoFocus={!owned} label="Ver na Steam" onConfirm={() => void api.openExternalUrl(`https://store.steampowered.com/app/${appId}/`)} />
            {!sources.length && <Button id="cg:sources" icon={Download} label="Adicionar uma fonte" onConfirm={() => pushScreen("downloads", { section: "sources" }, { single: false })} />}
          </div>
        </div>
      </div>
      {sources.length > 0 && (
        <FormSection title="Nas suas fontes" desc={Array.isArray(options) && options.length ? "Encontradas pelo nome do jogo. Confira o título antes de baixar." : undefined}>
          {!options && <p class="t-body" role="status">Procurando…</p>}
          {options === "error" && (
            <ActionRow id="cg:retry-sources" icon={RefreshCw} label="Não deu para consultar suas fontes. Tentar de novo" hint="Tentar" onConfirm={() => setOptionsAttempt((n) => n + 1)} />
          )}
          {Array.isArray(options) && !options.length && <p class="t-body" role="status">Nenhuma das suas fontes tem este jogo.</p>}
          {Array.isArray(options) && <OptionRows options={options} gameId={null} />}
        </FormSection>
      )}
      {d?.description && <ReadBlock id="cg:about" title="Sobre o jogo">{d.description}</ReadBlock>}
      {d && d.screenshots.length > 0 && (
        <FormSection title="Imagens">
          <ActionRow id="cg:shots" label={`Ver ${d.screenshots.length} imagens`} onConfirm={() => pushScreen("viewer", { images: d.screenshots, index: 0 }, { overlay: true })} />
        </FormSection>
      )}
    </Page>
  );
}
