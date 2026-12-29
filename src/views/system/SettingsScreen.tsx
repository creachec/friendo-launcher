import { hdrStatus } from "../../ui/HdrSurface";
import { useEffect, useRef, useState } from "preact/hooks";
import {
  Keyboard,  AtSign,
  Archive,
  Bell,
  CloudUpload,
  BookOpen,
  Download,
  FolderPlus,
  Gamepad2,
  Globe,
  HardDrive,
  HelpCircle,
  Image as ImageIcon,
  KeyRound,
  LibraryBig,
  Link2,
  LogIn,
  LogOut,
  MonitorPlay,
  Music,
  Palette,
  RefreshCw,
  RotateCcw,
  ShieldCheck,
  Sparkles,
  Upload,
  UserRound,
  Volume2,
  Wrench,
  Zap,
} from "lucide-preact";
import type { DriveStatus, EmulatorProfile, GameBarConflictStatus, LibraryRoot, ModoGamerPreview, ShellSettings } from "../../types";
import type { ScreenProps } from "../../shell/Outlet";
import * as api from "../../api/tauri";
import { formatNumber, languageOptions, localizeBackendText, localizeError, t } from "../../i18n";
import { appUpdateState, checkForAppUpdate, installAppUpdate } from "../../system/autoUpdater";
import { showGoogleDriveGuide, showIgdbGuide, showSteamGridDbGuide } from "./apiGuides";
import { ButtonRemapSection } from "./ButtonRemapSection";
import { useScreenActions } from "../../nav/dispatch";
import { focusedId, useFocusable } from "../../nav/focus";
import { pushScreen } from "../../nav/router";
import { isFullscreen, setFullscreen } from "../../nav/window";
import {
  customThemes,
  emulators,
  fillMissingArt,
  friends,
  games,
  modoGamer,
  profile,
  resolvedTheme,
  settings,
  updateSettingsPatch,
  voiceCall,
} from "../../state/appStore";
import { FACTORY_THEMES, paletteName, themeDescription, themeName, themePicture, type ThemeManifest } from "../../theme/manifest";
import { ActionRow, FormSection, PickerRow, SliderRow, TextRow, ToggleRow } from "../../ui/form";
import { useHints } from "../../ui/hints";
import { askText } from "../../ui/keyboard";
import { SplitPage, type NavEntry } from "../../ui/Page";
import { pushToast } from "../../ui/toast";
import { scanLibraries } from "../games/gameActions";
import { ReadBlock } from "../games/GamePage";
import { askConfirm } from "./ConfirmDialog";
import { HINTS } from "./hints";
import { startTour } from "./Tour";
import { askInvite, INVITE_HANDLE } from "../../social/VoiceGate";

function settingsSections(): NavEntry[] {
  return [
    { id: "aparencia", label: t("settings.section.aparencia"), icon: Palette },
    { id: "tela", label: t("settings.section.tela"), icon: MonitorPlay },
    { id: "som", label: t("settings.section.som"), icon: Volume2 },
    { id: "controle", label: t("settings.section.controle"), icon: Gamepad2 },
    { id: "bibliotecas", label: t("settings.section.bibliotecas"), icon: LibraryBig },
    { id: "contas", label: t("settings.section.contas"), icon: UserRound },
    { id: "notificacoes", label: t("settings.section.notificacoes"), icon: Bell },
    { id: "sistema", label: t("settings.section.sistema"), icon: Wrench },
    { id: "dicas", label: t("settings.section.dicas"), icon: BookOpen },
  ];
}

const set = (patch: Partial<ShellSettings>) => {
  void updateSettingsPatch(patch);
};
const pct = (v: number) => `${Math.round(v * 100)}%`;

function fail(title: string) {
  return (e: unknown) => pushToast({ kind: "error", title, body: localizeError(e) });
}

// ---------------------------------------------------------------------------
// Aparência
// ---------------------------------------------------------------------------
export function ThemeCard(p: { theme: ThemeManifest; active: boolean; autoFocus?: boolean }) {
  const th = p.theme;
  const pal = th.palettes.find((x) => x.id === th.defaultPalette) ?? th.palettes[0];
  const picture = themePicture(th);
  const { ref, props } = useFocusable<HTMLButtonElement>({
    id: `theme:${th.id}`,
    group: "themes",
    autoFocus: p.autoFocus,
    onConfirm: () => set({ themeId: th.id, themeVariant: "", layoutOverride: "" }),
  });
  return (
    <button ref={ref} {...props} type="button" class="theme-card" aria-pressed={p.active} data-hint-confirm={p.active ? t("artworkPicker.inUse") : t("settings.appearance.useTheme")}>
      <span class="theme-preview" data-preview={th.id} style={{ background: picture ? `url(${picture}) center / cover` : `linear-gradient(135deg, ${pal.artA}, ${pal.bg} 60%, ${pal.artB})` }}>
        {th.layout === "barra-cruzada" ? (
          // Cross bar: a row of category marks with a column of items under the open one.
          <span class="tp-xb">
            <span class="tp-xb-row">
              {[0, 1, 2, 3, 4].map((i) => (
                <span key={i} class="tp-xb-cat" style={{ background: i === 1 ? pal.text : pal.textDim, opacity: i === 1 ? 1 : 0.5 }} />
              ))}
            </span>
            {[0, 1, 2].map((i) => (
              <span key={i} class="tp-xb-item" style={{ background: i === 0 ? pal.accent : pal.textDim, opacity: i === 0 ? 1 : 0.45 }} />
            ))}
          </span>
        ) : (
        <span class="tp-tiles">
          {[0, 1, 2].map((i) => (
            <span
              key={i}
              class="tp-tile"
              style={{
                background: i === 0 ? pal.accent : pal.surfaceStrong,
                borderRadius: th.shape.radiusTile,
                aspectRatio: th.tiles === "portrait" ? "2 / 3" : th.tiles === "landscape" ? "16 / 9" : "1",
              }}
            />
          ))}
        </span>
        )}
        {th.layout !== "barra-cruzada" && <span class="tp-dock" style={{ background: pal.surface, borderRadius: th.shape.radiusPill }} />}
      </span>
      <span class="theme-name" style={{ fontFamily: th.typography.display }}>
        {themeName(th)}
      </span>
      <span class="t-caption">{themeDescription(th)}</span>
    </button>
  );
}

