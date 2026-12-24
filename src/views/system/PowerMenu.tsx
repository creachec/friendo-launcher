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
import { resolvedTheme, settings, updateSettingsPatch } from "../../state/appStore";
import { downloads } from "../../state/downloads";
import { FACTORY_THEMES } from "../../theme/manifest";
import { MenuRow } from "../../ui/controls";
import { useHints } from "../../ui/hints";
import { pushToast } from "../../ui/toast";
import { scanLibraries } from "../games/gameActions";
import { askConfirm } from "./ConfirmDialog";

async function power(action: api.AppPowerActionKind): Promise<void> {
  try {
    await api.appPowerAction(action);
  } catch (err) {
    pushToast({ kind: "error", title: "Não foi possível concluir", body: String(err) });
  }
}

/** START: quick menu with theme, full screen, libraries and power (always confirmed). */
export function PowerMenu({ entry }: ScreenProps) {
  const close = () => closeScreen(entry.key);
  const { manifest, palette } = resolvedTheme.value;
  const downloading = downloads.value.items.filter((i) => i.status === "downloading" || i.status === "queued").length;
  useHints([{ action: "start", label: "Fechar" }]);

  const cycleTheme = () => {
    const i = FACTORY_THEMES.findIndex((t) => t.id === manifest.id);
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
      <aside class="sheet panel-strong" aria-label="Menu rápido">
        <div class="menu-title">
          <div class="t-label">Menu rápido</div>
          <div class="t-title">{settings.value.profileDisplayName || "Friendo Launcher"}</div>
        </div>
        <MenuRow id="pm:theme" icon={Palette} label="Tema" value={manifest.name} hint="Trocar tema" autoFocus onConfirm={cycleTheme} />
        <MenuRow id="pm:variant" icon={SwatchBook} label="Cor" value={palette.name} hint="Trocar cor" onConfirm={cycleVariant} />
        <MenuRow
          id="pm:fullscreen"
          icon={isFullscreen.value ? Minimize : Maximize}
          label="Tela cheia"
          value={isFullscreen.value ? "Ligada" : "Desligada"}
          hint="Alternar"
          onConfirm={toggleFullscreen}
        />
        <MenuRow id="pm:lists" icon={LibraryBig} label="Listas e armazenamento" onConfirm={() => {close(); pushScreen("organizer");}} />
        <MenuRow
          id="pm:downloads"
          icon={Download}
          label="Downloads"
          value={downloading || undefined}
          onConfirm={() => {
            close();
            pushScreen("downloads");
          }}
        />
        <MenuRow
          id="pm:scan"
          icon={RefreshCw}
          label="Atualizar bibliotecas"
          onConfirm={() => {
            close();
            void scanLibraries();
          }}
        />
        <MenuRow
          id="pm:settings"
          icon={Settings}
          label="Ajustes"
          onConfirm={() => {
            close();
            pushScreen("settings");
          }}
        />
        <div class="menu-sep" />
        <MenuRow id="pm:minimize" icon={Monitor} label="Ir para a área de trabalho" onConfirm={() => void power("minimize")} />
        <MenuRow
          id="pm:sleep"
          icon={Moon}
          label="Suspender o PC"
          danger
          onConfirm={() =>
            askConfirm({ title: "Suspender o PC?", body: "Jogos abertos ficam pausados.", confirmLabel: "Suspender", onConfirm: () => power("sleep") })
          }
        />
        <MenuRow
          id="pm:reboot"
          icon={RotateCcw}
          label="Reiniciar o PC"
          danger
          onConfirm={() =>
            askConfirm({ title: "Reiniciar o PC?", body: "Salve seus jogos antes. O Windows reinicia em 5 segundos.", confirmLabel: "Reiniciar", onConfirm: () => power("reboot") })
          }
        />
        <MenuRow
          id="pm:shutdown"
          icon={Power}
          label="Desligar o PC"
          danger
          onConfirm={() =>
            askConfirm({ title: "Desligar o PC?", body: "Salve seus jogos antes. O Windows desliga em 5 segundos.", confirmLabel: "Desligar", onConfirm: () => power("shutdown") })
          }
        />
        <MenuRow
          id="pm:quit"
          icon={LogOut}
          label="Fechar o launcher"
          danger
          onConfirm={() =>
            askConfirm({ title: "Fechar o Friendo Launcher?", confirmLabel: "Fechar", onConfirm: () => power("close") })
          }
        />
      </aside>
    </>
  );
}
