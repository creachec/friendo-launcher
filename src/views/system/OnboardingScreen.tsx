import { useEffect, useRef, useState } from "preact/hooks";
import {
  ArrowLeft,
  ArrowRight,
  Check,
  FolderPlus,
  Gamepad2,
  Globe,
  HelpCircle,
  KeyRound,
  Link2,
  LogIn,
  RefreshCw,
  UserRound,
} from "lucide-preact";
import type { LibraryRoot } from "../../types";
import type { ScreenProps } from "../../shell/Outlet";
import type { Action } from "../../nav/actions";
import * as api from "../../api/tauri";
import { languageOptions, localizeError, t } from "../../i18n";
import { soundEngine } from "../../audio/soundEngine";
import { useScreenActions } from "../../nav/dispatch";
import { useFocusable } from "../../nav/focus";
import { closeScreen } from "../../nav/router";
import { inputSource, padFamily } from "../../nav/input";
import { setFullscreen } from "../../nav/window";
import {
  fillMissingArt,
  friends,
  games,
  isScanning,
  profile,
  resolvedTheme,
  settings,
  updateSettingsPatch,
  voiceCall,
} from "../../state/appStore";
import { FACTORY_THEMES, themeDescription, themeName } from "../../theme/manifest";
import { Button } from "../../ui/controls";
import { ActionRow, FormSection, PickerRow, TextRow, ToggleRow } from "../../ui/form";
import { Glyph } from "../../ui/Glyph";
import { useHints } from "../../ui/hints";
import { askText } from "../../ui/keyboard";
import { pushToast } from "../../ui/toast";
import { scanLibraries } from "../games/gameActions";
import { showIgdbGuide, showSteamGridDbGuide } from "./apiGuides";

const STEP_KEYS = [
  "onboarding.step.profile",
  "onboarding.step.theme",
  "onboarding.step.controller",
  "onboarding.step.libraries",
  "onboarding.step.accounts",
] as const;

function ThemePick(p: { id: string; name: string; desc: string; active: boolean; autoFocus?: boolean; onPick: () => void }) {
  // Only apply the theme when explicitly confirmed (A / Enter / click), never while scrolling focus.
  const { ref, props } = useFocusable<HTMLButtonElement>({
    id: `ob:theme:${p.id}`,
    group: "ob-themes",
    autoFocus: p.autoFocus,
    onConfirm: p.onPick,
  });
  return (
    <button ref={ref} {...props} type="button" class="theme-card ob-theme" aria-pressed={p.active} data-hint-confirm={t("onboarding.applyTheme")}>
      <span class="theme-name">
        {p.name}
        {p.active && <Check size={18} style={{ marginLeft: "0.45rem", verticalAlign: "-0.12em" }} />}
      </span>
      <span class="t-caption">{p.desc}</span>
    </button>
  );
}

const TEST_BUTTONS: Action[] = ["confirm", "back", "options", "search", "lb", "rb", "lt", "rt", "select", "start"];
const ALL_TRAPPED_PAD_ACTIONS: Action[] = [...TEST_BUTTONS, "up", "down", "left", "right"];

function ControllerTest({
  seen,
  testing,
  onToggle,
}: {
  seen: Set<Action>;
  testing: boolean;
  onToggle: () => void;
}) {
  return (
    <div class="ob-pad" data-testing={testing ? "" : undefined}>
      <div class="ob-pad-head">
        <p class="t-body" style={{ margin: 0 }}>
          {testing ? t("onboarding.padTestActive") : t("onboarding.padTestIdle")}
        </p>
        <Button
          id="ob:test-pad"
          icon={Gamepad2}
          label={testing ? t("onboarding.endTest") : t("onboarding.testController")}
          variant={testing ? "primary" : "secondary"}
          autoFocus={!testing}
          onConfirm={onToggle}
        />
      </div>
      <div class="ob-buttons">
        {TEST_BUTTONS.map((b) => (
          <span key={b} class="ob-button" data-on={seen.has(b) ? "" : undefined}>
            <Glyph action={b} />
          </span>
        ))}
      </div>
      <p class="t-caption" style={{ margin: 0 }}>
        {inputSource.value === "gamepad"
          ? t("onboarding.padDetected", { family: padFamily.value === "playstation" ? "PlayStation" : padFamily.value === "switch" ? "Nintendo" : "Xbox" })
          : t("onboarding.noPadYet")}
      </p>
    </div>
  );
}