function Aparencia() {
  const s = settings.value;
  const { manifest, palette } = resolvedTheme.value;
  const variants = [
    ...manifest.palettes.map((p) => ({ id: p.id, label: paletteName(p) })),
    ...customThemes.value.filter((c) => c.isLight === palette.isLight).map((c) => ({ id: c.id, label: t("settings.appearance.imported", { name: c.name }) })),
  ];
  const importZip = async () => {
    const path = await api.pickFile([{ name: t("settings.appearance.themeFilter"), extensions: ["zip"] }]);
    if (!path) return;
    try {
      const preset = await api.importThemeZip(path);
      customThemes.value = await api.listCustomThemes();
      set({ themeVariant: preset.id, themeId: preset.isLight ? "cristal" : "palco" });
      pushToast({ kind: "success", title: t("settings.appearance.themeImported"), body: preset.name });
    } catch (e) {
      fail(t("settings.appearance.importFailed"))(e);
    }
  };
  return (
    <>
      <FormSection title={t("power.theme")} desc={t("settings.appearance.themeDesc")}>
        <div class="theme-gallery">
          {FACTORY_THEMES.map((th) => (
            <ThemeCard key={th.id} theme={th} active={manifest.id === th.id} />
          ))}
        </div>
      </FormSection>
      <FormSection title={t("settings.appearance.details")}>
        <PickerRow id="ap:variant" label={t("power.color")} value={palette.id} options={variants} onChange={(v) => set({ themeId: manifest.id, themeVariant: v })} />
        <PickerRow
          id="ap:layout"
          label={t("settings.appearance.homeLayout")}
          value={(s.layoutOverride || "") as "" | "grade-dock" | "barra-cruzada" | "bolhas" | "capas" | "orbita" | "lumen" | "nuke" | "mesa"}
          options={[
            { id: "", label: t("settings.appearance.layout.theme") },
            { id: "grade-dock", label: t("settings.appearance.layout.gradeDock") },
            { id: "barra-cruzada", label: t("settings.appearance.layout.crossBar") },
            { id: "bolhas", label: t("settings.appearance.layout.bubbles") },
            { id: "capas", label: t("settings.appearance.layout.covers") },
            { id: "orbita", label: t("settings.appearance.layout.orbit") },
            { id: "lumen", label: t("settings.appearance.layout.lumen") },
            { id: "nuke", label: t("settings.appearance.layout.nuke") },
            { id: "mesa", label: t("settings.appearance.layout.desk") },
          ]}
          onChange={(v) => set({ layoutOverride: v })}
        />
        {manifest.background.kind === "wallpaper" && (
          <PickerRow id="ap:wallpaper" label={t("settings.appearance.wallpaper")} value={s.wallpaperMode} options={[
            { id: "dynamic", label: t("settings.appearance.wallpaper.dynamic") },
            { id: "focus", label: t("settings.appearance.wallpaper.focus") },
            { id: "theme", label: t("settings.appearance.wallpaper.theme") },
          ]} onChange={(v) => set({ wallpaperMode: v })} />
        )}
        {(["streaks", "wallpaper", "wave", "nuke"].includes(manifest.background.kind) || (manifest.background.kind === "video" && !palette.video)) && (
          <ToggleRow id="ap:particles" label={t("settings.appearance.particles")} value={s.particlesEnabled} onChange={(v) => set({ particlesEnabled: v })} />
        )}
        <ToggleRow id="ap:motion" label={t("settings.appearance.reduceMotion")} desc={t("settings.appearance.reduceMotionDesc")} value={s.reduceMotion} onChange={(v) => set({ reduceMotion: v })} />
        <ToggleRow id="ap:boot" label={t("settings.appearance.bootAnim")} value={s.bootAnimationEnabled} onChange={(v) => set({ bootAnimationEnabled: v })} />
        <ActionRow id="ap:import" icon={Upload} label={t("settings.appearance.importZip")} hint={t("common.chooseFile")} onConfirm={() => void importZip()} />
      </FormSection>
    </>
  );
}

// ---------------------------------------------------------------------------
// Tela
// ---------------------------------------------------------------------------
function Tela() {
  const s = settings.value;
  const [hdr, setHdr] = useState<boolean | null>(null);
  useEffect(() => {
    const refresh = () => void api.primaryHdrActive().then(setHdr);
    refresh();
    const mq = window.matchMedia?.("(dynamic-range: high)");
    mq?.addEventListener("change",refresh);
    window.addEventListener("focus",refresh);
    return () => { mq?.removeEventListener("change",refresh); window.removeEventListener("focus",refresh); };
  }, []);
  // While the safe-area slider has focus, a frame shows the usable area.
  const calibrating = focusedId.value === "tl:safe";
  useEffect(() => {
    document.documentElement.toggleAttribute("data-calibrate", calibrating);
    return () => document.documentElement.removeAttribute("data-calibrate");
  }, [calibrating]);
  return (
    <>
      <FormSection title={t("settings.display.imageSection")}>
        <ToggleRow id="tl:interface-hdr" label={t("settings.display.interfaceHdr")} value={s.interfaceHdrEnabled}
          desc={hdrStatus.value === "extended" ? t("settings.display.hdrExtended")
            : hdrStatus.value === "unavailable" ? t("settings.display.hdrUnavailable")
            : s.interfaceHdrEnabled ? t("settings.display.hdrAuto") : t("settings.display.hdrSdr")}
          onChange={(v) => set({ interfaceHdrEnabled: v })} />
        <ActionRow id="tl:hdr" icon={Sparkles} label={hdr === null ? t("settings.display.checkingHdr") : hdr ? t("settings.display.hdrActive") : t("settings.display.hdrInactive")}
          desc={t("settings.display.hdrDesc")}
          onConfirm={() => void api.openExternalUrl("ms-settings:display")} />
        <ToggleRow
          id="tl:fullscreen"
          label={t("power.fullscreen")}
          desc={t("settings.display.fullscreenDesc")}
          value={isFullscreen.value}
          onChange={(v) => {
            void setFullscreen(v);
            set({ startFullscreen: v });
          }}
        />
        <SliderRow
          id="tl:safe"
          label={t("settings.display.safeArea")}
          desc={t("settings.display.safeAreaDesc")}
          value={s.safeAreaPercent}
          min={0}
          max={10}
          step={0.5}
          format={(v) => `${v}%`}
          onChange={(v) => set({ safeAreaPercent: v })}
        />
        <PickerRow
          id="tl:perf"
          label={t("settings.display.animatedBg")}
          value={s.performanceMode}
          options={[
            { id: "auto", label: t("common.auto") },
            { id: "quality", label: t("settings.display.perf.quality") },
            { id: "performance", label: t("settings.display.perf.performance") },
          ]}
          onChange={(v) => set({ performanceMode: v })}
        />
      </FormSection>
      <FormSection title={t("settings.display.whenIdle")}>
        <ToggleRow id="tl:idle" label={t("settings.display.idleClock")} value={s.idleClockEnabled} onChange={(v) => set({ idleClockEnabled: v })} />
        <SliderRow
          id="tl:idlemin"
          label={t("settings.display.after")}
          value={s.idleClockMinutes}
          min={1}
          max={30}
          step={1}
          disabled={!s.idleClockEnabled}
          format={(v) => t("common.minutesShort", { count: v })}
          onChange={(v) => set({ idleClockMinutes: v })}
        />

      </FormSection>
    </>
  );
}

