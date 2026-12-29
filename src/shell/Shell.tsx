import { signal } from "@preact/signals";
import { useEffect, useLayoutEffect } from "preact/hooks";
import * as api from "../api/tauri";
import { localizeBackendText, localizeError, t } from "../i18n";
import { HdrInterface } from "../ui/HdrSurface";
import { GameThemePlayer } from "../audio/GameThemePlayer";
import { soundEngine } from "../audio/soundEngine";
import { isDirection } from "../nav/actions";
import { dispatchAction, useGlobalActions } from "../nav/dispatch";
import { ensureFocus, focusById, onFocusMoved, setFocusReduceMotion, setPointerModeProbe } from "../nav/focus";
import { inputSource, installInput, lastInputAt } from "../nav/input";
import { closeScreen, popScreen, pushScreen, resetToRoot, screenStack, topScreen } from "../nav/router";
import { isFullscreen, setFullscreen, syncFullscreenState, toggleFullscreen } from "../nav/window";
import {
  achievements,
  activeSession,
  announceTrophies,
  bootDone,
  completeSessionWithRecap,
  games,
  hydrateStoreFromBackend,
  markSessionLaunchFailed,
  notifications,
  musicPlaying,
  padBindings,
  pushNotification,
  resolveGameArtwork,
  loadWideArt,
  resolvedTheme,
  runLibraryScan,
  syncPlatformStats,
  fillMissingArt,
  fillPlayModes,
  sessionRecap,
  settings,
  updateSettingsPatch,
} from "../state/appStore";
import { applyTheme, legacyPresetFor } from "../theme/manifest";
import { applyThemePreset } from "../theme/presets";
import type { AchievementRecord, ActiveGameSession, DashNotification, SessionLaunchFailure, SessionRecap } from "../types";
import { Backdrop } from "../ui/Backdrop";
import { HintBar } from "../ui/HintBar";
import { Toasts } from "../ui/Toasts";
import { pushToast, type ToastKind } from "../ui/toast";
import { BootSplash } from "../views/BootSplash";
import { Organizer } from "../views/games/Organizer";
import { GameOptionsSheet } from "../views/games/GameOptionsSheet";
import { GamePickerSheet } from "../views/games/GamePickerSheet";
import { HomeScreen, homeSection } from "../views/games/HomeScreen";
import { StandbyScreen } from "../views/games/StandbyScreen";
import { AchievementsScreen } from "../views/games/Achievements";
import { ArtworkPickerScreen } from "../views/games/ArtworkPickerScreen";
import { EditMediaScreen } from "../views/games/EditMediaScreen";
import { GamePage } from "../views/games/GamePage";
import { ImageViewer } from "../views/games/ImageViewer";
import { RecapScreen } from "../views/games/RecapScreen";
import { SessionHistoryScreen } from "../views/games/SessionHistoryScreen";
import { SearchScreen } from "../views/games/SearchScreen";
import { KeyboardScreen } from "../views/system/KeyboardScreen";
import { OnboardingScreen } from "../views/system/OnboardingScreen";
import { SettingsScreen } from "../views/system/SettingsScreen";
import { ArticleSheet, GalleryScreen, MusicScreen, NewsScreen } from "../views/media/MediaScreens";
import "../media/musicService";
import { ChatScreen, FriendsScreen, GuildScreen, ProfileScreen, StreamScreen } from "../views/social/SocialScreens";
import { NetplayScreen } from "../views/social/NetplayScreen";
import { SketchScreen } from "../views/social/SketchScreen";
import { startSocialLive } from "../social/socialService";
import { checkForAppUpdate } from "../system/autoUpdater";
import { MenuSheet } from "../ui/MenuSheet";
import { ConfirmDialog, askConfirm } from "../views/system/ConfirmDialog";
import { IdleClock } from "../views/system/IdleClock";
import { PowerMenu } from "../views/system/PowerMenu";
import { PaletteScreen } from "../views/system/Palette";
import { ShortcutsScreen } from "../views/system/Shortcuts";
import { TourScreen } from "../views/system/Tour";
import { installShortcuts } from "./shortcuts";
import { Outlet, type ScreenRegistry } from "./Outlet";
import { stageGame } from "./stage";
import { startControllerBattery } from "../input/battery";
import { CatalogGameScreen } from "../views/downloads/CatalogScreens";
import { RecompScreen } from "../views/downloads/RecompViews";
import { startOfficialInstalls } from "../state/steam";
import { ExtractDialog } from "../views/downloads/ExtractDialog";
import { TorrentFilesScreen } from "../views/downloads/TorrentFilesScreen";
import { GameSavesScreen, startSaveBackupNotices } from "../views/games/GameSavesScreen";
import { startDownloads } from "../state/downloads";
import { DownloadFilesScreen, DownloadOptionsScreen, DownloadsScreen } from "../views/downloads/DownloadsScreen";