/** First run: five short steps, all with the controller or keyboard/mouse. */
export function OnboardingScreen({ entry }: ScreenProps) {
  const [step, setStep] = useState(0);
  const [seen, setSeen] = useState<Set<Action>>(new Set());
  const [testingPad, setTestingPad] = useState(false);
  const [romRoots, setRomRoots] = useState<LibraryRoot[]>([]);
  const [secretKeys, setSecretKeys] = useState<string[]>([]);
  const [fvInstalled, setFvInstalled] = useState(false);
  const [fvBusy, setFvBusy] = useState(false);
  const lastBackTapRef = useRef(0);
  const s = settings.value;

  const finish = () => {
    setTestingPad(false);
    void updateSettingsPatch({ onboardingComplete: true });
    closeScreen(entry.key);
  };
  const go = (d: number) => {
    setTestingPad(false);
    const next = step + d;
    if (next < 0) return;
    if (next >= STEP_KEYS.length) finish();
    else setStep(next);
  };

  useEffect(() => {
    if (!testingPad) return;
    const onEsc = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        e.stopImmediatePropagation();
        setTestingPad(false);
      }
    };
    window.addEventListener("keydown", onEsc, true);
    return () => window.removeEventListener("keydown", onEsc, true);
  }, [testingPad]);

  useScreenActions((a) => {
    if (step === 2 && testingPad) {
      if (TEST_BUTTONS.includes(a)) {
        soundEngine.playTick(1);
        setSeen((prev) => new Set(prev).add(a));
      }
      if (a === "back") {
        const now = Date.now();
        if (now - lastBackTapRef.current < 450) {
          lastBackTapRef.current = 0;
          setTestingPad(false);
          return true;
        }
        lastBackTapRef.current = now;
        return true;
      }
      if (ALL_TRAPPED_PAD_ACTIONS.includes(a)) return true;
    }
    if (a === "back" && step > 0) {
      go(-1);
      return true;
    }
    if (a === "start") {
      go(1);
      return true;
    }
    return false;
  });

  useHints(
    step === 2 && testingPad
      ? [{ action: "back", label: t("onboarding.exitTestHint") }]
      : [
          { action: "start", label: step === STEP_KEYS.length - 1 ? t("common.finish") : t("common.next") },
          ...(step > 0 ? [{ action: "back" as const, label: t("common.previous") }] : []),
        ],
  );

  useEffect(() => {
    if (step === 3) {
      void api
        .listLibraryRoots()
        .then((roots) => setRomRoots(roots.filter((r) => r.kind === "roms")))
        .catch(() => {});
      if (games.value.length === 0 && api.isTauriRuntime()) void scanLibraries();
    }
    if (step === 4) {
      void api.listSecretKeys().then(setSecretKeys).catch(() => {});
      void api.detectFriendoVoiceApp().then(setFvInstalled).catch(() => {});
    }
  }, [step]);

  const connectFromApp = async () => {
    setFvBusy(true);
    try {
      const st = await api.friendoConnectFromApp();
      profile.value = st.profile;
      friends.value = st.friends;
      voiceCall.value = st.voiceCall;
      pushToast({ kind: "social", title: t("settings.accounts.connectedVoice"), body: st.profile.displayName });
    } catch (e) {
      pushToast({ kind: "error", title: t("settings.accounts.importAppFailed"), body: localizeError(e) });
    } finally {
      setFvBusy(false);
    }
  };

  const login = async () => {
    if (!s.friendoVoiceEmail.trim()) {
      pushToast({ kind: "info", title: t("settings.accounts.enterEmailFirst") });
      return;
    }
    const password = await askText({ title: t("settings.accounts.voicePasswordTitle"), secret: true, submitLabel: t("common.enter") });
    if (!password) return;
    setFvBusy(true);
    try {
      const st = await api.friendoLogin("", s.friendoVoiceEmail, password);
      profile.value = st.profile;
      friends.value = st.friends;
      voiceCall.value = st.voiceCall;
      pushToast({ kind: "social", title: t("settings.accounts.connectedVoice"), body: st.profile.displayName });
    } catch (e) {
      pushToast({ kind: "error", title: t("settings.accounts.loginFailed"), body: localizeError(e) });
    } finally {
      setFvBusy(false);
    }
  };

  const saveApiSecret = (secretKey: string, label: string, val: string) => {
    const trimmed = val.trim();
    api
      .setSecret(secretKey, trimmed)
      .then((keys) => {
        setSecretKeys(keys);
        pushToast({ kind: "success", title: trimmed ? t("settings.accounts.secretSaved", { label }) : t("settings.accounts.secretDeleted", { label }) });
        if (trimmed && api.isTauriRuntime() && games.value.length > 0) {
          void fillMissingArt(true);
        }
      })
      .catch((e) => pushToast({ kind: "error", title: t("common.couldNotSave"), body: localizeError(e) }));
  };

  const hasSecret = (k: string) => secretKeys.includes(k);

  return (
    <div class="onboarding">
      <div class="ob-card panel-strong">
        <ol class="ob-steps" aria-label={t("onboarding.stepsAria")}>
          {STEP_KEYS.map((key, i) => (
            <li key={key} data-state={i < step ? "done" : i === step ? "now" : "next"}>
              <span class="t-num">{i < step ? <Check /> : i + 1}</span>
              {t(key)}
            </li>
          ))}
        </ol>
        <div class="ob-body" key={step}>
          {step === 0 && (
            <>
              <h1 class="t-section">{t("onboarding.welcomeTitle")}</h1>
              <p class="t-body ob-lead">{t("onboarding.welcomeLead")}</p>
              <FormSection title={t("onboarding.profileSection")}>
                <PickerRow
                  id="ob:language"
                  icon={Globe}
                  label={t("settings.system.languageLabel")}
                  value={s.language}
                  options={languageOptions()}
                  autoFocus
                  onChange={(v) => void updateSettingsPatch({ language: v })}
                />
                <TextRow
                  id="ob:name"
                  icon={UserRound}
                  label={t("onboarding.nameLabel")}
                  placeholder={t("common.playerDefault")}
                  value={s.profileDisplayName}
                  onChange={(v) => void updateSettingsPatch({ profileDisplayName: v.trim() || t("common.playerDefault") })}
                />
                <ToggleRow
                  id="ob:fullscreen"
                  label={t("onboarding.startFullscreen")}
                  desc={t("onboarding.startFullscreenDesc")}
                  value={s.startFullscreen}
                  onChange={(v) => {
                    void setFullscreen(v);
                    void updateSettingsPatch({ startFullscreen: v });
                  }}
                />
              </FormSection>
            </>
          )}
          {step === 1 && (
            <>
              <h1 class="t-section">{t("onboarding.themeTitle")}</h1>
              <p class="t-body ob-lead">{t("onboarding.themeLead")}</p>
              <div class="theme-gallery">
                {FACTORY_THEMES.map((th, i) => (
                  <ThemePick
                    key={th.id}
                    id={th.id}
                    name={themeName(th)}
                    desc={themeDescription(th)}
                    active={resolvedTheme.value.manifest.id === th.id}
                    autoFocus={i === 0}
                    onPick={() => {
                      if (settings.value.themeId !== th.id) {
                        void updateSettingsPatch({ themeId: th.id, themeVariant: "" });
                      }
                    }}
                  />
                ))}
              </div>
            </>
          )}
          {step === 2 && (
            <>
              <h1 class="t-section">{t("settings.section.controle")}</h1>
              <ControllerTest
                seen={seen}
                testing={testingPad}
                onToggle={() => {
                  setTestingPad((prev) => {
                    if (!prev) setSeen(new Set());
                    return !prev;
                  });
                }}
              />
              <FormSection title={t("onboarding.preferencesSection")}>
                <PickerRow
                  id="ob:glyphs"
                  label={t("settings.controller.glyphs")}
                  value={s.glyphStyle}
                  disabled={testingPad}
                  options={[
                    { id: "auto", label: t("settings.controller.glyphs.auto") },
                    { id: "xbox", label: "Xbox" },
                    { id: "playstation", label: "PlayStation" },
                    { id: "switch", label: "Nintendo" },
                  ]}
                  onChange={(v) => void updateSettingsPatch({ glyphStyle: v })}
                />
                <ToggleRow
                  id="ob:swap"
                  label={t("onboarding.swapAB")}
                  value={s.swapConfirmBack}
                  disabled={testingPad}
                  onChange={(v) => void updateSettingsPatch({ swapConfirmBack: v })}
                />
              </FormSection>
            </>
          )}
          {step === 3 && (
            <>
              <h1 class="t-section">{t("onboarding.gamesTitle")}</h1>
              <p class="t-body ob-lead">
                {isScanning.value ? t("shell.scanningLibraries") : t("onboarding.gamesFoundSoFar", { count: games.value.length })}
              </p>
              <FormSection title={t("settings.section.bibliotecas")}>
                <ActionRow id="ob:scan" icon={RefreshCw} label={t("onboarding.scanAgain")} autoFocus disabled={isScanning.value} onConfirm={() => void scanLibraries()} />
                <ActionRow
                  id="ob:roms"
                  icon={FolderPlus}
                  label={t("settings.libraries.addRomsFolder")}
                  desc={t("onboarding.addRomsDesc")}
                  onConfirm={async () => {
                    const path = await api.pickFolder();
                    if (!path) return;
                    const roots = await api.listLibraryRoots();
                    const saved = await api.saveLibraryRoots([
                      ...roots,
                      {
                        id: `user:${Date.now()}`,
                        path,
                        kind: "roms",
                        label: path.split(/[\\/]/).pop() ?? path,
                        forcedPlatformId: null,
                        recursive: true,
                      },
                    ]);
                    setRomRoots(saved.filter((r) => r.kind === "roms"));
                    pushToast({ kind: "success", title: t("onboarding.romsAdded"), body: path });
                    void scanLibraries({ queueIfBusy: true });
                  }}
                />
                <ToggleRow
                  id="ob:scrape"
                  label={t("onboarding.autoScrape")}
                  value={s.autoScrapeAfterScan}
                  onChange={(v) => void updateSettingsPatch({ autoScrapeAfterScan: v })}
                />
              </FormSection>
              {romRoots.length > 0 && (
                <FormSection title={t("onboarding.monitoredRoms")}>
                  <div class="ob-roots">
                    {romRoots.map((r) => (
                      <div key={r.id} class="ob-root-pill">
                        <span>{r.label}</span>
                        <span class="ob-root-path">{r.path}</span>
                      </div>
                    ))}
                  </div>
                </FormSection>
              )}
            </>
          )}
          {step === 4 && (
            <>
              <h1 class="t-section">{t("onboarding.accountsTitle")}</h1>
              <p class="t-body ob-lead">{t("onboarding.accountsLead")}</p>
              <FormSection title="Discord">
                <ToggleRow id="ob:discord" label={t("onboarding.discordToggle")} value={s.discordRpcEnabled} autoFocus onChange={(v) => void updateSettingsPatch({ discordRpcEnabled: v })} />
              </FormSection>
              <FormSection
                title={t("nav.voice")}
                desc={profile.value.connectedFriendoVoice ? t("settings.accounts.connectedAs", { name: profile.value.displayName }) : t("onboarding.voiceDesc")}
              >
                {!profile.value.connectedFriendoVoice && (
                  <>
                    <ActionRow
                      id="ob:fv:app"
                      icon={Link2}
                      label={fvBusy ? t("settings.accounts.connecting") : t("settings.accounts.connectFromApp")}
                      desc={fvInstalled ? t("settings.accounts.appDetectedDesc") : t("settings.accounts.appFallbackDesc")}
                      disabled={fvBusy}
                      onConfirm={() => void connectFromApp()}
                    />
                    <TextRow id="ob:fv:email" label={t("settings.accounts.email")} placeholder={t("onboarding.emailPlaceholder")} value={s.friendoVoiceEmail} onChange={(v) => void updateSettingsPatch({ friendoVoiceEmail: v.trim() })} />
                    <ActionRow id="ob:fv:login" icon={LogIn} label={fvBusy ? t("settings.accounts.signingIn") : t("settings.accounts.signInEmailPassword")} disabled={fvBusy || !s.friendoVoiceEmail.trim()} onConfirm={() => void login()} />
                  </>
                )}
              </FormSection>
              <FormSection title={t("settings.accounts.metadataSection")} desc={t("onboarding.metadataDesc")}>
                <ToggleRow
                  id="ob:proxy"
                  label={t("onboarding.sharedProxy")}
                  desc={t("onboarding.sharedProxyDesc")}
                  value={s.sharedMetadataProxyEnabled}
                  onChange={(v) => void updateSettingsPatch({ sharedMetadataProxyEnabled: v })}
                />
                <TextRow
                  id="ob:sgdb"
                  icon={KeyRound}
                  label={t("onboarding.sgdbKey")}
                  placeholder={t("common.notProvided")}
                  value={hasSecret("steamgriddb_key") ? t("common.saved") : ""}
                  secret
                  onChange={(v) => saveApiSecret("steamgriddb_key", t("onboarding.sgdbKey"), v)}
                />
                <ActionRow
                  id="ob:sgdb:help"
                  icon={HelpCircle}
                  label={t("settings.accounts.howToSgdb")}
                  desc={t("onboarding.sgdbHelpDesc")}
                  hint={t("common.viewGuide")}
                  onConfirm={showSteamGridDbGuide}
                />
                <TextRow
                  id="ob:igdb:id"
                  icon={KeyRound}
                  label="IGDB Client ID"
                  placeholder={t("common.notProvidedMasc")}
                  value={hasSecret("igdb_client_id") ? t("common.saved") : ""}
                  secret
                  onChange={(v) => saveApiSecret("igdb_client_id", "IGDB Client ID", v)}
                />
                <TextRow
                  id="ob:igdb:secret"
                  icon={KeyRound}
                  label="IGDB Client Secret"
                  placeholder={t("common.notProvidedMasc")}
                  value={hasSecret("igdb_client_secret") ? t("common.saved") : ""}
                  secret
                  onChange={(v) => saveApiSecret("igdb_client_secret", "IGDB Client Secret", v)}
                />
                <ActionRow
                  id="ob:igdb:help"
                  icon={HelpCircle}
                  label={t("settings.accounts.howToIgdb")}
                  desc={t("onboarding.igdbHelpDesc")}
                  hint={t("common.viewGuide")}
                  onConfirm={showIgdbGuide}
                />
              </FormSection>
              <FormSection title="RetroAchievements">
                <TextRow id="ob:ra:user" label={t("settings.accounts.username")} value={s.raUsername} onChange={(v) => void updateSettingsPatch({ raUsername: v.trim(), raEnabled: Boolean(v.trim()) })} />
                <TextRow
                  id="ob:ra:key"
                  label={t("settings.accounts.webApiKey")}
                  placeholder={t("common.notProvided")}
                  value={hasSecret("ra_api_key") ? t("common.saved") : ""}
                  secret
                  onChange={(v) => saveApiSecret("ra_api_key", t("onboarding.raKey"), v)}
                />
              </FormSection>
            </>
          )}
        </div>
        <div class="ob-nav">
          {step === 0 ? (
            <Button id="ob:skip" group="ob-nav" label={t("onboarding.skip")} onConfirm={finish} />
          ) : (
            <Button id="ob:prev" group="ob-nav" label={t("common.previous")} icon={ArrowLeft} disabled={testingPad} onConfirm={() => go(-1)} />
          )}
          <Button
            id="ob:next"
            group="ob-nav"
            label={step === STEP_KEYS.length - 1 ? t("onboarding.start") : t("common.next")}
            icon={step === STEP_KEYS.length - 1 ? Check : ArrowRight}
            variant="primary"
            disabled={testingPad}
            onConfirm={() => go(1)}
          />
        </div>
      </div>
    </div>
  );
}
