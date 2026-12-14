import { signal } from "@preact/signals";
import { useEffect, useMemo, useRef, useState } from "preact/hooks";
import { ExternalLink, Film, Images, Music, Newspaper, Pause, Play, RefreshCw, SkipBack, SkipForward } from "lucide-preact";
import type { MediaGalleryItem, MusicTrack, RssArticle } from "../../types";
import type { ScreenProps } from "../../shell/Outlet";
import * as api from "../../api/tauri";
import { useScreenActions } from "../../nav/dispatch";
import { useFocusable } from "../../nav/focus";
import { closeScreen, pushScreen } from "../../nav/router";
import { currentTrack, gallery, lyrics, musicPlaying, musicPositionSec, musicTracks, rssArticles, smtc } from "../../state/appStore";
import { durationSec, formatClock, loadLibrary, next, playTrack, prev, refreshSmtc, seekBy, togglePlay } from "../../media/musicService";
import { requestPreview, isPicture } from "../../media/previews";
import { Button, Chip, iconStroke } from "../../ui/controls";
import { useHints } from "../../ui/hints";
import { Page } from "../../ui/Page";
import { pushToast } from "../../ui/toast";

// ---------------------------------------------------------------------------
// Shared loaders (each screen and the dock section call them once)
// ---------------------------------------------------------------------------
let pending: Promise<void> | undefined;
let again = false;
function loadGallery(force = false): Promise<void> {
  if (pending) {
    again ||= force;
    return pending;
  }
  pending = (async () => {
    do {
      again = false;
      gallery.value = await api.scanGallery();
    } while (again);
  })().finally(() => { pending = undefined; });
  return pending;
}

let galleryViews = 0;
let galleryListener: Promise<() => void> | undefined;
function useGallery() {
  useEffect(() => {
    if (++galleryViews === 1) {
      void loadGallery();
      galleryListener = api.subscribeEvent("capture-saved", () => void loadGallery(true));
    }
    return () => {
      if (--galleryViews === 0) {
        void galleryListener?.then((unsubscribe) => unsubscribe());
        galleryListener = undefined;
      }
    };
  }, []);
}

let newsLoaded = 0;
const newsState = signal<"loading" | "ready" | "error">("loading");
const newsError = signal("");
async function loadNews(force = false): Promise<void> {
  if (!force && Date.now() - newsLoaded < 15 * 60_000) return;
  newsLoaded = Date.now();
  if (rssArticles.value.length === 0) newsState.value = "loading";
  try {
    rssArticles.value = await api.fetchRssArticles();
    newsState.value = "ready";
  } catch (e) {
    newsLoaded = 0;
    newsError.value = String(e instanceof Error ? e.message : e);
    newsState.value = "error";
  }
}

function PreviewArt({ item }: { item: MediaGalleryItem }) {
  const target = useRef<HTMLSpanElement>(null);
  const [preview, setPreview] = useState<api.GalleryPreview | null | undefined>(undefined);
  const [failed, setFailed] = useState(false);
  const clip = !isPicture(item);
  useEffect(() => {
    setFailed(false);
    let cancel: (() => void) | undefined;
    const load = () => { cancel ??= requestPreview(item, setPreview); };
    if (typeof IntersectionObserver === "undefined") { load(); return () => cancel?.(); }
    const observer = new IntersectionObserver(([entry]) => {
      if (entry.isIntersecting) load();
      else { cancel?.(); cancel = undefined; setPreview(undefined); }
    }, { rootMargin: "160px" });
    observer.observe(target.current!);
    return () => { observer.disconnect(); cancel?.(); };
  }, [item.filePath, item.createdAt, item.sizeBytes]);
  const url = api.toAssetUrl(preview?.path ?? (preview === null && !clip ? item.filePath : null));
  return (
    <span ref={target} class="media-card-art capture-art">
      {url && !failed ? <img src={url} loading="lazy" decoding="async" alt="" onError={() => setFailed(true)} /> :
        clip ? <Film /> : <Images />}
      {clip && <span class="capture-time"><Play fill="currentColor" />{preview?.duration ? formatClock(preview.duration) : "Vídeo"}</span>}
      {preview?.hdr && <span class="capture-hdr">HDR</span>}
    </span>
  );
}

