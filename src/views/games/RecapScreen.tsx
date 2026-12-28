import { useEffect, useState } from "preact/hooks";
import { Check, House, Images, Play, Share2, Trophy } from "lucide-preact";
import type { ScreenProps } from "../../shell/Outlet";
import * as api from "../../api/tauri";
import { localizeError, t } from "../../i18n";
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
  useHints([{ action: "back", label: t("common.close") }]);

  if (!recap) return null;
  const hero = api.toAssetUrl(recap.heroPath || recap.boxArtPath);
  const shots = recap.newScreenshots.map((s) => api.toAssetUrl(s)).filter(Boolean) as string[];
  const game = games.value.find((g) => g.id === recap.gameId);

  const share = async () => {
    const summary = `${t("recap.shareText", { title: recap.gameTitle, duration: formatSessionShort(recap.durationMs) })}${
      recap.trophiesEarned.length > 0 ? t("recap.shareTextTrophies", { count: recap.trophiesEarned.length }) : ""
    }`;
    try {
      const next = await api.updateProfileStatus(summary, profile.value.presence, profile.value.chirperId);
      profile.value = next;
      settings.value = { ...settings.peek(), profileCustomStatus:next.customStatus };
      setShared(true);
      pushToast({ kind: "social", title: t("recap.statusUpdated"), body: summary });
    } catch (e) {
      pushToast({ kind: "error", title: t("recap.shareFailed"), body: localizeError(e) });
    }
  };

  return (
    <div class="recap">
      {hero && <div class="game-page-art" style={{ backgroundImage: `url("${hero}")` }} />}
      <div class="game-page-scrim" />
      <div class="recap-card panel-strong">
        <span class="t-label">{t("recap.endedKicker", { platform: recap.platformLabel })}</span>
        <h1 class="t-section">{recap.gameTitle}</h1>
        <div class="stat-row">
          <div class="stat">
            <span class="stat-num t-num">{formatSessionShort(recap.durationMs)}</span>
            <span class="t-caption">{t("recap.thisSession")}</span>
          </div>
          <div class="stat">
            <span class="stat-num t-num">{formatPlayTime(recap.totalPlayTimeMs)}</span>
            <span class="t-caption">{t("recap.inTotal")}</span>
          </div>
          <div class="stat">
            <span class="stat-num t-num">{recap.trophiesEarned.length}</span>
            <span class="t-caption">{t("recap.newAchievements")}</span>
          </div>
          {shots.length > 0 && (
            <div class="stat">
              <span class="stat-num t-num">{shots.length}</span>
              <span class="t-caption">{t("recap.captures")}</span>
            </div>
          )}
        </div>
        {recap.trophiesEarned.length > 0 && (
          <ul class="trophy-list">
            {recap.trophiesEarned.slice(0, 4).map((tr) => (
              <li key={tr.id}>
                {tr.iconUrl ? <img src={tr.iconUrl} alt="" loading="lazy" decoding="async" /> : <Trophy />}
                <span>
                  <strong>{tr.title}</strong>
                  <span class="t-caption">{tr.description}</span>
                </span>
              </li>
            ))}
            {recap.trophiesEarned.length > 4 && <li class="t-caption">{t("common.andMore", { count: recap.trophiesEarned.length - 4 })}</li>}
          </ul>
        )}
        {recap.missedAlertsCount > 0 && <p class="t-caption">{t("recap.missedAlerts", { count: recap.missedAlertsCount })}</p>}
        <div class="hero-actions">
          <Button id="recap:home" label={t("common.continue")} icon={House} variant="primary" autoFocus onConfirm={close} />
          {game && (
            <Button
              id="recap:again"
              label={t("recap.playAgain")}
              icon={Play}
              onConfirm={() => {
                close();
                void playGame(game);
              }}
            />
          )}
          {shots.length > 0 && (
            <Button id="recap:shots" label={t("recap.viewCaptures")} icon={Images} onConfirm={() => pushScreen("viewer", { images: shots, index: 0 }, { overlay: true })} />
          )}
          <Button id="recap:share" label={shared ? t("recap.shared") : t("recap.shareStatus")} icon={shared ? Check : Share2} disabled={shared} onConfirm={() => void share()} />
        </div>
      </div>
    </div>
  );
}