// ---------------------------------------------------------------------------
// Som
// ---------------------------------------------------------------------------
function Som() {
  const s = settings.value;
  return (
    <FormSection title={t("settings.sound.title")}>
      <SliderRow id="sm:sfx" icon={Volume2} label={t("settings.sound.sfx")} value={s.sfxVolume} min={0} max={1} step={0.05} format={pct} onChange={(v) => set({ sfxVolume: v })} />
      <SliderRow id="sm:bgm" icon={Sparkles} label={t("settings.sound.bgm")} value={s.bgmVolume} min={0} max={1} step={0.05} format={pct} onChange={(v) => set({ bgmVolume: v })} />
      <ToggleRow id="sm:themes" label={t("settings.sound.gameThemes")} desc={t("settings.sound.gameThemesDesc")} value={s.gameThemesEnabled} onChange={(v) => set({ gameThemesEnabled: v })} />
      <ToggleRow id="sm:downloads" label={t("settings.sound.downloadThemes")} desc={t("settings.sound.downloadThemesDesc")} value={s.downloadGameThemes} onChange={(v) => set({ downloadGameThemes: v })} />
      <SliderRow id="sm:music" icon={Music} label={t("settings.sound.musicPlayer")} value={s.musicVolume} min={0} max={1} step={0.05} format={pct} onChange={(v) => set({ musicVolume: v })} />
      <ToggleRow
        id="sm:standby"
        label={t("settings.sound.standbyMusic")}
        value={s.allowMusicDuringStandby}
        onChange={(v) => set({ allowMusicDuringStandby: v })}
      />
      <ToggleRow id="sm:welcome" label={t("settings.sound.welcomeCue")} value={s.welcomeVoiceCueEnabled} onChange={(v) => set({ welcomeVoiceCueEnabled: v })} />
    </FormSection>
  );
}

// ---------------------------------------------------------------------------
// Controle
// ---------------------------------------------------------------------------
function Controle() {
  const s = settings.value;
  const [bar, setBar] = useState<GameBarConflictStatus | null>(null);
  useEffect(() => {
    api.checkGameBarConflicts().then(setBar).catch(() => {});
  }, []);
  return (
    <>
      <FormSection title={t("settings.controller.buttonsSection")}>
        <PickerRow
          id="ct:glyphs"
          label={t("settings.controller.glyphs")}
          value={s.glyphStyle}
          options={[
            { id: "auto", label: t("settings.controller.glyphs.auto") },
            { id: "xbox", label: "Xbox" },
            { id: "playstation", label: "PlayStation" },
            { id: "switch", label: "Nintendo" },
          ]}
          onChange={(v) => set({ glyphStyle: v })}
        />
        <ToggleRow
          id="ct:swap"
          label={t("settings.controller.swapAB")}
          desc={t("settings.controller.swapABDesc")}
          value={s.swapConfirmBack}
          onChange={(v) => set({ swapConfirmBack: v })}
        />
      </FormSection>
      <ButtonRemapSection />
      <FormSection title={t("settings.controller.inGameSection")} desc={t("settings.controller.inGameDesc")}>
        <ToggleRow id="ct:overlay" label={t("settings.controller.overlay")} value={s.quickOverlayEnabled} onChange={(v) => set({ quickOverlayEnabled: v })} />
        <TextRow
          id="ct:shortcut"
          icon={KeyRound}
          label={t("settings.controller.shortcut")}
          value={s.quickOverlayShortcut}
          placeholder="Alt+Shift+G"
          desc={t("settings.controller.shortcutDesc")}
          onChange={(v) => v.trim() && set({ quickOverlayShortcut: v.trim() })}
        />
        <ToggleRow
          id="ct:gamebar"
          label={t("settings.controller.gameBar")}
          desc={bar ? (bar.gameBarGuideHijackEnabled ? t("settings.controller.gameBarHijacked") : t("settings.controller.gameBarFree")) : t("settings.controller.checking")}
          value={bar ? !bar.gameBarGuideHijackEnabled : false}
          disabled={!bar}
          onChange={(v) => {
            api.setGameBarHijackDisabled(v).then(setBar).catch(fail(t("settings.controller.gameBarFailed")));
          }}
        />
      </FormSection>
    </>
  );
}

// ---------------------------------------------------------------------------
// Bibliotecas
// ---------------------------------------------------------------------------
function rootKindLabel(kind: string): string {
  switch (kind) {
    case "roms": return t("settings.libraries.kind.roms");
    case "games": return t("settings.libraries.kind.games");
    case "music": return t("settings.libraries.kind.music");
    case "photos": return t("settings.libraries.kind.photos");
    case "videos": return t("settings.libraries.kind.videos");
    case "manual": return t("settings.libraries.kind.manual");
    default: return kind;
  }
}

