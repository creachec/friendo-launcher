import { useEffect, useState } from "preact/hooks";
import { ArrowLeft, ArrowRight, Check, FolderPlus, LogIn, RefreshCw, UserRound } from "lucide-preact";
import type { ScreenProps } from "../../shell/Outlet";
import type { Action } from "../../nav/actions";
import * as api from "../../api/tauri";
import { useScreenActions } from "../../nav/dispatch";
import { useFocusable } from "../../nav/focus";
import { closeScreen } from "../../nav/router";
import { inputSource, padFamily } from "../../nav/input";
import { friends, games, isScanning, profile, resolvedTheme, settings, updateSettingsPatch, voiceCall } from "../../state/appStore";
import { FACTORY_THEMES } from "../../theme/manifest";
import { Button } from "../../ui/controls";
import { ActionRow, FormSection, PickerRow, TextRow, ToggleRow } from "../../ui/form";
import { setFullscreen } from "../../nav/window";
import { Glyph } from "../../ui/Glyph";
import { useHints } from "../../ui/hints";
import { askText } from "../../ui/keyboard";
import { pushToast } from "../../ui/toast";
import { scanLibraries } from "../games/gameActions";

const STEPS = ["Perfil", "Tema", "Controle", "Bibliotecas", "Contas"];

function ThemePick(p: { id: string; name: string; desc: string; active: boolean; autoFocus?: boolean; onPick: () => void }) {
  const { ref, props } = useFocusable<HTMLButtonElement>({ id: `ob:theme:${p.id}`, group: "ob-themes", autoFocus: p.autoFocus, onConfirm: p.onPick, onFocus: p.onPick });
  return (
    <button ref={ref} {...props} type="button" class="theme-card ob-theme" aria-pressed={p.active} data-hint-confirm="Escolher">
      <span class="theme-name">{p.name}</span>
      <span class="t-caption">{p.desc}</span>
    </button>
  );
}

const TEST_BUTTONS: Action[] = ["confirm", "back", "options", "search", "lb", "rb", "lt", "rt", "select", "start"];

function ControllerTest({ seen }: { seen: Set<Action> }) {
  return (
    <div class="ob-pad">
      <p class="t-body">Aperte cada botão do controle. Os que funcionarem acendem.</p>
      <div class="ob-buttons">
        {TEST_BUTTONS.map((b) => (
          <span key={b} class="ob-button" data-on={seen.has(b) ? "" : undefined}>
            <Glyph action={b} />
          </span>
        ))}
      </div>
      <p class="t-caption">
        {inputSource.value === "gamepad" ? `Controle detectado: ${padFamily.value === "playstation" ? "PlayStation" : padFamily.value === "switch" ? "Nintendo" : "Xbox"}` : "Nenhum controle usado ainda — o teclado também funciona."}
      </p>
    </div>
  );
}

