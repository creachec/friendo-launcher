import type { ReadonlySignal } from "@preact/signals";
import { useMemo, useState } from "preact/hooks";
import { ArrowLeft, Dices, Gamepad2, Info } from "lucide-preact";
import type { GameRecord } from "../../types";
import type { ScreenProps } from "../../shell/Outlet";
import { t } from "../../i18n";
import { closeScreen, pushScreen } from "../../nav/router";
import { providerDisplayName, resolveGameArtwork } from "../../state/appStore";
import { MenuRow } from "../../ui/controls";
import { useHints } from "../../ui/hints";
import { openGameDetails } from "./gameActions";

type PickerParams = { ids: string[]; results: ReadonlySignal<GameRecord[]> };

/** Freeze the initial pool, but share the source's live filters with the sheet. */
export function openGamePicker(results: PickerParams["results"]) {
  const ids = [...new Set(results.peek().map(g => g.id))];
  if (ids.length) pushScreen("game-picker", { ids, results }, { overlay: true, single: false });
}

/** Draw without replacement. At the turn of a round, avoid a back-to-back repeat. */
function draw(ids: string[], history: string[]): string[] {
  if (!ids.length) return [];
  const seen = new Set(history);
  const remaining = ids.filter(id => !seen.has(id));
  const pool = remaining.length ? remaining : ids.filter(id => id !== history.at(-1));
  if (!pool.length) return [ids[0]];
  const next = pool[Math.floor(Math.random() * pool.length)];
  return remaining.length ? [...history, next] : [next];
}

export function GamePickerSheet({ entry }: ScreenProps) {
  const close = () => closeScreen(entry.key);
  useHints([{ action: "back", label: t("common.back") }]);
  // A rescan or an edit in the details page can remove a match. Never pick a substitute automatically.
  const { ids: initialIds, results } = entry.params as PickerParams;
  const visible = results.value;
  const library = useMemo(() => new Map(visible.map(g => [g.id, g])), [visible]);
  const ids = useMemo(() => initialIds.filter(id => library.has(id)), [initialIds, library]);
  const [history, setHistory] = useState(() => draw(ids, []));
  const game = library.get(history.at(-1) ?? "");
  const [failed, setFailed] = useState<string>();
  const hero = resolveGameArtwork(game, "hero");
  const art = hero ?? resolveGameArtwork(game, "card");
  const position = history.filter(id => library.has(id)).length;
  return (
    <>
      <div class="screen-overlay" onClick={close} />
      <aside class="sheet panel-strong" role="dialog" aria-modal="true" aria-label={t("library.pickForMe")}>
        <div class="menu-title" aria-live="polite" aria-atomic="true">
          <div class="t-label">{t("library.pickForMe")}{game && ` · ${t("common.xOfY", { current: position, total: ids.length })}`}</div>
          {game ? (
            <>
              <div class="np-cover" style={{ width: "100%", height: "18rem", margin: "1rem 0" }}>
                {art && failed !== art
                  ? <img src={art} alt="" loading="lazy" decoding="async" style={{ objectFit: hero ? "cover" : "contain" }} onError={() => setFailed(art)} />
                  : <Gamepad2 aria-hidden="true" />}
              </div>
              <h2 class="t-title" style={{ overflowWrap: "anywhere" }}>{game.title}</h2>
              <div class="t-caption">{game.platformLabel || providerDisplayName(game.provider)}</div>
            </>
          ) : <p class="t-body">{t("gamePicker.removed")}</p>}
        </div>
        {game && <MenuRow id="pick:details" label={t("gamePicker.viewDetails")} icon={Info} autoFocus onConfirm={() => openGameDetails(game)} />}
        {ids.length > (game ? 1 : 0) && (
          <MenuRow id="pick:another" label={t("gamePicker.drawAnother")} icon={Dices} autoFocus={!game}
            onConfirm={() => setHistory(previous => draw(ids, previous))} />
        )}
        <MenuRow id="pick:back" label={t("common.back")} icon={ArrowLeft} onConfirm={close} />
      </aside>
    </>
  );
}
