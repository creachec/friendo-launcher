import { cachedVoice } from "../../state/player";
import { useEffect, useMemo, useState } from "preact/hooks";
import type { ComponentChildren } from "preact";
import { compareLocale, formatNumber, formatTime, locale, t, type TranslationKey } from "../../i18n";
import {
  Bell, House, Headphones, Blocks, Clock3, Download, Ellipsis, Gamepad2, Grid2X2, Images, LibraryBig, MicOff,
  MonitorCog, Search, Settings, Trophy, Users, UserRound, Clapperboard,
} from "lucide-preact";
import { focusById, focusedId, useFocusable } from "../../nav/focus";
import { pushScreen } from "../../nav/router";
import { stageGameId } from "../../shell/stage";
import {
  formatPlayTime, friends, libraryGames, profile, providerDisplayName,
  resolveGameArtwork, settings, unreadNotificationCount, voiceCall,
} from "../../state/appStore";
import { achievements, lastPlayed, playTime } from "../../state/gameStats";
import type { GameRecord } from "../../types";
import { Tile } from "../../ui/Tile";
import { useClock } from "../../ui/TopBar";
import { PadBattery } from "../../ui/PadBattery";
import { openEditMedia, openGameDetails, openGameOptions, playGame } from "./gameActions";

import { inputSource } from "../../nav/input";
import { Glyph } from "../../ui/Glyph";

// Both the header and the shoulder buttons consume the same ordered lists.
// Utilities (search, settings, profile) open other screens, never a tab.
type ConsoleTab = { id:string; labelKey:TranslationKey; icon?:typeof House };
const xboxTabs: ConsoleTab[] = [
  { id:"inicio", labelKey:"nav.home", icon:House },
  { id:"biblioteca", labelKey:"nav.myGames", icon:LibraryBig },
  { id:"baixar", labelKey:"nav.getGames", icon:Download },
  { id:"apps", labelKey:"nav.applications", icon:Grid2X2 },
  { id:"conquistas", labelKey:"nav.achievements", icon:Trophy },
  { id:"midia", labelKey:"nav.media", icon:Images },
  { id:"voice", labelKey:"nav.voice", icon:Headphones },
];
const psTabs: ConsoleTab[] = [
  { id:"inicio", labelKey:"nav.games" },
  { id:"biblioteca", labelKey:"nav.library" },
  { id:"baixar", labelKey:"nav.getGames" },
  { id:"midia", labelKey:"nav.media" },
  { id:"welcome", labelKey:"nav.more" },
];
const psMore: Array<{ id: string; labelKey: TranslationKey }> = [
  { id:"welcome", labelKey:"nav.welcome" },
  { id:"apps", labelKey:"nav.applications" },
  { id:"conquistas", labelKey:"nav.trophies" },
  { id:"voice", labelKey:"nav.voice" },
];

export function consoleTab(lumen:boolean, section:string): string {
  if (lumen && psMore.some(tab => tab.id === section)) return "welcome";
  return (lumen ? psTabs : xboxTabs).some(tab => tab.id === section) ? section : "inicio";
}

export function stepConsoleTab(lumen:boolean, section:string, delta:1|-1): string {
  const tabs = lumen ? psTabs : xboxTabs;
  const index = tabs.findIndex(tab => tab.id === consoleTab(lumen,section));
  return tabs[(index + delta + tabs.length) % tabs.length].id;
}

type OpenSection = (id: string) => void;
type HomeProps = { lumen: boolean; openSection: OpenSection };
type FrameProps = HomeProps & { section: string; children: ComponentChildren };
type RowProps = { games: GameRecord[]; current: GameRecord; openSection: OpenSection };

export function Action(p: { current?: boolean; id: string; name: string; group?: string; style?: string; run: () => void; children: ComponentChildren }) {
  const { ref, props } = useFocusable<HTMLButtonElement>({ id: p.id, group: p.group, onConfirm: p.run });
  return <button ref={ref} {...props} type="button" class={`pad-action ${p.style ?? ""}`}
    aria-current={p.current ? "page" : undefined} aria-label={p.name} data-hint-confirm={p.name}>{p.children}</button>;
}

function Art({ game, slot, fallback }: { game: GameRecord; slot: "card" | "hero" | "logo"; fallback?: ComponentChildren }) {
  const src = resolveGameArtwork(game, slot);
  const [failed, setFailed] = useState<string>();
  return src && src !== failed ? <img alt="" src={src} draggable={false} decoding="async" onError={() => setFailed(src)} />
    : <>{fallback}</>;
}

