import { signal } from "@preact/signals";
import { useEffect, useMemo, useRef, useState } from "preact/hooks";
import { ExternalLink, Film, Images, Music, Newspaper, Pause, Play, RefreshCw, SkipBack, SkipForward } from "lucide-preact";
import type { MediaGalleryItem, MusicTrack, RssArticle } from "../../types";
import type { ScreenProps } from "../../shell/Outlet";
import * as api from "../../api/tauri";
import { formatDate, localizeError, t } from "../../i18n";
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
      {clip && <span class="capture-time"><Play fill="currentColor" />{preview?.duration ? formatClock(preview.duration) : t("media.video")}</span>}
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
    <button ref={ref} {...props} type="button" class={`media-card ${p.wide ? "wide" : ""}`} data-hint-confirm={p.hint ?? t("common.open")}>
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
  const tr = currentTrack.value;
  const ext = smtc.value;
  const title = tr?.title ?? (ext.available ? ext.title : null);
  const artist = tr?.artist ?? (ext.available ? ext.artist : null);
  const source = tr ? "Friendo Launcher" : ext.sourceApp;
  const playing = tr ? musicPlaying.value : ext.playing;
  const cover = tr ? api.toAssetUrl(tr.coverPath) : null;
  return (
    <section class="now-playing glass">
      <span class="np-cover">{cover ? <img src={cover} alt="" /> : <Music strokeWidth={iconStroke()} />}</span>
      <div class="np-text">
        <span class="t-label">{title ? t("media.nowPlaying", { source: source ?? "" }) : t("nav.music")}</span>
        <span class="t-title">{title ?? t("media.nothingPlaying")}</span>
        {artist && <span class="t-caption">{artist}</span>}
      </div>
      <div class="hero-actions">
        <Button id="np:prev" group="np" label="" icon={SkipBack} hint={t("viewer.prev")} onConfirm={prev} />
        <Button
          id="np:play"
          group="np"
          label={playing ? t("viewer.pause") : t("viewer.play")}
          icon={playing ? Pause : Play}
          variant="primary"
          autoFocus={p.autoFocus}
          onConfirm={() => {
            if (!title) pushScreen("music");
            else togglePlay();
          }}
        />
        <Button id="np:next" group="np" label="" icon={SkipForward} hint={t("viewer.next")} onConfirm={next} />
        <Button id="np:open" group="np" label={t("nav.library")} icon={Music} onConfirm={() => pushScreen("music")} />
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
          <h1 class="t-section">{t("nav.media")}</h1>
        </div>
        <NowPlayingCard />
      </div>
      <section class="shelf">
        <header class="shelf-head">
          <h2 class="shelf-title">{t("home.capturesAndVideos")}</h2>
          <span class="t-caption t-num">{gallery.value.length || ""}</span>
        </header>
        <div class="shelf-row">
          {shots.length === 0 && <div class="shelf-empty">{t("media.capturesEmpty")}</div>}
          {shots.map((g, i) => (
              <MediaCard
                key={g.id}
                id={`mg:${g.id}`}
                group="media-shots"
                item={g}
                icon={Film}
                title={g.title}
                sub={formatDate(g.createdAt)}
                hint={isPicture(g) ? t("game.zoom") : t("common.open")}
                onConfirm={() => openItem(gallery.value, i)}
              />
            ))}
          {/* Always there, so the shelf can be reached and opened with the controller. */}
          <MediaCard id="mg:all" group="media-shots" icon={Images} title={shots.length ? t("media.viewAll") : t("media.openGallery")} onConfirm={() => pushScreen("gallery")} />
        </div>
      </section>
      <section class="shelf">
        <header class="shelf-head">
          <h2 class="shelf-title">{t("nav.news")}</h2>
        </header>
        <div class="shelf-row">
          {news.length === 0 && (
            <div class="shelf-empty">
              {newsState.value === "loading"
                ? t("media.newsLoading")
                : newsState.value === "error"
                  ? t("media.newsError")
                  : t("media.newsEmpty")}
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
                hint={t("media.readHint")}
                onConfirm={() => pushScreen("article", { article: a }, { overlay: true })}
              />
            ))}
          <MediaCard id="mn:all" group="media-news" icon={Newspaper} title={t("media.allNews")} onConfirm={() => pushScreen("news")} />
        </div>
      </section>
    </>
  );
}

// ---------------------------------------------------------------------------
// Music
// ---------------------------------------------------------------------------
function TrackRow(p: { track: MusicTrack; list: MusicTrack[]; autoFocus?: boolean }) {
  const tr = p.track;
  const playingThis = currentTrack.value?.id === tr.id;
  const { ref, props } = useFocusable<HTMLButtonElement>({
    id: `trk:${tr.id}`,
    group: "tracks",
    autoFocus: p.autoFocus,
    onConfirm: () => (playingThis ? togglePlay() : playTrack(tr, p.list)),
  });
  const cover = api.toAssetUrl(tr.coverPath);
  return (
    <button ref={ref} {...props} type="button" class={`list-row ${playingThis ? "current" : ""}`} data-hint-confirm={playingThis ? (musicPlaying.value ? t("viewer.pause") : t("viewer.play")) : t("viewer.play")}>
      <span class="list-thumb">{cover ? <img src={cover} alt="" loading="lazy" /> : <Music />}</span>
      <span class="list-main">
        <span class="list-title">{tr.title}</span>
        <span class="list-sub">
          {tr.artist || t("media.unknownArtist")}
          {tr.album ? ` · ${tr.album}` : ""}
        </span>
      </span>
      <span class="list-end t-num">{formatClock(tr.durationSec)}</span>
    </button>
  );
}

