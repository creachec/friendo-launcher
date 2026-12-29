import { signal } from "@preact/signals";
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "preact/hooks";
import { Check, Disc3, Download, ExternalLink, FilePlus2, Info, Library, Play, Puzzle, RefreshCw, ShieldCheck, Trash2, WandSparkles } from "lucide-preact";
import * as api from "../../api/tauri";
import { localizeError, t, type TranslationKey } from "../../i18n";
import { focusById, useFocusable } from "../../nav/focus";
import { pushScreen } from "../../nav/router";
import type { ScreenProps } from "../../shell/Outlet";
import { games } from "../../state/appStore";
import { cardByName } from "../../state/catalog";
import { formatBytes } from "../../state/downloads";
import { installRecomp, loadRecomps, recompProgress, recomps } from "../../state/steam";
import type { OnlineRecompMod, Recomp, RecompMod, RecompMods, RecompProgress } from "../../types";
import { Button, Chip, iconStroke } from "../../ui/controls";
import { ActionRow, FormSection, ToggleRow } from "../../ui/form";
import { useHints } from "../../ui/hints";
import { openMenu } from "../../ui/MenuSheet";
import { Page } from "../../ui/Page";
import { TextField } from "../../ui/TextField";
import { pushToast } from "../../ui/toast";
import { openGameDetails, playGame } from "../games/gameActions";
import { askConfirm } from "../system/ConfirmDialog";
import { Banner } from "./Banner";
import { quietly } from "./downloadActions";
import { cardOf, CoverArt } from "./catalogUi";
import { steamHeader } from "./SteamTab";

/** Names of the recomp list → ids of the catalogue. */
const PLATFORM: Record<string, string> = { x360: "xbox360" };
const PLATFORM_NAME: Record<string, string> = {
  n64: "Nintendo 64", x360: "Xbox 360", ps1: "PlayStation", ps2: "PlayStation 2", gc: "GameCube", snes: "Super Nintendo", genesis: "Mega Drive",
};
export const recompPlatform = (r: Recomp) => (r.platform && PLATFORM_NAME[r.platform]) || t("recomp.otherPlatform");

export function RecompArt({ r }: { r: Recomp }) {
  const platform = r.platform && PLATFORM_NAME[r.platform] ? PLATFORM[r.platform] ?? r.platform : null;
  const found = r.steamAppId ? null : platform ? cardByName(r.game, platform) : null;
  const card = r.steamAppId ? cardOf({ appId: r.steamAppId, title: r.game, image: steamHeader(r.steamAppId), price: null, discount: 0 }) : found;
  return <CoverArt key={card?.key ?? r.id} card={card ?? { ...cardOf({ appId: 0, title: r.game, image: "", price: null, discount: 0 }), appId: null, image: null }} />;
}

const percent = (p: RecompProgress) => (p.total ? Math.min(99, Math.floor((p.done / p.total) * 100)) : null);
const phase = (p: RecompProgress) => {
  const key = `recomp.phase.${p.phase}`;
  const pct = percent(p);
  const known: TranslationKey = ["downloading", "verifying", "extracting", "checking"].includes(p.phase) ? (key as TranslationKey) : "recomp.phase.working";
  return pct === null ? t(known) : `${t(known)} · ${pct}%`;
};

const recompText = signal("");
const recompShow = signal<string>("all");
let recompScroll = 0;
let recompFocus: string | null = null;

function RecompTile({ r }: { r: Recomp }) {
  const { ref, props } = useFocusable<HTMLButtonElement>({
    id: `rc:${r.id}`,
    group: "rc-grid",
    onConfirm: () => pushScreen("recomp", { id: r.id }, { single: false }),
    onFocus: () => {
      recompFocus = `rc:${r.id}`;
    },
  });
  const going = recompProgress.value.get(r.id);
  return (
    <button ref={ref} {...props} type="button" class="cat-tile" data-console="" data-hint-confirm={t("common.open")}>
      <span class="cat-art" data-filling={going ? "" : undefined} style={going ? { "--fill": `${percent(going) ?? 0}%` } : undefined}>
        <RecompArt r={r} />
        <span class="cat-badges">
          {(r.thunderstore || r.modsDir) && <span class="cat-badge"><Puzzle />{t("recomp.mods")}</span>}
          {r.updateAvailable && <span class="cat-badge sale"><RefreshCw />{t("recomp.update")}</span>}
        </span>
      </span>
      <span class="cat-title">{r.title}</span>
      <span class="cat-meta">
        {going ? <span class="cat-own">{phase(going)}</span> : r.installed ? <span class="cat-own"><Check />{t("steam.state.installed")}</span> : <span>{r.game}</span>}
        <span class="cat-price">{recompPlatform(r)}</span>
      </span>
    </button>
  );
}