function Bibliotecas() {
  const s = settings.value;
  const [roots, setRoots] = useState<LibraryRoot[]>([]);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    api.listLibraryRoots().then(setRoots).catch(() => {});
  }, []);

  const addRoot = async (kind: LibraryRoot["kind"]) => {
    const path = await api.pickFolder();
    if (!path) return;
    const label = path.split(/[\\/]/).filter(Boolean).pop() ?? path;
    const next = [...roots, { id: `user:${Date.now()}`, path, kind, label, forcedPlatformId: null, recursive: true }];
    try {
      setRoots(await api.saveLibraryRoots(next));
      // Installed games show up right away; music and ROMs keep waiting for a scan.
      if (kind === "games") void scanLibraries({ queueIfBusy: true });
      pushToast({ kind: "success", title: t("settings.libraries.folderAdded"), body: path });
    } catch (e) {
      fail(t("settings.libraries.saveFolderFailed"))(e);
    }
  };
  const removeRoot = (root: LibraryRoot) =>
    askConfirm({
      title: t("settings.libraries.removeFolderTitle"),
      body: root.path,
      confirmLabel: t("common.remove"),
      onConfirm: async () => setRoots(await api.saveLibraryRoots(roots.filter((r) => r.id !== root.id))),
    });

  // X on a folder removes it.
  useScreenActions((a) => {
    if (a !== "options") return false;
    const root = roots.find((r) => focusedId.value === `lib:root:${r.id}`);
    if (!root || root.id.startsWith("auto:")) return false;
    removeRoot(root);
    return true;
  });

  const refreshEmus = async () => {
    setBusy(true);
    try {
      emulators.value = await api.detectEmulators();
    } finally {
      setBusy(false);
    }
  };
  const addManual = async () => {
    const path = await api.pickFile([{ name: t("settings.libraries.programOrRomFilter"), extensions: ["exe", "lnk", "url", "bat", "iso", "chd", "zip", "7z", "nsp", "xci", "rvz", "cue"] }]);
    if (!path) return;
    const title = await askText({ title: t("playerHub.gameNamePlaceholder"), initial: path.split(/[\\/]/).pop()?.replace(/\.[^.]+$/, "") ?? "" });
    if (title === null) return;
    try {
      await api.addManualGame(path, title || undefined);
      pushToast({ kind: "success", title: t("settings.libraries.gameAdded"), body: title });
      await scanLibraries();
    } catch (e) {
      fail(t("settings.libraries.addFailed"))(e);
    }
  };

  return (
    <>
      <FormSection title={t("nav.games")}>
        <ActionRow id="lib:scan" icon={RefreshCw} label={t("settings.libraries.scanNow")} hint={t("downloads.searchBtn")} onConfirm={() => void scanLibraries()} />
        <ActionRow id="lib:manual" icon={FolderPlus} label={t("settings.libraries.addManual")} desc={t("settings.libraries.addManualDesc")} onConfirm={() => void addManual()} />
        <ActionRow
          id="lib:playnite"
          icon={Download}
          label={t("settings.libraries.importPlaynite")}
          onConfirm={() => {
            api
              .importPlaynite()
              .then((r) =>
                pushToast(
                  r.totalGames > 0
                    ? { kind: "success", title: t("settings.libraries.playniteImported"), body: t("common.gamesCount", { count: r.totalGames }) }
                    : { kind: "info", title: t("settings.libraries.nothingToImport"), body: t("settings.libraries.playniteEmpty") },
                ),
              )
              .catch(fail(t("settings.libraries.playniteFailed")));
          }}
        />
        <ToggleRow id="lib:scrape" label={t("settings.libraries.autoScrape")} value={s.autoScrapeAfterScan} onChange={(v) => set({ autoScrapeAfterScan: v })} />
        <ToggleRow id="lib:hidden" label={t("settings.libraries.showHidden")} value={s.showHiddenGames} onChange={(v) => set({ showHiddenGames: v })} />
        <ToggleRow id="lib:tools" label={t("settings.libraries.showSteamTools")} desc={t("settings.libraries.showSteamToolsDesc")} value={s.showSteamTools} onChange={(v) => set({ showSteamTools: v })} />
      </FormSection>
      <FormSection
        title={t("settings.libraries.capturesSection")}
        desc={t("settings.libraries.capturesDesc")}
      >
        <ActionRow
          id="lib:captures"
          icon={ImageIcon}
          label={t("settings.libraries.capturesFolder")}
          desc={s.screenshotsFolder || t("settings.libraries.capturesDefault")}
          hint={t("common.choose")}
          onConfirm={async () => {
            const path = await api.pickFolder();
            if (!path) return;
            set({ screenshotsFolder: path });
            pushToast({ kind: "success", title: t("settings.libraries.capturesFolder"), body: path });
          }}
        />
        {s.screenshotsFolder && (
          <ActionRow id="lib:captures-reset" icon={RefreshCw} label={t("settings.libraries.capturesReset")} onConfirm={() => set({ screenshotsFolder: "" })} />
        )}
      </FormSection>
      <FormSection title={t("settings.libraries.foldersSection")} desc={t("settings.libraries.foldersDesc")}>
        {roots.filter((r) => r.kind !== "photos" && r.kind !== "videos").map((r) => (
          <ActionRow
            key={r.id}
            id={`lib:root:${r.id}`}
            icon={r.kind === "music" ? Music : r.kind === "roms" || r.kind === "games" ? Gamepad2 : ImageIcon}
            label={r.label}
            desc={`${rootKindLabel(r.kind)} · ${r.path}${r.id.startsWith("auto:") ? t("settings.libraries.autoFound") : ""}`}
            hint={t("common.details")}
            onConfirm={() => pushToast({ kind: "info", title: r.label, body: r.path })}
          />
        ))}
        <ActionRow id="lib:add-games" icon={FolderPlus} label={t("settings.libraries.addGamesFolder")} desc={t("settings.libraries.addGamesFolderDesc")} onConfirm={() => void addRoot("games")} />
        <ActionRow id="lib:add-roms" icon={FolderPlus} label={t("settings.libraries.addRomsFolder")} onConfirm={() => void addRoot("roms")} />
        <ActionRow id="lib:add-music" icon={FolderPlus} label={t("settings.libraries.addMusicFolder")} onConfirm={() => void addRoot("music")} />
      </FormSection>
      <FormSection title={t("settings.libraries.emulatorsSection")}>
        {emulators.value.filter((e: EmulatorProfile) => e.installed).length === 0 && <p class="t-caption">{t("settings.libraries.noEmulators")}</p>}
        {emulators.value
          .filter((e) => e.installed)
          .map((e) => (
            <ActionRow key={e.id} id={`lib:emu:${e.id}`} icon={Gamepad2} label={e.name} desc={e.platforms.join(", ")} hint={t("settings.libraries.pathHint")} onConfirm={() => pushToast({ kind: "info", title: e.name, body: e.executablePath })} />
          ))}
        <ActionRow id="lib:emus" icon={RefreshCw} label={busy ? t("editMedia.searching") : t("settings.libraries.rescanEmulators")} disabled={busy} onConfirm={() => void refreshEmus()} />
      </FormSection>
    </>
  );
}

// ---------------------------------------------------------------------------
// Contas
// ---------------------------------------------------------------------------
function SecretRow(p: { id: string; label: string; desc?: string; secretKey: string; keys: string[]; onSaved: (keys: string[]) => void }) {
  const has = p.keys.includes(p.secretKey);
  return (
    <TextRow
      id={p.id}
      icon={KeyRound}
      label={p.label}
      desc={p.desc}
      value={has ? t("common.saved") : ""}
      secret
      placeholder={t("common.notProvided")}
      onChange={(v) => {
        api
          .setSecret(p.secretKey, v.trim())
          .then((keys) => {
            p.onSaved(keys);
            pushToast({ kind: "success", title: v.trim() ? t("settings.accounts.secretSaved", { label: p.label }) : t("settings.accounts.secretDeleted", { label: p.label }) });
            if (
              v.trim() &&
              ["steamgriddb_key", "igdb_client_id", "igdb_client_secret"].includes(p.secretKey) &&
              api.isTauriRuntime() &&
              games.value.length > 0
            ) {
              void fillMissingArt(true);
            }
          })
          .catch(fail(t("common.couldNotSave")));
      }}
    />
  );
}

function GoogleDriveSection({ keys, onSaved }: { keys: string[]; onSaved: (keys: string[]) => void }) {
  const [status, setStatus] = useState<DriveStatus | null>(null);
  const [waiting, setWaiting] = useState(false);
  const [showAdvanced, setShowAdvanced] = useState(false);
  useEffect(() => {
    let alive = true;
    api.driveStatus().then((st) => alive && setStatus(st)).catch(() => {});
    return () => {
      alive = false;
    };
  }, [keys]);
  useEffect(() => {
    // Leaving the screen gives up on a sign-in that was not finished.
    return () => void api.cancelDrive().catch(() => {});
  }, []);
  const connect = async () => {
    setWaiting(true);
    try {
      setStatus(await api.connectDrive());
      pushToast({ kind: "success", title: t("settings.accounts.driveConnectedTitle"), body: t("settings.accounts.driveConnectedBody") });
    } catch {
      // The reason is already on screen.
    } finally {
      setWaiting(false);
    }
  };
  const hasPersonal = Boolean(status?.hasPersonalClient || (keys.includes("google_drive_client_id") && keys.includes("google_drive_client_secret")));
  const oneClickReady = Boolean(status?.brokerAvailable && !hasPersonal);
  const needsPersonal = status !== null && !status.hasClient && !status.connected;
  const desc = oneClickReady
    ? t("settings.accounts.driveDescOneClick")
    : hasPersonal
      ? t("settings.accounts.driveDescPersonal")
      : t("settings.accounts.driveDescFallback");
  return (
    <FormSection title={t("settings.accounts.driveSection")} desc={desc}>
      {status?.connected ? (
        <ActionRow
          id="ac:gd:off"
          icon={CloudUpload}
          label={t("settings.accounts.connected")}
          value={status.account ?? ""}
          hint={t("settings.accounts.disconnect")}
          onConfirm={() =>
            askConfirm({
              title: t("settings.accounts.disconnectDriveTitle"),
              body: t("settings.accounts.disconnectDriveBody"),
              confirmLabel: t("settings.accounts.disconnect"),
              onConfirm: () => void api.disconnectDrive().then(setStatus).catch(() => {}),
            })
          }
        />
      ) : waiting ? (
        <ActionRow id="ac:gd:wait" icon={CloudUpload} label={t("settings.accounts.waitingBrowser")} hint={t("common.cancel")} onConfirm={() => void api.cancelDrive()} />
      ) : (
        <ActionRow
          id="ac:gd:on"
          icon={CloudUpload}
          label={oneClickReady ? t("settings.accounts.signInGoogle") : t("settings.accounts.connectDrive")}
          desc={
            oneClickReady
              ? t("settings.accounts.driveOneClickDesc")
              : needsPersonal
                ? t("settings.accounts.driveNeedsPersonalDesc")
                : t("settings.accounts.driveBrowserDesc")
          }
          disabled={!status?.hasClient}
          onConfirm={() => void connect()}
        />
      )}
      <ActionRow
        id="ac:gd:adv"
        icon={KeyRound}
        label={t("settings.accounts.personalKey")}
        value={hasPersonal ? t("settings.accounts.configured") : showAdvanced ? t("settings.accounts.hide") : t("settings.accounts.optional")}
        onConfirm={() => setShowAdvanced((v) => !v)}
      />
      {(showAdvanced || (needsPersonal && !status?.connected)) && (
        <>
          <ActionRow id="ac:gd:help" icon={HelpCircle} label={t("settings.accounts.howToGoogleKey")} hint={t("common.viewGuide")} onConfirm={showGoogleDriveGuide} />
          <SecretRow id="ac:gd:id" label={t("settings.accounts.googleClientId")} secretKey="google_drive_client_id" keys={keys} onSaved={onSaved} />
          <SecretRow id="ac:gd:secret" label={t("settings.accounts.googleClientSecret")} secretKey="google_drive_client_secret" keys={keys} onSaved={onSaved} />
        </>
      )}
    </FormSection>
  );
}

