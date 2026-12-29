import type { ComponentType } from "preact";
import { useEffect, useMemo, useRef, useState } from "preact/hooks";
import {
  AppWindow, Bell, Cpu, Dices, Download, Gamepad2, Headphones, Images, Keyboard, Library, LibraryBig, Maximize, MonitorPlay, Moon, Music,
  Newspaper, Palette as PaletteIcon, Power, RefreshCw, Search, Sofa, Trophy, UserRound, Users, Volume2, Wrench,
} from "lucide-preact";
import * as api from "../../api/tauri";
import { t } from "../../i18n";
import { closeScreen, pushScreen, resetToRoot, screenStack } from "../../nav/router";
import { isFullscreen, toggleFullscreen } from "../../nav/window";
import type { ScreenProps } from "../../shell/Outlet";
import { filteredGames, libraryGames, providerDisplayName, recentGames, resolveGameArtwork, updateSettingsPatch } from "../../state/appStore";
import { NO_FILTERS, presetFilters } from "../../state/catalog";
import { fold, searchGames } from "../../state/search";
import { FACTORY_THEMES, themeName } from "../../theme/manifest";
import type { CatalogCard } from "../../types";
import { useHints } from "../../ui/hints";
import { openCatalogGame, ownedGame } from "../downloads/catalogUi";
import { openGameDetails, playGame, scanLibraries } from "../games/gameActions";
import { openGamePicker } from "../games/GamePickerSheet";
import { homeSection } from "../games/HomeScreen";
import { askConfirm } from "./ConfirmDialog";
import "../../ui/desk.css";

// ============================================================================
// Ctrl+K: one box for everything. Games of the library, what the launcher does
// and, from two letters on, games of the catalogue.
// ============================================================================

type Icon = ComponentType<{ size?: number | string; strokeWidth?: number | string }>;
interface Row {
  id: string;
  group: "games" | "actions" | "get";
  label: string;
  note?: string;
  icon?: Icon;
  art?: string | null;
  /** Other words that find it. */
  words?: string;
  run: () => void;
  /** Shift+Enter. */
  alt?: () => void;
}

export function openPalette(text?: string): void {
  if (screenStack.peek().at(-1)?.id === "palette") return;
  pushScreen("palette", { text: typeof text === "string" ? text : "" }, { overlay: true });
}

function goHome(section: string): void {
  resetToRoot();
  homeSection.value = section;
}