const profilePage = () => pushScreen("profile");
const alerts = () => pushScreen("profile", { section: "notificacoes" });
const setup = () => pushScreen("settings");
const search = () => pushScreen("search");
const gallery = () => pushScreen("gallery");
const social = () => pushScreen("friends");

function Header({ lumen, openSection, section }: Omit<FrameProps,"children">) {
  const now = useClock();
  const voice = cachedVoice.value;
  const name = voice?.player.name || profile.value.displayName || settings.value.profileDisplayName || t("common.playerDefault");
  const avatar = voice?.player.avatar || profile.value.avatarUrl;
  const total = useMemo(() => libraryGames.value.reduce((n, g) => n + (achievements(g)?.earned ?? 0), 0), [libraryGames.value]);
  const account = <Action id="top:profile" name={t("nav.profile")} style="pad-account" run={profilePage}>
    <span class="pad-avatar">{avatar ? <img alt="" src={avatar} /> : name.slice(0,1).toUpperCase()}</span>
    {!lumen && <span class="pad-name"><b>{name}</b><small><Trophy /> {formatNumber(voice?.library?.summary?.achievements_earned ?? total)}</small></span>}
  </Action>;
  const tools = <>
    <Action id="top:search" name={t("common.search")} run={search}><Search /></Action>
    <Action id="top:settings" name={t("nav.settings")} run={setup}><Settings /></Action>
  </>;
  const start = () => {
    if (section !== "inicio") openSection("inicio");
    else if (lumen && focusById("ps-play")) return;
    else focusById(`console:${stageGameId.peek()}`);
  };
  const selected = consoleTab(lumen, section);
  const showPad = inputSource.value === "gamepad";
  return <header class="pad-header" data-focus-region="top">
    {!lumen && account}
    <nav class={lumen ? "ps-tabs" : "xb-tools"} aria-label={t("common.sections")}>
      {showPad && <Glyph action="lb" />}
      {(lumen ? psTabs : xboxTabs).map(tab => {
        const Icon = tab.icon;
        const label = t(tab.labelKey);
        return <Action key={tab.id} id={`dock:${tab.id}`} group="console-tabs" name={label}
          current={selected === tab.id} run={tab.id === "inicio" ? start : () => openSection(tab.id)}>
          {Icon ? <Icon /> : label}
        </Action>;
      })}
      {showPad && <Glyph action="rb" />}
    </nav>
    <div class="pad-status">
      {tools}
      {lumen ? account : <>
        {voiceCall.value.connected && voiceCall.value.muted && <MicOff aria-label={t("home.micMuted")} />}
        <Action id="top:friends" name={t("nav.friends")} run={social}><Users /></Action>
        <Action id="top:notifications" name={t("nav.notifications")} run={alerts}><Bell />
          {unreadNotificationCount.value > 0 && <i class="unread-dot" />}</Action>
      </>}
      <PadBattery />
      <time>{formatTime(now, { hour:"2-digit", minute:"2-digit" })}</time>
    </div>
  </header>;
}

function GameTile({ game, active }: { game: GameRecord; active: boolean }) {
  return <div class="pad-slot" data-current={active}>
    <Tile id={`console:${game.id}`} group="console-games" game={game} autoFocus={active}
      hintConfirm={t("common.play")} onConfirm={() => void playGame(game)}
      onOptions={() => openGameOptions(game)} onSelect={() => openEditMedia(game)}
      onFocus={() => { stageGameId.value = game.id; }} />
  </div>;
}

