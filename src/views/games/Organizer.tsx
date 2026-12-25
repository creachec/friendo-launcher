import { useEffect, useState } from "preact/hooks";
import { BadgeCheck, Bookmark, Folders, HardDrive, Plus, Star, Pencil, Trash2, FolderOpen, RefreshCw, Sofa } from "lucide-preact";
import type { GameRecord, SmartList } from "../../types";
import * as api from "../../api/tauri";
import { fillPlayModes, libraryGames, providerDisplayName, resolveGameArtwork, settings, updateSettingsPatch } from "../../state/appStore";
import { PLAY_MODE_FILTERS, PLAYER_OPTIONS, playModeBadges } from "../../state/playModes";
import { emptyList, selectGames, sizeLabel } from "../../state/organizer";
import { useFocusable, focusById } from "../../nav/focus";
import { SplitPage } from "../../ui/Page";
import { ActionRow, FormSection, PickerRow, ToggleRow, TextRow } from "../../ui/form";
import { useHints } from "../../ui/hints";
import { pushToast } from "../../ui/toast";
import { askConfirm } from "../system/ConfirmDialog";
import { openGameDetails, openGameOptions } from "./gameActions";
import "../../ui/organizer.css";

const options = [
  {id:"",label:"Todos"}, {id:"new",label:"Nunca jogados"}, {id:"ongoing",label:"Em andamento"},
  {id:"done",label:"Zerados"}, {id:"later",label:"Jogar depois"},
];
const stars = Array.from({length:6}, (_,i)=>({id:String(i),label:i ? "★".repeat(i) + " ou mais" : "Qualquer nota"}));
const failed = (e:unknown) => pushToast({kind:"error", title:"Armazenamento",body:String(e)});
const modeOptions = [{id:"",label:"Todos"},...PLAY_MODE_FILTERS.map(f=>({id:f.id,label:f.label}))];