function Contas() {
  const s = settings.value;
  const [keys, setKeys] = useState<string[]>([]);
  const [busy, setBusy] = useState(false);
  const [fvInstalled, setFvInstalled] = useState(false);
  useEffect(() => {
    api.listSecretKeys().then(setKeys).catch(() => {});
    api.detectFriendoVoiceApp().then(setFvInstalled).catch(() => {});
  }, []);
  const connected = profile.value.connectedFriendoVoice;

  const connectFromApp = async () => {
    setBusy(true);
    try {
      const st = await api.friendoConnectFromApp();
      profile.value = st.profile;
      friends.value = st.friends;
      voiceCall.value = st.voiceCall;
      pushToast({ kind: "social", title: t("settings.accounts.connectedVoice"), body: st.profile.displayName });
    } catch (e) {
      fail(t("settings.accounts.importAppFailed"))(e);
    } finally {
      setBusy(false);
    }
  };

  const login = async () => {
    if (!s.friendoVoiceEmail) {
      pushToast({ kind: "info", title: t("settings.accounts.enterEmailFirst") });
      return;
    }
    const password = await askText({ title: t("settings.accounts.voicePasswordTitle"), secret: true, submitLabel: t("common.enter") });
    if (!password) return;
    setBusy(true);
    try {
      const st = await api.friendoLogin("", s.friendoVoiceEmail, password);
      profile.value = st.profile;
      friends.value = st.friends;
      voiceCall.value = st.voiceCall;
      pushToast({ kind: "social", title: t("settings.accounts.connectedVoice"), body: st.profile.displayName });
    } catch (e) {
      fail(t("settings.accounts.loginFailed"))(e);
    } finally {
      setBusy(false);
    }
  };
  const logout = () =>
    askConfirm({
      title: t("settings.accounts.logoutVoiceTitle"),
      confirmLabel: t("social.leave"),
      onConfirm: async () => {
        const st = await api.friendoLogout();
        profile.value = st.profile;
        friends.value = st.friends;
        voiceCall.value = st.voiceCall;
      },
    });

  return (
    <>
      <FormSection title={t("nav.profile")}>
        <TextRow id="ac:name" icon={UserRound} label={t("organizer.name")} value={s.profileDisplayName} onChange={(v) => set({ profileDisplayName: v.trim() })} />
        <TextRow id="ac:status" label={t("social.customStatus")} value={s.profileCustomStatus} placeholder={t("settings.accounts.noCustomStatus")} onChange={(v) => set({ profileCustomStatus: v })} />
      </FormSection>
      <FormSection title={t("nav.voice")} desc={connected ? t("settings.accounts.connectedAs", { name: profile.value.displayName }) : t("settings.accounts.voiceDesc")}>
        {connected ? (
          <ActionRow id="ac:fv:logout" icon={LogOut} label={t("settings.accounts.signOut")} danger onConfirm={logout} />
        ) : (
          <>
            <ActionRow id="ac:fv:invite" icon={AtSign} label={t("voiceGate.ask", { handle: INVITE_HANDLE })} desc={t("voiceGate.short")} onConfirm={askInvite} />
            <ActionRow
              id="ac:fv:app"
              icon={Link2}
              label={busy ? t("settings.accounts.connecting") : t("settings.accounts.connectFromApp")}
              desc={fvInstalled ? t("settings.accounts.appDetectedDesc") : t("settings.accounts.appFallbackDesc")}
              disabled={busy}
              onConfirm={() => void connectFromApp()}
            />
            <TextRow id="ac:fv:email" label={t("settings.accounts.email")} value={s.friendoVoiceEmail} onChange={(v) => set({ friendoVoiceEmail: v.trim() })} />
            <ActionRow id="ac:fv:login" icon={LogIn} label={busy ? t("settings.accounts.signingIn") : t("settings.accounts.signInEmailPassword")} disabled={busy} hint={t("common.enter")} onConfirm={() => void login()} />
          </>
        )}
        {connected && <ActionRow id="ac:player" icon={UserRound} label={t("settings.accounts.trophiesAndAccounts")} onConfirm={() => pushScreen("achievements")} />}
        <ToggleRow id="ac:discord" label={t("settings.accounts.discordRpc")} value={s.discordRpcEnabled} onChange={(v) => set({ discordRpcEnabled: v })} />
      </FormSection>
      <FormSection title="RetroAchievements" desc={t("settings.accounts.raDesc")}>
        <ToggleRow id="ac:ra" label={t("settings.accounts.useRa")} value={s.raEnabled} onChange={(v) => set({ raEnabled: v })} />
        <TextRow id="ac:ra:user" label={t("settings.accounts.username")} value={s.raUsername} onChange={(v) => set({ raUsername: v.trim() })} />
        <SecretRow id="ac:ra:key" label={t("settings.accounts.webApiKey")} desc={t("settings.accounts.raKeyDesc")} secretKey="ra_api_key" keys={keys} onSaved={setKeys} />
        <ToggleRow id="ac:ra:hc" label={t("settings.accounts.hardcoreOnly")} value={s.raHardcoreOnly} onChange={(v) => set({ raHardcoreOnly: v })} />
      </FormSection>
      <GoogleDriveSection keys={keys} onSaved={setKeys} />
      <FormSection title={t("settings.accounts.steamDirectSection")} desc={t("settings.accounts.steamDirectDesc")}>
        <SecretRow id="ac:steam:key" label={t("settings.accounts.webApiKey")} secretKey="steam_api_key" keys={keys} onSaved={setKeys} />
        <SecretRow id="ac:steam:id" label="SteamID64" secretKey="steam_id64" keys={keys} onSaved={setKeys} />
      </FormSection>
      <FormSection
        title={t("settings.accounts.metadataSection")}
        desc={t("settings.accounts.metadataDesc")}
      >
        <ToggleRow
          id="ac:proxy"
          label={t("settings.accounts.sharedProxy")}
          desc={t("settings.accounts.sharedProxyDesc")}
          value={s.sharedMetadataProxyEnabled}
          onChange={(v) => {
            void updateSettingsPatch({ sharedMetadataProxyEnabled: v })
              .then((saved) => {
                if (v && saved.sharedMetadataProxyEnabled && api.isTauriRuntime() && games.value.length > 0) {
                  void fillMissingArt(true);
                }
              })
              .catch(() => {});
          }}
        />
        <SecretRow id="ac:sgdb" label={t("settings.accounts.sgdbOptional")} secretKey="steamgriddb_key" keys={keys} onSaved={setKeys} />
        <ActionRow id="ac:sgdb:help" icon={HelpCircle} label={t("settings.accounts.howToSgdb")} hint={t("common.viewGuide")} onConfirm={showSteamGridDbGuide} />
        <SecretRow id="ac:igdb:id" label={t("settings.accounts.igdbIdOptional")} secretKey="igdb_client_id" keys={keys} onSaved={setKeys} />
        <SecretRow id="ac:igdb:secret" label={t("settings.accounts.igdbSecretOptional")} secretKey="igdb_client_secret" keys={keys} onSaved={setKeys} />
        <ActionRow id="ac:igdb:help" icon={HelpCircle} label={t("settings.accounts.howToIgdb")} hint={t("common.viewGuide")} onConfirm={showIgdbGuide} />
      </FormSection>
    </>
  );
}