/** First run: five short steps, all with the controller. */
export function OnboardingScreen({ entry }: ScreenProps) {
  const [step, setStep] = useState(0);
  const [seen, setSeen] = useState<Set<Action>>(new Set());
  const s = settings.value;
  const finish = () => {
    void updateSettingsPatch({ onboardingComplete: true });
    closeScreen(entry.key);
  };
  const go = (d: number) => {
    const next = step + d;
    if (next < 0) return;
    if (next >= STEPS.length) finish();
    else setStep(next);
  };

  useScreenActions((a) => {
    if (step === 2 && TEST_BUTTONS.includes(a)) {
      setSeen((prev) => new Set(prev).add(a));
      // Only tested here: A still presses the focused button, B and START still navigate.
      if (a !== "confirm" && a !== "back" && a !== "start") return true;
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
  useHints([
    { action: "start", label: step === STEPS.length - 1 ? "Concluir" : "Próximo" },
    ...(step > 0 ? [{ action: "back" as const, label: "Anterior" }] : []),
  ]);
  useEffect(() => {
    if (step === 3 && games.value.length === 0 && api.isTauriRuntime()) void scanLibraries();
  }, [step]);

  const login = async () => {
    if (!s.friendoVoiceApiUrl.trim()) {
      pushToast({ kind: "info", title: "Informe o servidor primeiro" });
      return;
    }
    const password = await askText({ title: "Senha do Friendo Voice", secret: true, submitLabel: "Entrar" });
    if (!password) return;
    try {
      const st = await api.friendoLogin(s.friendoVoiceApiUrl, s.friendoVoiceEmail, password);
      profile.value = st.profile;
      friends.value = st.friends;
      voiceCall.value = st.voiceCall;
      pushToast({ kind: "social", title: "Conectado ao Friendo Voice" });
    } catch (e) {
      pushToast({ kind: "error", title: "Não foi possível entrar", body: String(e) });
    }
  };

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
                <TextRow
                  id="ob:name"
                  icon={UserRound}
                  label="Como você quer ser chamado?"
                  placeholder="Jogador"
                  value={s.profileDisplayName}
                  autoFocus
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
              <p class="t-body ob-lead">A tela muda na hora. Dá para trocar depois com START.</p>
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
                      if (settings.value.themeId !== t.id) void updateSettingsPatch({ themeId: t.id, themeVariant: "" });
                    }}
                  />
                ))}
              </div>
            </>
          )}
          {step === 2 && (
            <>
              <h1 class="t-section">Teste o controle</h1>
              <ControllerTest seen={seen} />
              <FormSection title="Preferências">
                <PickerRow
                  id="ob:glyphs"
                  label="Ícones dos botões"
                  value={s.glyphStyle}
                  autoFocus
                  options={[
                    { id: "auto", label: "Do controle em uso" },
                    { id: "xbox", label: "Xbox" },
                    { id: "playstation", label: "PlayStation" },
                    { id: "switch", label: "Nintendo" },
                  ]}
                  onChange={(v) => void updateSettingsPatch({ glyphStyle: v })}
                />
                <ToggleRow id="ob:swap" label="Trocar A e B (estilo Nintendo)" value={s.swapConfirmBack} onChange={(v) => void updateSettingsPatch({ swapConfirmBack: v })} />
              </FormSection>
            </>
          )}
          {step === 3 && (
            <>
              <h1 class="t-section">Seus jogos</h1>
              <p class="t-body ob-lead">
                {isScanning.value ? "Procurando nas lojas e emuladores…" : `${games.value.length} jogos encontrados até agora.`}
              </p>
              <FormSection title="Bibliotecas">
                <ActionRow id="ob:scan" icon={RefreshCw} label="Procurar de novo" autoFocus disabled={isScanning.value} onConfirm={() => void scanLibraries()} />
                <ActionRow
                  id="ob:roms"
                  icon={FolderPlus}
                  label="Adicionar pasta de ROMs"
                  onConfirm={async () => {
                    const path = await api.pickFolder();
                    if (!path) return;
                    const roots = await api.listLibraryRoots();
                    await api.saveLibraryRoots([...roots, { id: `user:${Date.now()}`, path, kind: "roms", label: path.split(/[\\/]/).pop() ?? path, forcedPlatformId: null, recursive: true }]);
                    void scanLibraries();
                  }}
                />
                <ToggleRow id="ob:scrape" label="Baixar capas e artes automaticamente" value={s.autoScrapeAfterScan} onChange={(v) => void updateSettingsPatch({ autoScrapeAfterScan: v })} />
              </FormSection>
            </>
          )}
          {step === 4 && (
            <>
              <h1 class="t-section">Contas e integrações (opcional)</h1>
              <p class="t-body ob-lead">Tudo aqui é opcional e pode ser configurado depois em Ajustes › Contas.</p>
              <FormSection title="Discord">
                <ToggleRow id="ob:discord" label="Mostrar o jogo atual no Discord" value={s.discordRpcEnabled} autoFocus onChange={(v) => void updateSettingsPatch({ discordRpcEnabled: v })} />
              </FormSection>
              <FormSection title="Friendo Voice (servidor próprio)" desc={profile.value.connectedFriendoVoice ? `Conectado como ${profile.value.displayName}` : "Opcional · servidor próprio compatível com Spacebar"}>
                {!profile.value.connectedFriendoVoice && (
                  <>
                    <TextRow id="ob:fv:url" label="Servidor" placeholder="https://seu-servidor/api/v9" value={s.friendoVoiceApiUrl} onChange={(v) => void updateSettingsPatch({ friendoVoiceApiUrl: v.trim() })} />
                    <TextRow id="ob:fv:email" label="E-mail" placeholder="voce@exemplo.com" value={s.friendoVoiceEmail} onChange={(v) => void updateSettingsPatch({ friendoVoiceEmail: v.trim() })} />
                    <ActionRow id="ob:fv:login" icon={LogIn} label="Entrar" disabled={!s.friendoVoiceApiUrl.trim() || !s.friendoVoiceEmail.trim()} onConfirm={() => void login()} />
                  </>
                )}
              </FormSection>
              <FormSection title="RetroAchievements">
                <TextRow id="ob:ra:user" label="Usuário" value={s.raUsername} onChange={(v) => void updateSettingsPatch({ raUsername: v.trim(), raEnabled: Boolean(v.trim()) })} />
                <TextRow
                  id="ob:ra:key"
                  label="Chave da Web API"
                  value=""
                  secret
                  onChange={(v) => {
                    api
                      .setSecret("ra_api_key", v.trim())
                      .then(() => pushToast({ kind: "success", title: "Chave salva" }))
                      .catch((e) => pushToast({ kind: "error", title: "Não foi possível salvar", body: String(e) }));
                  }}
                />
              </FormSection>
            </>
          )}
        </div>
        <div class="ob-nav">
          {step === 0 ? (
            <Button id="ob:skip" group="ob-nav" label="Pular" onConfirm={finish} />
          ) : (
            <Button id="ob:prev" group="ob-nav" label="Anterior" icon={ArrowLeft} onConfirm={() => go(-1)} />
          )}
          <Button
            id="ob:next"
            group="ob-nav"
            label={step === STEPS.length - 1 ? "Começar" : "Próximo"}
            icon={step === STEPS.length - 1 ? Check : ArrowRight}
            variant="primary"
            onConfirm={() => go(1)}
          />
        </div>
      </div>
    </div>
  );
}