function GameEntry({game,info,storage=false,position,modes=false}:{game:GameRecord;info?:api.InstallInfo|null;storage?:boolean;position?:number;modes?:boolean}) {
  const {ref,props} = useFocusable<HTMLButtonElement>({
    id:"org:game:"+game.id, group:"org:results",
    onConfirm:()=> storage && info ? void api.openGameFolder(game.id).catch(failed) : openGameDetails(game),
    onOptions:()=>openGameOptions(game),
  });
  const src = resolveGameArtwork(game,"banner") || resolveGameArtwork(game,"card");
  const s = settings.value;
  const rating = s.gameRatings[game.id];
  const sub = storage ? info?.folder || (info === undefined ? "Calculando…" : "Pasta indisponível") :
    [game.platformLabel || providerDisplayName(game.provider),...(modes ? playModeBadges(game,2) : []),
      s.completedGames.includes(game.id) && "Zerado",
      !position && s.playLater.includes(game.id) && "Na fila"].filter(Boolean).join(" · ");
  return <button type="button" ref={ref} {...props} class="form-row org-game" data-hint-confirm={storage && info ? "Abrir pasta" : "Ver jogo"} data-hint-options="Opções">
    {position && <span class="org-position">{position}</span>}
    <span class="org-art">{src && <img loading="lazy" src={src} alt="" onError={e=>e.currentTarget.hidden=true} />}</span>
    <span class="form-text"><b class="form-label">{game.title}</b><span class="form-desc" title={sub}>{sub}</span></span>
    {storage ? <><b>{info === undefined ? "…" : info?.shared ? "Pasta compartilhada" : sizeLabel(info?.bytes ?? null)}</b>{info && <FolderOpen />}</> :
      !!rating && <span class="org-stars" aria-label={rating+" de 5"}>{"★".repeat(Math.min(5,rating))}</span>}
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
    .sort((a,b)=>(data[b.id]?.bytes ?? -1) - (data[a.id]?.bytes ?? -1) || a.title.localeCompare(b.title));
  return <>
    <FormSection title="Armazenamento" desc="Tamanho dos arquivos, do maior para o menor. Pastas compartilhadas aparecem sem tamanho.">
      {drives.map(d=><div key={d.root} class="org-drive">
        <HardDrive /><b>{d.root}</b>
        <meter min={0} max={d.total} value={d.total-d.free} aria-label={"Espaço usado em "+d.root} />
        <span>{sizeLabel(d.free)} livres de {sizeLabel(d.total)}</span>
      </div>)}
      <PickerRow id="org:disk" label="Unidade" options={[{id:"",label:"Todas"},...drives.map(d=>({id:d.root,label:d.root}))]} value={root} onChange={setRoot} />
      <ActionRow id="org:refresh" icon={RefreshCw} label={done < games.length ? "Calculando tamanhos…" : "Atualizar tamanhos"}
        value={done+" / "+games.length} onConfirm={()=>{setRoot("");setRun(n=>n+1);}} disabled={done < games.length} />
      {error && <p class="t-caption">Algumas informações não puderam ser lidas.</p>}
    </FormSection>
    <FormSection title={"Instalações · "+results.length} desc="Selecione um jogo com pasta disponível para abri-la no Explorador.">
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
  const nav = [
    {id:"later",label:"Jogar depois",icon:Bookmark},
    {id:"done",label:"Zerados",icon:BadgeCheck},
    {id:"ratings",label:"Minhas notas",icon:Star},
    {id:"couch",label:"No sofá",icon:Sofa},
    {id:"create",label:"Nova coleção",icon:Plus},
    ...lists.map((l,i)=>({id:"custom:"+i,label:l.name,icon:Folders})),
    {id:"storage",label:"Armazenamento",icon:HardDrive},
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
      pushToast({kind:"error",title:"Escolha um nome diferente",body:"Use de 1 a 32 caracteres."}); return;
    }
    const next=[...lists];
    const target=editing<0 ? lists.length : editing;
    next[target]={...rules,name};
    const updated=await updateSettingsPatch({smartLists:next});
    if (updated.smartLists[target]?.name===name) go("custom:"+target);
  };
  const providers = Array.from(new Set(games.map(g=>g.provider)));
  const genres = Array.from(new Set(games.flatMap(g=>g.genres || []).concat(rules.genre).filter(Boolean))).sort();
  const empty = tab==="later" ? "Em um jogo, abra Opções e escolha Jogar depois." :
    tab==="done" ? "Abra as opções de um jogo e escolha Marcar como zerado." :
    tab==="ratings" ? "Escolha Minha nota nas opções de um jogo." :
    tab==="couch" ? "Nenhum jogo da biblioteca tem modo local registrado ainda. Os modos vêm da Steam, do IGDB, de gamelist.xml (emuladores) ou podem ser marcados em Opções do jogo › Jogadores no sofá." :
    "Nenhum jogo atende a esses filtros agora.";
  const lookUpModes = async () => {
    setLookingUp(true);
    try {
      const found = await fillPlayModes(true);
      pushToast({kind:"info",title:"Modos de jogo",body:found ? `${found} jogos ganharam modos de jogo.` : "Nada novo encontrado agora."});
    } finally {
      setLookingUp(false);
    }
  };
  useHints([{action:"back",label:"Voltar"}]);
  return <SplitPage kicker="Biblioteca" title="Listas e armazenamento" nav={nav} active={tab} onSelect={select}>
    {tab==="storage" ? <Storage games={games} /> : <>
      {draft ? <FormSection title={editing<0 ? "Coleção automática" : "Editar coleção"} desc="Combine filtros. A lista acompanha sua biblioteca e seu progresso.">
        <TextRow id="org:name" label="Nome" placeholder="Ex.: RPGs para começar" value={rules.name} onChange={name=>patch({name})} />
        <PickerRow id="org:provider" label="Origem" value={rules.provider} options={[{id:"",label:"Todas"},...Array.from(new Set([...providers,rules.provider])).filter(Boolean).map(id=>({id,label:providerDisplayName(id as GameRecord["provider"])}))]} onChange={provider=>patch({provider})} />
        <PickerRow id="org:genre" label="Gênero" desc={!genres.length?"Os jogos ainda não têm gêneros cadastrados.":undefined} value={rules.genre} options={[{id:"",label:"Todos"},...genres.map(id=>({id,label:id}))]} onChange={genre=>patch({genre})} />
        <PickerRow id="org:state" label="Progresso" value={rules.state} options={options} onChange={state=>patch({state})} />
        <PickerRow id="org:stars" label="Minha nota" options={stars} value={String(rules.minRating)} onChange={v=>patch({minRating:+v})} />
        <ToggleRow id="org:fav" label="Só favoritos" value={rules.favorites} onChange={favorites=>patch({favorites})} />
        <PickerRow id="org:mode" label="Modo de jogo" value={rules.mode ?? ""} options={modeOptions} onChange={mode=>patch({mode})} />
        <PickerRow id="org:players" label="Jogadores no sofá" desc="3 ou mais usa o número de jogadores do IGDB." value={String(rules.players ?? 0)} options={PLAYER_OPTIONS} onChange={v=>patch({players:+v})} />
        <ToggleRow id="org:controller" label="Só com suporte completo a controle" value={!!rules.controller} onChange={controller=>patch({controller})} />
        <ActionRow id="org:save" icon={Folders} label="Salvar coleção" value={results.length+" jogos"} onConfirm={()=>void save()} />
        {editing>=0 && <ActionRow id="org:cancel" label="Cancelar edição" onConfirm={()=>go(tab)} />}
      </FormSection> : saved && <FormSection title="Coleção automática">
        <ActionRow id="org:edit" icon={Pencil} label="Editar filtros e nome" onConfirm={()=>{setDraft({...saved});setEditing(index);requestAnimationFrame(()=>focusById("org:name"));}} />
        <ActionRow id="org:remove" icon={Trash2} label="Excluir coleção" onConfirm={()=>askConfirm({
          title:"Excluir "+saved.name+"?",body:"Os jogos e as notas serão mantidos.",confirmLabel:"Excluir",
          onConfirm:async()=>{ const next=lists.filter((_,i)=>i!==index); const updated=await updateSettingsPatch({smartLists:next}); if(updated.smartLists.length===next.length)go("later"); }
        })} />
      </FormSection>}
      {!draft && tab==="couch" && <FormSection title="Jogar junto" desc="Jogos para mais de uma pessoa na mesma TV: co-op, competitivo e tela dividida.">
        <PickerRow id="org:couch-players" label="Quantas pessoas" options={PLAYER_OPTIONS} value={couchPlayers} onChange={setCouchPlayers} />
        <ToggleRow id="org:couch-controller" label="Só com suporte completo a controle" value={couchController} onChange={setCouchController} />
        <ActionRow id="org:modes-refresh" icon={RefreshCw} label={lookingUp ? "Procurando modos de jogo…" : "Procurar modos de jogo de novo"}
          disabled={lookingUp} onConfirm={()=>void lookUpModes()} />
      </FormSection>}
      <FormSection title={(draft ? "Prévia" : nav.find(n=>n.id===tab)?.label)+" · "+results.length}
        desc={results.length ? tab==="later" ? "Na ordem em que você adicionou. Use Opções para tirar um jogo da fila." : "Por nota, da maior para a menor." : empty}>
        {results.map((g,i)=><GameEntry key={g.id} game={g} modes={showModes} position={rules.state==="later" ? i+1 : undefined} />)}
      </FormSection>
    </>}
  </SplitPage>;
}