// ---------------------------------------------------------------------------
// Notificações
// ---------------------------------------------------------------------------
function Notificacoes() {
  const s = settings.value;
  return (
    <FormSection title={t("settings.notifications.title")}>
      <ToggleRow id="nt:on" label={t("settings.notifications.enable")} value={s.notificationsEnabled} onChange={(v) => set({ notificationsEnabled: v })} />
      <ToggleRow id="nt:sound" label={t("settings.notifications.sound")} value={s.notificationSoundEnabled} onChange={(v) => set({ notificationSoundEnabled: v })} />
      <ToggleRow id="nt:dnd" label={t("settings.notifications.dnd")} desc={t("settings.notifications.dndDesc")} value={s.doNotDisturb} onChange={(v) => set({ doNotDisturb: v })} />
      <ToggleRow id="nt:online" label={t("settings.notifications.friendOnline")} value={s.friendOnlineNotifications} onChange={(v) => set({ friendOnlineNotifications: v })} />
      <ToggleRow id="nt:playing" label={t("settings.notifications.friendPlaying")} value={s.friendPlayingNotifications} onChange={(v) => set({ friendPlayingNotifications: v })} />
      <ToggleRow id="nt:ach" label={t("settings.notifications.achievement")} value={s.raUnlockNotifications} onChange={(v) => set({ raUnlockNotifications: v })} />
      <ActionRow
        id="nt:test"
        icon={Bell}
        label={t("settings.notifications.sendTest")}
        hint={t("settings.notifications.testHint")}
        onConfirm={() => {
          api.triggerTestNotification().catch(fail(t("settings.notifications.testFailed")));
        }}
      />
    </FormSection>
  );
}

