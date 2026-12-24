import { computed } from "@preact/signals";
import { useEffect, useMemo, useRef, useState } from "preact/hooks";
import { Compass, Dices, Search } from "lucide-preact";
import type { GameRecord } from "../../types";
import type { ScreenProps } from "../../shell/Outlet";
import { useScreenActions } from "../../nav/dispatch";
import { focusById, useFocusable } from "../../nav/focus";
import { pushScreen } from "../../nav/router";
import { appEntries, libraryGames } from "../../state/appStore";
import { stageGameId } from "../../shell/stage";
import { Tile } from "../../ui/Tile";
import { askText } from "../../ui/keyboard";
import { useHints } from "../../ui/hints";
import { Page } from "../../ui/Page";
import { Button } from "../../ui/controls";
import { openEditMedia, openGameOptions, playGame, scanLibraries } from "./gameActions";
import { openGamePicker } from "./GamePickerSheet";

import { searchGames } from "../../state/search";
export { fold, searchGames } from "../../state/search";

function SearchField(p: { query: string; onEdit: () => void }) {
  const { ref, props } = useFocusable<HTMLButtonElement>({ id: "search:field", group: "search-field", onConfirm: p.onEdit });
  return (
    <button ref={ref} {...props} type="button" class="search-field" data-hint-confirm="Digitar">
      <Search />
      {p.query ? <span>{p.query}</span> : <span class="form-placeholder">Jogo, sigla, loja ou gênero</span>}
    </button>
  );
}

export function SearchScreen({ entry }: ScreenProps) {
  const [query, setQuery] = useState(String(entry.params.query ?? ""));
  const opened = useRef(false);
  const term = query.trim();
  const results = useMemo(() => computed(() => searchGames(libraryGames.value, term)), [term]);
  const games = results.value;
  const apps = useMemo(() => searchGames(appEntries.value, term), [term, appEntries.value]);
  const choices = term ? results : libraryGames;

  const edit = async () => {
    const next = await askText({ title: "Buscar", initial: query, placeholder: "Digite o nome", submitLabel: "Buscar", onInput: setQuery });
    if (next === null) return;
    setQuery(next);
    window.requestAnimationFrame(() => {
      const r = searchGames(libraryGames.value, next);
      if (r[0]) focusById(`sr:${r[0].id}`);
      else {
        const app = searchGames(appEntries.value, next)[0];
        if (app) focusById(`sra:${app.id}`);
      }
    });
  };

  useEffect(() => {
    if (opened.current) return;
    opened.current = true;
    void edit();
  }, []);

  useScreenActions((a) => {
    if (a === "search") {
      void edit();
      return true;
    }
    return false;
  });
  useHints([{ action: "search", label: "Digitar" }]);

  const handlers = (g: GameRecord) => ({
    hintConfirm: "Jogar",
    onConfirm: () => void playGame(g),
    onOptions: () => openGameOptions(g),
    onSelect: () => openEditMedia(g),
    onFocus: () => {
      stageGameId.value = g.id;
    },
  });

  return (
    <Page title="Buscar" aside={term ? <span class="t-num">{games.length + apps.length} resultados</span> : undefined}>
      <SearchField query={term} onEdit={() => void edit()} />
      {term && games.length === 0 && apps.length === 0 && <p class="t-body" style={{ color: "var(--text-dim)" }}>Nada encontrado para “{term}”.</p>}
      <div class="hero-actions">
        {choices.value.length > 0 && <Button id="search:pick" icon={Dices} label="Escolhe por mim" onConfirm={() => openGamePicker(choices)} />}
        <Button id="search:catalog" icon={Compass} label="Descobrir jogos" onConfirm={() => pushScreen("downloads", { section: "discover" })} />
        {!games.length && <Button id="search:scan" label="Procurar jogos instalados" onConfirm={() => void scanLibraries()} />}
      </div>
      {games.length > 0 && (
        <div class="grid flush">
          {games.map((g) => (
            <Tile key={g.id} id={`sr:${g.id}`} group="search-results" game={g} {...handlers(g)} />
          ))}
        </div>
      )}
      {apps.length > 0 && (
        <>
          <h2 class="shelf-title" style={{ margin: "2rem 0 1rem" }}>
            Apps
          </h2>
          <div class="grid flush">
            {apps.map((g) => (
              <Tile key={g.id} id={`sra:${g.id}`} group="search-apps" game={g} {...handlers(g)} hintConfirm="Abrir" />
            ))}
          </div>
        </>
      )}
    </Page>
  );
}
