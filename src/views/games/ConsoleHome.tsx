import { cachedVoice } from "../../state/player";
import { useEffect, useMemo, useState } from "preact/hooks";
import type { ComponentChildren } from "preact";
import {
  Bell, House, Headphones, Blocks, Clock3, Ellipsis, Gamepad2, Grid2X2, Images, LibraryBig, MicOff,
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
type ConsoleTab = { id:string; label:string; icon?:typeof House };
const xboxTabs: ConsoleTab[] = [
  { id:"inicio", label:"Início", icon:House },
  { id:"biblioteca", label:"Meus jogos", icon:LibraryBig },
  { id:"apps", label:"Aplicativos", icon:Grid2X2 },
  { id:"conquistas", label:"Conquistas", icon:Trophy },
  { id:"midia", label:"Mídia", icon:Images },
  { id:"voice", label:"Friendo Voice", icon:Headphones },
];
const psTabs: ConsoleTab[] = [
  { id:"inicio", label:"Jogos" },
  { id:"biblioteca", label:"Biblioteca" },
  { id:"midia", label:"Mídia" },
  { id:"welcome", label:"Mais" },
];
const psMore = [
  { id:"welcome", label:"Boas-vindas" },
  { id:"apps", label:"Aplicativos" },
  { id:"conquistas", label:"Troféus" },
  { id:"voice", label:"Friendo Voice" },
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
  const name = voice?.player.name || profile.value.displayName || settings.value.profileDisplayName || "Jogador";
  const avatar = voice?.player.avatar || profile.value.avatarUrl;
  const total = useMemo(() => libraryGames.value.reduce((n, g) => n + (achievements(g)?.earned ?? 0), 0), [libraryGames.value]);
  const account = <Action id="top:profile" name="Perfil" style="pad-account" run={profilePage}>
    <span class="pad-avatar">{avatar ? <img alt="" src={avatar} /> : name.slice(0,1).toUpperCase()}</span>
    {!lumen && <span class="pad-name"><b>{name}</b><small><Trophy /> {(voice?.library?.summary?.achievements_earned ?? total).toLocaleString("pt-BR")}</small></span>}
  </Action>;
  const tools = <>
    <Action id="top:search" name="Buscar" run={search}><Search /></Action>
    <Action id="top:settings" name="Ajustes" run={setup}><Settings /></Action>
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
    <nav class={lumen ? "ps-tabs" : "xb-tools"} aria-label="Seções">
      {showPad && <Glyph action="lb" />}
      {(lumen ? psTabs : xboxTabs).map(tab => {
        const Icon = tab.icon;
        return <Action key={tab.id} id={`dock:${tab.id}`} group="console-tabs" name={tab.label}
          current={selected === tab.id} run={tab.id === "inicio" ? start : () => openSection(tab.id)}>
          {Icon ? <Icon /> : tab.label}
        </Action>;
      })}
      {showPad && <Glyph action="rb" />}
    </nav>
    <div class="pad-status">
      {tools}
      {lumen ? account : <>
        {voiceCall.value.connected && voiceCall.value.muted && <MicOff aria-label="Microfone desligado" />}
        <Action id="top:friends" name="Amigos" run={social}><Users /></Action>
        <Action id="top:notifications" name="Notificações" run={alerts}><Bell />
          {unreadNotificationCount.value > 0 && <i class="unread-dot" />}</Action>
      </>}
      <PadBattery />
      <time>{now.toLocaleTimeString("pt-BR",{ hour:"2-digit", minute:"2-digit" })}</time>
    </div>
  </header>;
}

function GameTile({ game, active }: { game: GameRecord; active: boolean }) {
  return <div class="pad-slot" data-current={active}>
    <Tile id={`console:${game.id}`} group="console-games" game={game} autoFocus={active}
      hintConfirm="Jogar" onConfirm={() => void playGame(game)}
      onOptions={() => openGameOptions(game)} onSelect={() => openEditMedia(game)}
      onFocus={() => { stageGameId.value = game.id; }} />
  </div>;
}

function Xbox({ games, current, openSection }: RowProps) {
  const shortcuts = [
    { id:"media", label:"Mídia", icon:Clapperboard, go:()=>openSection("midia") },
    { id:"voice", label:"Amigos", icon:Users, go:social },
    { id:"gallery", label:"Capturas", icon:Images, go:gallery },
    { id:"apps", label:"Apps", icon:Blocks, go:()=>openSection("apps") },
    { id:"ach", label:"Conquistas", icon:Trophy, go:()=>openSection("conquistas") },
    { id:"profile", label:"Perfil", icon:UserRound, go:profilePage },
  ];
  return <main class="xb-main" data-focus-region="content">
    <section class="pad-rail" aria-label="Jogos recentes">
      {games.map(g => <GameTile key={g.id} game={g} active={current.id === g.id} />)}
      {shortcuts.slice(0, Math.max(0,9-games.length)).map(({id,label,icon:Icon,go}) =>
        <Action key={id} id={`pin:${id}`} group="console-games" style={`xb-pin pin-${id}`} name={label} run={go}>
          <Icon /><span>{label}</span>
        </Action>)}
    </section>
    <section class="xb-cards" aria-label="Atalhos de início">
      <Action id="console-library" group="xb-cards" name="Meus jogos" run={() => openSection("biblioteca")}>
        <div class="xb-collage">{games.slice(0,4).map(g => <Art key={g.id} game={g} slot="card" />)}</div>
        <Gamepad2 /><span>Meus jogos</span>
      </Action>
      <Action id="console-personalize" group="xb-cards" name="Personalizar início"
        run={() => pushScreen("settings", {section:"aparencia"})}>
        <MonitorCog /><span>Personalizar início</span>
      </Action>
      <Action id="console-details" group="xb-cards" name="Detalhes do jogo" run={() => openGameDetails(current)}>
        <Art game={current} slot="card" /><small>{providerDisplayName(current.provider)}</small><span>{current.title}</span>
      </Action>
      <Action id="console-media" group="xb-cards" name="Capturas e vídeos" run={gallery}>
        <Art game={current} slot="hero" /><Images /><span>Capturas e vídeos</span>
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
  const shortcut = focus === "console-library" ? "Biblioteca de jogos" : focus === "ps-apps" ? "Aplicativos" : null;
  return <main class="ps-main" data-focus-region="content">
    <section class="ps-strip" aria-label="Jogos recentes">
      <div class="pad-rail" style={{ transform: `translateX(${-6.34 * games.indexOf(g)}vw)` }}>
        <Action id="console-library" group="console-games" style="ps-library" name="Biblioteca de jogos"
          run={() => openSection("biblioteca")}><Grid2X2 /></Action>
        {games.map(item => <GameTile key={item.id} game={item} active={g.id === item.id} />)}
        <Action id="ps-apps" group="console-games" style="ps-library" name="Aplicativos" run={() => openSection("apps")}><Blocks /></Action>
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
          <Action id="ps-play" group="ps-actions" name="Jogar" run={() => void playGame(g)}>Jogar</Action>
          <Action id="ps-more" group="ps-actions" name="Mais opções" run={() => openGameOptions(g)}><Ellipsis /></Action>
        </div>
      </div>
      <div class="ps-side">
        <Action id="console-details" name="Detalhes do jogo" run={() => openGameDetails(g)}>
          <Art game={g} slot="card" fallback={<Gamepad2 />} />
          <span>Detalhes do jogo</span>
        </Action>
        {time > 0 && <div class="ps-time"><Clock3 />{formatPlayTime(time)}</div>}
      </div>
    </section>
    <section class="ps-cards" aria-label="Atividades">
      <Action id="dock:conquistas" group="ps-cards" name="Troféus" run={() => pushScreen("achievements",{gameId:g.id})}>
        <Trophy /><span>Troféus</span>
        {progress && <small>{progress.earned}{progress.total > 0 && ` / ${progress.total}`}</small>}
      </Action>
      <Action id="top:friends" group="ps-cards" name="Amigos que jogam" run={social}>
        <Users /><span>Amigos que jogam</span>
        {playing.length > 0 && <small>{playing.length}</small>}
      </Action>
      <Action id="console-media" group="ps-cards" name="Capturas" run={gallery}>
        <Art game={g} slot="hero" /><Images /><span>Capturas</span>
      </Action>
    </section>
  </main>;
}

export function ConsoleHome(p: HomeProps) {
  const games = useMemo(() => [...libraryGames.value].sort((a, b) =>
    (lastPlayed(b) ?? 0) - (lastPlayed(a) ?? 0) || Number(b.favorite) - Number(a.favorite)
    || (b.addedAt ?? 0) - (a.addedAt ?? 0) || a.sortKey.localeCompare(b.sortKey)
  ).slice(0, p.lumen ? 11 : 9), [libraryGames.value, p.lumen]);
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
      <nav class="ps-subnav" data-focus-region="more" aria-label="Mais opções do console">
        {psMore.map(tab => <Action key={tab.id} id={`more:${tab.id}`} group="ps-more-tabs"
          current={props.section === tab.id} name={tab.label} run={() => props.openSection(tab.id)}>
          {tab.label}
        </Action>)}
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
    <h1>Boas-vindas, {profile.value.displayName || settings.value.profileDisplayName || "Jogador"}</h1>
    <div class="welcome-cards">
      {latest && <Action id="welcome:play" name="Detalhes do jogo" run={() => openGameDetails(latest)}>
        <Art game={latest} slot="card" /><span><Gamepad2 />{lastPlayed(latest) ? "Continuar jogando" : "Em destaque"}</span>
        <strong>{latest.title}</strong>
      </Action>}
      <Action id="welcome:games" name="Biblioteca" run={() => openSection("biblioteca")}>
        <span><LibraryBig />Biblioteca</span><strong>{collection.length} {collection.length === 1 ? "jogo" : "jogos"}</strong>
      </Action>
      <Action id="welcome:trophy" name="Troféus" run={() => openSection("conquistas")}>
        <span><Trophy />Troféus</span><strong>{total.toLocaleString("pt-BR")}</strong>
      </Action>
      <Action id="welcome:friends" name="Amigos" run={social}>
        <span><Users />Amigos</span><strong>{playing.length} jogando</strong>
      </Action>
      <Action id="welcome:gallery" name="Capturas e vídeos" run={gallery}>
        <span><Images />Galeria</span><strong>Capturas e vídeos</strong>
      </Action>
      <Action id="welcome:voice" name="Friendo Voice" run={() => openSection("voice")}>
        <span><Headphones />Friendo Voice</span><strong>{voiceCall.value.connected ? "Em chamada" : "Abrir salas"}</strong>
      </Action>
      <Action id="welcome:apps" name="Aplicativos" run={() => openSection("apps")}>
        <span><Blocks />Aplicativos</span><strong>Meus apps</strong>
      </Action>
    </div>
  </div>;
}
