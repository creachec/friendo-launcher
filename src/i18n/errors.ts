import { isTranslationKey, t, type TranslationVars } from "./index";

// ============================================================================
// Coded Rust error & status decoder.
// Backend emits stable codes formatted as:
//   `@@i18n:<key>` or `@@i18n:<key>|<json-params>`
// Any nested param value that also begins with `@@i18n:` is decoded recursively.
// Unrecognized plain-text backend errors fall back to a generic localized
// message while logging the raw technical detail to the console.
// ============================================================================

const PREFIX = "@@i18n:";

function decodeMarker(segment: string): string | null {
  const trimmed = segment.trim();
  const idx = trimmed.indexOf(PREFIX);
  if (idx < 0) return null;
  const payload = trimmed.slice(idx + PREFIX.length);
  const pipe = payload.indexOf("|");
  const rawKey = (pipe >= 0 ? payload.slice(0, pipe) : payload).trim();
  if (!isTranslationKey(rawKey)) return null;

  let vars: TranslationVars | undefined;
  if (pipe >= 0) {
    const jsonText = payload.slice(pipe + 1).trim();
    try {
      const parsed = JSON.parse(jsonText) as Record<string, unknown>;
      if (parsed && typeof parsed === "object" && !Array.isArray(parsed)) {
        vars = {};
        for (const [k, v] of Object.entries(parsed)) {
          if (typeof v === "string") {
            vars[k] = v.includes(PREFIX) ? localizeBackendText(v) : v;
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
  }
  return t(rawKey, vars);
}

/**
 * Translates a string that may contain a `@@i18n:` marker emitted by Rust.
 * Non-marker text (such as user chat messages or OS notifications) is returned unchanged.
 */
export function localizeBackendText(raw: string | null | undefined): string {
  if (!raw) return "";
  const direct = decodeMarker(raw);
  if (direct !== null) return direct;
  return raw;
}

/**
 * Translates an error thrown by IPC/Rust or frontend code.
 * - If the message carries a `@@i18n:` code, translates it into the active locale.
 * - If it is raw technical text from Rust/OS/network, logs the detail and returns
 *   the localized generic fallback message (`errors.generic`).
 */
export function localizeError(err: unknown, opts?: { allowPlainMessage?: boolean }): string {
  const raw = (err instanceof Error ? err.message : String(err ?? "")).replace(/^Error:\s*/i, "").trim();
  if (!raw) return t("errors.generic");
  const decoded = decodeMarker(raw);
  if (decoded !== null) return decoded;
  if (opts?.allowPlainMessage) return raw;
  console.error("[Friendo Launcher error detail]", raw);
  return t("errors.generic");
}
