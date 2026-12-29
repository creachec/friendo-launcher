import type { ScreenProps } from "../../shell/Outlet";
import { t, type TranslationKey } from "../../i18n";
import { closeScreen } from "../../nav/router";
import { Button } from "../../ui/controls";
import "../../ui/desk.css";

const KEYS: Array<{ title: TranslationKey; rows: Array<[string[], TranslationKey]> }> = [
  { title: "shortcuts.everywhere", rows: [
    [["Ctrl", "K"], "shortcuts.palette"], [["Ctrl", "J"], "shortcuts.downloads"], [["Ctrl", ","], "shortcuts.settings"],
    [["Ctrl", "Z"], "shortcuts.undo"], [["F11"], "shortcuts.fullscreen"], [["Esc"], "shortcuts.back"], [["M"], "shortcuts.menu"],
    [["F2"], "shortcuts.friends"], [["F3"], "shortcuts.profile"],
  ] },
  { title: "shortcuts.library", rows: [
    [["Enter"], "shortcuts.play"], [["X"], "shortcuts.options"], [["Tab"], "shortcuts.details"], [["Ctrl", "F"], "shortcuts.search"],
    [["Q", "E"], "shortcuts.tabs"], [["Ctrl", "⟳"], "shortcuts.size"],
  ] },
];

/** Every key, on one page (Ctrl+K, "Atalhos"; also in Ajustes › Dicas). */
export function ShortcutsScreen({ entry }: ScreenProps) {
  const close = () => closeScreen(entry.key);
  return (
    <>
      <div class="screen-overlay" onClick={close} />
      <div class="dialog panel-strong keys-dialog" role="dialog" aria-label={t("shortcuts.title")}>
        <h1 class="t-section">{t("shortcuts.title")}</h1>
        <div class="keys-cols">
          {KEYS.map((g) => (
            <section key={g.title}>
              <h2 class="t-label">{t(g.title)}</h2>
              {g.rows.map(([keys, label]) => (
                <p key={label}><span>{keys.map((k) => <kbd key={k}>{k}</kbd>)}</span>{t(label)}</p>
              ))}
            </section>
          ))}
        </div>
        <Button id="keys:close" label={t("common.gotIt")} variant="primary" autoFocus onConfirm={close} />
      </div>
    </>
  );
}
