import type { GameRecord } from "../types";

export function fold(text: string): string {
  return text.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase()
    .replace(/[^\p{L}\p{N}]+/gu, " ").trim();
}

function indexGame(g: GameRecord) {
  const title = fold(g.title);
  const words = title.split(" ");
  const initials = words.map((w) => /^\d+$/.test(w) ? w : w[0]).join("");
  const source = g.provider === "manual" ? "pc local manual solto" : g.provider === "xbox" ? "xbox game pass" : g.provider;
  const fields = fold([g.platformLabel, source, ...g.genres, g.developer, g.installDir?.split(/[\\/]/).pop()].join(" "));
  return { title, words, initials, compact: words.join(""), fields };
}

const index = new WeakMap<GameRecord, ReturnType<typeof indexGame>>();

// At most one insertion, deletion, substitution or adjacent key transposition.
function closeWord(a: string, b: string): boolean {
  if (a.length < 5 || Math.abs(a.length - b.length) > 1) return false;
  let i = 0;
  while (i < a.length && a[i] === b[i]) i++;
  if (a.length !== b.length) return a.slice(i + Number(a.length > b.length)) === b.slice(i + Number(b.length > a.length));
  return a.slice(i + 1) === b.slice(i + 1) ||
    (a[i] === b[i + 1] && a[i + 1] === b[i] && a.slice(i + 2) === b.slice(i + 2));
}

export function searchGames(games: GameRecord[], query: string): GameRecord[] {
  const q = fold(query);
  if (!q) return [];
  const tokens = q.split(" ");
  const compact = tokens.join("");
  const hits: [number, GameRecord][] = [];
  for (const g of games) {
    let doc = index.get(g);
    if (!doc) { doc = indexGame(g); index.set(g, doc); }
    const { title, words, fields, initials } = doc;
    let rank = 0;
    if (doc.compact === compact) rank = 0;
    else if (title.startsWith(q)) rank = 1;
    else if (compact.length > 1 && (initials === compact || doc.compact.startsWith(compact))) rank = 2;
    else if (tokens.every(t => words.some(w => w.startsWith(t)))) rank = 3;
    else if (doc.compact.includes(compact)) rank = 4;
    else if (tokens.every(t => title.includes(t) || fields.includes(t) || (t.length > 1 && t === initials))) rank = 5;
    else if (tokens.every(t => title.includes(t) || fields.includes(t) || words.some(w => closeWord(t,w)))) rank = 6;
    else continue;
    hits.push([rank,g]);
  }
  return hits.sort(([a,x],[b,y]) => a-b || x.sortKey.localeCompare(y.sortKey,"pt-BR")).map(([,g]) => g);
}
