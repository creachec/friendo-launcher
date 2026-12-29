import type { ComponentType } from "preact";
import { useLayoutEffect, useRef } from "preact/hooks";
import type { ScreenProps } from "../shell/Outlet";
import { closeScreen, pushScreen } from "../nav/router";
import { MenuRow } from "./controls";
import { useHints } from "./hints";

type Icon = ComponentType<{ size?: number | string; strokeWidth?: number | string }>;

export interface MenuItem {
  id: string;
  label: string;
  icon?: Icon;
  danger?: boolean;
  disabled?: boolean;
  onConfirm: () => void;
}

export interface MenuParams {
  kicker?: string;
  title: string;
  items: MenuItem[];
  /** Where the mouse asked for it: a small menu there, instead of the side sheet. */
  at?: { x: number; y: number };
}

/** X on anything that is not a game: a side sheet with its actions. */
export function openMenu(params: MenuParams): void {
  pushScreen("menu", params as unknown as Record<string, unknown>, { overlay: true });
}

export function MenuSheet({ entry }: ScreenProps) {
  const p = entry.params as unknown as MenuParams;
  const close = () => closeScreen(entry.key);
  useHints([]);
  const box = useRef<HTMLElement>(null);
  useLayoutEffect(() => {
    if (!p.at || !box.current) return;
    // Never off the screen: near an edge it opens to the other side.
    const { width, height } = box.current.getBoundingClientRect();
    box.current.style.left = `${Math.max(8, Math.min(p.at.x, window.innerWidth - width - 8))}px`;
    box.current.style.top = `${Math.max(8, p.at.y + height > window.innerHeight - 8 ? p.at.y - height : p.at.y)}px`;
  }, []);
  return (
    <>
      <div class={p.at ? "menu-catch" : "screen-overlay"} onClick={close} onContextMenu={(e) => { e.preventDefault(); close(); }} />
      <aside ref={box} class={p.at ? "menu-pop panel-strong" : "sheet panel-strong"} aria-label={p.title}>
        <div class="menu-title">
          {p.kicker && <div class="t-label">{p.kicker}</div>}
          <div class="t-title">{p.title}</div>
        </div>
        {p.items.map((it, i) => (
          <MenuRow
            key={it.id}
            id={`menu:${it.id}`}
            icon={it.icon}
            label={it.label}
            danger={it.danger}
            disabled={it.disabled}
            autoFocus={i === 0}
            onConfirm={() => {
              close();
              it.onConfirm();
            }}
          />
        ))}
      </aside>
    </>
  );
}
