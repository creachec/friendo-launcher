import { hdrStatus } from "../../ui/HdrSurface";
import { useEffect, useRef, useState } from "preact/hooks";
import {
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
import { languageOptions, t } from "../../i18n";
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
import { FACTORY_THEMES, themePicture, type ThemeManifest } from "../../theme/manifest";
import { ActionRow, FormSection, PickerRow, SliderRow, TextRow, ToggleRow } from "../../ui/form";
import { useHints } from "../../ui/hints";
import { askText } from "../../ui/keyboard";
import { SplitPage, type NavEntry } from "../../ui/Page";
import { pushToast } from "../../ui/toast";
import { scanLibraries } from "../games/gameActions";
import { ReadBlock } from "../games/GamePage";
import { askConfirm } from "./ConfirmDialog";
import { HINTS } from "./hints";

const SECTIONS: NavEntry[] = [
  { id: "aparencia", label: "Aparência", icon: Palette },
  { id: "tela", label: "Tela", icon: MonitorPlay },
  { id: "som", label: "Som", icon: Volume2 },
  { id: "controle", label: "Controle", icon: Gamepad2 },
  { id: "bibliotecas", label: "Bibliotecas", icon: LibraryBig },
  { id: "contas", label: "Contas", icon: UserRound },
  { id: "notificacoes", label: "Notificações", icon: Bell },
  { id: "sistema", label: "Sistema", icon: Wrench },
  { id: "dicas", label: "Dicas", icon: BookOpen },
];

const set = (patch: Partial<ShellSettings>) => {
  void updateSettingsPatch(patch);
};
const pct = (v: number) => `${Math.round(v * 100)}%`;

function fail(title: string) {
  return (e: unknown) => pushToast({ kind: "error", title, body: String(e) });
}

// ---------------------------------------------------------------------------
// Aparência
// ---------------------------------------------------------------------------
function ThemeCard(p: { theme: ThemeManifest; active: boolean }) {
  const t = p.theme;
  const pal = t.palettes.find((x) => x.id === t.defaultPalette) ?? t.palettes[0];
  const picture = themePicture(t);
  const { ref, props } = useFocusable<HTMLButtonElement>({
    id: `theme:${t.id}`,
    group: "themes",
    onConfirm: () => set({ themeId: t.id, themeVariant: "", layoutOverride: "" }),
  });
  return (
    <button ref={ref} {...props} type="button" class="theme-card" aria-pressed={p.active} data-hint-confirm={p.active ? "Em uso" : "Usar tema"}>
      <span class="theme-preview" data-preview={t.id} style={{ background: picture ? `url(${picture}) center / cover` : `linear-gradient(135deg, ${pal.artA}, ${pal.bg} 60%, ${pal.artB})` }}>
        {t.layout === "barra-cruzada" ? (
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
                borderRadius: t.shape.radiusTile,
                aspectRatio: t.tiles === "portrait" ? "2 / 3" : t.tiles === "landscape" ? "16 / 9" : "1",
              }}
            />
          ))}
        </span>
        )}
        {t.layout !== "barra-cruzada" && <span class="tp-dock" style={{ background: pal.surface, borderRadius: t.shape.radiusPill }} />}
      </span>
      <span class="theme-name" style={{ fontFamily: t.typography.display }}>
        {t.name}
      </span>
      <span class="t-caption">{t.description}</span>
    </button>
  );
}

