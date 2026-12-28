import type { ComponentType } from "preact";
import { t } from "../i18n";
import { useFocusable } from "../nav/focus";
import { iconStroke } from "./controls";
import { Glyph } from "./Glyph";

type Icon = ComponentType<{ size?: number | string; strokeWidth?: number | string }>;

export interface DockSection {
  id: string;
  label: string;
  icon: Icon;
}

function DockItem(p: { section: DockSection; active: boolean; onFocus: () => void; onConfirm: () => void }) {
  const { ref, props } = useFocusable<HTMLButtonElement>({
    id: `dock:${p.section.id}`,
    group: "dock",
    onFocus: p.onFocus,
    onConfirm: p.onConfirm,
  });
  const Icon = p.section.icon;
  return (
    <button
      ref={ref}
      {...props}
      type="button"
      class="dock-item"
      aria-label={p.section.label}
      aria-current={p.active ? "page" : undefined}
      data-hint-confirm={t("common.enter")}
    >
      <span class="dock-bubble">
        <Icon strokeWidth={iconStroke()} />
      </span>
      <span class="dock-label">{p.section.label}</span>
    </button>
  );
}

export interface DockProps {
  sections: DockSection[];
  active: string;
  /** Focusing a dock item switches the section (TV tab-bar behaviour). */
  onFocusSection: (id: string) => void;
  /** A on a dock item moves into the section's content. */
  onEnterSection: (id: string) => void;
}

export function Dock(p: DockProps) {
  return (
    <nav class="dock-row" aria-label={t("common.sections")} data-focus-region="dock">
      <span class="dock-shoulder">
        <Glyph action="lb" />
      </span>
      <div class="dock glass">
        {p.sections.map((s) => (
          <DockItem
            key={s.id}
            section={s}
            active={s.id === p.active}
            onFocus={() => p.onFocusSection(s.id)}
            onConfirm={() => p.onEnterSection(s.id)}
          />
        ))}
      </div>
      <span class="dock-shoulder">
        <Glyph action="rb" />
      </span>
    </nav>
  );
}