/** Old games rebuilt for the PC, with their mods. */
export function RecompTab() {
  const list = recomps.value;
  const text = recompText.value;
  const show = recompShow.value;
  const wrap = useRef<HTMLDivElement>(null);
  useEffect(() => {
    void loadRecomps(true).catch(() => {});
  }, []);
  useLayoutEffect(() => {
    const el = wrap.current;
    if (el) el.scrollTop = recompScroll;
    if (recompFocus) {
      const target = recompFocus;
      window.requestAnimationFrame(() => focusById(target, { silent: true, scroll: false }));
    }
    return () => {
      if (el) recompScroll = el.scrollTop;
    };
  }, []);
  const filterKey = `${show}|${text}`;
  const lastFilterKey = useRef(filterKey);
  useLayoutEffect(() => {
    if (lastFilterKey.current === filterKey) return;
    lastFilterKey.current = filterKey;
    recompScroll = 0;
    recompFocus = null;
    if (wrap.current) wrap.current.scrollTop = 0;
  }, [filterKey]);
  const platforms = useMemo(() => [...new Set((list ?? []).map((r) => (r.platform && PLATFORM_NAME[r.platform] ? r.platform : "other")))], [list]);
  const found = (list ?? []).filter((r) => {
    const term = text.trim().toLowerCase();
    const at = r.platform && PLATFORM_NAME[r.platform] ? r.platform : "other";
    return (show === "all" || (show === "installed" ? r.installed : show === "mods" ? Boolean(r.thunderstore || r.modsDir) : at === show)) && (!term || `${r.title} ${r.game}`.toLowerCase().includes(term));
  });
  return (
    <div
      ref={wrap}
      class="tab-scroll"
      data-focus-region="content"
      data-scroll-pad-y="3rem"
      onScroll={(e) => {
        recompScroll = e.currentTarget.scrollTop;
      }}
    >
      <Banner art="recomp" title={t("recomp.title")} text={t("recomp.body")}>
        <Button id="rc:how" icon={Info} label={t("recomp.howButton")} onConfirm={() => askConfirm({ title: t("recomp.howTitle"), body: t("recomp.howBody"), confirmLabel: t("common.gotIt"), onConfirm: () => {} })} />
      </Banner>
      <div class="ex-tools">
        <TextField id="rc:find" group="rc-tools" value={text} placeholder={t("recomp.find")} onInput={(v) => (recompText.value = v)} />
        {[["all", t("common.all")], ["installed", t("steam.show.installed")], ["mods", t("recomp.withMods")], ...platforms.map((p) => [p, PLATFORM_NAME[p] ?? t("recomp.otherPlatform")])].map(([id, label]) => (
          <Chip key={id} id={`rc:show:${id}`} group="rc-tools" label={label} pressed={show === id} onConfirm={() => (recompShow.value = id)} />
        ))}
      </div>
      {!list && <p class="t-body" role="status">{t("common.loading")}</p>}
      {list && !found.length && <div class="ex-empty"><WandSparkles /><p>{t("recomp.nothing")}</p></div>}
      <div class="cat-grid">{found.map((r) => <RecompTile key={r.id} r={r} />)}</div>
    </div>
  );
}

function Step(p: { n: number; done: boolean; title: string; text: string; children?: preact.ComponentChildren }) {
  return (
    <li class="step" data-done={p.done ? "" : undefined}>
      <span class="step-n" aria-hidden="true">{p.done ? <Check strokeWidth={3} /> : p.n}</span>
      <div class="step-text"><strong>{p.title}</strong><span>{p.text}</span></div>
      {p.children && <div class="step-do">{p.children}</div>}
    </li>
  );
}

