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
import { languageOptions, t } from "../../i18n";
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
import { FACTORY_THEMES } from "../../theme/manifest";
import { Button } from "../../ui/controls";
import { ActionRow, FormSection, PickerRow, TextRow, ToggleRow } from "../../ui/form";
import { Glyph } from "../../ui/Glyph";
import { useHints } from "../../ui/hints";
import { askText } from "../../ui/keyboard";
import { pushToast } from "../../ui/toast";
import { scanLibraries } from "../games/gameActions";
import { showIgdbGuide, showSteamGridDbGuide } from "./apiGuides";

const STEPS = ["Perfil", "Tema", "Controle", "Bibliotecas", "Contas"];

function ThemePick(p: { id: string; name: string; desc: string; active: boolean; autoFocus?: boolean; onPick: () => void }) {
  // Only apply the theme when explicitly confirmed (A / Enter / click), never while scrolling focus.
  const { ref, props } = useFocusable<HTMLButtonElement>({
    id: `ob:theme:${p.id}`,
    group: "ob-themes",
    autoFocus: p.autoFocus,
    onConfirm: p.onPick,
  });
  return (
    <button ref={ref} {...props} type="button" class="theme-card ob-theme" aria-pressed={p.active} data-hint-confirm="Aplicar tema">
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
          {testing
            ? "Modo de teste ativo: aperte qualquer botão do controle. Aperte B duas vezes rápido, Esc ou clique em Encerrar teste."
            : "Clique em Testar controle para testar todos os botões sem mexer no menu."}
        </p>
        <Button
          id="ob:test-pad"
          icon={Gamepad2}
          label={testing ? "Encerrar teste" : "Testar controle"}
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
          ? `Controle detectado: ${padFamily.value === "playstation" ? "PlayStation" : padFamily.value === "switch" ? "Nintendo" : "Xbox"}`
          : "Nenhum controle usado ainda — o teclado também funciona."}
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
      ? [{ action: "back", label: "2× B ou Esc: sair do teste" }]
      : [
          { action: "start", label: step === STEPS.length - 1 ? "Concluir" : "Próximo" },
          ...(step > 0 ? [{ action: "back" as const, label: "Anterior" }] : []),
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
      pushToast({ kind: "social", title: "Conectado ao Friendo Voice", body: st.profile.displayName });
    } catch (e) {
      pushToast({ kind: "error", title: "Não foi possível importar do app", body: String(e) });
    } finally {
      setFvBusy(false);
    }
  };

  const login = async () => {
    if (!s.friendoVoiceEmail.trim()) {
      pushToast({ kind: "info", title: "Informe o e-mail primeiro" });
      return;
    }
    const password = await askText({ title: "Senha do Friendo Voice", secret: true, submitLabel: "Entrar" });
    if (!password) return;
    setFvBusy(true);
    try {
      const st = await api.friendoLogin("", s.friendoVoiceEmail, password);
      profile.value = st.profile;
      friends.value = st.friends;
      voiceCall.value = st.voiceCall;
      pushToast({ kind: "social", title: "Conectado ao Friendo Voice", body: st.profile.displayName });
    } catch (e) {
      pushToast({ kind: "error", title: "Não foi possível entrar", body: String(e) });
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
        pushToast({ kind: "success", title: trimmed ? `${label} salva` : `${label} apagada` });
        if (trimmed && api.isTauriRuntime() && games.value.length > 0) {
          void fillMissingArt(true);
        }
      })
      .catch((e) => pushToast({ kind: "error", title: "Não foi possível salvar", body: String(e) }));
  };

  const hasSecret = (k: string) => secretKeys.includes(k);

  return (
    <div class="onboarding">
      <div class="ob-card panel-strong">
        <ol class="ob-steps" aria-label="Passos">
          {STEPS.map((name, i) => (
            <li key={name} data-state={i < step ? "done" : i === step ? "now" : "next"}>
              <span class="t-num">{i < step ? <Check /> : i + 1}</span>
              {name}
            </li>
          ))}
        </ol>
        <div class="ob-body" key={step}>
          {step === 0 && (
            <>
              <h1 class="t-section">Bem-vindo ao Friendo Launcher</h1>
              <p class="t-body ob-lead">Seus jogos do PC, de todas as lojas e emuladores, num lugar feito para a TV e o controle.</p>
              <FormSection title="Perfil e tela">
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
                  label="Como você quer ser chamado?"
                  placeholder="Jogador"
                  value={s.profileDisplayName}
                  onChange={(v) => void updateSettingsPatch({ profileDisplayName: v.trim() || "Jogador" })}
                />
                <ToggleRow
                  id="ob:fullscreen"
                  label="Iniciar em tela cheia"
                  desc="Você pode alternar depois com F11 ou em Ajustes › Tela"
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
              <h1 class="t-section">Escolha um tema</h1>
              <p class="t-body ob-lead">Selecione um tema e pressione A (ou clique) para aplicar. Dá para trocar depois com START.</p>
              <div class="theme-gallery">
                {FACTORY_THEMES.map((t, i) => (
                  <ThemePick
                    key={t.id}
                    id={t.id}
                    name={t.name}
                    desc={t.description}
                    active={resolvedTheme.value.manifest.id === t.id}
                    autoFocus={i === 0}
                    onPick={() => {
                      if (settings.value.themeId !== t.id) {
                        void updateSettingsPatch({ themeId: t.id, themeVariant: "" });
                      }
                    }}
                  />
                ))}
              </div>
            </>
          )}
          {step === 2 && (
            <>
              <h1 class="t-section">Controle</h1>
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
              <FormSection title="Preferências">
                <PickerRow
                  id="ob:glyphs"
                  label="Ícones dos botões"
                  value={s.glyphStyle}
                  disabled={testingPad}
                  options={[
                    { id: "auto", label: "Do controle em uso" },
                    { id: "xbox", label: "Xbox" },
                    { id: "playstation", label: "PlayStation" },
                    { id: "switch", label: "Nintendo" },
                  ]}
                  onChange={(v) => void updateSettingsPatch({ glyphStyle: v })}
                />
                <ToggleRow
                  id="ob:swap"
                  label="Trocar A e B (estilo Nintendo)"
                  value={s.swapConfirmBack}
                  disabled={testingPad}
                  onChange={(v) => void updateSettingsPatch({ swapConfirmBack: v })}
                />
              </FormSection>
            </>
          )}
          {step === 3 && (
            <>
              <h1 class="t-section">Seus jogos</h1>
              <p class="t-body ob-lead">
                {isScanning.value ? "Procurando nas lojas, emuladores e pastas de ROMs…" : `${games.value.length} jogos encontrados até agora.`}
              </p>
              <FormSection title="Bibliotecas">
                <ActionRow id="ob:scan" icon={RefreshCw} label="Procurar de novo" autoFocus disabled={isScanning.value} onConfirm={() => void scanLibraries()} />
                <ActionRow
                  id="ob:roms"
                  icon={FolderPlus}
                  label="Adicionar pasta de ROMs"
                  desc="Pode escolher pastas em qualquer disco (C:, D:, E:…)"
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
                    pushToast({ kind: "success", title: "Pasta de ROMs adicionada", body: path });
                    void scanLibraries({ queueIfBusy: true });
                  }}
                />
                <ToggleRow
                  id="ob:scrape"
                  label="Baixar capas, wallpapers e artes ao sincronizar"
                  value={s.autoScrapeAfterScan}
                  onChange={(v) => void updateSettingsPatch({ autoScrapeAfterScan: v })}
                />
              </FormSection>
              {romRoots.length > 0 && (
                <FormSection title="Pastas de ROMs monitoradas">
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
              <h1 class="t-section">Contas e integrações (opcional)</h1>
              <p class="t-body ob-lead">Tudo aqui é opcional e pode ser configurado depois em Ajustes › Contas. Nos campos de texto você pode usar Ctrl+V para colar.</p>
              <FormSection title="Discord">
                <ToggleRow id="ob:discord" label="Mostrar o jogo atual no Discord" value={s.discordRpcEnabled} autoFocus onChange={(v) => void updateSettingsPatch({ discordRpcEnabled: v })} />
              </FormSection>
              <FormSection
                title="Friendo Voice"
                desc={profile.value.connectedFriendoVoice ? `Conectado como ${profile.value.displayName}` : "Amigos, salas de voz e perfil sincronizado"}
              >
                {!profile.value.connectedFriendoVoice && (
                  <>
                    <ActionRow
                      id="ob:fv:app"
                      icon={Link2}
                      label={fvBusy ? "Conectando…" : "Conectar pelo app Friendo Voice instalado"}
                      desc={fvInstalled ? "App detectado neste PC — importa sua sessão em 1 clique" : "Usa a conta já logada no aplicativo Friendo Voice (se instalado)"}
                      disabled={fvBusy}
                      onConfirm={() => void connectFromApp()}
                    />
                    <TextRow id="ob:fv:email" label="E-mail" placeholder="voce@exemplo.com" value={s.friendoVoiceEmail} onChange={(v) => void updateSettingsPatch({ friendoVoiceEmail: v.trim() })} />
                    <ActionRow id="ob:fv:login" icon={LogIn} label={fvBusy ? "Entrando…" : "Entrar com e-mail e senha"} disabled={fvBusy || !s.friendoVoiceEmail.trim()} onConfirm={() => void login()} />
                  </>
                )}
              </FormSection>
              <FormSection title="Artes e metadados (SteamGridDB e IGDB)" desc="Já vem ativo pelo serviço compartilhado! Só preencha abaixo se preferir usar suas próprias chaves.">
                <ToggleRow
                  id="ob:proxy"
                  label="Serviço compartilhado (SteamGridDB + IGDB)"
                  desc="Baixa capas, wallpapers, logos, banners, notas e trailers automaticamente"
                  value={s.sharedMetadataProxyEnabled}
                  onChange={(v) => void updateSettingsPatch({ sharedMetadataProxyEnabled: v })}
                />
                <TextRow
                  id="ob:sgdb"
                  icon={KeyRound}
                  label="Chave do SteamGridDB"
                  placeholder="Não informada"
                  value={hasSecret("steamgriddb_key") ? "salva" : ""}
                  secret
                  onChange={(v) => saveApiSecret("steamgriddb_key", "Chave do SteamGridDB", v)}
                />
                <ActionRow
                  id="ob:sgdb:help"
                  icon={HelpCircle}
                  label="Como pegar a chave do SteamGridDB?"
                  desc="Explica para que serve e abre a página oficial"
                  hint="Ver guia"
                  onConfirm={showSteamGridDbGuide}
                />
                <TextRow
                  id="ob:igdb:id"
                  icon={KeyRound}
                  label="IGDB Client ID"
                  placeholder="Não informado"
                  value={hasSecret("igdb_client_id") ? "salva" : ""}
                  secret
                  onChange={(v) => saveApiSecret("igdb_client_id", "IGDB Client ID", v)}
                />
                <TextRow
                  id="ob:igdb:secret"
                  icon={KeyRound}
                  label="IGDB Client Secret"
                  placeholder="Não informado"
                  value={hasSecret("igdb_client_secret") ? "salva" : ""}
                  secret
                  onChange={(v) => saveApiSecret("igdb_client_secret", "IGDB Client Secret", v)}
                />
                <ActionRow
                  id="ob:igdb:help"
                  icon={HelpCircle}
                  label="Como pegar as chaves da IGDB?"
                  desc="Explica para que serve e abre o console da Twitch"
                  hint="Ver guia"
                  onConfirm={showIgdbGuide}
                />
              </FormSection>
              <FormSection title="RetroAchievements">
                <TextRow id="ob:ra:user" label="Usuário" value={s.raUsername} onChange={(v) => void updateSettingsPatch({ raUsername: v.trim(), raEnabled: Boolean(v.trim()) })} />
                <TextRow
                  id="ob:ra:key"
                  label="Chave da Web API"
                  placeholder="Não informada"
                  value={hasSecret("ra_api_key") ? "salva" : ""}
                  secret
                  onChange={(v) => saveApiSecret("ra_api_key", "Chave do RetroAchievements", v)}
                />
              </FormSection>
            </>
          )}
        </div>
        <div class="ob-nav">
          {step === 0 ? (
            <Button id="ob:skip" group="ob-nav" label="Pular" onConfirm={finish} />
          ) : (
            <Button id="ob:prev" group="ob-nav" label="Anterior" icon={ArrowLeft} disabled={testingPad} onConfirm={() => go(-1)} />
          )}
          <Button
            id="ob:next"
            group="ob-nav"
            label={step === STEPS.length - 1 ? "Começar" : "Próximo"}
            icon={step === STEPS.length - 1 ? Check : ArrowRight}
            variant="primary"
            disabled={testingPad}
            onConfirm={() => go(1)}
          />
        </div>
      </div>
    </div>
  );
}