export function MusicScreen(_: ScreenProps) {
  const [busy, setBusy] = useState(!musicTracks.value.length);
  useEffect(() => {
    void loadLibrary()
      .catch((e) => pushToast({ kind: "error", title: t("media.musicReadError"), body: localizeError(e) }))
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
    { action: "options", label: musicPlaying.value ? t("viewer.pause") : t("viewer.play") },
    { action: "lb", label: t("viewer.prev") },
    { action: "rb", label: t("viewer.next") },
  ]);

  const list = musicTracks.value;
  const tr = currentTrack.value;
  const pos = musicPositionSec.value;
  const dur = durationSec.value || tr?.durationSec || 0;
  const line = useMemo(() => {
    const l = lyrics.value;
    let cur = -1;
    for (let i = 0; i < l.length; i++) if (l[i].timeSec <= pos) cur = i;
    return cur >= 0 ? l[cur].text : null;
  }, [lyrics.value, Math.floor(pos)]);

  return (
    <Page
      kicker={t("nav.media")}
      title={t("nav.music")}
      aside={<Button id="mu:rescan" label={t("media.scanMusic")} icon={RefreshCw} onConfirm={() => void loadLibrary(true)} />}
    >
      <div class="music">
        <aside class="music-now glass">
          <span class="np-cover big">{tr && api.toAssetUrl(tr.coverPath) ? <img src={api.toAssetUrl(tr.coverPath)} alt="" /> : <Music strokeWidth={iconStroke()} />}</span>
          <span class="t-title">{tr?.title ?? (smtc.value.available ? smtc.value.title : t("media.chooseTrack"))}</span>
          <span class="t-caption">{tr?.artist ?? (smtc.value.available ? `${smtc.value.artist ?? ""} · ${smtc.value.sourceApp ?? ""}` : "")}</span>
          {tr && (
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
          {busy && <p class="t-body">{t("media.scanningMusic")}</p>}
          {!busy && list.length === 0 && (
            <p class="t-body" style={{ color: "var(--text-dim)" }}>
              {t("media.noMusicFound")}
            </p>
          )}
          {list.map((track, i) => (
            <TrackRow key={track.id} track={track} list={list} autoFocus={tr ? track.id === tr.id : i === 0} />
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
    <Page kicker={t("nav.media")} title={t("home.capturesAndVideos")} aside={list.length > 0 ? <span class="t-label t-num">{t("common.itemsCount", { count: list.length })}</span> : undefined}>
      {items.length > 0 && <div class="gallery-tools">
        {([["all", t("media.gallery.all"), items.length], ["photo", t("media.gallery.photos"), photos], ["clip", t("media.gallery.videos"), items.length - photos]] as const).map(([id,label,count]) =>
          <Chip key={id} id={`gl:${id}`} group="gallery-filters" label={label} count={count} pressed={filter === id} onConfirm={() => {setFilter(id); setLimit(48);}} />)}
        <Button id="gl:update" group="gallery-filters" label={t("common.refresh")} icon={RefreshCw} onConfirm={() => void loadGallery(true)} />
      </div>}
      {list.length === 0 && (
        <div class="empty-block">
          <p class="t-body">{items.length ? t("media.gallery.emptyFilter") : t("media.gallery.emptyAll")}</p>
          <Button id="gl:refresh" group="gallery-empty" label={t("media.gallery.scanAgain")} icon={RefreshCw} autoFocus onConfirm={() => void loadGallery(true)} />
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
            sub={`${g.folderLabel} · ${formatDate(g.createdAt)}`}
            hint={isPicture(g) ? t("game.zoom") : t("common.open")}
            onConfirm={() => openItem(list, i)}
          />
        ))}
      </div>
      {limit < list.length && <Button id="gl:more" label={t("common.showMore")} onConfirm={() => setLimit(n => n + 48)} />}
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
    <Page kicker={t("nav.media")} title={t("nav.news")}>
      {list.length === 0 && state === "loading" && <p class="t-body">{t("common.loading")}</p>}
      {list.length === 0 && state !== "loading" && (
        <div class="empty-block">
          <p class="t-body">{state === "error" ? t("media.newsFetchErrorDetail", { error: localizeError(newsError.value) }) : t("media.newsEmpty")}</p>
          <Button id="nw:retry" group="news-empty" label={t("common.retry")} icon={RefreshCw} autoFocus onConfirm={() => void loadNews(true)} />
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
            sub={`${a.feedName}${a.publishedAt ? ` · ${formatDate(a.publishedAt)}` : ""}`}
            hint={t("media.readHint")}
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
          <Button id="art:open" label={t("downloads.openInBrowser")} icon={ExternalLink} variant="primary" autoFocus onConfirm={() => void api.openExternalUrl(a.link)} />
          <Button id="art:close" label={t("common.close")} onConfirm={() => closeScreen(entry.key)} />
        </div>
      </article>
    </>
  );
}
