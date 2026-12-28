import { effect, signal } from "@preact/signals";
import { en } from "./en";
import { ptBR, type TranslationKey } from "./pt-BR";

export type { TranslationKey };
export type Locale = "pt-BR" | "en";
export type LanguageSetting = "auto" | Locale;
export type TranslationVars = Record<string, string | number>;

const MESSAGES: Record<Locale, Record<TranslationKey, string>> = {
  "pt-BR": ptBR,
  en,
};

const pluralRulesCache = new Map<Locale, Intl.PluralRules>();
const collatorCache = new Map<Locale, Intl.Collator>();

function getPluralRules(loc: Locale): Intl.PluralRules {
  let rules = pluralRulesCache.get(loc);
  if (!rules) {
    rules = new Intl.PluralRules(loc);
    pluralRulesCache.set(loc, rules);
  }
  return rules;
}

function getCollator(loc: Locale): Intl.Collator {
  let collator = collatorCache.get(loc);
  if (!collator) {
    collator = new Intl.Collator(loc);
    collatorCache.set(loc, collator);
  }
  return collator;
}

export function detectBrowserLocale(): string {
  if (typeof navigator !== "undefined") {
    const lang = navigator.languages?.[0] || navigator.language;
    if (lang && lang.trim()) return lang.trim();
  }
  return "pt-BR";
}

/**
 * Resolves a language setting against an OS/browser locale.
 * In `"auto"` mode: any Portuguese locale (`pt`, `pt-BR`, `pt-PT`, ...) resolves
 * to `"pt-BR"`; every other locale resolves to `"en"`.
 */
export function resolveLocale(setting: LanguageSetting | string | undefined, osLocale = systemLocale.peek()): Locale {
  if (setting === "pt-BR" || setting === "en") return setting;
  const normalized = (osLocale || "").trim().toLowerCase().replace(/_/g, "-");
  return normalized === "pt" || normalized.startsWith("pt-") ? "pt-BR" : "en";
}

/**
 * Legacy saved settings that predate the `language` field must stay in `"pt-BR"`
 * until the user explicitly changes it.
 */
export function normalizeLegacyLanguage(raw: unknown): LanguageSetting {
  if (raw === "auto" || raw === "pt-BR" || raw === "en") return raw;
  return "pt-BR";
}

/** Current OS/browser locale string (updated from Rust Windows locale on startup). */
export const systemLocale = signal<string>(detectBrowserLocale());

/** Current configured language preference (`auto` | `pt-BR` | `en`). */
export const languagePreference = signal<LanguageSetting>("pt-BR");

/** Active display locale (`"pt-BR"` | `"en"`). Reactive across Preact components. */
export const locale = signal<Locale>("pt-BR");

/** Updates the active locale from a saved setting and optional OS locale override. */
export function applyLanguageSetting(setting: LanguageSetting | string | undefined, osLocale?: string): Locale {
  const pref = normalizeLegacyLanguage(setting);
  if (osLocale !== undefined && osLocale.trim()) {
    systemLocale.value = osLocale.trim();
  }
  languagePreference.value = pref;
  const resolved = resolveLocale(pref, systemLocale.peek());
  locale.value = resolved;
  if (typeof document !== "undefined") {
    document.documentElement.lang = resolved;
  }
  return resolved;
}

/** Updates OS locale (e.g. from Windows `GetUserDefaultLocaleName`) and re-resolves if in `"auto"`. */
export function setSystemLocale(osLocale: string): Locale {
  if (osLocale.trim()) {
    systemLocale.value = osLocale.trim();
  }
  if (languagePreference.peek() === "auto") {
    const resolved = resolveLocale("auto", systemLocale.peek());
    locale.value = resolved;
    if (typeof document !== "undefined") {
      document.documentElement.lang = resolved;
    }
    return resolved;
  }
  return locale.peek();
}

// Keep `<html lang>` synchronized whenever `locale` changes (including direct assignments in tests).
effect(() => {
  const active = locale.value;
  if (typeof document !== "undefined") {
    document.documentElement.lang = active;
  }
});

// ----------------------------------------------------------------------------
// ICU-like compact plural + variable interpolation (`Intl.PluralRules`)
// Supports `{name}` and `{count, plural, one {# game} other {# games}}`.
// ----------------------------------------------------------------------------

function findMatchingBrace(input: string, openIndex: number): number {
  let depth = 0;
  for (let i = openIndex; i < input.length; i++) {
    if (input[i] === "{") depth += 1;
    else if (input[i] === "}") {
      depth -= 1;
      if (depth === 0) return i;
    }
  }
  return -1;
}

