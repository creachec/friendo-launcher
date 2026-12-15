import { useEffect, useRef, useState } from "preact/hooks";
import { Check, FolderOpen, RefreshCw, Search } from "lucide-preact";
import type { ArtworkChoice, ArtworkSlot, GameRecord } from "../../types";
import type { ScreenProps } from "../../shell/Outlet";
import * as api from "../../api/tauri";
import { useScreenActions } from "../../nav/dispatch";
import { useFocusable } from "../../nav/focus";
import { closeScreen } from "../../nav/router";
import { games, saveGameRecord } from "../../state/appStore";
import { useHints } from "../../ui/hints";
import { askText } from "../../ui/keyboard";
import { Page } from "../../ui/Page";
import { pushToast } from "../../ui/toast";

type GameArtKey = "boxArtPath" | "heroPath" | "logoPath" | "bannerPath" | "iconPath";

const IMAGE_FILTER = [{ name: "Imagens", extensions: ["png", "jpg", "jpeg", "webp", "gif", "ico"] }];

function ToolButton(p: {
  id: string;
  label: string;
  icon: typeof Search;
  autoFocus?: boolean;
  disabled?: boolean;
  onConfirm: () => void;
}) {
  const { ref, props } = useFocusable<HTMLButtonElement>({
    id: p.id,
    group: "art-tools",
    autoFocus: p.autoFocus,
    disabled: p.disabled,
    onConfirm: p.onConfirm,
  });
  const Icon = p.icon;
  return (
    <button ref={ref} {...props} type="button" class="btn" disabled={p.disabled} data-hint-confirm={p.label}>
      <Icon />
      {p.label}
    </button>
  );
}

function ArtCard(p: {
  id: string;
  choice: ArtworkChoice;
  slot: ArtworkSlot;
  active: boolean;
  autoFocus?: boolean;
  disabled?: boolean;
  onConfirm: () => void;
}) {
  const { ref, props } = useFocusable<HTMLButtonElement>({
    id: p.id,
    group: "art-grid",
    autoFocus: p.autoFocus,
    disabled: p.disabled,
    onConfirm: p.onConfirm,
  });
  const sourceLabel = p.choice.source === "igdb" ? "IGDB" : "SteamGridDB";
  const dims = p.choice.width > 0 && p.choice.height > 0 ? `${p.choice.width}×${p.choice.height}` : "";
  return (
    <button
      ref={ref}
      {...props}
      type="button"
      disabled={p.disabled}
      class={`art-card glass fx-ring ${p.active ? "art-card--active" : ""}`}
      data-hint-confirm="Aplicar arte"
    >
      <div class={`art-card-thumb art-card-thumb--${p.slot}`}>
        <img src={p.choice.thumb || p.choice.url} alt="" loading="lazy" draggable={false} />
        {p.active && (
          <span class="art-badge">
            <Check class="inline-icon" /> Em uso
          </span>
        )}
      </div>
      <div class="art-card-meta">
        <span class="art-source">{sourceLabel}</span>
        {dims && <span class="t-num">{dims}</span>}
        {p.choice.author && <span class="art-author">@{p.choice.author}</span>}
      </div>
    </button>
  );
}