function actions(): Row[] {
  const go = (id: string, icon: Icon, label: string, words?: string): Row => ({ id: `go:${id}`, group: "actions", icon, label, words, run: () => goHome(id) });
  const open = (id: string, icon: Icon, label: string, screen: string, params: Record<string, unknown> = {}, words?: string): Row => ({
    id: `open:${id}`, group: "actions", icon, label, words, run: () => void pushScreen(screen, params),
  });
  const setting = (id: string, icon: Icon, label: string): Row => ({ ...open(`set-${id}`, icon, label, "settings", { section: id }), note: t("nav.settings") });
  const confirmPower = (action: "sleep" | "shutdown", icon: Icon, label: string, title: string, body: string, ok: string): Row => ({
    id: `pw:${action}`, group: "actions", icon, label, run: () => askConfirm({ title, body, confirmLabel: ok, onConfirm: () => api.appPowerAction(action) }),
  });
  return [
    go("biblioteca", LibraryBig, t("nav.library")),
    go("baixar", Download, t("nav.getGames"), "catalog store downloads"),
    open("queue", Download, t("downloads.nav.queue"), "downloads", { section: "queue" }, "downloads"),
    open("steam", Library, t("getGames.steamTitle"), "downloads", { section: "steam" }),
    open("recomps", Cpu, t("recomp.title"), "downloads", { section: "recomps" }, "mods n64"),
    { id: "couch", group: "actions", icon: Sofa, label: t("explore.couch"), run: () => { presetFilters({ players: 2 }); pushScreen("downloads", { section: "discover" }); } },
    { id: "pick", group: "actions", icon: Dices, label: t("library.pickForMe"), run: () => openGamePicker(filteredGames) },
    { id: "scan", group: "actions", icon: RefreshCw, label: t("power.refreshLibraries"), run: () => void scanLibraries() },
    go("conquistas", Trophy, t("nav.achievements")),
    go("voice", Headphones, t("nav.voice"), "discord chat"),
    open("friends", Users, t("nav.friends"), "friends"),
    open("profile", UserRound, t("nav.profile"), "profile"),
    open("notif", Bell, t("nav.notifications"), "profile", { section: "notificacoes" }),
    go("midia", Images, t("nav.media")),
    open("music", Music, t("nav.music"), "music"),
    open("news", Newspaper, t("nav.news"), "news"),
    go("apps", AppWindow, t("nav.apps")),
    open("lists", LibraryBig, t("library.listsAndStorage"), "organizer"),
    { id: "full", group: "actions", icon: Maximize, label: t("power.fullscreen"), note: "F11", run: () => void toggleFullscreen().then(() => updateSettingsPatch({ startFullscreen: isFullscreen.value })) },
    open("keys", Keyboard, t("shortcuts.title"), "shortcuts"),
    open("tour", Gamepad2, t("tour.again"), "tour"),
    setting("aparencia", PaletteIcon, t("settings.section.aparencia")),
    setting("tela", MonitorPlay, t("settings.section.tela")),
    setting("som", Volume2, t("settings.section.som")),
    setting("controle", Gamepad2, t("settings.section.controle")),
    setting("bibliotecas", LibraryBig, t("settings.section.bibliotecas")),
    setting("contas", UserRound, t("settings.section.contas")),
    setting("sistema", Wrench, t("settings.section.sistema")),
    ...FACTORY_THEMES.map((th): Row => ({
      id: `th:${th.id}`, group: "actions", icon: PaletteIcon, label: t("palette.theme", { name: themeName(th) }),
      run: () => void updateSettingsPatch({ themeId: th.id, themeVariant: "", layoutOverride: "" }),
    })),
    confirmPower("sleep", Moon, t("power.sleep"), t("power.sleepTitle"), t("power.sleepBody"), t("power.sleepBtn")),
    confirmPower("shutdown", Power, t("power.shutdown"), t("power.shutdownTitle"), t("power.shutdownBody"), t("power.shutdownBtn")),
  ];
}

/** Every word typed is somewhere in the text; what starts with it comes first. */
export function matchRows(rows: Row[], text: string): Row[] {
  const words = fold(text).split(/\s+/).filter(Boolean);
  if (!words.length) return rows;
  return rows
    .map((r) => {
      const label = fold(r.label);
      const all = `${label} ${fold(r.note ?? "")} ${r.words ?? ""}`;
      return { r, score: words.every((w) => all.includes(w)) ? (label.startsWith(words[0]) ? 0 : label.includes(` ${words[0]}`) ? 1 : 2) : 9 };
    })
    .filter((x) => x.score < 9)
    .sort((a, b) => a.score - b.score)
    .map((x) => x.r);
}

const TITLES = { games: "nav.library", actions: "palette.actions", get: "nav.getGames" } as const;