function parsePluralForms(body: string): Record<string, string> {
  const forms: Record<string, string> = {};
  let i = 0;
  while (i < body.length) {
    while (i < body.length && /\s/.test(body[i])) i++;
    const keyStart = i;
    while (i < body.length && !/[\s{]/.test(body[i])) i++;
    const key = body.slice(keyStart, i).trim();
    while (i < body.length && /\s/.test(body[i])) i++;
    if (!key || body[i] !== "{") break;
    const close = findMatchingBrace(body, i);
    if (close < 0) break;
    forms[key] = body.slice(i + 1, close);
    i = close + 1;
  }
  return forms;
}

function interpolate(template: string, values: TranslationVars | undefined, loc: Locale): string {
  if (!template.includes("{")) return template;
  let out = "";
  let i = 0;
  while (i < template.length) {
    const open = template.indexOf("{", i);
    if (open < 0) {
      out += template.slice(i);
      break;
    }
    out += template.slice(i, open);
    const close = findMatchingBrace(template, open);
    if (close < 0) {
      out += template.slice(open);
      break;
    }
    const expr = template.slice(open + 1, close);
    const firstComma = expr.indexOf(",");
    if (firstComma < 0) {
      const name = expr.trim();
      const val = values?.[name];
      out += val === undefined ? `{${name}}` : String(val);
    } else {
      const name = expr.slice(0, firstComma).trim();
      const rest = expr.slice(firstComma + 1).trim();
      const secondComma = rest.indexOf(",");
      const kind = (secondComma >= 0 ? rest.slice(0, secondComma) : rest).trim();
      if (kind === "plural" && secondComma >= 0) {
        const raw = values?.[name];
        const count = typeof raw === "number" ? raw : Number(raw ?? 0);
        const safeCount = Number.isFinite(count) ? count : 0;
        const forms = parsePluralForms(rest.slice(secondComma + 1));
        const exactKey = `=${safeCount}`;
        const category = getPluralRules(loc).select(safeCount);
        const chosen = forms[exactKey] ?? forms[category] ?? forms.other ?? "";
        const formattedCount = new Intl.NumberFormat(loc).format(safeCount);
        const withHash = chosen.replace(/#/g, formattedCount);
        out += interpolate(withHash, values, loc);
      } else {
        const val = values?.[name];
        out += val === undefined ? `{${expr}}` : String(val);
      }
    }
    i = close + 1;
  }
  return out;
}

/**
 * Translates a key using the reactive `locale` signal.
 * Reading `locale.value` inside `t()` subscribes Preact components automatically.
 */
export function t(key: TranslationKey, values?: TranslationVars): string {
  const active = locale.value;
  const template = MESSAGES[active][key] ?? MESSAGES["pt-BR"][key];
  return interpolate(template, values, active);
}

/** Translates a key for an explicit locale without subscribing to the signal. */
export function tFor(loc: Locale, key: TranslationKey, values?: TranslationVars): string {
  const template = MESSAGES[loc][key] ?? MESSAGES["pt-BR"][key];
  return interpolate(template, values, loc);
}

export function isTranslationKey(key: string): key is TranslationKey {
  return Object.prototype.hasOwnProperty.call(ptBR, key);
}

/** Language picker options: native language names are always shown in their own language. */
export function languageOptions(): Array<{ id: LanguageSetting; label: string; lang?: string }> {
  return [
    { id: "auto", label: t("settings.system.languageAuto") },
    { id: "pt-BR", label: "Português (Brasil)", lang: "pt-BR" },
    { id: "en", label: "English", lang: "en" },
  ];
}

// ----------------------------------------------------------------------------
// Locale-aware formatting & collation helpers (reactive to `locale.value`)
// ----------------------------------------------------------------------------

export function formatNumber(value: number, options?: Intl.NumberFormatOptions): string {
  return value.toLocaleString(locale.value, options);
}

export function formatDate(value: number | Date | string, options?: Intl.DateTimeFormatOptions): string {
  const date = value instanceof Date ? value : new Date(value);
  return date.toLocaleDateString(locale.value, options);
}

export function formatTime(value: number | Date | string, options?: Intl.DateTimeFormatOptions): string {
  const date = value instanceof Date ? value : new Date(value);
  return date.toLocaleTimeString(locale.value, options);
}

export function formatDateTime(value: number | Date | string, options?: Intl.DateTimeFormatOptions): string {
  const date = value instanceof Date ? value : new Date(value);
  return date.toLocaleString(locale.value, options);
}

export function compareLocale(a: string, b: string): number {
  return getCollator(locale.value).compare(a, b);
}

export function toLowerLocale(text: string): string {
  return text.toLocaleLowerCase(locale.value);
}

export { localizeBackendText, localizeError } from "./errors";
export { ptBR, en };
