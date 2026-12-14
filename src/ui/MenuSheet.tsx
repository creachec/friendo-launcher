import type { ComponentType } from "preact";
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
}

/** X on anything that is not a game: a side sheet with its actions. */
export function openMenu(params: MenuParams): void {
  pushScreen("menu", params as unknown as Record<string, unknown>, { overlay: true });
}

export function MenuSheet({ entry }: ScreenProps) {
  const p = entry.params as unknown as MenuParams;
  const close = () => closeScreen(entry.key);
  useHints([]);
  return (
    <>
      <div class="screen-overlay" onClick={close} />
      <aside class="sheet panel-strong" aria-label={p.title}>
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