function Xbox({ games, current, openSection }: RowProps) {
  const shortcuts = [
    { id:"get", label:t("nav.getGames"), icon:Download, go:()=>openSection("baixar") },
    { id:"media", label:t("nav.media"), icon:Clapperboard, go:()=>openSection("midia") },
    { id:"voice", label:t("nav.friends"), icon:Users, go:social },
    { id:"gallery", label:t("game.captures"), icon:Images, go:gallery },
    { id:"apps", label:t("nav.apps"), icon:Blocks, go:()=>openSection("apps") },
    { id:"ach", label:t("nav.achievements"), icon:Trophy, go:()=>openSection("conquistas") },
    { id:"profile", label:t("nav.profile"), icon:UserRound, go:profilePage },
  ];
  return <main class="xb-main" data-focus-region="content">
    <section class="pad-rail" aria-label={t("home.recentGames")}>
      {games.map(g => <GameTile key={g.id} game={g} active={current.id === g.id} />)}
      {shortcuts.slice(0, Math.max(0,9-games.length)).map(({id,label,icon:Icon,go}) =>
        <Action key={id} id={`pin:${id}`} group="console-games" style={`xb-pin pin-${id}`} name={label} run={go}>
          <Icon /><span>{label}</span>
        </Action>)}
    </section>
    <section class="xb-cards" aria-label={t("home.homeShortcuts")}>
      <Action id="console-library" group="xb-cards" name={t("nav.myGames")} run={() => openSection("biblioteca")}>
        <div class="xb-collage">{games.slice(0,4).map(g => <Art key={g.id} game={g} slot="card" />)}</div>
        <Gamepad2 /><span>{t("nav.myGames")}</span>
      </Action>
      <Action id="console-personalize" group="xb-cards" name={t("home.personalizeHome")}
        run={() => pushScreen("settings", {section:"aparencia"})}>
        <MonitorCog /><span>{t("home.personalizeHome")}</span>
      </Action>
      <Action id="console-details" group="xb-cards" name={t("home.gameDetails")} run={() => openGameDetails(current)}>
        <Art game={current} slot="card" /><small>{providerDisplayName(current.provider)}</small><span>{current.title}</span>
      </Action>
      <Action id="console-media" group="xb-cards" name={t("home.capturesAndVideos")} run={gallery}>
        <Art game={current} slot="hero" /><Images /><span>{t("home.capturesAndVideos")}</span>
      </Action>
    </section>
  </main>;
}

function PlayStation({ games, current: g, openSection }: RowProps) {
  const progress = achievements(g);
  const time = playTime(g);
  const playing = friends.value.filter(f => f.playingGameTitle?.toLowerCase() === g.title.toLowerCase());
  const label = providerDisplayName(g.provider);
  const focus = focusedId.value;
  const shortcut = focus === "console-library" ? t("nav.gameLibrary") : focus === "ps-apps" ? t("nav.applications") : null;
  return <main class="ps-main" data-focus-region="content">
    <section class="ps-strip" aria-label={t("home.recentGames")}>
      <div class="pad-rail" style={{ transform: `translateX(${-6.34 * games.indexOf(g)}vw)` }}>
        <Action id="console-library" group="console-games" style="ps-library" name={t("nav.gameLibrary")}
          run={() => openSection("biblioteca")}><Grid2X2 /></Action>
        {games.map(item => <GameTile key={item.id} game={item} active={g.id === item.id} />)}
        <Action id="ps-apps" group="console-games" style="ps-library" name={t("nav.applications")} run={() => openSection("apps")}><Blocks /></Action>
      </div>
      <div class="ps-caption" key={g.id}>
        {shortcut ? <span>{shortcut}</span> : <><b>{label}</b><span>{g.title}</span></>}
      </div>
    </section>
    <section class="ps-showcase">
      <div class="ps-game">
        <div class="ps-logo" key={g.id} aria-label={g.title}>
          <Art game={g} slot="logo" fallback={<h1>{g.title}</h1>} />
        </div>
        <div class="ps-sub">{g.genres?.slice(0,2).join(" · ") || g.developer || g.platformLabel || label}</div>
        <div class="ps-actions">
          <Action id="ps-play" group="ps-actions" name={t("common.play")} run={() => void playGame(g)}>{t("common.play")}</Action>
          <Action id="ps-more" group="ps-actions" name={t("home.moreOptions")} run={() => openGameOptions(g)}><Ellipsis /></Action>
        </div>
      </div>
      <div class="ps-side">
        <Action id="console-details" name={t("home.gameDetails")} run={() => openGameDetails(g)}>
          <Art game={g} slot="card" fallback={<Gamepad2 />} />
          <span>{t("home.gameDetails")}</span>
        </Action>
        {time > 0 && <div class="ps-time"><Clock3 />{formatPlayTime(time)}</div>}
      </div>
    </section>
    <section class="ps-cards" aria-label={t("home.activities")}>
      <Action id="dock:conquistas" group="ps-cards" name={t("nav.trophies")} run={() => pushScreen("achievements",{gameId:g.id})}>
        <Trophy /><span>{t("nav.trophies")}</span>
        {progress && <small>{progress.earned}{progress.total > 0 && ` / ${progress.total}`}</small>}
      </Action>
      <Action id="top:friends" group="ps-cards" name={t("home.friendsPlaying")} run={social}>
        <Users /><span>{t("home.friendsPlaying")}</span>
        {playing.length > 0 && <small>{playing.length}</small>}
      </Action>
      <Action id="console-media" group="ps-cards" name={t("game.captures")} run={gallery}>
        <Art game={g} slot="hero" /><Images /><span>{t("game.captures")}</span>
      </Action>
    </section>
  </main>;
}

