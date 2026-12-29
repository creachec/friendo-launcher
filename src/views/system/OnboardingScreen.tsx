import { useEffect, useRef, useState } from "preact/hooks";
import {
  ArrowLeft,
  ArrowRight,
  Check,
  FolderDown,
  FolderPlus,
  Gamepad2,
  Globe,
  HelpCircle,
  KeyRound,
  Keyboard,
  Link2,
  LogIn,
  RefreshCw,
  Sofa,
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
import { closeScreen, pushScreen } from "../../nav/router";
import { inputSource, padFamily } from "../../nav/input";
import { setFullscreen } from "../../nav/window";
import {
  fillMissingArt,
  games,
  isScanning,
  libraryGames,
  profile,
  resolvedTheme,
  resolveGameArtwork,
  settings,
  updateSettingsPatch,
} from "../../state/appStore";
import { downloads } from "../../state/downloads";
import { useVoiceSignIn, VoiceGate } from "../../social/VoiceGate";
import { FACTORY_THEMES } from "../../theme/manifest";
import { Button } from "../../ui/controls";
import { ActionRow, FormSection, PickerRow, TextRow, ToggleRow } from "../../ui/form";
import { Glyph } from "../../ui/Glyph";
import { Mark } from "../../ui/Mark";
import { useHints } from "../../ui/hints";
import { pushToast } from "../../ui/toast";
import { scanLibraries } from "../games/gameActions";
import { showIgdbGuide, showSteamGridDbGuide } from "./apiGuides";
import { ThemeCard } from "./SettingsScreen";
import "../../ui/boot.css";

const STEPS = ["place", "theme", "you", "games", "voice", "accounts"] as const;

/** Where the person plays decides the theme that suits it. Both can change later. */
function PlacePick(p: { id: string; art: string; icon: typeof Sofa; title: string; text: string; autoFocus?: boolean; onPick: () => void }) {
  const { ref, props } = useFocusable<HTMLButtonElement>({ id: `ob:place:${p.id}`, group: "ob-places", autoFocus: p.autoFocus, onConfirm: p.onPick });
  const Icon = p.icon;
  return (
    <button ref={ref} {...props} type="button" class="onb-place" data-hint-confirm={t("common.select")}>
      <img src={`/art/${p.art}.webp`} alt="" draggable={false} />
      <span><strong><Icon />{p.title}</strong><small>{p.text}</small></span>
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

/** First run: six short steps, all with the controller or keyboard/mouse. */
export function OnboardingScreen({ entry }: ScreenProps) {
  const [step, setStep] = useState(0);
  const [seen, setSeen] = useState<Set<Action>>(new Set());
  const [testingPad, setTestingPad] = useState(false);
  const [romRoots, setRomRoots] = useState<LibraryRoot[]>([]);
  const [secretKeys, setSecretKeys] = useState<string[]>([]);
  const voice = useVoiceSignIn();
  const lastBackTapRef = useRef(0);
  const s = settings.value;

  const finish = (withTour = true) => {
    setTestingPad(false);
    void updateSettingsPatch({ onboardingComplete: true });
    closeScreen(entry.key);
    if (withTour) pushScreen("tour", {}, { overlay: true });
  };
  const at = STEPS[step];
  const go = (d: number) => {
    setTestingPad(false);
    const next = step + d;
    if (next < 0) return;
    if (next >= STEPS.length) finish();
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
    if (at === "you" && testingPad) {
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
    at === "you" && testingPad
      ? [{ action: "back", label: t("onboarding.exitTestHint") }]
      : [
          { action: "start", label: step === STEPS.length - 1 ? t("common.finish") : t("common.next") },
          ...(step > 0 ? [{ action: "back" as const, label: t("common.previous") }] : []),
        ],
  );

  useEffect(() => {
    if (at === "games") {
      void api
        .listLibraryRoots()
        .then((roots) => setRomRoots(roots.filter((r) => r.kind === "roms")))
        .catch(() => {});
      if (games.value.length === 0 && api.isTauriRuntime()) void scanLibraries();
    }
    if (at === "accounts") void api.listSecretKeys().then(setSecretKeys).catch(() => {});
  }, [at]);

  const pickedPlace = useRef<string | null>(null);
  const pickPlace = (themeId: string) => {
    // Coming back to this step must not throw away a theme picked by hand.
    if (pickedPlace.current !== themeId) {
      pickedPlace.current = themeId;
      if (settings.peek().themeId !== themeId) void updateSettingsPatch({ themeId, themeVariant: "", layoutOverride: "" });
    }
    setStep(1);
  };
  const pickDownloads = async () => {
    const folder = await api.pickFolder();
    if (!folder) return;
    const { maxActive, limitKbps } = downloads.peek();
    try {
      downloads.value = await api.saveDownloadSettings(folder, maxActive, limitKbps);
    } catch (e) {
      pushToast({ kind: "error", title: t("common.couldNotSave"), body: localizeError(e) });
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

  const covers = (() => {
    if (at !== "games") return [];
    const out: string[] = [];
    const seen = new Set<string>();
    for (const g of libraryGames.value) {
      const art = resolveGameArtwork(g, "card");
      if (art && !seen.has(art)) {
        seen.add(art);
        out.push(art);
        if (out.length >= 26) break;
      }
    }
    return out;
  })();
  const connected = profile.value.connectedFriendoVoice;
  return (
    <div class="onb" data-step={step}>
      <i class="onb-ribbon" aria-hidden="true" />
      <header class="onb-head">
        <span class="onb-brand"><Mark />Friendo Launcher</span>
        <ol class="onb-steps" aria-label={t("onboarding.stepsAria")}>
          {STEPS.map((id, i) => (
            <li key={id} data-state={i < step ? "done" : i === step ? "now" : "next"} aria-current={i === step ? "step" : undefined}>{t(`onboarding.step.${id}`)}</li>
          ))}
        </ol>
        <Button id="ob:skip" group="ob-head" label={t("onboarding.skip")} onConfirm={() => finish(false)} />
      </header>
      <div class={`onb-body ${at === "place" || at === "voice" ? "center" : ""}`} key={step} data-focus-region="content" data-scroll-pad-y="3rem">
        {at === "place" && (
          <>
            <h1 class="onb-title">{t("onboarding.placeTitle")}</h1>
            <p class="onb-lead">{t("onboarding.placeLead")}</p>
            <div class="onb-places">
              <PlacePick id="desk" art="desk" icon={Keyboard} title={t("onboarding.desk")} text={t("onboarding.deskText")} autoFocus={inputSource.peek() !== "gamepad"} onPick={() => pickPlace("mesa")} />
              <PlacePick id="sofa" art="sofa" icon={Sofa} title={t("onboarding.sofa")} text={t("onboarding.sofaText")} autoFocus={inputSource.peek() === "gamepad"} onPick={() => pickPlace("palco")} />
            </div>
            <div class="onb-lang">
                <PickerRow
                  id="ob:language"
                  icon={Globe}
                  label={t("settings.system.languageLabel")}
                  value={s.language}
                  options={languageOptions()}
                  onChange={(v) => void updateSettingsPatch({ language: v })}
                />
            </div>
          </>
        )}
        {at === "theme" && (
          <>
            <h1 class="onb-title">{t("onboarding.themeTitle")}</h1>
            <p class="onb-lead">{t("onboarding.themeLead")}</p>
            <div class="theme-gallery">
              {FACTORY_THEMES.map((th) => (
                <ThemeCard key={th.id} theme={th} active={resolvedTheme.value.manifest.id === th.id} autoFocus={resolvedTheme.value.manifest.id === th.id} />
              ))}
            </div>
          </>
        )}
        {at === "you" && (
          <>
            <h1 class="onb-title">{t("onboarding.youTitle")}</h1>
            <p class="onb-lead">{t("onboarding.youLead")}</p>
            <div class="onb-cols">
              <FormSection title={t("onboarding.profileSection")}>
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
              <div>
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
              </div>
            </div>
          </>
        )}
        {at === "games" && (
          <>
            <h1 class="onb-title">{t("onboarding.gamesTitle")}</h1>
            <p class="onb-lead">
              {isScanning.value ? t("shell.scanningLibraries") : t("onboarding.gamesFoundSoFar", { count: games.value.length })}
            </p>
            <div class="onb-cols">
              <div>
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
              <FormSection title={t("nav.getGames")} desc={t("onboarding.downloadsDesc")}>
                <ActionRow id="ob:downloads" icon={FolderDown} label={t("onboarding.downloadsFolder")} desc={downloads.value.folder || undefined} onConfirm={() => void pickDownloads()} />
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
              </div>
              {covers.length > 0 && <div class="onb-covers" aria-hidden="true">{covers.map((src, i) => <img key={src} src={src} alt="" loading="lazy" style={{ animationDelay: `${i * 30}ms` }} />)}</div>}
            </div>
          </>
        )}
        {at === "voice" && (connected ? (
          <>
            <h1 class="onb-title">{t("onboarding.voiceInTitle", { name: profile.value.displayName })}</h1>
            <p class="onb-lead">{t("onboarding.voiceInLead")}</p>
          </>
        ) : (
          <>
            <VoiceGate compact autoFocus />
            <FormSection title={t("voiceGate.haveAccount")}>
              {voice.installed && (
                <ActionRow id="ob:fv:app" icon={Link2} label={voice.busy ? t("settings.accounts.connecting") : t("settings.accounts.connectFromApp")} desc={t("settings.accounts.appDetectedDesc")} disabled={voice.busy} onConfirm={() => void voice.fromApp()} />
              )}
              <TextRow id="ob:fv:email" label={t("settings.accounts.email")} placeholder={t("onboarding.emailPlaceholder")} value={s.friendoVoiceEmail} onChange={(v) => void updateSettingsPatch({ friendoVoiceEmail: v.trim() })} />
              <ActionRow id="ob:fv:login" icon={LogIn} label={voice.busy ? t("settings.accounts.signingIn") : t("settings.accounts.signInEmailPassword")} disabled={voice.busy || !s.friendoVoiceEmail.trim()} onConfirm={() => void voice.withEmail()} />
            </FormSection>
          </>
        ))}
        {at === "accounts" && (
          <>
            <h1 class="onb-title">{t("onboarding.accountsTitle")}</h1>
            <p class="onb-lead">{t("onboarding.accountsLead")}</p>
            <div class="onb-cols">
              <div>
              <FormSection title="Discord">
                <ToggleRow id="ob:discord" label={t("onboarding.discordToggle")} value={s.discordRpcEnabled} autoFocus onChange={(v) => void updateSettingsPatch({ discordRpcEnabled: v })} />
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
              </div>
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
            </div>
          </>
        )}
      </div>
      <div class="onb-nav" data-focus-region="nav">
        {step > 0 && <Button id="ob:prev" group="ob-nav" label={t("common.previous")} icon={ArrowLeft} disabled={testingPad} onConfirm={() => go(-1)} />}
        <Button
          id="ob:next"
          group="ob-nav"
          label={step === STEPS.length - 1 ? t("onboarding.start") : t("common.next")}
          icon={step === STEPS.length - 1 ? Check : ArrowRight}
          variant="primary"
          disabled={testingPad}
          onConfirm={() => go(1)}
        />
      </div>
    </div>
  );
}
