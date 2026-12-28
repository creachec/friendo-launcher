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

// ============================================================================
// Coded Rust error & status decoder.
// Backend emits stable codes formatted as:
//   `@@i18n:<key>` or `@@i18n:<key>|<json-params>`
// Any nested param value that also begins with `@@i18n:` is decoded recursively.
// Unrecognized plain-text backend errors fall back to a generic localized
// message while logging the raw technical detail to the console.
// ============================================================================

const I18N_MARKER_PREFIX = "@@i18n:";

/**
 * Error thrown by frontend code whose message is already localized for the user.
 * `localizeError()` preserves its message directly without replacing it with
 * `errors.generic` or logging it as an unrecognized backend failure.
 */
export class LocalizedError extends Error {
  readonly isLocalized = true;
  constructor(message: string) {
    super(message);
    this.name = "LocalizedError";
  }
}

export function createLocalizedError(key: TranslationKey, vars?: TranslationVars): LocalizedError {
  return new LocalizedError(t(key, vars));
}

function findJsonObjectEnd(str: string, openIndex: number): number {
  if (str[openIndex] !== "{") return -1;
  let depth = 0;
  let inString = false;
  let escaped = false;
  for (let i = openIndex; i < str.length; i++) {
    const ch = str[i];
    if (inString) {
      if (escaped) {
        escaped = false;
      } else if (ch === "\\") {
        escaped = true;
      } else if (ch === "\"") {
        inString = false;
      }
      continue;
    }
    if (ch === "\"") {
      inString = true;
    } else if (ch === "{") {
      depth++;
    } else if (ch === "}") {
      depth--;
      if (depth === 0) return i;
    }
  }
  return -1;
}

function decodeMarker(segment: string): { text: string; trailing: string } | null {
  const trimmed = segment.trim();
  const idx = trimmed.indexOf(I18N_MARKER_PREFIX);
  if (idx < 0) return null;
  const payload = trimmed.slice(idx + I18N_MARKER_PREFIX.length);
  const keyMatch = /^([A-Za-z0-9_.-]+)/.exec(payload);
  if (!keyMatch) return null;
  const rawKey = keyMatch[1];
  if (!isTranslationKey(rawKey)) return null;

  let pos = rawKey.length;
  let vars: TranslationVars | undefined;
  if (payload[pos] === "|") {
    const jsonStart = payload.indexOf("{", pos + 1);
    const jsonEnd = jsonStart >= 0 ? findJsonObjectEnd(payload, jsonStart) : -1;
    if (jsonStart >= 0 && jsonEnd > jsonStart) {
      const jsonText = payload.slice(jsonStart, jsonEnd + 1);
      pos = jsonEnd + 1;
      try {
        const parsed = JSON.parse(jsonText) as Record<string, unknown>;
        if (parsed && typeof parsed === "object" && !Array.isArray(parsed)) {
          vars = {};
          for (const [k, v] of Object.entries(parsed)) {
            if (typeof v === "string") {
              vars[k] = v.includes(I18N_MARKER_PREFIX) ? localizeBackendText(v) : v;
            } else if (typeof v === "number") {
              vars[k] = v;
            } else if (v !== null && v !== undefined) {
              vars[k] = String(v);
            }
          }
        }
      } catch {
        // Ignore malformed JSON params; fall back to key with no params.
      }
    } else {
      return null;
    }
  }

  const trailing = payload.slice(pos).trim();
  // Only accept end-of-string or anyhow `{e:#}` context chain separator (`: ...`).
  if (trailing.length > 0 && !trailing.startsWith(":")) {
    return null;
  }
  return { text: t(rawKey, vars), trailing: trailing.replace(/^:\s*/, "").trim() };
}

/**
 * Translates a string that may contain one or more `@@i18n:` markers emitted by Rust
 * (including multi-line coded hints separated by `\n`).
 * Non-marker text (such as user chat messages or OS notifications) is returned unchanged.
 */
export function localizeBackendText(raw: string | null | undefined): string {
  if (!raw) return "";
  if (raw.includes("\n") && raw.includes(I18N_MARKER_PREFIX)) {
    return raw
      .split("\n")
      .map((line) => {
        const decoded = decodeMarker(line);
        return decoded !== null ? decoded.text : line;
      })
      .join("\n");
  }
  const direct = decodeMarker(raw);
  if (direct !== null) return direct.text;
  return raw;
}

/**
 * Translates an error thrown by IPC/Rust or frontend code.
 * - If it is a `LocalizedError`, returns its already-localized message.
 * - If the message carries a `@@i18n:` code, translates it into the active locale.
 * - If it is raw technical text from Rust/OS/network, logs the detail and returns
 *   the localized generic fallback message (`errors.generic`).
 */
export function localizeError(err: unknown, opts?: { allowPlainMessage?: boolean }): string {
  if (err instanceof LocalizedError) return err.message || t("errors.generic");
  const raw = (err instanceof Error ? err.message : String(err ?? "")).replace(/^Error:\s*/i, "").trim();
  if (!raw) return t("errors.generic");
  const decoded = decodeMarker(raw);
  if (decoded !== null) {
    if (decoded.trailing) {
      console.error("[Friendo Launcher error cause]", decoded.trailing);
    }
    return decoded.text;
  }
  if (opts?.allowPlainMessage) return raw;
  console.error("[Friendo Launcher error detail]", raw);
  return t("errors.generic");
}

export { ptBR, en };