function MediaCard(p: {
  id: string;
  group: string;
  img?: string | null;
  item?: MediaGalleryItem;
  icon?: typeof Music;
  title: string;
  sub?: string;
  wide?: boolean;
  hint?: string;
  onConfirm: () => void;
}) {
  const { ref, props } = useFocusable<HTMLButtonElement>({ id: p.id, group: p.group, onConfirm: p.onConfirm });
  const I = p.icon ?? Images;
  return (
    <button ref={ref} {...props} type="button" class={`media-card ${p.wide ? "wide" : ""}`} data-hint-confirm={p.hint ?? "Abrir"}>
      {p.item ? <PreviewArt item={p.item} key={`${p.item.createdAt}:${p.item.sizeBytes}`} /> : <span class="media-card-art">{p.img ? <img src={p.img} alt="" loading="lazy" /> : <I strokeWidth={iconStroke()} />}</span>}
      <span class="media-card-title">{p.title}</span>
      {p.sub && <span class="media-card-sub">{p.sub}</span>}
    </button>
  );
}

/** Pictures and clips open in the launcher's own viewer (videos play there too). */
function openItem(list: MediaGalleryItem[], index: number): void {
  pushScreen(
    "viewer",
    {
      captures: list,
      index,
    },
    { overlay: true },
  );
}

function NowPlayingCard(p: { autoFocus?: boolean }) {
  const t = currentTrack.value;
  const ext = smtc.value;
  const title = t?.title ?? (ext.available ? ext.title : null);
  const artist = t?.artist ?? (ext.available ? ext.artist : null);
  const source = t ? "Friendo Launcher" : ext.sourceApp;
  const playing = t ? musicPlaying.value : ext.playing;
  const cover = t ? api.toAssetUrl(t.coverPath) : null;
  return (
    <section class="now-playing glass">
      <span class="np-cover">{cover ? <img src={cover} alt="" /> : <Music strokeWidth={iconStroke()} />}</span>
      <div class="np-text">
        <span class="t-label">{title ? `Tocando · ${source ?? ""}` : "Música"}</span>
        <span class="t-title">{title ?? "Nada tocando"}</span>
        {artist && <span class="t-caption">{artist}</span>}
      </div>
      <div class="hero-actions">
        <Button id="np:prev" group="np" label="" icon={SkipBack} hint="Anterior" onConfirm={prev} />
        <Button
          id="np:play"
          group="np"
          label={playing ? "Pausar" : "Tocar"}
          icon={playing ? Pause : Play}
          variant="primary"
          autoFocus={p.autoFocus}
          onConfirm={() => {
            if (!title) pushScreen("music");
            else togglePlay();
          }}
        />
        <Button id="np:next" group="np" label="" icon={SkipForward} hint="Próxima" onConfirm={next} />
        <Button id="np:open" group="np" label="Biblioteca" icon={Music} onConfirm={() => pushScreen("music")} />
      </div>
    </section>
  );
}

// ---------------------------------------------------------------------------
// Dock section "Mídia"
// ---------------------------------------------------------------------------
export function MediaSection() {
  useGallery();
  useEffect(() => {
    void loadNews();
    void refreshSmtc();
  }, []);
  const shots = gallery.value.slice(0, 12);
  const news = rssArticles.value.slice(0, 10);
  return (
    <>
      <div class="section-pad">
        <div class="section-head" style={{ padding: "1rem 0 0.5rem" }}>
          <h1 class="t-section">Mídia</h1>
        </div>
        <NowPlayingCard />
      </div>
      <section class="shelf">
        <header class="shelf-head">
          <h2 class="shelf-title">Capturas e vídeos</h2>
          <span class="t-caption t-num">{gallery.value.length || ""}</span>
        </header>
        <div class="shelf-row">
          {shots.length === 0 && <div class="shelf-empty">As capturas e os vídeos salvos aparecem aqui.</div>}
          {shots.map((g, i) => (
              <MediaCard
                key={g.id}
                id={`mg:${g.id}`}
                group="media-shots"
                item={g}
                icon={Film}
                title={g.title}
                sub={new Date(g.createdAt).toLocaleDateString("pt-BR")}
                hint={isPicture(g) ? "Ampliar" : "Abrir"}
                onConfirm={() => openItem(gallery.value, i)}
              />
            ))}
          {/* Always there, so the shelf can be reached and opened with the controller. */}
          <MediaCard id="mg:all" group="media-shots" icon={Images} title={shots.length ? "Ver tudo" : "Abrir galeria"} onConfirm={() => pushScreen("gallery")} />
        </div>
      </section>
      <section class="shelf">
        <header class="shelf-head">
          <h2 class="shelf-title">Notícias</h2>
        </header>
        <div class="shelf-row">
          {news.length === 0 && (
            <div class="shelf-empty">
              {newsState.value === "loading"
                ? "Carregando notícias de IGN, Nintendo Life e outros sites…"
                : newsState.value === "error"
                  ? "Não foi possível buscar as notícias agora."
                  : "Nenhuma notícia nos feeds agora."}
            </div>
          )}
          {news.map((a) => (
              <MediaCard
                key={a.id}
                id={`mn:${a.id}`}
                group="media-news"
                wide
                img={a.imageUrl}
                icon={Newspaper}
                title={a.title}
                sub={a.feedName}
                hint="Ler"
                onConfirm={() => pushScreen("article", { article: a }, { overlay: true })}
              />
            ))}
          <MediaCard id="mn:all" group="media-news" icon={Newspaper} title="Todas as notícias" onConfirm={() => pushScreen("news")} />
        </div>
      </section>
    </>
  );
}

