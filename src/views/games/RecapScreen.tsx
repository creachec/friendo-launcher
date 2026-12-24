import { useEffect, useState } from "preact/hooks";
import { Check, House, Images, Play, Share2, Trophy } from "lucide-preact";
import type { ScreenProps } from "../../shell/Outlet";
import * as api from "../../api/tauri";
import { closeScreen, pushScreen } from "../../nav/router";
import { stageGameId } from "../../shell/stage";
import { formatPlayTime, formatSessionShort, games, profile, settings, sessionRecap } from "../../state/appStore";
import { Button } from "../../ui/controls";
import { useHints } from "../../ui/hints";
import { pushToast } from "../../ui/toast";
import { playGame } from "./gameActions";

/** After a game: how long, what was unlocked, what was captured. */
export function RecapScreen({ entry }: ScreenProps) {
  const recap = sessionRecap.value;
  const [shared, setShared] = useState(false);
  const close = () => {
    sessionRecap.value = null;
    closeScreen(entry.key);
  };
  useEffect(() => {
    if (recap) stageGameId.value = recap.gameId;
  }, [recap?.sessionId]);
  // Closing the screen (B) also clears the recap.
  useEffect(() => () => {
    if (sessionRecap.value?.sessionId === recap?.sessionId) sessionRecap.value = null;
  }, []);
  useHints([{ action: "back", label: "Fechar" }]);

  if (!recap) return null;
  const hero = api.toAssetUrl(recap.heroPath || recap.boxArtPath);
  const shots = recap.newScreenshots.map((s) => api.toAssetUrl(s)).filter(Boolean) as string[];
  const game = games.value.find((g) => g.id === recap.gameId);

  const share = async () => {
    const summary = `Acabei de jogar ${recap.gameTitle} por ${formatSessionShort(recap.durationMs)}${
      recap.trophiesEarned.length > 0 ? ` (+${recap.trophiesEarned.length} conquistas)` : ""
    }`;
    try {
      const next = await api.updateProfileStatus(summary, profile.value.presence, profile.value.chirperId);
      profile.value = next;
      settings.value = { ...settings.peek(), profileCustomStatus:next.customStatus };
      setShared(true);
      pushToast({ kind: "social", title: "Status atualizado", body: summary });
    } catch (e) {
      pushToast({ kind: "error", title: "Não foi possível compartilhar", body: String(e) });
    }
  };

  return (
    <div class="recap">
      {hero && <div class="game-page-art" style={{ backgroundImage: `url("${hero}")` }} />}
      <div class="game-page-scrim" />
      <div class="recap-card panel-strong">
        <span class="t-label">Sessão encerrada · {recap.platformLabel}</span>
        <h1 class="t-section">{recap.gameTitle}</h1>
        <div class="stat-row">
          <div class="stat">
            <span class="stat-num t-num">{formatSessionShort(recap.durationMs)}</span>
            <span class="t-caption">nesta sessão</span>
          </div>
          <div class="stat">
            <span class="stat-num t-num">{formatPlayTime(recap.totalPlayTimeMs)}</span>
            <span class="t-caption">no total</span>
          </div>
          <div class="stat">
            <span class="stat-num t-num">{recap.trophiesEarned.length}</span>
            <span class="t-caption">conquistas novas</span>
          </div>
          {shots.length > 0 && (
            <div class="stat">
              <span class="stat-num t-num">{shots.length}</span>
              <span class="t-caption">capturas</span>
            </div>
          )}
        </div>
        {recap.trophiesEarned.length > 0 && (
          <ul class="trophy-list">
            {recap.trophiesEarned.slice(0, 4).map((t) => (
              <li key={t.id}>
                {t.iconUrl ? <img src={t.iconUrl} alt="" loading="lazy" decoding="async" /> : <Trophy />}
                <span>
                  <strong>{t.title}</strong>
                  <span class="t-caption">{t.description}</span>
                </span>
              </li>
            ))}
            {recap.trophiesEarned.length > 4 && <li class="t-caption">e mais {recap.trophiesEarned.length - 4}</li>}
          </ul>
        )}
        {recap.missedAlertsCount > 0 && <p class="t-caption">{recap.missedAlertsCount} notificações chegaram enquanto você jogava.</p>}
        <div class="hero-actions">
          <Button id="recap:home" label="Continuar" icon={House} variant="primary" autoFocus onConfirm={close} />
          {game && (
            <Button
              id="recap:again"
              label="Jogar de novo"
              icon={Play}
              onConfirm={() => {
                close();
                void playGame(game);
              }}
            />
          )}
          {shots.length > 0 && (
            <Button id="recap:shots" label="Ver capturas" icon={Images} onConfirm={() => pushScreen("viewer", { images: shots, index: 0 }, { overlay: true })} />
          )}
          <Button id="recap:share" label={shared ? "Compartilhado" : "Compartilhar no status"} icon={shared ? Check : Share2} disabled={shared} onConfirm={() => void share()} />
        </div>
      </div>
    </div>
  );
}
