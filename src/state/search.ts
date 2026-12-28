import { locale, type Locale } from "../i18n";
import type { GameRecord } from "../types";

export function fold(text: string): string {
  return text.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase()
    .replace(/[^\p{L}\p{N}]+/gu, " ").trim();
}

function indexGame(g: GameRecord) {
  const title = fold(g.title);
  const words = title.split(" ");
  const initials = words.map((w) => /^\d+$/.test(w) ? w : w[0]).join("");
  const source = g.provider === "manual" ? "pc local manual solto loose" : g.provider === "xbox" ? "xbox game pass" : g.provider;
  const fields = fold([g.platformLabel, source, ...g.genres, g.developer, g.installDir?.split(/[\\/]/).pop()].join(" "));
  return { title, words, initials, compact: words.join(""), fields };
}

type SearchDoc = ReturnType<typeof indexGame>;
const index = new WeakMap<GameRecord, SearchDoc>();

// At most one insertion, deletion, substitution or adjacent key transposition.
function closeWord(a: string, b: string): boolean {
  if (Math.abs(a.length - b.length) > 1) return false;
  let i = 0;
  while (i < a.length && a[i] === b[i]) i++;
  if (a.length !== b.length) return a.slice(i + Number(a.length > b.length)) === b.slice(i + Number(b.length > a.length));
  return a.slice(i + 1) === b.slice(i + 1) ||
    (a[i] === b[i + 1] && a[i + 1] === b[i] && a.slice(i + 2) === b.slice(i + 2));
}

// Recreate the locale comparator whenever the active locale changes.
let collatorLocale: Locale | undefined;
let compareKeys: Intl.Collator["compare"] | undefined;
function bySortKey(a: GameRecord, b: GameRecord) {
  const active = locale.value;
  if (!compareKeys || collatorLocale !== active) {
    collatorLocale = active;
    compareKeys = new Intl.Collator(active).compare;
  }
  return compareKeys(a.sortKey, b.sortKey);
}

function matchRank(doc: SearchDoc, q: string, tokens: string[], compact: string): number | null {
  if (doc.compact === compact) return 0;
  if (doc.title.startsWith(q)) return 1;
  if (compact.length > 1 && (doc.initials === compact || doc.compact.startsWith(compact))) return 2;

  // Check each token once. Initials and typos are independent fallback paths:
  // matching one word only by initials and another only by typo is not enough.
  let allPrefixes = true;
  let exact = true;
  let fuzzy = true;
  for (const t of tokens) {
    if (doc.title.includes(t)) {
      // fold() turns every word boundary into a single space.
      allPrefixes &&= doc.title.startsWith(t) || doc.title.includes(" " + t);
      continue;
    }
    allPrefixes = false;
    if (doc.fields.includes(t)) continue;
    exact &&= t.length > 1 && t === doc.initials;
    fuzzy &&= t.length >= 5 && doc.words.some(w => closeWord(t, w));
    if (!exact && !fuzzy) break;
  }
  if (allPrefixes) return 3;
  // Compact substrings can span words even when neither fallback matched.
  if (doc.compact.includes(compact)) return 4;
  if (exact) return 5;
  return fuzzy ? 6 : null;
}

export function searchGames(games: GameRecord[], query: string): GameRecord[] {
  const q = fold(query);
  if (!q) return [];
  const tokens = q.split(" ");
  const compact = tokens.join("");
  // Seven relevance levels, with stable pt-BR ordering only within each level.
  const byRank: GameRecord[][] = [[], [], [], [], [], [], []];
  for (const g of games) {
    let doc = index.get(g);
    if (!doc) { doc = indexGame(g); index.set(g, doc); }
    const rank = matchRank(doc, q, tokens, compact);
    if (rank !== null) byRank[rank].push(g);
  }
  for (const bucket of byRank) bucket.sort(bySortKey);
  return byRank.flat();
}