// ---------------------------------------------------------------------------
// Sistema
// ---------------------------------------------------------------------------
function Sistema() {
  const s = settings.value;
  const upd = appUpdateState.value;
  const [mgPreview, setMgPreview] = useState<ModoGamerPreview | null>(null);
  const [mgPreviewLoading, setMgPreviewLoading] = useState(true);
  const [mgPreviewError, setMgPreviewError] = useState<string | null>(null);
  const [mgBusy, setMgBusy] = useState(false);
  const previewSeqRef = useRef(0);
  const aliveRef = useRef(true);
  const localExclusionsDirtyRef = useRef(false);

  const reconcilePreviewWithLocalSelections = (raw: ModoGamerPreview): ModoGamerPreview => {
    if (!localExclusionsDirtyRef.current) return raw;
    const excludedSet = new Set(
      (settings.peek().modoGamerExcludedProcesses ?? []).map((p) => p.toLowerCase()),
    );
    const candidates = raw.candidates.map((c) =>
      c.protected ? c : { ...c, selected: !excludedSet.has(c.name.toLowerCase()) },
    );
    const runningSelected = candidates.filter((c) => c.running && c.selected && !c.protected);
    return {
      ...raw,
      candidates,
      runningSelectedCount: runningSelected.length,
      estimatedRamMb: runningSelected.reduce((sum, c) => sum + c.ramMb, 0),
    };
  };

  type ModoGamerPreviewResult =
    | { status: "ok"; preview: ModoGamerPreview }
    | { status: "stale" }
    | { status: "error" };

  const loadModoGamerPreview = async (): Promise<ModoGamerPreviewResult> => {
    const reqId = ++previewSeqRef.current;
    if (aliveRef.current) {
      setMgPreviewLoading(true);
      setMgPreviewError(null);
    }
    try {
      const raw = await api.previewModoGamer();
      if (!aliveRef.current || reqId !== previewSeqRef.current) {
        return { status: "stale" };
      }
      const next = reconcilePreviewWithLocalSelections(raw);
      setMgPreview(next);
      setMgPreviewLoading(false);
      setMgPreviewError(null);
      return { status: "ok", preview: next };
    } catch (err) {
      if (!aliveRef.current || reqId !== previewSeqRef.current) {
        return { status: "stale" };
      }
      const msg = localizeError(err);
      setMgPreviewLoading(false);
      setMgPreviewError(msg);
      return { status: "error" };
    }
  };

  const refreshModoGamerPreview = () => {
    void loadModoGamerPreview();
  };

  useEffect(() => {
    aliveRef.current = true;
    void loadModoGamerPreview();
    api.getModoGamerStatus().then((st) => aliveRef.current && (modoGamer.value = st)).catch(() => {});
    return () => {
      aliveRef.current = false;
      previewSeqRef.current += 1;
    };
  }, []);

  const updateModoGamerFlag = (patch: Partial<Pick<ShellSettings, "modoGamerAutoBoost" | "modoGamerWslShutdown">>) => {
    set(patch);
    // Invalidate any in-flight preview captured before the WSL/auto-boost toggle changed.
    previewSeqRef.current += 1;
    const nextAuto = patch.modoGamerAutoBoost ?? settings.peek().modoGamerAutoBoost;
    const nextWsl = patch.modoGamerWslShutdown ?? settings.peek().modoGamerWslShutdown;
    const excluded = settings.peek().modoGamerExcludedProcesses ?? [];
    void api
      .configureModoGamer(nextAuto, nextWsl, excluded)
      .then((st) => {
        modoGamer.value = st;
        refreshModoGamerPreview();
      })
      .catch(fail(t("settings.system.modoGamerFailed")));
  };

  const toggleCandidate = (name: string, include: boolean) => {
    localExclusionsDirtyRef.current = true;
    const current = settings.peek().modoGamerExcludedProcesses ?? [];
    const lower = name.toLowerCase();
    const nextExcluded = include
      ? current.filter((p) => p.toLowerCase() !== lower)
      : [...current.filter((p) => p.toLowerCase() !== lower), name];
    set({ modoGamerExcludedProcesses: nextExcluded });
    // Invalidate any in-flight preview response from before this toggle.
    previewSeqRef.current += 1;
    setMgPreview((prev) => {
      if (!prev) return prev;
      const candidates = prev.candidates.map((c) =>
        c.name.toLowerCase() === lower && !c.protected ? { ...c, selected: include } : c,
      );
      const runningSelected = candidates.filter((c) => c.running && c.selected && !c.protected);
      return {
        ...prev,
        candidates,
        runningSelectedCount: runningSelected.length,
        estimatedRamMb: runningSelected.reduce((sum, c) => sum + c.ramMb, 0),
      };
    });
    void api
      .configureModoGamer(settings.peek().modoGamerAutoBoost, settings.peek().modoGamerWslShutdown, nextExcluded)
      .then((st) => {
        modoGamer.value = st;
        refreshModoGamerPreview();
      })
      .catch(fail(t("settings.system.modoGamerFailed")));
  };

  const confirmActivateModoGamer = async () => {
    setMgBusy(true);
    let result: ModoGamerPreviewResult;
    try {
      result = await loadModoGamerPreview();
    } finally {
      if (aliveRef.current) setMgBusy(false);
    }
    if (result.status === "stale") {
      // Superseded by a newer setting change or screen unmount — abort silently.
      return;
    }
    if (result.status === "error") {
      pushToast({ kind: "error", title: t("settings.system.modoGamerFailed"), body: t("settings.system.modoGamerCheckError") });
      return;
    }
    const currentPreview = result.preview;
    const candidates = currentPreview.candidates;
    const selectedCandidates = candidates.filter((c) => c.selected && !c.protected);
    const runningSelected = selectedCandidates.filter((c) => c.running);
    const wslOn = currentPreview.wslShutdownEnabled ?? settings.peek().modoGamerWslShutdown;
    const lines: string[] = [];
    if (runningSelected.length > 0) {
      lines.push(
        t("settings.system.modoGamerConfirmRunning", { count: runningSelected.length, ram: currentPreview.estimatedRamMb }),
        ...runningSelected.map((c) => `• ${c.name} (${c.ramMb} MB)`),
      );
    } else {
      lines.push(t("settings.system.modoGamerConfirmNoneRunning"));
    }
    if (wslOn) {
      lines.push(t("settings.system.modoGamerConfirmWsl"));
    }
    lines.push(t("settings.system.modoGamerConfirmFooter"));
    const selectedNames = selectedCandidates.map((c) => c.name);
    askConfirm({
      title: t("settings.system.modoGamerConfirmTitle"),
      body: lines.join("\n"),
      confirmLabel: t("settings.system.modoGamerConfirmBtn"),
      onConfirm: async () => {
        setMgBusy(true);
        try {
          const st = await api.activateModoGamerWithSelection(selectedNames);
          modoGamer.value = st;
          refreshModoGamerPreview();
          pushToast({
            kind: "success",
            title: t("settings.system.modoGamerActiveTitle"),
            body: st.suspendedProcesses.length
              ? t("settings.system.modoGamerActiveBody", { count: st.suspendedProcesses.length, ram: st.freedRamMb })
              : t("settings.system.modoGamerActiveNone"),
          });
        } catch (e) {
          fail(t("settings.system.modoGamerFailed"))(e);
        } finally {
          setMgBusy(false);
        }
      },
    });
  };

  const deactivateModoGamer = () => {
    setMgBusy(true);
    void api
      .toggleModoGamerBoost(false)
      .then((m) => {
        modoGamer.value = m;
        refreshModoGamerPreview();
        pushToast({ kind: "success", title: t("settings.system.modoGamerOffTitle"), body: t("settings.system.modoGamerOffBody") });
      })
      .catch(fail(t("settings.system.modoGamerFailed")))
      .finally(() => setMgBusy(false));
  };

  const mg = modoGamer.value;
  const activePausedDesc = mg.suspendedProcesses.length > 0
    ? t("settings.system.modoGamerPausedSummary", { count: mg.suspendedProcesses.length, list: mg.suspendedProcesses.join(", ") })
    : t("settings.system.modoGamerActiveIdle");
  const idleBoostDesc = mgPreview
    ? mgPreview.runningSelectedCount > 0
      ? t("settings.system.modoGamerIdleSelected", { count: mgPreview.runningSelectedCount, ram: mgPreview.estimatedRamMb })
      : t("settings.system.modoGamerIdleNone")
    : t("settings.system.modoGamerIdleFallback");

  const checkUpdates = async () => {
    const r = await checkForAppUpdate();
    if (r.status === "available" && r.latestVersion) {
      pushToast({
        kind: "info",
        title: t("settings.system.versionAvailable", { version: r.latestVersion }),
        body: r.canAutoInstall ? t("settings.system.pressAgainInstall") : t("settings.system.pressAgainGithub"),
      });
    } else if (r.status === "up-to-date") {
      pushToast({ kind: "success", title: t("settings.system.upToDate"), body: `v${r.currentVersion}` });
    } else if (r.status === "error") {
      fail(t("settings.system.checkFailed"))(r.error ?? t("common.unknownError"));
    }
  };
  const runInstall = async () => {
    const ok = await installAppUpdate();
    if (!ok && appUpdateState.value.error) {
      fail(t("settings.system.updateFailed"))(appUpdateState.value.error);
    }
  };
  const updateLabel =
    upd.status === "checking"
      ? t("settings.system.checkingUpdates")
      : upd.status === "downloading"
        ? upd.progressPercent !== null
          ? t("settings.system.downloadingPct", { pct: upd.progressPercent })
          : t("settings.system.downloading")
        : upd.status === "available" && upd.latestVersion
          ? upd.canAutoInstall
            ? t("settings.system.installUpdate", { version: upd.latestVersion })
            : t("settings.system.downloadVersion", { version: upd.latestVersion })
          : t("settings.system.checkUpdates");
  const updateDesc =
    upd.status === "available"
      ? upd.canAutoInstall
        ? t("settings.system.autoInstallDesc")
        : t("settings.system.githubReleaseDesc")
      : t("settings.system.checkUpdatesDesc");
  const updateValue =
    upd.status === "available" && upd.latestVersion
      ? `v${upd.currentVersion} → v${upd.latestVersion}`
      : `v${upd.currentVersion}`;
  const backup = async () => {
    const out = await api.pickSaveFile(`friendo-launcher-backup-${new Date().toISOString().slice(0, 10)}.zip`, [{ name: t("settings.system.backupFilter"), extensions: ["zip"] }]);
    if (!out) return;
    try {
      const r = await api.exportBackupZip(out);
      pushToast({ kind: "success", title: t("settings.system.backupSaved"), body: `${r.path} · ${formatNumber(r.sizeBytes / 1e6, { maximumFractionDigits: 1 })} MB` });
    } catch (e) {
      fail(t("settings.system.backupFailed"))(e);
    }
  };
  const restore = async () => {
    const zip = await api.pickFile([{ name: t("settings.system.backupFilter"), extensions: ["zip"] }]);
    if (!zip) return;
    askConfirm({
      title: t("settings.system.restoreConfirmTitle"),
      body: t("settings.system.restoreConfirmBody"),
      confirmLabel: t("common.restore"),
      onConfirm: async () => {
        try {
          const r = await api.restoreBackupZip(zip);
          if (!r.restored) throw new Error(r.message);
          pushToast({ kind: "success", title: t("settings.system.backupRestored"), body: localizeBackendText(r.message) });
        } catch (e) {
          fail(t("settings.system.restoreFailed"))(e);
        }
      },
    });
  };
  return (
    <>
      <FormSection title={t("settings.system.languageSection")} desc={t("settings.system.languageDesc")}>
        <PickerRow
          id="sy:language"
          icon={Globe}
          label={t("settings.system.languageLabel")}
          value={s.language}
          options={languageOptions()}
          onChange={(v) => set({ language: v })}
        />
      </FormSection>
      <FormSection title={t("settings.system.modoGamerTitle")} desc={t("settings.system.modoGamerDesc")}>
        <p
          class="t-caption"
          style={{
            display: "flex",
            alignItems: "center",
            gap: "0.5rem",
            margin: "0 0 0.5rem",
            padding: "0.65rem 0.9rem",
            borderRadius: "var(--r-control, 0.75rem)",
            background: "var(--surface)",
            border: "1px solid var(--border)",
            color: "var(--text-dim)",
          }}
        >
          <ShieldCheck size={18} strokeWidth={2} style={{ flexShrink: 0 }} />
          <span>{t("settings.system.modoGamerProtectedBanner")}</span>
        </p>
        <ToggleRow id="sy:boost" icon={Zap} label={t("settings.system.modoGamerAuto")} value={s.modoGamerAutoBoost} onChange={(v) => updateModoGamerFlag({ modoGamerAutoBoost: v })} />
        <ToggleRow
          id="sy:wsl"
          label={t("settings.system.modoGamerWsl")}
          desc={t("settings.system.modoGamerWslDesc")}
          value={s.modoGamerWslShutdown}
          onChange={(v) => updateModoGamerFlag({ modoGamerWslShutdown: v })}
        />
        <ActionRow
          id="sy:boostnow"
          icon={Zap}
          label={mg.active ? t("settings.system.modoGamerDisableNow") : t("settings.system.modoGamerEnableNow")}
          desc={mg.active ? activePausedDesc : idleBoostDesc}
          value={mg.active ? t("settings.system.modoGamerFreeRam", { ram: mg.freedRamMb }) : mgPreview && mgPreview.runningSelectedCount > 0 ? `~${mgPreview.estimatedRamMb} MB` : undefined}
          hint={mg.active ? t("common.restore") : t("settings.system.modoGamerReviewEnable")}
          disabled={mgBusy}
          onConfirm={() => {
            if (mg.active) deactivateModoGamer();
            else void confirmActivateModoGamer();
          }}
        />
      </FormSection>
      <FormSection title={t("settings.system.modoGamerProcessesTitle")} desc={t("settings.system.modoGamerProcessesDesc")}>
        {mgPreview === null && mgPreviewLoading ? (
          <p class="t-caption" role="status">{t("settings.system.modoGamerLoading")}</p>
        ) : mgPreview === null && mgPreviewError ? (
          <ActionRow
            id="sy:mg:retry"
            icon={RefreshCw}
            label={t("settings.system.modoGamerLoadFailed")}
            desc={mgPreviewError}
            hint={t("overlay.stream.tryAgain")}
            onConfirm={refreshModoGamerPreview}
          />
        ) : mgPreview === null ? (
          <p class="t-caption">{t("settings.system.modoGamerNoProcesses")}</p>
        ) : (
          mgPreview.candidates.map((c) => {
            const safeId = `sy:mg:${c.name.toLowerCase().replace(/[^a-z0-9]+/g, "-")}`;
            const statusDesc = c.running
              ? c.instanceCount > 1
                ? t("settings.system.modoGamerRunningMany", { count: c.instanceCount, ram: c.ramMb })
                : t("settings.system.modoGamerRunningOne", { ram: c.ramMb })
              : t("settings.system.modoGamerClosed");
            return (
              <ToggleRow
                key={c.name}
                id={safeId}
                label={c.name}
                desc={c.protected ? t("settings.system.modoGamerProtected") : statusDesc}
                value={c.selected && !c.protected}
                disabled={c.protected || mgBusy}
                onChange={(v) => toggleCandidate(c.name, v)}
              />
            );
          })
        )}
      </FormSection>
      <FormSection title={t("settings.system.dataSection")}>
        <ActionRow id="sy:backup" icon={Archive} label={t("settings.system.createBackup")} desc={t("settings.system.createBackupDesc")} onConfirm={() => void backup()} />
        <ActionRow id="sy:restore" icon={HardDrive} label={t("settings.system.restoreBackup")} onConfirm={() => void restore()} />
      </FormSection>
      <FormSection title={t("settings.system.aboutSection")}>
        <ActionRow
          id="sy:update"
          icon={RefreshCw}
          label={updateLabel}
          desc={updateDesc}
          value={updateValue}
          hint={upd.status === "available" ? t("common.install") : t("common.check")}
          disabled={upd.status === "checking" || upd.status === "downloading"}
          onConfirm={() => {
            if (upd.status === "available") void runInstall();
            else void checkUpdates();
          }}
        />
        <ActionRow
          id="sy:onboarding"
          icon={RotateCcw}
          label={t("settings.system.redoOnboarding")}
          onConfirm={() => pushScreen("onboarding")}
        />
        <ActionRow id="sy:tour" icon={BookOpen} label={t("tour.again")} onConfirm={startTour} />
      </FormSection>
    </>
  );
}

