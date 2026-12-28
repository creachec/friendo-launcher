import {
  Download,
  LibraryBig, LogOut,
  Maximize,
  Minimize,
  Moon,
  Palette,
  Power,
  RefreshCw,
  RotateCcw,
  Monitor,
  Settings,
  SwatchBook,
} from "lucide-preact";
import type { ScreenProps } from "../../shell/Outlet";
import { closeScreen, pushScreen } from "../../nav/router";
import { isFullscreen, setFullscreen } from "../../nav/window";
import * as api from "../../api/tauri";
import { localizeError, t } from "../../i18n";
import { resolvedTheme, settings, updateSettingsPatch } from "../../state/appStore";
import { downloads } from "../../state/downloads";
import { FACTORY_THEMES, paletteName, themeName } from "../../theme/manifest";
import { MenuRow } from "../../ui/controls";
import { useHints } from "../../ui/hints";
import { pushToast } from "../../ui/toast";
import { scanLibraries } from "../games/gameActions";
import { askConfirm } from "./ConfirmDialog";

async function power(action: api.AppPowerActionKind): Promise<void> {
  try {
    await api.appPowerAction(action);
  } catch (err) {
    pushToast({ kind: "error", title: t("common.couldNotComplete"), body: localizeError(err) });
  }
}

/** START: quick menu with theme, full screen, libraries and power (always confirmed). */
export function PowerMenu({ entry }: ScreenProps) {
  const close = () => closeScreen(entry.key);
  const { manifest, palette } = resolvedTheme.value;
  const downloading = downloads.value.items.filter((i) => i.status === "downloading" || i.status === "queued").length;
  useHints([{ action: "start", label: t("common.close") }]);

  const cycleTheme = () => {
    const i = FACTORY_THEMES.findIndex((th) => th.id === manifest.id);
    const next = FACTORY_THEMES[(i + 1) % FACTORY_THEMES.length];
    void updateSettingsPatch({ themeId: next.id, themeVariant: "" });
  };
  const cycleVariant = () => {
    const list = manifest.palettes;
    const i = list.findIndex((p) => p.id === palette.id);
    const next = list[(i + 1) % list.length];
    void updateSettingsPatch({ themeId: manifest.id, themeVariant: next.id });
  };
  const toggleFullscreen = () => {
    const next = !isFullscreen.value;
    void setFullscreen(next);
    void updateSettingsPatch({ startFullscreen: next });
  };

  return (
    <>
      <div class="screen-overlay" onClick={close} />
      <aside class="sheet panel-strong" aria-label={t("power.quickMenu")}>
        <div class="menu-title">
          <div class="t-label">{t("power.quickMenu")}</div>
          <div class="t-title">{settings.value.profileDisplayName || t("common.appName")}</div>
        </div>
        <MenuRow id="pm:theme" icon={Palette} label={t("power.theme")} value={themeName(manifest)} hint={t("power.changeTheme")} autoFocus onConfirm={cycleTheme} />
        <MenuRow id="pm:variant" icon={SwatchBook} label={t("power.color")} value={paletteName(palette)} hint={t("power.changeColor")} onConfirm={cycleVariant} />
        <MenuRow
          id="pm:fullscreen"
          icon={isFullscreen.value ? Minimize : Maximize}
          label={t("power.fullscreen")}
          value={isFullscreen.value ? t("common.on") : t("common.off")}
          hint={t("common.toggle")}
          onConfirm={toggleFullscreen}
        />
        <MenuRow id="pm:lists" icon={LibraryBig} label={t("organizer.title")} onConfirm={() => {close(); pushScreen("organizer");}} />
        <MenuRow
          id="pm:downloads"
          icon={Download}
          label={t("nav.downloads")}
          value={downloading || undefined}
          onConfirm={() => {
            close();
            pushScreen("downloads");
          }}
        />
        <MenuRow
          id="pm:scan"
          icon={RefreshCw}
          label={t("power.refreshLibraries")}
          onConfirm={() => {
            close();
            void scanLibraries();
          }}
        />
        <MenuRow
          id="pm:settings"
          icon={Settings}
          label={t("nav.settings")}
          onConfirm={() => {
            close();
            pushScreen("settings");
          }}
        />
        <div class="menu-sep" />
        <MenuRow id="pm:minimize" icon={Monitor} label={t("power.minimize")} onConfirm={() => void power("minimize")} />
        <MenuRow
          id="pm:sleep"
          icon={Moon}
          label={t("power.sleep")}
          danger
          onConfirm={() =>
            askConfirm({ title: t("power.sleepTitle"), body: t("power.sleepBody"), confirmLabel: t("power.sleepBtn"), onConfirm: () => power("sleep") })
          }
        />
        <MenuRow
          id="pm:reboot"
          icon={RotateCcw}
          label={t("power.reboot")}
          danger
          onConfirm={() =>
            askConfirm({ title: t("power.rebootTitle"), body: t("power.rebootBody"), confirmLabel: t("power.rebootBtn"), onConfirm: () => power("reboot") })
          }
        />
        <MenuRow
          id="pm:shutdown"
          icon={Power}
          label={t("power.shutdown")}
          danger
          onConfirm={() =>
            askConfirm({ title: t("power.shutdownTitle"), body: t("power.shutdownBody"), confirmLabel: t("power.shutdownBtn"), onConfirm: () => power("shutdown") })
          }
        />
        <MenuRow
          id="pm:quit"
          icon={LogOut}
          label={t("power.quit")}
          danger
          onConfirm={() =>
            askConfirm({ title: t("power.quitTitle"), confirmLabel: t("common.close"), onConfirm: () => power("close") })
          }
        />
      </aside>
    </>
  );
}
