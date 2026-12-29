import type { ComponentChildren, ComponentType, Ref } from "preact";
import { useRef } from "preact/hooks";
import { t } from "../i18n";
import { useScreenActions } from "../nav/dispatch";
import { focusById, focusedId, useFocusable } from "../nav/focus";
import { iconStroke } from "./controls";
import { Glyph } from "./Glyph";

type Icon = ComponentType<{ size?: number | string; strokeWidth?: number | string }>;

/** A full-screen page pushed on the router (game page, settings, social...). */
export function Page(p: {
  kicker?: string;
  title: ComponentChildren;
  aside?: ComponentChildren;
  class?: string;
  bodyRef?: Ref<HTMLDivElement>;
  children: ComponentChildren;
}) {
  return (
    <div class={`page ${p.class ?? ""}`}>
      <header class="page-head">
        <div class="page-title">
          {p.kicker && <div class="t-label">{p.kicker}</div>}
          <h1 class="t-section">{p.title}</h1>
        </div>
        {p.aside && <div class="page-aside">{p.aside}</div>}
      </header>
      <div class="page-body" ref={p.bodyRef} data-focus-region="content" data-scroll-pad-y="4rem">
        {p.children}
      </div>
    </div>
  );
}

export interface NavEntry {
  id: string;
  label: string;
  icon?: Icon;
  badge?: ComponentChildren;
}

function NavItem(p: { item: NavEntry; active: boolean; group: string; onFocus: () => void; onEnter: () => void }) {
  const { ref, props } = useFocusable<HTMLButtonElement>({
    id: `nav:${p.item.id}`,
    group: p.group,
    // Open on the section that was asked for: focusing a section selects it,
    // so starting on the first one would throw the request away.
    autoFocus: p.active,
    onFocus: p.onFocus,
    onConfirm: p.onEnter,
  });
  const I = p.item.icon;
  return (
    <button ref={ref} {...props} type="button" class="nav-item" aria-current={p.active ? "page" : undefined} data-hint-confirm={t("common.enter")}>
      {I && <I strokeWidth={iconStroke()} />}
      <span>{p.item.label}</span>
      {p.item.badge !== undefined && <span class="nav-badge">{p.item.badge}</span>}
    </button>
  );
}

/**
 * Settings-style layout: a list of sections on the left, the selected
 * section on the right. Focusing a section shows it; A (or →) goes in.
 */
export function SplitPage(p: {
  kicker?: string;
  title: ComponentChildren;
  nav: NavEntry[];
  active: string;
  onSelect: (id: string) => void;
  aside?: ComponentChildren;
  navFooter?: ComponentChildren;
  children: ComponentChildren;
}) {
  const bodyRef = useRef<HTMLDivElement>(null);
  // B inside a section goes back to the section list first (TV settings
  // convention); B on the list closes the screen.
  useScreenActions((action) => {
    // → on a section enters it, like A: the first item can sit lower than the
    // section's name, and the spatial move never goes diagonally.
    if (action === "right" && focusedId.value === `nav:${p.active}`) {
      enterFirst(bodyRef.current);
      return true;
    }
    if (action !== "back") return false;
    const id = focusedId.value;
    const inBody = id ? Array.from(bodyRef.current?.querySelectorAll<HTMLElement>("[data-focus-id]") ?? []).some((el) => el.dataset.focusId === id) : false;
    if (!inBody) return false;
    focusById(`nav:${p.active}`);
    return true;
  });
  return (
    <div class="page split-page">
      <header class="page-head">
        <div class="page-title">
          {p.kicker && <div class="t-label">{p.kicker}</div>}
          <h1 class="t-section">{p.title}</h1>
        </div>
        {p.aside && <div class="page-aside">{p.aside}</div>}
      </header>
      <div class="split">
        <nav class="split-nav" data-focus-region="nav" aria-label={t("common.sections")}>
          {p.nav.map((n) => (
            <NavItem
              key={n.id}
              item={n}
              group="split-nav"
              active={n.id === p.active}
              onFocus={() => p.onSelect(n.id)}
              onEnter={() => {
                p.onSelect(n.id);
                enterFirst(bodyRef.current);
              }}
            />
          ))}
          {p.navFooter}
        </nav>
        <div class="split-body" ref={bodyRef} data-focus-region="content" data-scroll-pad-y="4rem" key={p.active}>
          {p.children}
        </div>
      </div>
    </div>
  );
}

/**
 * Sections as tabs at the top, for screens whose content needs the whole width
 * (Baixar jogos). LB / RB change tab from anywhere; B goes back to the tabs.
 */
export function TabPage(p: {
  title: ComponentChildren;
  tabs: NavEntry[];
  active: string;
  onSelect: (id: string) => void;
  children: ComponentChildren;
}) {
  const bodyRef = useRef<HTMLDivElement>(null);
  const go = (delta: number) => {
    const i = p.tabs.findIndex((tab) => tab.id === p.active);
    const next = p.tabs[(i + delta + p.tabs.length) % p.tabs.length].id;
    p.onSelect(next);
    focusById(`nav:${next}`);
  };
  useScreenActions((action) => {
    if (action === "lb" || action === "rb") {
      go(action === "rb" ? 1 : -1);
      return true;
    }
    const onTabs = focusedId.peek()?.startsWith("nav:");
    if (onTabs && action === "down") {
      enterFirst(bodyRef.current);
      return true;
    }
    if (action !== "back" || onTabs) return false;
    return focusById(`nav:${p.active}`);
  });
  return (
    <div class="page tab-page">
      <header class="tab-head" data-focus-region="nav">
        <h1 class="t-section">{p.title}</h1>
        <nav class="tab-bar" aria-label={t("common.sections")}>
          <Glyph action="lb" />
          {p.tabs.map((n) => (
            <NavItem key={n.id} item={n} group="split-nav" active={n.id === p.active} onFocus={() => p.onSelect(n.id)} onEnter={() => {
              p.onSelect(n.id);
              enterFirst(bodyRef.current);
            }} />
          ))}
          <Glyph action="rb" />
        </nav>
      </header>
      <div class="tab-body" ref={bodyRef} key={p.active}>{p.children}</div>
    </div>
  );
}

/** Moves focus to the first focusable inside `root` (after it painted). */
export function enterFirst(root: HTMLElement | null | undefined): void {
  window.requestAnimationFrame(() => {
    const first = root?.querySelector<HTMLElement>("[data-autofocus]:not([data-disabled])") ?? root?.querySelector<HTMLElement>("[data-focus-id]:not([data-disabled])");
    if (first?.dataset.focusId) focusById(first.dataset.focusId);
  });
}
