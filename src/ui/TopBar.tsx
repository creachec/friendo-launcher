import { cachedVoice } from "../state/player";
import { useEffect, useState } from "preact/hooks";
import { Bell, Users, Search } from "lucide-preact";
import { formatTime, t } from "../i18n";
import { pushScreen } from "../nav/router";
import { useFocusable } from "../nav/focus";
import { friends, profile, settings, unreadNotificationCount } from "../state/appStore";
import { iconStroke } from "./controls";
import { Glyph } from "./Glyph";
import { PadBattery } from "./PadBattery";

export function useClock(): Date {
  const [now, setNow] = useState(() => new Date());
  useEffect(() => {
    const tick = () => setNow(new Date());
    // Align to the next minute, then tick every minute.
    const first = window.setTimeout(() => {
      tick();
      interval = window.setInterval(tick, 60_000);
    }, 60_000 - (Date.now() % 60_000));
    let interval = 0;
    return () => {
      window.clearTimeout(first);
      window.clearInterval(interval);
    };
  }, []);
  return now;
}

function TopItem(p: { id: string; onConfirm: () => void; hint: string; iconOnly?: boolean; children: preact.ComponentChildren }) {
  const { ref, props } = useFocusable<HTMLButtonElement>({ id: p.id, group: "topbar", onConfirm: p.onConfirm });
  return (
    <button ref={ref} {...props} type="button" class={`topbar-item ${p.iconOnly ? "icon-only" : ""}`} aria-label={p.hint} data-hint-confirm={p.hint}>
      {p.children}
    </button>
  );
}

export interface TopBarProps {
  onOpenProfile: () => void;
  onOpenFriends: () => void;
  onOpenNotifications: () => void;
}

export function TopBar(p: TopBarProps) {
  const now = useClock();
  const voice = cachedVoice.value;
  const name = voice?.player.name || profile.value.displayName || settings.value.profileDisplayName || t("common.playerDefault");
  const online = friends.value.filter((f) => f.presence !== "invisible" && f.presence !== "offline").length;
  const unread = unreadNotificationCount.value;
  const avatar = voice?.player.avatar || profile.value.avatarUrl;

  return (
    <header class="topbar" data-focus-region="top">
      <TopItem id="top:profile" onConfirm={p.onOpenProfile} hint={t("nav.profile")}>
        <span class="avatar">{avatar ? <img src={avatar} alt="" /> : name.slice(0, 1).toUpperCase()}</span>
        <span>
          <div style={{ fontWeight: 700 }}>{name}</div>
        </span>
        <Glyph action="rt" />
      </TopItem>
      <div class="topbar-spacer" />
      <TopItem id="top:search" onConfirm={() => pushScreen("search")} hint={t("common.search")} iconOnly>
        <Search strokeWidth={iconStroke()} />
      </TopItem>
      {profile.value.connectedFriendoVoice && (
        <TopItem id="top:friends" onConfirm={p.onOpenFriends} hint={t("nav.voice")}>
          <Glyph action="lt" />
          <Users strokeWidth={iconStroke()} />
          <span class="t-num">{online}</span>
        </TopItem>
      )}
      <TopItem id="top:notifications" onConfirm={p.onOpenNotifications} hint={t("nav.notifications")} iconOnly>
        <Bell strokeWidth={iconStroke()} />
        {unread > 0 && <span class="badge-count">{unread > 99 ? "99+" : unread}</span>}
      </TopItem>
      <PadBattery />
      <span class="clock" aria-label={t("common.time")}>
        {formatTime(now, { hour: "2-digit", minute: "2-digit" })}
      </span>
    </header>
  );
}