function Aparencia() {
  const s = settings.value;
  const { manifest, palette } = resolvedTheme.value;
  const variants = [
    ...manifest.palettes.map((p) => ({ id: p.id, label: p.name })),
    ...customThemes.value.filter((c) => c.isLight === palette.isLight).map((c) => ({ id: c.id, label: `${c.name} (importado)` })),
  ];
  const importZip = async () => {
    const path = await api.pickFile([{ name: "Tema", extensions: ["zip"] }]);
    if (!path) return;
    try {
      const preset = await api.importThemeZip(path);
      customThemes.value = await api.listCustomThemes();
      set({ themeVariant: preset.id, themeId: preset.isLight ? "cristal" : "palco" });
      pushToast({ kind: "success", title: "Tema importado", body: preset.name });
    } catch (e) {
      fail("Não foi possível importar o tema")(e);
    }
  };
  return (
    <>
      <FormSection title="Tema" desc="O tema muda capas, fontes, sons, fundo e movimento.">
        <div class="theme-gallery">
          {FACTORY_THEMES.map((t) => (
            <ThemeCard key={t.id} theme={t} active={manifest.id === t.id} />
          ))}
        </div>
      </FormSection>
      <FormSection title="Detalhes">
        <PickerRow id="ap:variant" label="Cor" value={palette.id} options={variants} onChange={(v) => set({ themeId: manifest.id, themeVariant: v })} />
        <PickerRow
          id="ap:layout"
          label="Layout da tela inicial"
          value={(s.layoutOverride || "") as "" | "grade-dock" | "barra-cruzada" | "bolhas" | "capas" | "orbita" | "lumen" | "nuke"}
          options={[
            { id: "", label: "Do tema" },
            { id: "grade-dock", label: "Grade + Dock" },
            { id: "barra-cruzada", label: "Barra Cruzada" },
            { id: "bolhas", label: "Bolhas (Vita)" },
            { id: "capas", label: "Capas grandes" },
            { id: "orbita", label: "Órbita · Xbox Series" },
            { id: "lumen", label: "Lúmen · PS5" },
            { id: "nuke", label: "Nuke · Reator" },
          ]}
          onChange={(v) => set({ layoutOverride: v })}
        />
        {manifest.background.kind === "wallpaper" && (
          <PickerRow id="ap:wallpaper" label="Plano de fundo" value={s.wallpaperMode} options={[
            { id: "dynamic", label: "Alternar tema, favoritos e recentes" },
            { id: "focus", label: "Arte do jogo selecionado" },
            { id: "theme", label: "Somente o tema" },
          ]} onChange={(v) => set({ wallpaperMode: v })} />
        )}
        {(["streaks", "wallpaper", "wave", "nuke"].includes(manifest.background.kind) || (manifest.background.kind === "video" && !palette.video)) && (
          <ToggleRow id="ap:particles" label="Partículas no fundo" value={s.particlesEnabled} onChange={(v) => set({ particlesEnabled: v })} />
        )}
        <ToggleRow id="ap:motion" label="Movimento reduzido" desc="Menos animações e transições" value={s.reduceMotion} onChange={(v) => set({ reduceMotion: v })} />
        <ToggleRow id="ap:boot" label="Animação de abertura" value={s.bootAnimationEnabled} onChange={(v) => set({ bootAnimationEnabled: v })} />
        <ActionRow id="ap:import" icon={Upload} label="Importar tema (.zip)" hint="Escolher arquivo" onConfirm={() => void importZip()} />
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
      <FormSection title="Imagem">
        <ToggleRow id="tl:interface-hdr" label="HDR na interface" value={s.interfaceHdrEnabled}
          desc={hdrStatus.value === "extended" ? "HDR unificado ativo em toda a interface (Display-P3 e realces calibrados, sem piscar)."
            : hdrStatus.value === "unavailable" ? "O renderizador não oferece HDR aqui. A interface usa SDR."
            : s.interfaceHdrEnabled ? "Automático. Aguarda uma tela com HDR ativo." : "Interface em SDR. As mídias mantêm a cor original."}
          onChange={(v) => set({ interfaceHdrEnabled: v })} />
        <ActionRow id="tl:hdr" icon={Sparkles} label={hdr === null ? "Verificando HDR…" : hdr ? "HDR ativo na tela principal" : "HDR inativo na tela principal"}
          desc="Os vídeos usam a cor original. Em HDR, as capturas usam AVIF de 10 bits quando disponível. Abrir ajustes do Windows."
          onConfirm={() => void api.openExternalUrl("ms-settings:display")} />
        <ToggleRow
          id="tl:fullscreen"
          label="Tela cheia"
          desc="F11 também alterna"
          value={isFullscreen.value}
          onChange={(v) => {
            void setFullscreen(v);
            set({ startFullscreen: v });
          }}
        />
        <SliderRow
          id="tl:safe"
          label="Área segura da TV"
          desc="Aumente até a moldura aparecer inteira na TV"
          value={s.safeAreaPercent}
          min={0}
          max={10}
          step={0.5}
          format={(v) => `${v}%`}
          onChange={(v) => set({ safeAreaPercent: v })}
        />
        <PickerRow
          id="tl:perf"
          label="Fundo animado"
          value={s.performanceMode}
          options={[
            { id: "auto", label: "Automático" },
            { id: "quality", label: "Qualidade" },
            { id: "performance", label: "Desempenho" },
          ]}
          onChange={(v) => set({ performanceMode: v })}
        />
      </FormSection>
      <FormSection title="Quando parado">
        <ToggleRow id="tl:idle" label="Relógio de descanso" value={s.idleClockEnabled} onChange={(v) => set({ idleClockEnabled: v })} />
        <SliderRow
          id="tl:idlemin"
          label="Depois de"
          value={s.idleClockMinutes}
          min={1}
          max={30}
          step={1}
          disabled={!s.idleClockEnabled}
          format={(v) => `${v} min`}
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
    <FormSection title="Volume">
      <SliderRow id="sm:sfx" icon={Volume2} label="Efeitos de navegação" value={s.sfxVolume} min={0} max={1} step={0.05} format={pct} onChange={(v) => set({ sfxVolume: v })} />
      <SliderRow id="sm:bgm" icon={Sparkles} label="Música de fundo e dos jogos" value={s.bgmVolume} min={0} max={1} step={0.05} format={pct} onChange={(v) => set({ bgmVolume: v })} />
      <ToggleRow id="sm:themes" label="Música do jogo selecionado" desc="Toca ao parar sobre uma capa. A trilha do menu volta ao final." value={s.gameThemesEnabled} onChange={(v) => set({ gameThemesEnabled: v })} />
      <ToggleRow id="sm:downloads" label="Baixar músicas automaticamente" desc="Pesquisa pelo título do jogo e guarda até 160 MB. Desligue para usar só arquivos locais." value={s.downloadGameThemes} onChange={(v) => set({ downloadGameThemes: v })} />
      <SliderRow id="sm:music" icon={Music} label="Player de música" value={s.musicVolume} min={0} max={1} step={0.05} format={pct} onChange={(v) => set({ musicVolume: v })} />
      <ToggleRow
        id="sm:standby"
        label="Música continua durante o jogo"
        value={s.allowMusicDuringStandby}
        onChange={(v) => set({ allowMusicDuringStandby: v })}
      />
      <ToggleRow id="sm:welcome" label="Som de boas-vindas" value={s.welcomeVoiceCueEnabled} onChange={(v) => set({ welcomeVoiceCueEnabled: v })} />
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
      <FormSection title="Botões">
        <PickerRow
          id="ct:glyphs"
          label="Ícones dos botões"
          value={s.glyphStyle}
          options={[
            { id: "auto", label: "Do controle em uso" },
            { id: "xbox", label: "Xbox" },
            { id: "playstation", label: "PlayStation" },
            { id: "switch", label: "Nintendo" },
          ]}
          onChange={(v) => set({ glyphStyle: v })}
        />
        <ToggleRow
          id="ct:swap"
          label="Trocar A e B"
          desc="Estilo Nintendo: o botão da direita confirma"
          value={s.swapConfirmBack}
          onChange={(v) => set({ swapConfirmBack: v })}
        />
      </FormSection>
      <ButtonRemapSection />
      <FormSection title="Durante o jogo" desc="O botão Guide abre o menu sobre o jogo.">
        <ToggleRow id="ct:overlay" label="Menu sobre o jogo" value={s.quickOverlayEnabled} onChange={(v) => set({ quickOverlayEnabled: v })} />
        <TextRow
          id="ct:shortcut"
          icon={KeyRound}
          label="Atalho de teclado"
          value={s.quickOverlayShortcut}
          placeholder="Alt+Shift+G"
          desc="Com Ctrl ou Alt, ou uma tecla F (ex.: Alt+Shift+G, F10)"
          onChange={(v) => v.trim() && set({ quickOverlayShortcut: v.trim() })}
        />
        <ToggleRow
          id="ct:gamebar"
          label="Impedir a Xbox Game Bar de pegar o Guide"
          desc={bar ? (bar.gameBarGuideHijackEnabled ? "A Game Bar está usando o botão Guide" : "O Guide está livre para o launcher") : "Verificando…"}
          value={bar ? !bar.gameBarGuideHijackEnabled : false}
          disabled={!bar}
          onChange={(v) => {
            api.setGameBarHijackDisabled(v).then(setBar).catch(fail("Não foi possível mudar a Game Bar"));
          }}
        />
      </FormSection>
    </>
  );
}

