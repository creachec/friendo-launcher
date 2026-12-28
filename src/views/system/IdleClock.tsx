import { useEffect, useState } from "preact/hooks";
import type { ScreenProps } from "../../shell/Outlet";
import { formatDate, formatTime } from "../../i18n";
import { useScreenActions } from "../../nav/dispatch";
import { closeScreen } from "../../nav/router";
import { useHints } from "../../ui/hints";

/** Screensaver clock: any button (or a click) wakes the launcher up. */
export function IdleClock({ entry }: ScreenProps) {
  const [now, setNow] = useState(() => new Date());
  useEffect(() => {
    const t = window.setInterval(() => setNow(new Date()), 1000);
    return () => window.clearInterval(t);
  }, []);
  const wake = () => closeScreen(entry.key);
  useScreenActions(() => {
    wake();
    return true;
  });
  useHints([]);

  return (
    <div class="idle-clock" onClick={wake}>
      <div class="idle-clock-time t-num">{formatTime(now, { hour: "2-digit", minute: "2-digit" })}</div>
      <div class="idle-clock-date t-title">
        {formatDate(now, { weekday: "long", day: "2-digit", month: "long" })}
      </div>
    </div>
  );
}