async function chooseRom(r: Recomp): Promise<void> {
  const path = await api.pickFile([{ name: t("recomp.romFilter"), extensions: ["z64", "n64", "v64", "iso", "bin", "cue", "chd", "sfc", "smc", "rvz", "gcm", "xex", "zip", "*"] }]);
  if (!path) return;
  try {
    const result = await api.setRecompRom(r.id, path);
    pushToast(result.verified === false
      ? { kind: "error", title: t("recomp.romWrongTitle"), body: t("recomp.romWrongBody") }
      : { kind: "success", title: result.verified ? t("recomp.romOkTitle") : t("recomp.romSavedTitle"), body: r.game });
    await loadRecomps();
  } catch {
    // The reason is already on screen.
  }
}

/** One recomp: get it, point to the user's own game, play, and mods. */
export function RecompScreen({ entry }: ScreenProps) {
  const id = String(entry.params.id);
  const r = recomps.value?.find((x) => x.id === id);
  const going = recompProgress.value.get(id);
  useHints([]);
  useEffect(() => {
    if (!recomps.peek()) void loadRecomps().catch(() => {});
  }, []);
  if (!r) return <Page title={t("recomp.title")}><p class="t-body" role="status">{t("common.loading")}</p></Page>;
  const game = games.value.find((g) => g.id === r.gameId);
  const needsFile = r.needs === "rom" || r.needs === "disc";
  const hasMods = Boolean(r.thunderstore || r.modsDir || r.modExtensions.length);
  const remove = () => askConfirm({
    title: t("recomp.removeTitle"), body: t("recomp.removeBody", { title: r.title }), confirmLabel: t("common.remove"),
    onConfirm: () => quietly(api.uninstallRecomp(r.id).then(() => loadRecomps())),
  });
  return (
    <Page class="cat-page" kicker={`Recomp · ${recompPlatform(r)}${r.year ? ` · ${r.year}` : ""}`} title={r.title}>
      <div class="rc-head">
        <div class="cat-art rc-art" data-filling={going ? "" : undefined} style={going ? { "--fill": `${percent(going) ?? 0}%` } : undefined}><RecompArt r={r} /></div>
        <ol class="steps">
          <Step n={1} done={r.installed && !r.updateAvailable} title={r.installed ? r.updateAvailable ? t("recomp.step.updateTitle", { version: r.latestVersion ?? "" }) : t("recomp.step.gotTitle") : t("recomp.step.getTitle")}
            text={going ? `${phase(going)}${going.total ? ` · ${formatBytes(going.total)}` : ""}` : r.installed ? t("recomp.version", { version: r.installedVersion ?? "" }) : t("recomp.step.getText", { repo: r.repo ?? "GitHub" })}>
            {(!r.installed || r.updateAvailable) && <Button id="rc:install" variant="primary" autoFocus icon={Download} disabled={Boolean(going)} label={r.installed ? t("recomp.updateButton") : t("common.download")} onConfirm={() => void installRecomp(r)} />}
          </Step>
          <Step n={2} done={needsFile ? r.romPath !== null && r.romVerified !== false : false} title={needsFile ? t("recomp.step.gameTitle") : t("recomp.step.steamTitle")}
            text={r.romPath ? r.romVerified ? t("recomp.romChecked") : r.romVerified === false ? t("recomp.romWrongBody") : r.romPath : r.needsText ?? t("recomp.step.gameText")}>
            {needsFile
              ? <Button id="rc:rom" icon={Disc3} label={r.romPath ? t("recomp.changeRom") : t("recomp.chooseRom")} onConfirm={() => void chooseRom(r)} />
              : r.steamAppId && <Button id="rc:steam" icon={ExternalLink} label={t("catalog.viewOnSteam")} onConfirm={() => void api.openExternalUrl(`https://store.steampowered.com/app/${r.steamAppId}/`)} />}
          </Step>
          <Step n={3} done={false} title={t("recomp.step.playTitle")} text={t("recomp.step.playText")}>
            {game && r.installed && <Button id="rc:play" variant="primary" autoFocus={!r.updateAvailable} icon={Play} label={t("common.play")} onConfirm={() => void playGame(game)} />}
            {game && r.installed && <Button id="rc:library" icon={Library} label={t("catalog.openInLibrary")} onConfirm={() => openGameDetails(game)} />}
          </Step>
        </ol>
      </div>
      {hasMods && <Mods r={r} />}
      <FormSection title={t("recomp.about")}>
        {(r.homepage || r.repo) && (
          <ActionRow
            id="rc:home"
            icon={ExternalLink}
            label={t("recomp.projectPage")}
            desc={[r.repo, r.license].filter(Boolean).join(" · ")}
            onConfirm={() => void api.openExternalUrl(r.homepage ?? `https://github.com/${r.repo}`)}
          />
        )}
        {r.installed && <ActionRow id="rc:remove" icon={Trash2} danger label={t("recomp.remove")} desc={t("recomp.removeDesc")} onConfirm={remove} />}
      </FormSection>
      <p class="t-caption dl-note"><ShieldCheck class="inline-icon" /> {t("recomp.legal")}</p>
    </Page>
  );
}