// ---------------------------------------------------------------------------
// Music
// ---------------------------------------------------------------------------
function TrackRow(p: { track: MusicTrack; list: MusicTrack[]; autoFocus?: boolean }) {
  const t = p.track;
  const playingThis = currentTrack.value?.id === t.id;
  const { ref, props } = useFocusable<HTMLButtonElement>({
    id: `trk:${t.id}`,
    group: "tracks",
    autoFocus: p.autoFocus,
    onConfirm: () => (playingThis ? togglePlay() : playTrack(t, p.list)),
  });
  const cover = api.toAssetUrl(t.coverPath);
  return (
    <button ref={ref} {...props} type="button" class={`list-row ${playingThis ? "current" : ""}`} data-hint-confirm={playingThis ? (musicPlaying.value ? "Pausar" : "Tocar") : "Tocar"}>
      <span class="list-thumb">{cover ? <img src={cover} alt="" loading="lazy" /> : <Music />}</span>
      <span class="list-main">
        <span class="list-title">{t.title}</span>
        <span class="list-sub">
          {t.artist || "Artista desconhecido"}
          {t.album ? ` · ${t.album}` : ""}
        </span>
      </span>
      <span class="list-end t-num">{formatClock(t.durationSec)}</span>
    </button>
  );
}

export function MusicScreen(_: ScreenProps) {
  const [busy, setBusy] = useState(!musicTracks.value.length);
  useEffect(() => {
    void loadLibrary()
      .catch((e) => pushToast({ kind: "error", title: "Não foi possível ler as músicas", body: String(e) }))
      .finally(() => setBusy(false));
    void refreshSmtc();
  }, []);
  useScreenActions((a) => {
    if (a === "lb") return prev(), true;
    if (a === "rb") return next(), true;
    if (a === "options") return togglePlay(), true;
    if (a === "lt") return seekBy(-10), true;
    if (a === "rt") return seekBy(10), true;
    return false;
  });
  useHints([
    { action: "options", label: musicPlaying.value ? "Pausar" : "Tocar" },
    { action: "lb", label: "Anterior" },
    { action: "rb", label: "Próxima" },
  ]);

  const list = musicTracks.value;
  const t = currentTrack.value;
  const pos = musicPositionSec.value;
  const dur = durationSec.value || t?.durationSec || 0;
  const line = useMemo(() => {
    const l = lyrics.value;
    let cur = -1;
    for (let i = 0; i < l.length; i++) if (l[i].timeSec <= pos) cur = i;
    return cur >= 0 ? l[cur].text : null;
  }, [lyrics.value, Math.floor(pos)]);

  return (
    <Page
      kicker="Mídia"
      title="Música"
      aside={<Button id="mu:rescan" label="Procurar músicas" icon={RefreshCw} onConfirm={() => void loadLibrary(true)} />}
    >
      <div class="music">
        <aside class="music-now glass">
          <span class="np-cover big">{t && api.toAssetUrl(t.coverPath) ? <img src={api.toAssetUrl(t.coverPath)} alt="" /> : <Music strokeWidth={iconStroke()} />}</span>
          <span class="t-title">{t?.title ?? (smtc.value.available ? smtc.value.title : "Escolha uma música")}</span>
          <span class="t-caption">{t?.artist ?? (smtc.value.available ? `${smtc.value.artist ?? ""} · ${smtc.value.sourceApp ?? ""}` : "")}</span>
          {t && (
            <>
              <div class="progress">
                <span style={{ width: `${dur ? (pos / dur) * 100 : 0}%` }} />
              </div>
              <span class="t-caption t-num">
                {formatClock(pos)} / {formatClock(dur)}
              </span>
            </>
          )}
          {line && <p class="lyric">{line}</p>}
        </aside>
        <div class="list">
          {busy && <p class="t-body">Procurando músicas na pasta Músicas…</p>}
          {!busy && list.length === 0 && (
            <p class="t-body" style={{ color: "var(--text-dim)" }}>
              Nenhuma música encontrada. Adicione pastas em Ajustes › Bibliotecas.
            </p>
          )}
          {list.map((track, i) => (
            <TrackRow key={track.id} track={track} list={list} autoFocus={t ? track.id === t.id : i === 0} />
          ))}
        </div>
      </div>
    </Page>
  );
}