export function ConsoleHome(p: HomeProps) {
  const lang = locale.value;
  const games = useMemo(() => [...libraryGames.value].sort((a, b) =>
    (lastPlayed(b) ?? 0) - (lastPlayed(a) ?? 0) || Number(b.favorite) - Number(a.favorite)
    || (b.addedAt ?? 0) - (a.addedAt ?? 0) || compareLocale(a.sortKey, b.sortKey)
  ).slice(0, p.lumen ? 11 : 9), [libraryGames.value, p.lumen, lang]);
  const current = games.find((g) => stageGameId.value === g.id) ?? games[0];
  useEffect(() => { if (current) stageGameId.value = current.id; }, [current?.id]);
  if (!current) return null;
  const Body = p.lumen ? PlayStation : Xbox;
  return <Body games={games} current={current} openSection={p.openSection} />;
}

/** Keep the same header DOM and hit targets as the user changes sections. */
export function ConsoleFrame({ children, ...props }: FrameProps) {
  return <div class={`console-home ${props.lumen ? "ps-home" : "xb-home"}`} data-section={props.section}>
    <Header {...props} />
    {props.lumen && consoleTab(true, props.section) === "welcome" &&
      <nav class="ps-subnav" data-focus-region="more" aria-label={t("nav.consoleMore")}>
        {psMore.map(tab => {
          const label = t(tab.labelKey);
          return <Action key={tab.id} id={`more:${tab.id}`} group="ps-more-tabs"
            current={props.section === tab.id} name={label} run={() => props.openSection(tab.id)}>
            {label}
          </Action>;
        })}
      </nav>}
    {children}
  </div>;
}

export function Welcome({ openSection }: { openSection: OpenSection }) {
  const collection = libraryGames.value;
  const latest = useMemo(() => [...collection].sort((a,b) => (lastPlayed(b) ?? 0) - (lastPlayed(a) ?? 0))[0], [collection]);
  const total = collection.reduce((n,g) => n + (achievements(g)?.earned ?? 0), 0);
  const playing = friends.value.filter(f => f.playingGameTitle);
  return <div class="welcome">
    <h1>{t("home.welcomeGreeting", { name: profile.value.displayName || settings.value.profileDisplayName || t("common.playerDefault") })}</h1>
    <div class="welcome-cards">
      {latest && <Action id="welcome:play" name={t("home.gameDetails")} run={() => openGameDetails(latest)}>
        <Art game={latest} slot="card" /><span><Gamepad2 />{lastPlayed(latest) ? t("home.continuePlaying") : t("home.featured")}</span>
        <strong>{latest.title}</strong>
      </Action>}
      <Action id="welcome:games" name={t("nav.library")} run={() => openSection("biblioteca")}>
        <span><LibraryBig />{t("nav.library")}</span><strong>{t("common.gamesCount", { count: collection.length })}</strong>
      </Action>
      <Action id="welcome:trophy" name={t("nav.trophies")} run={() => openSection("conquistas")}>
        <span><Trophy />{t("nav.trophies")}</span><strong>{formatNumber(total)}</strong>
      </Action>
      <Action id="welcome:friends" name={t("nav.friends")} run={social}>
        <span><Users />{t("nav.friends")}</span><strong>{t("home.friendsPlayingCount", { count: playing.length })}</strong>
      </Action>
      <Action id="welcome:gallery" name={t("home.capturesAndVideos")} run={gallery}>
        <span><Images />{t("nav.gallery")}</span><strong>{t("home.capturesAndVideos")}</strong>
      </Action>
      <Action id="welcome:voice" name={t("nav.voice")} run={() => openSection("voice")}>
        <span><Headphones />{t("nav.voice")}</span><strong>{voiceCall.value.connected ? t("home.inCall") : t("home.openRooms")}</strong>
      </Action>
      <Action id="welcome:apps" name={t("nav.applications")} run={() => openSection("apps")}>
        <span><Blocks />{t("nav.applications")}</span><strong>{t("home.myApps")}</strong>
      </Action>
    </div>
  </div>;
}