function Mods({ r }: { r: Recomp }) {
  const [mods, setMods] = useState<RecompMods | "error" | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [text, setText] = useState("");
  const [shown, setShown] = useState(12);
  const reqSeq = useRef(0);
  const mounted = useRef(true);
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);
  const load = () => {
    const seq = ++reqSeq.current;
    return api.recompMods(r.id).then(
      (res) => {
        if (mounted.current && seq === reqSeq.current) setMods(res);
      },
      () => {
        if (mounted.current && seq === reqSeq.current) setMods("error");
      },
    );
  };
  useEffect(() => {
    void load();
  }, [r.id, r.installed]);
  const change = async (what: string, work: Promise<RecompMod[]>) => {
    setBusy(what);
    try {
      const installed = await work;
      setMods((m) => (m && m !== "error" ? { ...m, installed } : m));
    } catch {
      // The reason is already on screen.
    } finally {
      setBusy(null);
    }
  };
  const list = mods && mods !== "error" ? mods : null;
  const key = (s: string) => s.toLowerCase().replace(/[^\p{L}\p{N}]+/gu, "");
  const have = new Set(list?.installed.map((m) => key(m.name)));
  const online = (list?.online ?? []).filter((m) => !text.trim() || `${m.name} ${m.owner} ${m.description}`.toLowerCase().includes(text.trim().toLowerCase()));
  const install = (m: OnlineRecompMod) => askConfirm({
    title: t("recomp.modTitle", { name: m.name.replaceAll("_", " ") }),
    body: [t("recomp.modBy", { owner: m.owner, version: m.version }), m.description, m.dependencies.length ? t("recomp.modNeeds", { list: m.dependencies.join(", ") }) : "", t("recomp.modWarning")].filter(Boolean).join("\n"),
    confirmLabel: t("common.download"),
    onConfirm: () => change(m.name, api.installRecompMod(r.id, m.name, m.owner, m.version)),
  });
  const addFile = async () => {
    const path = await api.pickFile([{ name: t("recomp.mods"), extensions: [...r.modExtensions.map((e) => e.replace(/^\./, "")), "zip"] }]);
    if (path) await change("file", api.addRecompModFile(r.id, path));
  };
  return (
    <>
      <FormSection title={t("recomp.mods")} desc={r.installed ? t("recomp.modsDesc") : t("recomp.modsAfter")}>
        {mods === "error" && <ActionRow id="rc:mods:retry" icon={RefreshCw} label={t("recomp.modsError")} hint={t("catalog.tryHint")} onConfirm={() => void load()} />}
        {list?.installed.map((m) => <ModRow key={m.file} m={m} busy={busy === m.file} onToggle={(on) => void change(m.file, api.toggleRecompMod(r.id, m.file, on))} onRemove={() => void change(m.file, api.removeRecompMod(r.id, m.file))} />)}
        {r.installed && list?.dir && <ActionRow id="rc:mods:add" icon={FilePlus2} label={t("recomp.addMod")} desc={t("recomp.addModDesc")} disabled={busy !== null} onConfirm={() => void addFile()} />}
        {r.installed && r.gamebanana && <ActionRow id="rc:mods:gb" icon={ExternalLink} label="GameBanana" desc={t("recomp.gamebananaDesc")} onConfirm={() => void api.openExternalUrl(`https://gamebanana.com/games/${r.gamebanana}`)} />}
      </FormSection>
      {list && list.onlineError && (
        <FormSection title={t("recomp.onlineMods")}>
          <ActionRow
            id="rc:mods:online-retry"
            icon={RefreshCw}
            label={t("recomp.onlineModsError")}
            desc={localizeError(list.onlineError)}
            hint={t("catalog.tryHint")}
            onConfirm={() => void load()}
          />
        </FormSection>
      )}
      {list && list.online.length > 0 && (
        <FormSection title={t("recomp.onlineMods")} desc={t("recomp.onlineModsDesc", { count: list.online.length })}>
          <TextField id="rc:mods:find" value={text} placeholder={t("recomp.findMod")} onInput={(v) => { setText(v); setShown(12); }} />
          <div class="mod-grid">
            {online.slice(0, shown).map((m) => <ModCard key={`${m.owner}/${m.name}`} m={m} have={have.has(key(m.name))} busy={busy === m.name} disabled={!r.installed || busy !== null} onConfirm={() => install(m)} />)}
          </div>
          {online.length > shown && <Button id="rc:mods:more" label={t("explore.showMore", { count: Math.min(12, online.length - shown) })} onConfirm={() => setShown(shown + 12)} />}
        </FormSection>
      )}
    </>
  );
}