// ---------------------------------------------------------------------------
// Gallery
// ---------------------------------------------------------------------------
export function GalleryScreen(_: ScreenProps) {
  useGallery();
  useHints([]);
  const [filter, setFilter] = useState("all");
  const [limit, setLimit] = useState(48);
  const items = gallery.value;
  const list = useMemo(() => filter === "all" ? items : items.filter(g => isPicture(g) === (filter === "photo")), [items,filter]);
  const photos = items.filter(isPicture).length;
  return (
    <Page kicker="Mídia" title="Capturas e vídeos" aside={list.length > 0 ? <span class="t-label t-num">{list.length === 1 ? "1 item" : `${list.length} itens`}</span> : undefined}>
      {items.length > 0 && <div class="gallery-tools">
        {([["all","Tudo",items.length],["photo","Fotos",photos],["clip","Vídeos",items.length-photos]] as const).map(([id,label,count]) =>
          <Chip key={id} id={`gl:${id}`} group="gallery-filters" label={label} count={count} pressed={filter === id} onConfirm={() => {setFilter(id); setLimit(48);}} />)}
        <Button id="gl:update" group="gallery-filters" label="Atualizar" icon={RefreshCw} onConfirm={() => void loadGallery(true)} />
      </div>}
      {list.length === 0 && (
        <div class="empty-block">
          <p class="t-body">{items.length ? "Nenhum item neste filtro." : "Durante o jogo, aperte Guide e escolha Capturar tela. Suas capturas e vídeos aparecem aqui."}</p>
          <Button id="gl:refresh" group="gallery-empty" label="Procurar de novo" icon={RefreshCw} autoFocus onConfirm={() => void loadGallery(true)} />
        </div>
      )}
      <div class="media-grid">
        {list.slice(0,limit).map((g, i) => (
          <MediaCard
            key={g.id}
            id={`gal:${g.id}`}
            group="gallery"
            item={g}
            icon={Film}
            title={g.title}
            sub={`${g.folderLabel} · ${new Date(g.createdAt).toLocaleDateString("pt-BR")}`}
            hint={isPicture(g) ? "Ampliar" : "Abrir"}
            onConfirm={() => openItem(list, i)}
          />
        ))}
      </div>
      {limit < list.length && <Button id="gl:more" label="Mostrar mais" onConfirm={() => setLimit(n => n + 48)} />}
    </Page>
  );
}

// ---------------------------------------------------------------------------
// News
// ---------------------------------------------------------------------------
export function NewsScreen(_: ScreenProps) {
  useEffect(() => {
    void loadNews(true);
  }, []);
  useHints([]);
  const list = rssArticles.value;
  const state = newsState.value;
  return (
    <Page kicker="Mídia" title="Notícias">
      {list.length === 0 && state === "loading" && <p class="t-body">Carregando…</p>}
      {list.length === 0 && state !== "loading" && (
        <div class="empty-block">
          <p class="t-body">{state === "error" ? `Não foi possível buscar as notícias. ${newsError.value}` : "Nenhuma notícia nos feeds agora."}</p>
          <Button id="nw:retry" group="news-empty" label="Tentar de novo" icon={RefreshCw} autoFocus onConfirm={() => void loadNews(true)} />
        </div>
      )}
      <div class="media-grid wide">
        {list.map((a) => (
          <MediaCard
            key={a.id}
            id={`nw:${a.id}`}
            group="news"
            wide
            img={a.imageUrl}
            icon={Newspaper}
            title={a.title}
            sub={`${a.feedName}${a.publishedAt ? ` · ${new Date(a.publishedAt).toLocaleDateString("pt-BR")}` : ""}`}
            hint="Ler"
            onConfirm={() => pushScreen("article", { article: a }, { overlay: true })}
          />
        ))}
      </div>
    </Page>
  );
}

export function ArticleSheet({ entry }: ScreenProps) {
  const a = entry.params.article as RssArticle;
  useHints([]);
  return (
    <>
      <div class="screen-overlay" onClick={() => closeScreen(entry.key)} />
      <article class="dialog panel-strong article" aria-label={a.title}>
        {a.imageUrl && <img class="article-img" src={a.imageUrl} alt="" />}
        <span class="t-label">{a.feedName}</span>
        <h2 class="t-title">{a.title}</h2>
        <p class="t-body" style={{ margin: 0, color: "var(--text-dim)" }}>
          {a.summary}
        </p>
        <div class="hero-actions">
          <Button id="art:open" label="Abrir no navegador" icon={ExternalLink} variant="primary" autoFocus onConfirm={() => void api.openExternalUrl(a.link)} />
          <Button id="art:close" label="Fechar" onConfirm={() => closeScreen(entry.key)} />
        </div>
      </article>
    </>
  );
}
