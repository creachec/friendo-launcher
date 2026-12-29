import { useEffect, useState } from "preact/hooks";
import { AtSign, Headphones, Link2, LogIn } from "lucide-preact";
import * as api from "../api/tauri";
import { localizeError, t } from "../i18n";
import { pushScreen } from "../nav/router";
import { friends, profile, settings, voiceCall } from "../state/appStore";
import { Button } from "../ui/controls";
import { askText } from "../ui/keyboard";
import { pushToast } from "../ui/toast";
import "../ui/boot.css";

/** Who hands out the invites while Friendo Voice is being tested. */
export const INVITE_HANDLE = "@binhoc";
const INVITE_URL = "https://x.com/binhoc";

export const askInvite = (): void => {
  void api.openExternalUrl(INVITE_URL).catch((e) => pushToast({ kind: "error", title: t("voiceGate.openFailed", { handle: INVITE_HANDLE }), body: localizeError(e) }));
};

type SocialState = Awaited<ReturnType<typeof api.friendoLogin>>;
function receive(st: SocialState): void {
  profile.value = st.profile;
  friends.value = st.friends;
  voiceCall.value = st.voiceCall;
  pushToast({ kind: "social", title: t("settings.accounts.connectedVoice"), body: st.profile.displayName });
}

/** Signing in to Friendo Voice, from the installed app or with e-mail and password. */
export function useVoiceSignIn() {
  const [busy, setBusy] = useState(false);
  const [installed, setInstalled] = useState(false);
  useEffect(() => {
    void api.detectFriendoVoiceApp().then(setInstalled).catch(() => {});
  }, []);
  const attempt = async (failed: string, run: () => Promise<SocialState>) => {
    setBusy(true);
    try {
      receive(await run());
    } catch (e) {
      pushToast({ kind: "error", title: failed, body: localizeError(e) });
    } finally {
      setBusy(false);
    }
  };
  return {
    busy,
    installed,
    fromApp: () => attempt(t("settings.accounts.importAppFailed"), () => api.friendoConnectFromApp()),
    withEmail: async () => {
      const email = settings.peek().friendoVoiceEmail.trim();
      if (!email) {
        pushToast({ kind: "info", title: t("settings.accounts.enterEmailFirst") });
        return;
      }
      const password = await askText({ title: t("settings.accounts.voicePasswordTitle"), secret: true, submitLabel: t("common.enter") });
      if (password) await attempt(t("settings.accounts.loginFailed"), () => api.friendoLogin("", email, password));
    },
  };
}

/** Friendo Voice for who is not in it yet: what it is, and how to get in. */
export function VoiceGate(p: { compact?: boolean; autoFocus?: boolean }) {
  const { busy, installed, fromApp } = useVoiceSignIn();
  return (
    <section class="voice-gate">
      <img src="/art/voice.webp" alt="" draggable={false} />
      <div>
        <span class="voice-tag">{t("voiceGate.tag")}</span>
        <h1>{t("voiceGate.title")}</h1>
        <p>{t("voiceGate.body", { handle: INVITE_HANDLE })}</p>
        <div class="hero-actions">
          <Button id="fv:invite" group="voice-gate" icon={AtSign} variant="primary" autoFocus={p.autoFocus} label={t("voiceGate.ask", { handle: INVITE_HANDLE })} onConfirm={askInvite} />
          {!p.compact && installed && <Button id="fv:app" group="voice-gate" icon={Link2} disabled={busy} label={busy ? t("settings.accounts.connecting") : t("settings.accounts.connectFromApp")} onConfirm={() => void fromApp()} />}
          {!p.compact && <Button id="fv:login" group="voice-gate" icon={installed ? LogIn : Headphones} label={t("voiceGate.haveAccount")} onConfirm={() => pushScreen("settings", { section: "contas" })} />}
        </div>
      </div>
    </section>
  );
}