export function PaletteScreen({ entry }: ScreenProps) {
  const [text, setText] = useState(String(entry.params.text ?? ""));
  const [index, setIndex] = useState(0);
  const [found, setFound] = useState<{ of: string; cards: CatalogCard[] }>({ of: "", cards: [] });
  const input = useRef<HTMLInputElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const close = () => closeScreen(entry.key);
  useHints([]);

  useEffect(() => {
    // The router focuses the screen after it draws; the box must win.
    const raf = requestAnimationFrame(() => {
      input.current?.focus();
      input.current?.select();
    });
    return () => cancelAnimationFrame(raf);
  }, []);

  const term = text.trim();
  useEffect(() => {
    if (term.length < 2) return;
    let alive = true;
    const timer = window.setTimeout(() => {
      void api.catalogBrowse({ ...NO_FILTERS, text: term, pageSize: 5 })
        .then((r) => alive && setFound({ of: term, cards: r.items }))
        .catch(() => {});
    }, 160);
    return () => {
      alive = false;
      window.clearTimeout(timer);
    };
  }, [term]);

  const every = useMemo(actions, []);
  const rows = useMemo(() => {
    const games = (term ? searchGames(libraryGames.value, term) : recentGames.value).slice(0, term ? 6 : 4).map((g): Row => ({
      id: g.id, group: "games", label: g.title, note: g.platformLabel || providerDisplayName(g.provider), art: resolveGameArtwork(g, "card"),
      run: () => void playGame(g), alt: () => openGameDetails(g),
    }));
    const doing = matchRows(every, term).slice(0, term ? 6 : 7);
    // What is already in the library is one line above.
    const get = term.length < 2 || found.of !== term ? [] : found.cards.filter((c) => !ownedGame(c, libraryGames.value)).slice(0, 4).map((c): Row => ({
      id: c.key, group: "get", label: c.title, note: [c.year, c.developer].filter(Boolean).join(" · "), art: c.image, icon: Download, run: () => void openCatalogGame(c),
    }));
    return [...games, ...doing, ...get];
  }, [term, found, every, libraryGames.value, recentGames.value]);
  const at = Math.min(index, rows.length - 1);

  useEffect(() => {
    list.current?.querySelector("[aria-selected=true]")?.scrollIntoView({ block: "nearest" });
  }, [at]);

  const run = (r: Row | undefined, alt = false) => {
    if (!r) return;
    close();
    (alt && r.alt ? r.alt : r.run)();
  };
  return (
    <>
      <div class="screen-overlay" onClick={close} />
      <div class="palette panel-strong" role="dialog" aria-label={t("palette.open")}>
        <label class="palette-box">
          <Search />
          <input
            ref={input}
            type="text"
            role="combobox"
            aria-expanded="true"
            aria-controls="palette-list"
            aria-activedescendant={rows[at] ? `pl-${at}` : undefined}
            value={text}
            placeholder={t("palette.placeholder")}
            autocomplete="off"
            spellcheck={false}
            onInput={(e) => {
              setText(e.currentTarget.value);
              setIndex(0);
            }}
            onKeyDown={(e) => {
              const step = e.key === "ArrowDown" ? 1 : e.key === "ArrowUp" ? -1 : 0;
              if (step && rows.length) setIndex((at + step + rows.length) % rows.length);
              else if (e.key === "Enter") run(rows[at], e.shiftKey);
              else if (e.key === "Escape") close();
              else return;
              e.preventDefault();
              e.stopPropagation();
            }}
          />
          <kbd>Esc</kbd>
        </label>
        <div class="palette-list" id="palette-list" role="listbox" ref={list}>
          {rows.map((r, i) => (
            <div key={`${r.group}:${r.id}`}>
              {rows[i - 1]?.group !== r.group && <h2 class="palette-title">{r.group === "games" && !term ? t("home.recentlyPlayed") : t(TITLES[r.group])}</h2>}
              <button
                type="button" id={`pl-${i}`} tabIndex={-1} role="option" class="palette-row" aria-selected={i === at}
                onMouseMove={() => i !== at && setIndex(i)}
                onClick={(e) => run(r, e.shiftKey)}
              >
                {r.art ? <img src={r.art} alt="" /> : r.icon ? <r.icon /> : <Gamepad2 />}
                <span>{r.label}</span>
                {r.note && <small>{r.note}</small>}
                {i === at && <kbd>{r.group === "games" ? `Enter · ${t("common.play")}` : "Enter"}</kbd>}
              </button>
            </div>
          ))}
          {!rows.length && <p class="palette-none">{t("desk.noneFound", { text: term })}</p>}
        </div>
        <footer class="palette-foot"><span><kbd>↑</kbd><kbd>↓</kbd></span><span><kbd>Shift</kbd><kbd>Enter</kbd> {t("common.details")}</span></footer>
      </div>
    </>
  );
}