const SCREENS: ScreenRegistry = {
  home: HomeScreen,
  power: PowerMenu,
  confirm: ConfirmDialog,
  idle: IdleClock,
  standby: StandbyScreen,
  "game-options": GameOptionsSheet,
  "game-picker": GamePickerSheet,
  organizer: Organizer,
  game: GamePage,
  "edit-media": EditMediaScreen,
  "artwork-picker": ArtworkPickerScreen,
  achievements: AchievementsScreen,
  search: SearchScreen,
  viewer: ImageViewer,
  recap: RecapScreen,
  "session-history": SessionHistoryScreen,
  keyboard: KeyboardScreen,
  settings: SettingsScreen,
  onboarding: OnboardingScreen,
  music: MusicScreen,
  gallery: GalleryScreen,
  news: NewsScreen,
  article: ArticleSheet,
  menu: MenuSheet,
  friends: FriendsScreen,
  profile: ProfileScreen,
  guild: GuildScreen,
  chat: ChatScreen,
  sketch: SketchScreen,
  stream: StreamScreen,
  netplay: NetplayScreen,
  downloads: DownloadsScreen,
  "download-options": DownloadOptionsScreen,
  "download-files": DownloadFilesScreen,
  "torrent-files": TorrentFilesScreen,
  "game-saves": GameSavesScreen,
  extract: ExtractDialog,
  "catalog-game": CatalogGameScreen,
  recomp: RecompScreen,
  palette: PaletteScreen,
  shortcuts: ShortcutsScreen,
  tour: TourScreen,
};

const hydrated = signal(false);
/** The in-game overlay window is open: it owns the controller until it closes. */
const overlayOpen = signal(false);
/** True while the main window is hidden in the system tray or obscured. */
const windowHidden = signal(typeof document !== "undefined" ? document.hidden : false);
/** Incremented when a controller press skips the boot splash without leaking into Home. */
const bootSkipTick = signal(0);

function onBootDone(): void {
  bootDone.value = true;
}

const NOTIF_TOAST: Partial<Record<DashNotification["kind"], ToastKind>> = {
  achievement: "achievement",
  dm: "social",
  friend_online: "social",
  friend_playing: "social",
  netplay_invite: "social",
  chirper: "social",
};

