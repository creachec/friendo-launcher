import { useEffect, useState } from "preact/hooks";
import { BadgeCheck, Bookmark, Folders, HardDrive, Plus, Star, Pencil, Trash2, FolderOpen, RefreshCw, Sofa } from "lucide-preact";
import type { GameRecord, SmartList } from "../../types";
import * as api from "../../api/tauri";
import { compareLocale, localizeError, t } from "../../i18n";
import { fillPlayModes, libraryGames, providerDisplayName, resolveGameArtwork, settings, updateSettingsPatch } from "../../state/appStore";
import { PLAY_MODE_FILTERS, playerOptions, playModeBadges } from "../../state/playModes";
import { emptyList, selectGames, sizeLabel } from "../../state/organizer";
import { useFocusable, focusById } from "../../nav/focus";
import { SplitPage } from "../../ui/Page";
import { ActionRow, FormSection, PickerRow, ToggleRow, TextRow } from "../../ui/form";
import { useHints } from "../../ui/hints";
import { pushToast } from "../../ui/toast";
import { askConfirm } from "../system/ConfirmDialog";
import { openGameDetails, openGameOptions } from "./gameActions";
import "../../ui/organizer.css";

const failed = (e:unknown) => pushToast({kind:"error", title:t("organizer.tab.storage"),body:localizeError(e)});

function GameEntry({game,info,storage=false,position,modes=false}:{game:GameRecord;info?:api.InstallInfo|null;storage?:boolean;position?:number;modes?:boolean}) {
  const {ref,props} = useFocusable<HTMLButtonElement>({
    id:"org:game:"+game.id, group:"org:results",
    onConfirm:()=> storage && info ? void api.openGameFolder(game.id).catch(failed) : openGameDetails(game),
    onOptions:()=>openGameOptions(game),
  });
  const src = resolveGameArtwork(game,"banner") || resolveGameArtwork(game,"card");
  const s = settings.value;
  const rating = s.gameRatings[game.id];
  const sub = storage ? info?.folder || (info === undefined ? t("organizer.calculating") : t("organizer.folderUnavailable")) :
    [game.platformLabel || providerDisplayName(game.provider),...(modes ? playModeBadges(game,2) : []),
      s.completedGames.includes(game.id) && t("tile.completed"),
      !position && s.playLater.includes(game.id) && t("organizer.inQueue")].filter(Boolean).join(" · ");
  return <button type="button" ref={ref} {...props} class="form-row org-game" data-hint-confirm={storage && info ? t("common.openFolder") : t("organizer.viewGame")} data-hint-options={t("common.options")}>
    {position && <span class="org-position">{position}</span>}
    <span class="org-art">{src && <img loading="lazy" src={src} alt="" onError={e=>e.currentTarget.hidden=true} />}</span>
    <span class="form-text"><b class="form-label">{game.title}</b><span class="form-desc" title={sub}>{sub}</span></span>
    {storage ? <><b>{info === undefined ? "…" : info?.shared ? t("organizer.sharedFolder") : sizeLabel(info?.bytes ?? null)}</b>{info && <FolderOpen />}</> :
      !!rating && <span class="org-stars" aria-label={t("organizer.ratingAria", { rating })}>{"★".repeat(Math.min(5,rating))}</span>}
  </button>;
}

function Storage({games}:{games:GameRecord[]}) {
  const [drives,setDrives] = useState<api.DriveInfo[]>([]);
  const [root,setRoot] = useState("");
  const [run,setRun] = useState(0);
  const [data,setData] = useState<Record<string,api.InstallInfo|null>>({});
  const [error,setError] = useState(false);
  useEffect(()=>{
    let stop = false;
    setData({}); setError(false);
    void api.storageDrives().then(d=>{ if(!stop) setDrives(d); }).catch(()=>{if(!stop)setError(true);});
    let index = 0;
    async function worker() {
      while (!stop && index < games.length) {
        const id = games[index++].id;
        const info = await api.gameStorage(id).catch(()=>{if(!stop)setError(true); return null;});
        if(!stop) setData(previous=>({...previous,[id]:info}));
      }
    }
    const timer = window.setTimeout(()=>{ void worker(); void worker(); },250);
    return ()=>{ stop=true; window.clearTimeout(timer); };
  },[games,run]);
  const done = Object.keys(data).length;
  const results = games.filter(g=>!root || data[g.id]?.folder.toLowerCase().startsWith(root.toLowerCase()))
    .sort((a,b)=>(data[b.id]?.bytes ?? -1) - (data[a.id]?.bytes ?? -1) || compareLocale(a.title, b.title));
  return <>
    <FormSection title={t("organizer.tab.storage")} desc={t("organizer.storageDesc")}>
      {drives.map(d=><div key={d.root} class="org-drive">
        <HardDrive /><b>{d.root}</b>
        <meter min={0} max={d.total} value={d.total-d.free} aria-label={t("organizer.usedSpaceAria", { drive: d.root })} />
        <span>{t("organizer.freeOfTotal", { free: sizeLabel(d.free), total: sizeLabel(d.total) })}</span>
      </div>)}
      <PickerRow id="org:disk" label={t("organizer.drive")} options={[{id:"",label:t("common.allFem")},...drives.map(d=>({id:d.root,label:d.root}))]} value={root} onChange={setRoot} />
      <ActionRow id="org:refresh" icon={RefreshCw} label={done < games.length ? t("organizer.calculatingSizes") : t("organizer.refreshSizes")}
        value={done+" / "+games.length} onConfirm={()=>{setRoot("");setRun(n=>n+1);}} disabled={done < games.length} />
      {error && <p class="t-caption">{t("organizer.storagePartialError")}</p>}
    </FormSection>
    <FormSection title={t("organizer.installationsCount", { count: results.length })} desc={t("organizer.installationsDesc")}>
      {results.map(g=><GameEntry key={g.id} game={g} storage info={data[g.id]} />)}
    </FormSection>
  </>;
}