function Dicas() {
  return (
    <div class="list">
      <ActionRow id="hint:tour" icon={BookOpen} label={t("tour.again")} onConfirm={startTour} />
      <ActionRow id="hint:keys" icon={Keyboard} label={t("shortcuts.title")} onConfirm={() => pushScreen("shortcuts", {}, { overlay: true })} />
      {HINTS.map((h) => (
        <ReadBlock key={h.id} id={`hint:${h.id}`} group="hints" title={h.title}>
          <p style={{ margin: "0.25rem 0 0" }}>{h.body}</p>
          {h.tip && <p class="t-caption">{h.tip}</p>}
        </ReadBlock>
      ))}
    </div>
  );
}

const CONTENT: Record<string, () => preact.JSX.Element> = {
  aparencia: Aparencia,
  tela: Tela,
  som: Som,
  controle: Controle,
  bibliotecas: Bibliotecas,
  contas: Contas,
  notificacoes: Notificacoes,
  sistema: Sistema,
  dicas: Dicas,
};

export function SettingsScreen({ entry }: ScreenProps) {
  const [section, setSection] = useState(String(entry.params.section ?? "aparencia"));
  useHints([]);
  const Content = CONTENT[section] ?? Aparencia;
  return (
    <SplitPage title={t("nav.settings")} nav={settingsSections()} active={section} onSelect={setSection}>
      <Content />
    </SplitPage>
  );
}