/** The whole launcher: theme, background, router, hints, toasts and input. */
export function Shell() {
  const theme = resolvedTheme.value;
  const s = settings.value;

  // 1. Theme v2 on <html>: CSS variables, data-* switches, sounds, motion.
  useLayoutEffect(() => {
    applyTheme(theme, {
      safeAreaPercent: s.safeAreaPercent,
      reduceMotion: s.reduceMotion,
      layoutOverride: s.layoutOverride,
    });
    // Screens not migrated yet (Onda 1) still read the --fl-* variables.
    applyThemePreset(legacyPresetFor(theme), s.visualStyle, s.uiTextScale);
    delete document.documentElement.dataset.performance;
    if (hydrated.value) soundEngine.setSoundPack(theme.manifest.sounds);
    setFocusReduceMotion(s.reduceMotion);
  }, [hydrated.value, theme, s.safeAreaPercent, s.reduceMotion, s.layoutOverride, s.visualStyle, s.uiTextScale]);

  // 2. One input pipeline: Rust XInput handles Xbox/XInput pads even while main
  //    has focus (so input works before any click), W3C handles non-XInput pads
  //    while focused, and Guide is always global in Rust (see `src/nav/input.ts`).
  useEffect(() => {
    setPointerModeProbe(() => inputSource.value === "pointer");
    const offInput = installInput({
      isTauri: api.isTauriRuntime(),
      rustXInput: true,
      subscribeGamepad: (cb) => api.subscribeEvent("gamepad-event", cb),
      subscribeSuppressed: (cb) => api.subscribeEvent<boolean>("pad-suppressed", cb),
      swapConfirmBack: () => settings.value.swapConfirmBack,
      bindings: () => padBindings.value,
      onToggleFullscreen: () => {
        // Save what the window actually did, so the setting never drifts from the screen.
        void toggleFullscreen().then(() => updateSettingsPatch({ startFullscreen: isFullscreen.value }));
      },
      onAction: (action) => {
        if (!hydrated.value) return;
        if (!bootDone.value) {
          if (action !== "guide" && !isDirection(action)) {
            bootSkipTick.value += 1;
          }
          return;
        }
        // Gamepad events reach every window; while the overlay is up they are its.
        if (overlayOpen.value && action !== "guide") return;
        const oldKey = topScreen.value.key;
        dispatchAction(action);
        if (action === "confirm" && oldKey === topScreen.value.key && topScreen.value.id !== "viewer") soundEngine.playConfirm();
      },
    });
    const offShortcuts = installShortcuts();
    const offTick = onFocusMoved((_el, dir) => {
      if (dir) soundEngine.playTick(0);
    });
    const click = (ev: MouseEvent) => {
      if (!(ev.target as Element | null)?.closest?.("[data-focus-id]:not([data-disabled])")) return;
      const screen = topScreen.peek();
      if (screen.id !== "viewer") queueMicrotask(() => {
        if (screen.key === topScreen.peek().key) soundEngine.playConfirm();
      });
    };
    document.addEventListener("click", click, true);
    const offIpc = api.onIpcError((report) => {
      // Pre-flight launch failures already open the dedicated "Falha ao abrir" dialog in playGame.
      if (report.command === "launch_game") return;
      pushToast({ id: `ipc-${report.command}`, kind: "error", title: t("common.somethingWentWrong"), body: localizeError(report.message) });
    });
    return () => {
      offInput();
      offShortcuts();
      offTick();
      document.removeEventListener("click", click, true);
      offIpc();
    };
  }, []);

  useEffect(() => {
    let previous = screenStack.peek();
    return screenStack.subscribe((stack) => {
      if (stack.length > previous.length && stack.at(-1)?.overlay) soundEngine.playOpen();
      if (stack.length < previous.length) {
        if (previous.at(-1)?.overlay) soundEngine.playClose();
        else soundEngine.playBack();
      }
      previous = stack;
    });
  }, []);

  const playingMedia = musicPlaying.value || ["viewer", "stream", "idle"].includes(topScreen.value.id);
  // When boot animation is disabled, BootSplash unmounts right after hydration
  // without calling onComplete — mark boot done so input, focus and BGM activate.
  useEffect(() => {
    if (hydrated.value && !bootDone.value && !s.bootAnimationEnabled) {
      onBootDone();
    }
  }, [hydrated.value, bootDone.value, s.bootAnimationEnabled]);
  const ready = hydrated.value && bootDone.value;
  useEffect(() => {
    if (!ready || activeSession.peek()) return;
    if (windowHidden.value || playingMedia || s.bgmVolume <= .01) soundEngine.stopAmbientBgm();
    else soundEngine.startAmbientBgm();
  }, [ready, windowHidden.value, playingMedia, s.bgmVolume, theme.manifest.sounds, activeSession.value?.gameId]);

  // Grab real WebView2, DOM & spatial focus automatically as soon as the launcher finishes boot.
  useEffect(() => {
    if (!ready) return;
    if (api.isTauriRuntime()) void api.focusMainWindow(false);
    window.focus();
    const raf = window.requestAnimationFrame(() => ensureFocus());
    return () => window.cancelAnimationFrame(raf);
  }, [ready]);

  // 3. Load everything from the backend, then follow its events.
  useEffect(() => {
    const unsubs: Array<() => void> = [];
    let disposed = false;
    // `listen` resolves later: if the effect was already cleaned up, drop the listener at once.
    const keepUnsub = (u: () => void) => {
      if (disposed) u();
      else unsubs.push(u);
    };
    // Each boot step on its own: one failure must not skip the library refresh or the art fill.
    const step = async (name: string, run: () => unknown) => {
      try {
        await run();
      } catch (e) {
        console.error(`[boot] ${name}`, e);
      }
    };
    void (async () => {
      try {
        await hydrateStoreFromBackend();
      } finally {
        hydrated.value = true;
      }
      if (api.isTauriRuntime()) void api.focusMainWindow(true);
      soundEngine.setVolumes(settings.value.sfxVolume, settings.value.bgmVolume);
      await step("fullscreen", () => (settings.value.startFullscreen ? syncFullscreenState() : setFullscreen(false)));
      if (api.isTauriRuntime()) {
        await step("library", async () => {
          if (!games.value.length) await runLibraryScan();
          else if (await api.refreshLocalInstalls().catch(() => 0)) games.value = await api.listGames();
        });
        void step("platform stats", () => syncPlatformStats(true));
        // Art first (it may learn play modes on the way), then the modes still missing.
        void step("art", () => fillMissingArt()).finally(() => void step("play modes", () => fillPlayModes()));
      }
    })();

    void api
      .subscribeEvent<SessionRecap>("session-recap", (recap) => {
        completeSessionWithRecap(recap);
        void api.listGames().then((list) => (games.value = list));
        void api.listAllAchievements().then((list) => (achievements.value = list));
        void syncPlatformStats(true);
        void api.reportVoiceSession(recap).catch(() => false);
      })
      .then(keepUnsub);
    void api
      .subscribeEvent<ActiveGameSession | null>("standby-changed", (sess) => {
        activeSession.value = sess;
      })
      .then(keepUnsub);
    void api
      .subscribeEvent<SessionLaunchFailure>("session-launch-failed", (failure) => {
        const standby = screenStack.peek().find((e) => e.id === "standby");
        markSessionLaunchFailed(failure.gameId);
        if (standby) closeScreen(standby.key);
        if (!settings.peek().allowMusicDuringStandby) {
          soundEngine.resumeExactPosition();
        }
        soundEngine.playError();
        const reasonText = localizeBackendText(failure.reason);
        const details: string[] = [reasonText];
        if (failure.exitCode !== null && failure.exitCode !== undefined) {
          const code = failure.exitCode >>> 0;
          const hex = `0x${code.toString(16).toUpperCase().padStart(8, "0")}`;
          if (!reasonText.toUpperCase().includes(hex.toUpperCase())) {
            details.push(t("shell.exitCode", { hex, code }));
          }
        }
        if (failure.hint) {
          details.push(localizeBackendText(failure.hint));
        }
        const isEmulator = failure.provider === "emulator";
        askConfirm({
          title: t("shell.launchFailedTitle", { title: failure.gameTitle }),
          body: details.join("\n\n"),
          confirmLabel: isEmulator ? t("shell.checkEmulators") : t("common.gotIt"),
          onConfirm: () => {
            if (isEmulator) {
              pushScreen("settings", { section: "bibliotecas" });
            }
          },
        });
      })
      .then(keepUnsub);
    void api
      .subscribeEvent<DashNotification>("quick-toast", (n) => {
        if (document.hasFocus()) {
          pushToast({ id: n.id, kind: n.isError ? "error" : "info", title: localizeBackendText(n.title), body: localizeBackendText(n.body) || undefined });
        }
        const st = settings.peek();
        if (!document.hasFocus() && !overlayOpen.peek() && st.notificationSoundEnabled && !st.doNotDisturb) soundEngine.playNotify();
      })
      .then(keepUnsub);
    void api
      .subscribeEvent<DashNotification>("dash-notification", (n) => pushNotification({ ...n, title: localizeBackendText(n.title), body: localizeBackendText(n.body) }))
      .then(keepUnsub);
    // All native windows receive this event. Only this one plays the sound.
    void api
      .subscribeEvent<AchievementRecord>("achievement-unlocked", (a) => {
        announceTrophies([a]);
        pushToast({ id: `ach-${a.id}`, kind: "achievement", title: a.title, body: `${a.gameTitle}${a.points ? ` · ${t("common.pointsShort", { count: a.points })}` : ""}` });
      })
      .then(keepUnsub);
    void api.subscribeEvent<boolean>("overlay-toggled", (open) => (overlayOpen.value = open)).then(keepUnsub);
    void api.subscribeEvent<boolean>("main-window-hidden", () => {
      windowHidden.value = true;
      soundEngine.stopAmbientBgm();
    }).then(keepUnsub);
    void api.subscribeEvent<boolean>("main-window-restored", () => {
      windowHidden.value = false;
      window.focus();
      window.requestAnimationFrame(() => ensureFocus());
    }).then(keepUnsub);
    const onVisibility = () => {
      windowHidden.value = document.hidden;
    };
    const onWinFocus = () => {
      windowHidden.value = false;
      if (hydrated.value && bootDone.value) {
        window.requestAnimationFrame(() => ensureFocus());
      }
    };
    document.addEventListener("visibilitychange", onVisibility);
    window.addEventListener("focus", onWinFocus);
    unsubs.push(() => {
      document.removeEventListener("visibilitychange", onVisibility);
      window.removeEventListener("focus", onWinFocus);
    });
    void api.subscribeEvent<number>("library-art-updated", () => {
      void api.listGames().then((list) => (games.value = list)).catch(() => {});
    }).then(keepUnsub);
    // Friendo Voice live: messages, presence, voice rooms.
    unsubs.push(startSocialLive());
    unsubs.push(startControllerBattery());
    unsubs.push(startDownloads());
    unsubs.push(startOfficialInstalls());
    unsubs.push(startSaveBackupNotices());
    return () => {
      disposed = true;
      unsubs.forEach((u) => u());
    };
  }, []);

  // 4. Screens that follow app state: onboarding, standby, recap.
  useEffect(() => {
    if (hydrated.value && bootDone.value && !settings.value.onboardingComplete) {
      pushScreen("onboarding");
    }
  }, [hydrated.value, bootDone.value]);

  useEffect(() => {
    const open = screenStack.value.find((e) => e.id === "standby");
    if (activeSession.value && !open) pushScreen("standby");
    if (!activeSession.value && open) closeScreen(open.key);
  }, [activeSession.value]);

  useEffect(() => {
    if (sessionRecap.value) pushScreen("recap");
  }, [sessionRecap.value]);

  // 5. New notifications become toasts (the hydrated backlog does not).
  useEffect(() => {
    let seen = new Set<string>();
    return notifications.subscribe((list) => {
      if (!hydrated.value) {
        seen = new Set(list.map((n) => n.id));
        return;
      }
      if (seen.size > Math.max(list.length * 2, 256)) {
        seen = new Set(list.filter(n => seen.has(n.id)).map(n => n.id));
      }
      for (const n of list) {
        if (seen.has(n.id)) continue;
        seen.add(n.id);
        // Launch failures are already surfaced by playGame's modal; avoid a duplicate toast.
        if (n.id.startsWith("launch-err-")) continue;
        pushToast({ id: n.id, kind: NOTIF_TOAST[n.kind] ?? "info", title: n.title, body: n.body });
      }
    });
  }, []);

  // 6. Idle clock after N minutes without input (not while a game runs).
  useEffect(() => {
    const timer = window.setInterval(() => {
      const st = settings.value;
      if (!st.idleClockEnabled || activeSession.value || !bootDone.value) return;
      if (topScreen.value.id === "idle") return;
      if (Date.now() - lastInputAt.value > Math.max(1, st.idleClockMinutes) * 60_000) {
        pushScreen("idle", {}, { overlay: true });
      }
    }, 10_000);
    return () => window.clearInterval(timer);
  }, []);

  // 6b. Silent background update check via GitHub Releases once the launcher is ready.
  useEffect(() => {
    if (!ready || !api.isTauriRuntime()) return;
    const timer = window.setTimeout(() => {
      void checkForAppUpdate().then((res) => {
        if (res.status === "available" && res.latestVersion) {
          pushToast({
            id: `app-update-${res.latestVersion}`,
            kind: "info",
            title: t("shell.updateAvailableTitle", { version: res.latestVersion }),
            body: t("shell.updateAvailableBody"),
          });
        }
      });
    }, 4500);
    return () => window.clearTimeout(timer);
  }, [ready]);

  // 7. Shell-wide buttons.
  useGlobalActions((action) => {
    // Esc on the first screen (keyboard or mouse) opens the menu, as most PC apps do.
    if (action === "back" && screenStack.value.length <= 1 && inputSource.value !== "gamepad") {
      pushScreen("power", {}, { overlay: true });
      return true;
    }
    if (action === "start") {
      if (topScreen.value.id === "power") popScreen();
      else pushScreen("power", {}, { overlay: true });
      return true;
    }
    if (action === "guide") {
      // In game the Rust side opens the overlay window; in the launcher: Início.
      if (activeSession.value) return true;
      resetToRoot();
      homeSection.value = "inicio";
      window.requestAnimationFrame(() => focusById("dock:inicio", { silent: true }));
      return true;
    }
    if (action === "lt") {
      if (topScreen.value.id === "friends") popScreen();
      else pushScreen("friends");
      return true;
    }
    if (action === "rt") {
      if (topScreen.value.id === "profile") popScreen();
      else pushScreen("profile");
      return true;
    }
    if (action === "search") {
      pushScreen("search");
      return true;
    }
    return false;
  });

  const selected = stageGame.value;
  const screenId = topScreen.value.id;
  // What the user sees behind an overlay still counts as the open screen.
  const baseId = screenStack.value.filter((e) => !e.overlay).at(-1)?.id;
  const isMesa = theme.manifest.id === "mesa";
  const showGameHero =
    !isMesa &&
    ((screenId === "home" && (homeSection.value === "inicio" || homeSection.value === "biblioteca")) ||
      ["game", "game-options", "edit-media", "standby", "recap"].includes(screenId));
  const useWide = ready && (showGameHero || (isMesa && (screenId === "game" || (screenId === "home" && homeSection.value === "biblioteca")))) && !activeSession.value &&
    (theme.manifest.background.kind !== "wallpaper" || s.wallpaperMode !== "theme");
  useEffect(() => {
    if (!useWide || !selected || selected.provider === "windows_app") return;
    const timer = window.setTimeout(() => void loadWideArt(selected), 250);
    return () => window.clearTimeout(timer);
  }, [useWide, selected?.id, selected?.title, selected?.heroPath, selected?.bannerPath, selected?.boxArtPath]);

  const heroUrl = showGameHero && theme.manifest.background.heroArt ? (resolveGameArtwork(stageGame.value, "hero") ?? null) : null;
  const allowHomeClip =
    ready &&
    !isMesa &&
    screenId === "home" &&
    homeSection.value === "inicio" &&
    !activeSession.value &&
    !overlayOpen.value &&
    !windowHidden.value;

  const showBootSplash = !hydrated.value || (!bootDone.value && s.bootAnimationEnabled);

  return (
    <div class="tv">
      <HdrInterface
        enabled={hydrated.value && s.interfaceHdrEnabled && !activeSession.value && !windowHidden.value}
        lightMode={theme.palette.isLight}
        accentColor={theme.palette.accent}
        focusColor={theme.palette.focus}
      />
      {hydrated.value && (
        <>
          <GameThemePlayer enabled={ready && (showGameHero || (isMesa && screenId === "game")) && !playingMedia && !overlayOpen.value && !windowHidden.value} />
          <Backdrop
            theme={theme}
            heroUrl={heroUrl}
            clipGame={allowHomeClip ? selected : null}
            allowGameBackdrop={showGameHero}
            onHome={baseId === "home"}
            onStart={baseId === "home" && homeSection.value === "inicio"}
          />
          <Outlet screens={SCREENS} />
          <HintBar />
          <Toasts />
        </>
      )}
      {showBootSplash && (
        <BootSplash
          hydrated={hydrated.value}
          displayName={s.profileDisplayName}
          welcomeVoiceCueEnabled={s.welcomeVoiceCueEnabled}
          skipTick={bootSkipTick.value}
          first={hydrated.value && !s.onboardingComplete}
          reduceMotion={s.reduceMotion}
          onComplete={onBootDone}
        />
      )}
    </div>
  );
}