/** Visual online artwork picker powered by SteamGridDB + IGDB (proxy or personal key). */
export function ArtworkPickerScreen({ entry }: ScreenProps) {
  const gameId = String(entry.params.gameId ?? "");
  const slotKey = (entry.params.slotKey as GameArtKey | undefined) ?? "boxArtPath";
  const apiSlot = (entry.params.apiSlot as ArtworkSlot | undefined) ?? "cover";
  const label = String(entry.params.label ?? "Arte");

  const game = games.value.find((g) => g.id === gameId) as GameRecord | undefined;
  const [query, setQuery] = useState("");
  const [reloadTick, setReloadTick] = useState(0);
  const [loading, setLoading] = useState(true);
  const [saving, setSaving] = useState(false);
  const savingRef = useRef(false);
  const [items, setItems] = useState<ArtworkChoice[]>([]);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!game) return;
    let alive = true;
    setLoading(true);
    setError(null);
    api
      .searchGameArtwork(game.id, apiSlot, query || undefined, 16)
      .then((res) => {
        if (!alive) return;
        setItems(res);
      })
      .catch((err) => {
        if (!alive) return;
        setError(String(err));
        setItems([]);
      })
      .finally(() => {
        if (alive) setLoading(false);
      });
    return () => {
      alive = false;
    };
  }, [game?.id, apiSlot, query, reloadTick]);

  useScreenActions((a) => a === "back" && savingRef.current);
  useHints([{ action: "back", label: saving ? "Salvando…" : "Voltar" }]);

  if (!game) {
    return (
      <Page title="Escolher arte">
        <p class="t-body">Jogo não encontrado.</p>
      </Page>
    );
  }

  const applyUrl = async (url: string, sourceLabel: string) => {
    if (savingRef.current) return;
    savingRef.current = true;
    setSaving(true);
    try {
      const latest = games.value.find((g) => g.id === game.id) ?? game;
      await saveGameRecord({ ...latest, [slotKey]: url } as GameRecord);
      pushToast({ kind: "success", title: `${label} atualizada`, body: `${latest.title} · ${sourceLabel}` });
      closeScreen(entry.key);
    } catch (e) {
      pushToast({ kind: "error", title: "Não foi possível salvar", body: String(e) });
    } finally {
      savingRef.current = false;
      setSaving(false);
    }
  };

  const pickLocal = async () => {
    if (savingRef.current) return;
    const picked = await api.pickFile(IMAGE_FILTER);
    if (picked) {
      await applyUrl(picked, "Arquivo local");
    } else if (!api.isTauriRuntime()) {
      pushToast({ kind: "info", title: "Escolher arquivo só funciona no app instalado" });
    }
  };

  const refineSearch = async () => {
    const next = await askText({
      title: `Buscar ${label.toLowerCase()} por título`,
      initial: query || game.title,
      placeholder: "Ex.: Chrono Trigger",
      submitLabel: "Buscar",
    });
    if (next !== null) setQuery(next.trim());
  };

  const currentVal = game[slotKey] ?? "";

  return (
    <Page kicker="Galeria online · SteamGridDB e IGDB" title={`${label} · ${game.title}`}>
      <div class="art-tools" role="toolbar" aria-label="Ações da galeria">
        <ToolButton id="ap:local" label="Escolher arquivo do PC" icon={FolderOpen} autoFocus={items.length === 0} disabled={saving} onConfirm={() => void pickLocal()} />
        <ToolButton id="ap:search" label={query ? `Busca: ${query}` : "Buscar outro título"} icon={Search} disabled={saving} onConfirm={() => void refineSearch()} />
        <ToolButton id="ap:refresh" label="Atualizar" icon={RefreshCw} disabled={loading || saving} onConfirm={() => setReloadTick((n) => n + 1)} />
      </div>

      {loading && (
        <div class={`art-grid art-grid--${apiSlot}`} aria-busy="true">
          {Array.from({ length: 6 }, (_, i) => (
            <div key={i} class={`art-card glass art-skeleton art-card-thumb--${apiSlot}`} />
          ))}
        </div>
      )}

      {!loading && error && (
        <div class="empty glass">
          <div class="t-section">Não foi possível carregar artes online</div>
          <p class="t-caption">{error}</p>
        </div>
      )}

      {!loading && !error && items.length === 0 && (
        <div class="empty glass">
          <div class="t-section">Nenhuma arte encontrada para “{query || game.title}”</div>
          <p class="t-caption">
            Tente usar “Buscar outro título” (ex.: sem subtítulo ou sigla de região) ou selecione uma imagem do seu PC.
          </p>
        </div>
      )}

      {!loading && items.length > 0 && (
        <div class={`art-grid art-grid--${apiSlot}`}>
          {items.map((item, idx) => (
            <ArtCard
              key={item.id}
              id={`ap:item:${idx}`}
              choice={item}
              slot={apiSlot}
              active={currentVal === item.url}
              autoFocus={idx === 0}
              disabled={saving}
              onConfirm={() => void applyUrl(item.url, item.source === "igdb" ? "IGDB" : "SteamGridDB")}
            />
          ))}
        </div>
      )}
    </Page>
  );
}
