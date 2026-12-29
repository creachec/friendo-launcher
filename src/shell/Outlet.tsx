import type { ComponentType } from "preact";
import { useEffect, useRef } from "preact/hooks";
import { t } from "../i18n";
import { ScreenKeyContext } from "../nav/dispatch";
import { forgetScreen, recoverFocus } from "../nav/focus";
import { screenStack, screenVisibility, type ScreenEntry } from "../nav/router";

export interface ScreenProps {
  entry: ScreenEntry;
}

export type ScreenRegistry = Record<string, ComponentType<ScreenProps>>;

function Missing({ entry }: ScreenProps) {
  return (
    <div class="empty glass">
      <div class="t-section">{t("shell.screenUnavailable")}</div>
      <div class="t-caption">{t("shell.screenMissingInVersion", { id: entry.id })}</div>
    </div>
  );
}

/** Renders the router stack: the top screen is active, the rest stay mounted. */
export function Outlet({ screens }: { screens: ScreenRegistry }) {
  const stack = screenStack.value;
  const vis = screenVisibility(stack);
  const top = stack[stack.length - 1];
  const hostRef = useRef<HTMLDivElement>(null);
  const knownKeys = useRef<Set<string>>(new Set());

  // Focus the new top screen once it has painted.
  useEffect(() => {
    const raf = window.requestAnimationFrame(() => recoverFocus());
    return () => window.cancelAnimationFrame(raf);
  }, [top.key]);

  // Forget focus memory of screens that were closed.
  useEffect(() => {
    const live = new Set(stack.map((s) => s.key));
    for (const key of knownKeys.current) if (!live.has(key)) forgetScreen(key);
    knownKeys.current = live;
  }, [stack]);

  // Lists change under the focus (scan finished, filter applied...): recover it.
  useEffect(() => {
    const host = hostRef.current;
    if (!host) return;
    let raf = 0;
    const observer = new MutationObserver(() => {
      window.cancelAnimationFrame(raf);
      raf = window.requestAnimationFrame(() => recoverFocus());
    });
    observer.observe(host, { childList: true, subtree: true, attributeFilter: ["data-disabled"] });
    return () => {
      observer.disconnect();
      window.cancelAnimationFrame(raf);
    };
  }, []);

  return (
    <div ref={hostRef} class="outlet">
      {stack.map((entry, i) => {
        const Screen = screens[entry.id] ?? Missing;
        const v = vis[i];
        return (
          <section
            key={entry.key}
            class="screen screen-enter"
            data-screen-key={entry.key}
            data-screen-id={entry.id}
            data-vis={v}
            data-overlay={entry.overlay ? "" : undefined}
            inert={v !== "active"}
            aria-hidden={v !== "active"}
          >
            <ScreenKeyContext.Provider value={entry.key}>
              <Screen entry={entry} />
            </ScreenKeyContext.Provider>
          </section>
        );
      })}
    </div>
  );
}
