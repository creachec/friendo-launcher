import { compareLocale, formatNumber, t } from "../i18n";
import type { GameRecord, ShellSettings, SmartList } from "../types";
import { lastPlayed, playTime } from "./gameStats";
import { fitsPlayers, hasControllerSupport, matchesModeFilter } from "./playModes";

export const emptyList: SmartList = {
  name:"", provider:"", genre:"", state:"", minRating:0, favorites:false, mode:"", players:0, controller:false,
};

export function selectGames(list:SmartList, games:GameRecord[], s:ShellSettings) {
  const done = new Set(s.completedGames);
  const later = new Map(s.playLater.map((id,i) => [id,i]));
  const results = games.filter(g => {
    if (g.provider === "windows_app" || (g.hidden && !s.showHiddenGames)) return false;
    if (list.provider && list.provider !== g.provider) return false;
    if (list.genre && !g.genres?.includes(list.genre)) return false;
    if (list.favorites && !g.favorite) return false;
    if ((s.gameRatings[g.id] || 0) < list.minRating) return false;
    if (!matchesModeFilter(g, list.mode)) return false;
    if (!fitsPlayers(g, list.players)) return false;
    if (list.controller && !hasControllerSupport(g)) return false;
    switch (list.state) {
      case "new": return !playTime(g) && !lastPlayed(g) && !g.playCount && !done.has(g.id);
      case "ongoing": return !done.has(g.id) && !!(playTime(g) || lastPlayed(g) || g.playCount);
      case "done": return done.has(g.id);
      case "later": return later.has(g.id);
      default: return true;
    }
  });
  return results.sort((a,b) => list.state === "later" ? later.get(a.id)! - later.get(b.id)! :
    (s.gameRatings[b.id] || 0) - (s.gameRatings[a.id] || 0) || compareLocale(a.title, b.title));
}

export function supportsOptions(game:GameRecord) {
  return game.provider === "steam" ? /^\d+$/.test(game.providerGameId) :
    ["manual","epic","gog","itch"].includes(game.provider) && /\.exe$/i.test(game.executablePath || "");
}

export function sizeLabel(bytes:number | null) {
  if (bytes == null) return t("common.unavailable");
  const i = Math.min(4,Math.floor(Math.log(Math.max(1,bytes)) / Math.log(1024)));
  return formatNumber(bytes / 1024**i, { maximumFractionDigits: 1 }) + " " + ["B","KiB","MiB","GiB","TiB"][i];
}
