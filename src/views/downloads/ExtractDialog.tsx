import { useEffect, useState } from "preact/hooks";
import { Check, Minus } from "lucide-preact";
import * as api from "../../api/tauri";
import { t } from "../../i18n";
import { useFocusable } from "../../nav/focus";
import { closeScreen } from "../../nav/router";
import type { ScreenProps } from "../../shell/Outlet";
import { formatBytes } from "../../state/downloads";
import type { ExtractionOptions, ExtractMethod } from "../../types";
import { ActionRow } from "../../ui/form";
import { useHints } from "../../ui/hints";
import { quietly } from "./downloadActions";
import "../../ui/downloads.css";

const SEVEN_ZIP_SITE = "https://www.7-zip.org/";

function MethodCard(p: { id: string; name: string; tagline: string; pros: string[]; cons: string[]; autoFocus?: boolean; disabled?: boolean; onConfirm: () => void }) {
  const { ref, props } = useFocusable<HTMLButtonElement>({ id: p.id, group: "extract", autoFocus: p.autoFocus, disabled: p.disabled, onConfirm: p.onConfirm });
  return (
    <button ref={ref} {...props} type="button" class="ex-card" data-hint-confirm={t("extract.hint")}>
      <span class="t-title">{p.name}</span>
      <span class="t-caption">{p.tagline}</span>
      <span class="ex-kind">{t("extract.pros", { count: p.pros.length })}</span>
      {p.pros.map((line) => <span class="ex-point" key={line}><Check />{line}</span>)}
      <span class="ex-kind">{t("extract.cons", { count: p.cons.length })}</span>
      {p.cons.map((line) => <span class="ex-point ex-con" key={line}><Minus />{line}</span>)}
    </button>
  );
}

/** How to extract a download: 7-Zip or HatchZip, with what each one gains and costs. */
export function ExtractDialog({ entry }: ScreenProps) {
  const id = String(entry.params.downloadId ?? "");
  const path = String(entry.params.path ?? "");
  const size = Number(entry.params.size ?? 0);
  const [options, setOptions] = useState<ExtractionOptions | null>(null);
  useHints([]);
  useEffect(() => {
    let alive = true;
    const load = () => void api.extractionOptions(id).then((o) => alive && setOptions(o));
    load();
    window.addEventListener("focus", load);
    return () => {
      alive = false;
      window.removeEventListener("focus", load);
    };
  }, [id]);
  const run = (method: ExtractMethod) => {
    closeScreen(entry.key);
    quietly(api.extractDownload(id, path, method));
  };
  const isZip = /\.zip$/i.test(path);
  const free = options?.freeBytes;
  // Extracted files take at least the archive's size, so less than that surely does not fit.
  const tight = typeof free === "number" && free < size * 1.1;
  return (
    <>
      <div class="screen-overlay" onClick={() => closeScreen(entry.key)} />
      <div class="dialog panel-strong ex-dialog" role="dialog" aria-label={t("extract.ariaLabel")}>
        <h2 class="t-title">{t("extract.title")}</h2>
        <p class="t-body ex-file">
          {path} · {formatBytes(size)}
          {typeof free === "number" ? t("extract.freeDisk", { size: formatBytes(free) }) : ""}
        </p>
        {!options ? <p class="t-body" role="status">{t("extract.checkingSpace")}</p> : (
          <>
            <div class="ex-cards">
              <MethodCard
                id="ex:7z"
                name={options.sevenZip ? "7-Zip" : isZip ? t("extract.simpleName") : "7-Zip"}
                tagline={options.sevenZip ? t("extract.normalWay") : isZip ? t("extract.noSevenZip") : t("extract.notInstalled")}
                pros={[t("extract.sevenZipPro1"), ...(options.sevenZip ? [t("extract.sevenZipPro2")] : [])]}
                cons={[t("extract.sevenZipCon1")]}
                autoFocus={!tight && (options.sevenZip || isZip)}
                disabled={!options.sevenZip && !isZip}
                onConfirm={() => run(options.sevenZip ? "sevenZip" : "simple")}
              />
              <MethodCard
                id="ex:hatch"
                name="HatchZip"
                tagline={t("extract.hatchTagline")}
                pros={[t("extract.hatchPro1")]}
                cons={[t("extract.hatchCon1"), t("extract.hatchCon2")]}
                autoFocus={tight || (!options.sevenZip && !isZip)}
                onConfirm={() => run("hatchZip")}
              />
            </div>
            {tight && <p class="t-caption">{t("extract.tightDiskNote")}</p>}
            {!options.sevenZip && <ActionRow id="ex:get" label={t("extract.installSevenZip")} desc={t("extract.installSevenZipDesc")} hint={t("common.openSite")} onConfirm={() => void api.openExternalUrl(SEVEN_ZIP_SITE)} />}
          </>
        )}
      </div>
    </>
  );
}