// ---------------------------------------------------------------------------
// Bibliotecas
// ---------------------------------------------------------------------------
const ROOT_KIND_LABEL: Record<string, string> = { roms: "ROMs", games: "Jogos instalados", music: "Música", photos: "Fotos", videos: "Vídeos", manual: "Manuais" };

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
      pushToast({ kind: "success", title: "Pasta adicionada", body: path });
    } catch (e) {
      fail("Não foi possível salvar a pasta")(e);
    }
  };
  const removeRoot = (root: LibraryRoot) =>
    askConfirm({
      title: "Remover esta pasta?",
      body: root.path,
      confirmLabel: "Remover",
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
    const path = await api.pickFile([{ name: "Programa ou ROM", extensions: ["exe", "lnk", "url", "bat", "iso", "chd", "zip", "7z", "nsp", "xci", "rvz", "cue"] }]);
    if (!path) return;
    const title = await askText({ title: "Nome do jogo", initial: path.split(/[\\/]/).pop()?.replace(/\.[^.]+$/, "") ?? "" });
    if (title === null) return;
    try {
      await api.addManualGame(path, title || undefined);
      pushToast({ kind: "success", title: "Jogo adicionado", body: title });
      await scanLibraries();
    } catch (e) {
      fail("Não foi possível adicionar")(e);
    }
  };

  return (
    <>
      <FormSection title="Jogos">
        <ActionRow id="lib:scan" icon={RefreshCw} label="Procurar jogos agora" hint="Procurar" onConfirm={() => void scanLibraries()} />
        <ActionRow id="lib:manual" icon={FolderPlus} label="Adicionar jogo ou programa" desc="Um .exe, atalho ou ROM" onConfirm={() => void addManual()} />
        <ActionRow
          id="lib:playnite"
          icon={Download}
          label="Importar do Playnite"
          onConfirm={() => {
            api
              .importPlaynite()
              .then((r) =>
                pushToast(
                  r.totalGames > 0
                    ? { kind: "success", title: "Playnite importado", body: `${r.totalGames} jogos` }
                    : { kind: "info", title: "Nada para importar", body: "A biblioteca do Playnite não tinha jogos novos." },
                ),
              )
              .catch(fail("Não foi possível importar do Playnite"));
          }}
        />
        <ToggleRow id="lib:scrape" label="Baixar artes depois de procurar" value={s.autoScrapeAfterScan} onChange={(v) => set({ autoScrapeAfterScan: v })} />
        <ToggleRow id="lib:hidden" label="Mostrar jogos ocultos" value={s.showHiddenGames} onChange={(v) => set({ showHiddenGames: v })} />
        <ToggleRow id="lib:tools" label="Mostrar ferramentas da Steam" desc="Proton, SDKs, servidores dedicados" value={s.showSteamTools} onChange={(v) => set({ showSteamTools: v })} />
      </FormSection>
      <FormSection
        title="Capturas e replays"
        desc="Capturas de tela, vídeos e replays (NVIDIA App, AMD Adrenalin, Xbox Game Bar e Steam) são salvos aqui, numa pasta por jogo. A Galeria mostra só esta pasta."
      >
        <ActionRow
          id="lib:captures"
          icon={ImageIcon}
          label="Pasta de capturas"
          desc={s.screenshotsFolder || "Imagens › Friendo Screenshots"}
          hint="Escolher"
          onConfirm={async () => {
            const path = await api.pickFolder();
            if (!path) return;
            set({ screenshotsFolder: path });
            pushToast({ kind: "success", title: "Pasta de capturas", body: path });
          }}
        />
        {s.screenshotsFolder && (
          <ActionRow id="lib:captures-reset" icon={RefreshCw} label="Voltar para Imagens › Friendo Screenshots" onConfirm={() => set({ screenshotsFolder: "" })} />
        )}
      </FormSection>
      <FormSection title="Pastas" desc="A adiciona. X remove uma pasta sua.">
        {roots.filter((r) => r.kind !== "photos" && r.kind !== "videos").map((r) => (
          <ActionRow
            key={r.id}
            id={`lib:root:${r.id}`}
            icon={r.kind === "music" ? Music : r.kind === "roms" || r.kind === "games" ? Gamepad2 : ImageIcon}
            label={r.label}
            desc={`${ROOT_KIND_LABEL[r.kind] ?? r.kind} · ${r.path}${r.id.startsWith("auto:") ? " · encontrada sozinha" : ""}`}
            hint="Detalhes"
            onConfirm={() => pushToast({ kind: "info", title: r.label, body: r.path })}
          />
        ))}
        <ActionRow id="lib:add-games" icon={FolderPlus} label="Adicionar pasta de jogos instalados" desc="Cada pasta dentro dela é um jogo. C:\Games já é procurada sozinha." onConfirm={() => void addRoot("games")} />
        <ActionRow id="lib:add-roms" icon={FolderPlus} label="Adicionar pasta de ROMs" onConfirm={() => void addRoot("roms")} />
        <ActionRow id="lib:add-music" icon={FolderPlus} label="Adicionar pasta de música" onConfirm={() => void addRoot("music")} />
      </FormSection>
      <FormSection title="Emuladores encontrados">
        {emulators.value.filter((e: EmulatorProfile) => e.installed).length === 0 && <p class="t-caption">Nenhum emulador encontrado.</p>}
        {emulators.value
          .filter((e) => e.installed)
          .map((e) => (
            <ActionRow key={e.id} id={`lib:emu:${e.id}`} icon={Gamepad2} label={e.name} desc={e.platforms.join(", ")} hint="Caminho" onConfirm={() => pushToast({ kind: "info", title: e.name, body: e.executablePath })} />
          ))}
        <ActionRow id="lib:emus" icon={RefreshCw} label={busy ? "Procurando…" : "Procurar emuladores de novo"} disabled={busy} onConfirm={() => void refreshEmus()} />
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
      value={has ? "salva" : ""}
      secret
      placeholder="Não informada"
      onChange={(v) => {
        api
          .setSecret(p.secretKey, v.trim())
          .then((keys) => {
            p.onSaved(keys);
            pushToast({ kind: "success", title: v.trim() ? `${p.label} salva` : `${p.label} apagada` });
            if (
              v.trim() &&
              ["steamgriddb_key", "igdb_client_id", "igdb_client_secret"].includes(p.secretKey) &&
              api.isTauriRuntime() &&
              games.value.length > 0
            ) {
              void fillMissingArt(true);
            }
          })
          .catch(fail("Não foi possível salvar"));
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
      pushToast({ kind: "success", title: "Google Drive conectado", body: "Escolha os jogos em Opções do jogo › Backup dos saves." });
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
    ? "Entre direto com sua conta Google em 1 clique. O launcher só vê os arquivos que ele mesmo cria, na pasta Friendo Launcher Saves."
    : hasPersonal
      ? "Usando sua chave própria do Google. O launcher só vê os arquivos que ele mesmo cria, na pasta Friendo Launcher Saves."
      : "Guarde seus saves na pasta Friendo Launcher Saves do seu Drive. Quando o login direto estiver ativo no servidor compartilhado, basta 1 clique; você também pode usar uma chave própria.";
  return (
    <FormSection title="Google Drive · backup dos saves" desc={desc}>
      {status?.connected ? (
        <ActionRow
          id="ac:gd:off"
          icon={CloudUpload}
          label="Conectado"
          value={status.account ?? ""}
          hint="Desconectar"
          onConfirm={() =>
            askConfirm({
              title: "Desconectar o Google Drive?",
              body: "Os backups que já estão no seu Drive continuam lá.",
              confirmLabel: "Desconectar",
              onConfirm: () => void api.disconnectDrive().then(setStatus).catch(() => {}),
            })
          }
        />
      ) : waiting ? (
        <ActionRow id="ac:gd:wait" icon={CloudUpload} label="Esperando você permitir no navegador…" hint="Cancelar" onConfirm={() => void api.cancelDrive()} />
      ) : (
        <ActionRow
          id="ac:gd:on"
          icon={CloudUpload}
          label={oneClickReady ? "Entrar com o Google" : "Conectar ao Google Drive"}
          desc={
            oneClickReady
              ? "Abre o navegador para escolher sua conta Google."
              : needsPersonal
                ? "Login direto ainda não ativo no servidor compartilhado. Abra Chave própria (avançado) abaixo."
                : "Abre a tela do Google no navegador."
          }
          disabled={!status?.hasClient}
          onConfirm={() => void connect()}
        />
      )}
      <ActionRow
        id="ac:gd:adv"
        icon={KeyRound}
        label="Chave própria do Google (avançado)"
        value={hasPersonal ? "Configurada" : showAdvanced ? "Ocultar" : "Opcional"}
        onConfirm={() => setShowAdvanced((v) => !v)}
      />
      {(showAdvanced || (needsPersonal && !status?.connected)) && (
        <>
          <ActionRow id="ac:gd:help" icon={HelpCircle} label="Como pegar a chave do Google?" hint="Ver guia" onConfirm={showGoogleDriveGuide} />
          <SecretRow id="ac:gd:id" label="Google Client ID" secretKey="google_drive_client_id" keys={keys} onSaved={onSaved} />
          <SecretRow id="ac:gd:secret" label="Google Client Secret" secretKey="google_drive_client_secret" keys={keys} onSaved={onSaved} />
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
      pushToast({ kind: "social", title: "Conectado ao Friendo Voice", body: st.profile.displayName });
    } catch (e) {
      fail("Não foi possível importar do app")(e);
    } finally {
      setBusy(false);
    }
  };

  const login = async () => {
    if (!s.friendoVoiceEmail) {
      pushToast({ kind: "info", title: "Informe o e-mail primeiro" });
      return;
    }
    const password = await askText({ title: "Senha do Friendo Voice", secret: true, submitLabel: "Entrar" });
    if (!password) return;
    setBusy(true);
    try {
      const st = await api.friendoLogin("", s.friendoVoiceEmail, password);
      profile.value = st.profile;
      friends.value = st.friends;
      voiceCall.value = st.voiceCall;
      pushToast({ kind: "social", title: "Conectado ao Friendo Voice", body: st.profile.displayName });
    } catch (e) {
      fail("Não foi possível entrar")(e);
    } finally {
      setBusy(false);
    }
  };
  const logout = () =>
    askConfirm({
      title: "Sair do Friendo Voice?",
      confirmLabel: "Sair",
      onConfirm: async () => {
        const st = await api.friendoLogout();
        profile.value = st.profile;
        friends.value = st.friends;
        voiceCall.value = st.voiceCall;
      },
    });

  return (
    <>
      <FormSection title="Perfil">
        <TextRow id="ac:name" icon={UserRound} label="Nome" value={s.profileDisplayName} onChange={(v) => set({ profileDisplayName: v.trim() })} />
        <TextRow id="ac:status" label="Recado" value={s.profileCustomStatus} placeholder="Sem recado" onChange={(v) => set({ profileCustomStatus: v })} />
      </FormSection>
      <FormSection title="Friendo Voice" desc={connected ? `Conectado como ${profile.value.displayName}` : "Amigos, canais e salas de voz"}>
        {connected ? (
          <ActionRow id="ac:fv:logout" icon={LogOut} label="Sair da conta" danger onConfirm={logout} />
        ) : (
          <>
            <ActionRow
              id="ac:fv:app"
              icon={Link2}
              label={busy ? "Conectando…" : "Conectar pelo app Friendo Voice instalado"}
              desc={fvInstalled ? "App detectado neste PC — importa sua sessão em 1 clique" : "Usa a conta já logada no aplicativo Friendo Voice (se instalado)"}
              disabled={busy}
              onConfirm={() => void connectFromApp()}
            />
            <TextRow id="ac:fv:email" label="E-mail" value={s.friendoVoiceEmail} onChange={(v) => set({ friendoVoiceEmail: v.trim() })} />
            <ActionRow id="ac:fv:login" icon={LogIn} label={busy ? "Entrando…" : "Entrar com e-mail e senha"} disabled={busy} hint="Entrar" onConfirm={() => void login()} />
          </>
        )}
        {connected && <ActionRow id="ac:player" icon={UserRound} label="Troféus e contas vinculadas" onConfirm={() => pushScreen("achievements")} />}
        <ToggleRow id="ac:discord" label="Mostrar o jogo no Discord" value={s.discordRpcEnabled} onChange={(v) => set({ discordRpcEnabled: v })} />
      </FormSection>
      <FormSection title="RetroAchievements" desc="Conquistas de jogos de emulador">
        <ToggleRow id="ac:ra" label="Usar RetroAchievements" value={s.raEnabled} onChange={(v) => set({ raEnabled: v })} />
        <TextRow id="ac:ra:user" label="Usuário" value={s.raUsername} onChange={(v) => set({ raUsername: v.trim() })} />
        <SecretRow id="ac:ra:key" label="Chave da Web API" desc="retroachievements.org › Configurações" secretKey="ra_api_key" keys={keys} onSaved={setKeys} />
        <ToggleRow id="ac:ra:hc" label="Só modo hardcore" value={s.raHardcoreOnly} onChange={(v) => set({ raHardcoreOnly: v })} />
      </FormSection>
      <GoogleDriveSection keys={keys} onSaved={setKeys} />
      <FormSection title="Steam · acesso direto opcional" desc="Se você já vinculou a Steam no Friendo Voice, a aba Troféus funciona sem estas chaves.">
        <SecretRow id="ac:steam:key" label="Chave da Web API" secretKey="steam_api_key" keys={keys} onSaved={setKeys} />
        <SecretRow id="ac:steam:id" label="SteamID64" secretKey="steam_id64" keys={keys} onSaved={setKeys} />
      </FormSection>
      <FormSection
        title="Artes e metadados (SteamGridDB e IGDB)"
        desc="O serviço compartilhado já baixa capas, wallpapers, logos, banners, sinopses, notas e trailers sem precisar criar conta. Chaves próprias abaixo são opcionais e têm prioridade."
      >
        <ToggleRow
          id="ac:proxy"
          label="Serviço compartilhado de artes e metadados"
          desc="Usa o servidor oficial do Friendo Launcher (SteamGridDB + IGDB) quando não houver chave pessoal salva"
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
        <SecretRow id="ac:sgdb" label="SteamGridDB (chave pessoal opcional)" secretKey="steamgriddb_key" keys={keys} onSaved={setKeys} />
        <ActionRow id="ac:sgdb:help" icon={HelpCircle} label="Como pegar a chave do SteamGridDB?" hint="Ver guia" onConfirm={showSteamGridDbGuide} />
        <SecretRow id="ac:igdb:id" label="IGDB Client ID (opcional)" secretKey="igdb_client_id" keys={keys} onSaved={setKeys} />
        <SecretRow id="ac:igdb:secret" label="IGDB Client Secret (opcional)" secretKey="igdb_client_secret" keys={keys} onSaved={setKeys} />
        <ActionRow id="ac:igdb:help" icon={HelpCircle} label="Como pegar as chaves da IGDB?" hint="Ver guia" onConfirm={showIgdbGuide} />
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
    <FormSection title="Avisos">
      <ToggleRow id="nt:on" label="Notificações" value={s.notificationsEnabled} onChange={(v) => set({ notificationsEnabled: v })} />
      <ToggleRow id="nt:sound" label="Som das notificações" value={s.notificationSoundEnabled} onChange={(v) => set({ notificationSoundEnabled: v })} />
      <ToggleRow id="nt:dnd" label="Não perturbe" desc="Silencia tudo, menos conquistas" value={s.doNotDisturb} onChange={(v) => set({ doNotDisturb: v })} />
      <ToggleRow id="nt:online" label="Amigo ficou online" value={s.friendOnlineNotifications} onChange={(v) => set({ friendOnlineNotifications: v })} />
      <ToggleRow id="nt:playing" label="Amigo começou a jogar" value={s.friendPlayingNotifications} onChange={(v) => set({ friendPlayingNotifications: v })} />
      <ToggleRow id="nt:ach" label="Conquista desbloqueada" value={s.raUnlockNotifications} onChange={(v) => set({ raUnlockNotifications: v })} />
      <ActionRow
        id="nt:test"
        icon={Bell}
        label="Enviar notificação de teste"
        hint="Testar"
        onConfirm={() => {
          api.triggerTestNotification().catch(fail("Não foi possível testar"));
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
      const msg = err instanceof Error ? err.message : String(err ?? "Não foi possível consultar os processos.");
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
      .catch(fail("Modo Gamer falhou"));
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
      .catch(fail("Modo Gamer falhou"));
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
      fail("Modo Gamer falhou")("Não foi possível verificar os processos em execução agora.");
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
        `Processos em execução que serão pausados (${runningSelected.length}, ~${currentPreview.estimatedRamMb} MB):`,
        ...runningSelected.map((c) => `• ${c.name} (${c.ramMb} MB)`),
      );
    } else {
      lines.push("Nenhum dos processos selecionados está em execução neste momento.");
    }
    if (wslOn) {
      lines.push("• WSL: máquinas Linux ativas serão desligadas (wsl --shutdown).");
    }
    lines.push(
      "Os processos são apenas pausados de forma reversível (nada é encerrado à força) e restaurados automaticamente ao fechar o jogo ou desligar o Modo Gamer.",
    );
    const selectedNames = selectedCandidates.map((c) => c.name);
    askConfirm({
      title: "Ligar Modo Gamer agora?",
      body: lines.join("\n"),
      confirmLabel: "Pausar e ligar",
      onConfirm: async () => {
        setMgBusy(true);
        try {
          const st = await api.activateModoGamerWithSelection(selectedNames);
          modoGamer.value = st;
          refreshModoGamerPreview();
          pushToast({
            kind: "success",
            title: "Modo Gamer ativo",
            body: st.suspendedProcesses.length
              ? `${st.suspendedProcesses.length} pausados · ${st.freedRamMb} MB liberados`
              : "Ativado sem processos pendentes.",
          });
        } catch (e) {
          fail("Modo Gamer falhou")(e);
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
        pushToast({ kind: "success", title: "Modo Gamer desligado", body: "Todos os processos pausados foram restaurados." });
      })
      .catch(fail("Modo Gamer falhou"))
      .finally(() => setMgBusy(false));
  };

  const mg = modoGamer.value;
  const activePausedDesc = mg.suspendedProcesses.length > 0
    ? `${mg.suspendedProcesses.length} ${mg.suspendedProcesses.length === 1 ? "processo pausado" : "processos pausados"}: ${mg.suspendedProcesses.join(", ")}`
    : "Modo Gamer ativo (nenhum processo da lista estava em execução).";
  const idleBoostDesc = mgPreview
    ? mgPreview.runningSelectedCount > 0
      ? `${mgPreview.runningSelectedCount} ${mgPreview.runningSelectedCount === 1 ? "processo selecionado em execução" : "processos selecionados em execução"} (~${mgPreview.estimatedRamMb} MB). Confirma antes de pausar.`
      : "Nenhum processo selecionado está em execução agora. Confirma antes de ativar."
    : "Pede confirmação mostrando os processos antes de pausar.";

  const checkUpdates = async () => {
    const r = await checkForAppUpdate();
    if (r.status === "available" && r.latestVersion) {
      pushToast({
        kind: "info",
        title: `Versão ${r.latestVersion} disponível`,
        body: r.canAutoInstall ? "Pressione novamente para baixar e instalar." : "Pressione novamente para abrir no GitHub.",
      });
    } else if (r.status === "up-to-date") {
      pushToast({ kind: "success", title: "Você está na versão mais nova", body: `v${r.currentVersion}` });
    } else if (r.status === "error") {
      fail("Não foi possível verificar")(r.error ?? "erro desconhecido");
    }
  };
  const runInstall = async () => {
    const ok = await installAppUpdate();
    if (!ok && appUpdateState.value.error) {
      fail("Atualização falhou")(appUpdateState.value.error);
    }
  };
  const updateLabel =
    upd.status === "checking"
      ? "Procurando atualização…"
      : upd.status === "downloading"
        ? upd.progressPercent !== null
          ? `Baixando e instalando (${upd.progressPercent}%)…`
          : "Baixando e instalando…"
        : upd.status === "available" && upd.latestVersion
          ? upd.canAutoInstall
            ? `Instalar atualização v${upd.latestVersion}`
            : `Baixar versão v${upd.latestVersion}`
          : "Procurar atualização";
  const updateDesc =
    upd.status === "available"
      ? upd.canAutoInstall
        ? "Baixa, valida a assinatura e reinicia o launcher automaticamente."
        : "Abre a página da versão mais recente no GitHub."
      : "Verifica novas versões direto no GitHub Releases.";
  const updateValue =
    upd.status === "available" && upd.latestVersion
      ? `v${upd.currentVersion} → v${upd.latestVersion}`
      : `v${upd.currentVersion}`;
  const backup = async () => {
    const out = await api.pickSaveFile(`friendo-launcher-backup-${new Date().toISOString().slice(0, 10)}.zip`, [{ name: "Backup", extensions: ["zip"] }]);
    if (!out) return;
    try {
      const r = await api.exportBackupZip(out);
      pushToast({ kind: "success", title: "Backup salvo", body: `${r.path} · ${(r.sizeBytes / 1e6).toLocaleString("pt-BR", { maximumFractionDigits: 1 })} MB` });
    } catch (e) {
      fail("Backup falhou")(e);
    }
  };
  const restore = async () => {
    const zip = await api.pickFile([{ name: "Backup", extensions: ["zip"] }]);
    if (!zip) return;
    askConfirm({
      title: "Restaurar este backup?",
      body: "Ajustes, biblioteca e temas atuais serão substituídos. O launcher reinicia depois.",
      confirmLabel: "Restaurar",
      onConfirm: async () => {
        try {
          const r = await api.restoreBackupZip(zip);
          if (!r.restored) throw new Error(r.message);
          pushToast({ kind: "success", title: "Backup restaurado", body: r.message });
        } catch (e) {
          fail("Não foi possível restaurar")(e);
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
      <FormSection title="Modo Gamer" desc="Pausa de forma reversível apenas apps de segundo plano escolhidos por você e restaura tudo ao sair do jogo.">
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
          <span>Processos essenciais (Windows, drivers de vídeo/áudio, Friendo Launcher e Friendo Voice) são sempre protegidos e nunca encerrados.</span>
        </p>
        <ToggleRow id="sy:boost" icon={Zap} label="Ligar ao abrir um jogo" value={s.modoGamerAutoBoost} onChange={(v) => updateModoGamerFlag({ modoGamerAutoBoost: v })} />
        <ToggleRow
          id="sy:wsl"
          label="Desligar o WSL junto"
          desc="Libera a memória das máquinas Linux do WSL enquanto o Modo Gamer estiver ligado"
          value={s.modoGamerWslShutdown}
          onChange={(v) => updateModoGamerFlag({ modoGamerWslShutdown: v })}
        />
        <ActionRow
          id="sy:boostnow"
          icon={Zap}
          label={mg.active ? "Desligar e restaurar agora" : "Ligar agora"}
          desc={mg.active ? activePausedDesc : idleBoostDesc}
          value={mg.active ? `${mg.freedRamMb} MB livres` : mgPreview && mgPreview.runningSelectedCount > 0 ? `~${mgPreview.estimatedRamMb} MB` : undefined}
          hint={mg.active ? "Restaurar" : "Revisar e ligar"}
          disabled={mgBusy}
          onConfirm={() => {
            if (mg.active) deactivateModoGamer();
            else void confirmActivateModoGamer();
          }}
        />
      </FormSection>
      <FormSection title="Processos gerenciados pelo Modo Gamer" desc="Desmarque qualquer programa que você queira manter rodando mesmo com o Modo Gamer ativo.">
        {mgPreview === null && mgPreviewLoading ? (
          <p class="t-caption" role="status">Verificando processos em execução…</p>
        ) : mgPreview === null && mgPreviewError ? (
          <ActionRow
            id="sy:mg:retry"
            icon={RefreshCw}
            label="Não foi possível carregar os processos"
            desc={mgPreviewError}
            hint="Tentar novamente"
            onConfirm={refreshModoGamerPreview}
          />
        ) : mgPreview === null ? (
          <p class="t-caption">Nenhum processo configurado.</p>
        ) : (
          mgPreview.candidates.map((c) => {
            const safeId = `sy:mg:${c.name.toLowerCase().replace(/[^a-z0-9]+/g, "-")}`;
            const statusDesc = c.running
              ? c.instanceCount > 1
                ? `Em execução (${c.instanceCount} instâncias) · ${c.ramMb} MB`
                : `Em execução · ${c.ramMb} MB`
              : "Fechado agora";
            return (
              <ToggleRow
                key={c.name}
                id={safeId}
                label={c.name}
                desc={c.protected ? "Protegido pelo sistema" : statusDesc}
                value={c.selected && !c.protected}
                disabled={c.protected || mgBusy}
                onChange={(v) => toggleCandidate(c.name, v)}
              />
            );
          })
        )}
      </FormSection>
      <FormSection title="Dados">
        <ActionRow id="sy:backup" icon={Archive} label="Fazer backup" desc="Biblioteca, ajustes, temas e artes num .zip" onConfirm={() => void backup()} />
        <ActionRow id="sy:restore" icon={HardDrive} label="Restaurar backup" onConfirm={() => void restore()} />
      </FormSection>
      <FormSection title="Sobre e atualizações">
        <ActionRow
          id="sy:update"
          icon={RefreshCw}
          label={updateLabel}
          desc={updateDesc}
          value={updateValue}
          hint={upd.status === "available" ? "Instalar" : "Verificar"}
          disabled={upd.status === "checking" || upd.status === "downloading"}
          onConfirm={() => {
            if (upd.status === "available") void runInstall();
            else void checkUpdates();
          }}
        />
        <ActionRow
          id="sy:onboarding"
          icon={RotateCcw}
          label="Refazer a configuração inicial"
          onConfirm={() => pushScreen("onboarding")}
        />
      </FormSection>
    </>
  );
}

function Dicas() {
  return (
    <div class="list">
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
    <SplitPage title="Ajustes" nav={SECTIONS} active={section} onSelect={setSection}>
      <Content />
    </SplitPage>
  );
}