function ModRow(p: { m: RecompMod; busy: boolean; onToggle: (on: boolean) => void; onRemove: () => void }) {
  return (
    <div class="mod-row">
      <ToggleRow id={`rc:mod:${p.m.file}`} icon={Puzzle} label={p.m.name} desc={[p.m.version, p.m.file].filter(Boolean).join(" · ")} disabled={p.busy} value={p.m.enabled} onChange={p.onToggle} />
      <Button id={`rc:mod:x:${p.m.file}`} icon={Trash2} label={t("common.remove")} disabled={p.busy} onConfirm={p.onRemove} />
    </div>
  );
}

function ModCard(p: { m: OnlineRecompMod; have: boolean; busy: boolean; disabled: boolean; onConfirm: () => void }) {
  const [broken, setBroken] = useState(false);
  const name = p.m.name.replaceAll("_", " ");
  const safeUrl = /^https?:\/\//i.test(p.m.url.trim()) ? p.m.url.trim() : "";
  const page = () => {
    if (!safeUrl) return;
    openMenu({ kicker: p.m.owner, title: name, items: [{ id: "page", icon: ExternalLink, label: t("recomp.modPage"), onConfirm: () => void api.openExternalUrl(safeUrl) }] });
  };
  const { ref, props } = useFocusable<HTMLButtonElement>({ id: `rc:on:${p.m.owner}/${p.m.name}`, group: "rc-online", onConfirm: () => (p.disabled || p.have ? page() : p.onConfirm()), onOptions: safeUrl ? page : undefined });
  return (
    <button ref={ref} {...props} type="button" class="mod-card" data-hint-confirm={p.have || p.disabled ? t("common.open") : t("common.download")} data-hint-options={t("common.options")}>
      <span class="mod-icon">{p.m.icon && !broken ? <img src={p.m.icon} alt="" loading="lazy" onError={() => setBroken(true)} /> : <Puzzle strokeWidth={iconStroke()} />}</span>
      <span class="mod-text">
        <strong>{name}</strong>
        <span class="mod-desc">{p.m.description}</span>
        <span class="t-caption">{p.busy ? t("recomp.phase.downloading") : p.have ? t("steam.state.installed") : `${p.m.owner} · ${t("recomp.modDownloads", { count: p.m.downloads })}`}</span>
      </span>
      {p.have ? <Check class="mod-go" /> : <Download class="mod-go" />}
    </button>
  );
}