export function Organizer() {
  const [tab,setTab] = useState("later");
  const [draft,setDraft] = useState<SmartList|null>(null);
  const [editing,setEditing] = useState(-1);
  const [couchPlayers,setCouchPlayers] = useState("0");
  const [couchController,setCouchController] = useState(false);
  const [lookingUp,setLookingUp] = useState(false);
  const s = settings.value;
  const games = libraryGames.value;
  const lists = s.smartLists;
  const index = tab.startsWith("custom:") ? Number(tab.slice(7)) : -1;
  const saved = lists[index];
  const rules = draft || saved || (tab==="couch" ? {...emptyList,mode:"couch",players:+couchPlayers,controller:couchController} :
    {...emptyList,state:tab,minRating:tab==="ratings" ? 1 : 0});
  const showModes = tab==="couch" || !!rules.mode || !!rules.players || !!rules.controller;
  const results = selectGames(rules,games,s);
  const stateOptions = [
    {id:"",label:t("organizer.state.all")}, {id:"new",label:t("organizer.state.new")}, {id:"ongoing",label:t("organizer.state.ongoing")},
    {id:"done",label:t("organizer.state.done")}, {id:"later",label:t("organizer.state.later")},
  ];
  const starOptions = Array.from({length:6}, (_,i)=>({id:String(i),label:i ? t("organizer.starsOrMore", { stars: "★".repeat(i) }) : t("organizer.anyRating")}));
  const modeOptions = [{id:"",label:t("common.all")},...PLAY_MODE_FILTERS.map(f=>({id:f.id,label:f.label}))];
  const playersOpts = playerOptions();
  const nav = [
    {id:"later",label:t("organizer.tab.later"),icon:Bookmark},
    {id:"done",label:t("organizer.tab.done"),icon:BadgeCheck},
    {id:"ratings",label:t("organizer.tab.ratings"),icon:Star},
    {id:"couch",label:t("organizer.tab.couch"),icon:Sofa},
    {id:"create",label:t("organizer.tab.create"),icon:Plus},
    ...lists.map((l,i)=>({id:"custom:"+i,label:l.name,icon:Folders})),
    {id:"storage",label:t("organizer.tab.storage"),icon:HardDrive},
  ];
  const select = (id:string) => {
    if (id===tab) return;
    setTab(id);
    setEditing(-1);
    setDraft(id==="create" ? {...emptyList} : null);
  };
  const go = (id:string) => {
    setTab(id); setDraft(null); setEditing(-1);
    requestAnimationFrame(()=>focusById("nav:"+id));
  };
  const patch = (change:Partial<SmartList>)=>setDraft({...rules,...change});
  const save = async () => {
    const name=rules.name.trim();
    if(!name || name.length>32 || nav.some(n=>n.id!=="custom:"+editing && n.label.toLowerCase()===name.toLowerCase())) {
      pushToast({kind:"error",title:t("organizer.invalidNameTitle"),body:t("organizer.invalidNameBody")}); return;
    }
    const next=[...lists];
    const target=editing<0 ? lists.length : editing;
    next[target]={...rules,name};
    const updated=await updateSettingsPatch({smartLists:next});
    if (updated.smartLists[target]?.name===name) go("custom:"+target);
  };
  const providers = Array.from(new Set(games.map(g=>g.provider)));
  const genres = Array.from(new Set(games.flatMap(g=>g.genres || []).concat(rules.genre).filter(Boolean))).sort(compareLocale);
  const empty = tab==="later" ? t("organizer.emptyLater") :
    tab==="done" ? t("organizer.emptyDone") :
    tab==="ratings" ? t("organizer.emptyRatings") :
    tab==="couch" ? t("organizer.emptyCouch") :
    t("organizer.emptyFiltered");
  const lookUpModes = async () => {
    setLookingUp(true);
    try {
      const found = await fillPlayModes(true);
      pushToast({kind:"info",title:t("organizer.playModesToastTitle"),body:found ? t("organizer.playModesFound", { count: found }) : t("organizer.playModesNone")});
    } finally {
      setLookingUp(false);
    }
  };
  useHints([{action:"back",label:t("common.back")}]);
  return <SplitPage kicker={t("nav.library")} title={t("organizer.title")} nav={nav} active={tab} onSelect={select}>
    {tab==="storage" ? <Storage games={games} /> : <>
      {draft ? <FormSection title={editing<0 ? t("organizer.smartList") : t("organizer.editCollection")} desc={t("organizer.smartListDesc")}>
        <TextRow id="org:name" label={t("organizer.name")} placeholder={t("organizer.namePlaceholder")} value={rules.name} onChange={name=>patch({name})} />
        <PickerRow id="org:provider" label={t("organizer.source")} value={rules.provider} options={[{id:"",label:t("common.allFem")},...Array.from(new Set([...providers,rules.provider])).filter(Boolean).map(id=>({id,label:providerDisplayName(id as GameRecord["provider"])}))]} onChange={provider=>patch({provider})} />
        <PickerRow id="org:genre" label={t("organizer.genre")} desc={!genres.length?t("organizer.noGenresDesc"):undefined} value={rules.genre} options={[{id:"",label:t("common.all")},...genres.map(id=>({id,label:id}))]} onChange={genre=>patch({genre})} />
        <PickerRow id="org:state" label={t("organizer.progress")} value={rules.state} options={stateOptions} onChange={state=>patch({state})} />
        <PickerRow id="org:stars" label={t("tile.myRating")} options={starOptions} value={String(rules.minRating)} onChange={v=>patch({minRating:+v})} />
        <ToggleRow id="org:fav" label={t("organizer.favoritesOnly")} value={rules.favorites} onChange={favorites=>patch({favorites})} />
        <PickerRow id="org:mode" label={t("organizer.playMode")} value={rules.mode ?? ""} options={modeOptions} onChange={mode=>patch({mode})} />
        <PickerRow id="org:players" label={t("organizer.couchPlayers")} desc={t("organizer.couchPlayersDesc")} value={String(rules.players ?? 0)} options={playersOpts} onChange={v=>patch({players:+v})} />
        <ToggleRow id="org:controller" label={t("organizer.controllerOnly")} value={!!rules.controller} onChange={controller=>patch({controller})} />
        <ActionRow id="org:save" icon={Folders} label={t("organizer.saveCollection")} value={t("common.gamesCount", { count: results.length })} onConfirm={()=>void save()} />
        {editing>=0 && <ActionRow id="org:cancel" label={t("organizer.cancelEdit")} onConfirm={()=>go(tab)} />}
      </FormSection> : saved && <FormSection title={t("organizer.smartList")}>
        <ActionRow id="org:edit" icon={Pencil} label={t("organizer.editFiltersAndName")} onConfirm={()=>{setDraft({...saved});setEditing(index);requestAnimationFrame(()=>focusById("org:name"));}} />
        <ActionRow id="org:remove" icon={Trash2} label={t("organizer.deleteCollection")} onConfirm={()=>askConfirm({
          title:t("organizer.deleteCollectionConfirm", { name: saved.name }),body:t("organizer.deleteCollectionBody"),confirmLabel:t("common.delete"),
          onConfirm:async()=>{ const next=lists.filter((_,i)=>i!==index); const updated=await updateSettingsPatch({smartLists:next}); if(updated.smartLists.length===next.length)go("later"); }
        })} />
      </FormSection>}
      {!draft && tab==="couch" && <FormSection title={t("organizer.playTogether")} desc={t("organizer.playTogetherDesc")}>
        <PickerRow id="org:couch-players" label={t("organizer.howManyPeople")} options={playersOpts} value={couchPlayers} onChange={setCouchPlayers} />
        <ToggleRow id="org:couch-controller" label={t("organizer.controllerOnly")} value={couchController} onChange={setCouchController} />
        <ActionRow id="org:modes-refresh" icon={RefreshCw} label={lookingUp ? t("organizer.searchingModes") : t("organizer.searchModesAgain")}
          disabled={lookingUp} onConfirm={()=>void lookUpModes()} />
      </FormSection>}
      <FormSection title={(draft ? t("organizer.preview") : nav.find(n=>n.id===tab)?.label)+" · "+results.length}
        desc={results.length ? tab==="later" ? t("organizer.laterOrderDesc") : t("organizer.ratingOrderDesc") : empty}>
        {results.map((g,i)=><GameEntry key={g.id} game={g} modes={showModes} position={rules.state==="later" ? i+1 : undefined} />)}
      </FormSection>
    </>}
  </SplitPage>;
}
