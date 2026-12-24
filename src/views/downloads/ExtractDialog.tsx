import { useEffect, useState } from "preact/hooks";
import { Check, Minus } from "lucide-preact";
import * as api from "../../api/tauri";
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
    <button ref={ref} {...props} type="button" class="ex-card" data-hint-confirm="Extrair">
      <span class="t-title">{p.name}</span>
      <span class="t-caption">{p.tagline}</span>
      <span class="ex-kind">{p.pros.length > 1 ? "Vantagens" : "Vantagem"}</span>
      {p.pros.map((t) => <span class="ex-point" key={t}><Check />{t}</span>)}
      <span class="ex-kind">{p.cons.length > 1 ? "Desvantagens" : "Desvantagem"}</span>
      {p.cons.map((t) => <span class="ex-point ex-con" key={t}><Minus />{t}</span>)}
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
      <div class="dialog panel-strong ex-dialog" role="dialog" aria-label="Como extrair">
        <h2 class="t-title">Como você quer extrair?</h2>
        <p class="t-body ex-file">
          {path} · {formatBytes(size)}
          {typeof free === "number" ? ` · ${formatBytes(free)} livres no disco` : ""}
        </p>
        {!options ? <p class="t-body" role="status">Vendo o espaço no disco…</p> : (
          <>
            <div class="ex-cards">
              <MethodCard
                id="ex:7z"
                name={options.sevenZip ? "7-Zip" : isZip ? "Extração simples" : "7-Zip"}
                tagline={options.sevenZip ? "O jeito normal" : isZip ? "Sem 7-Zip neste PC" : "Não está instalado"}
                pros={["O arquivo baixado continua inteiro. Se algo falhar, é só tentar de novo.", ...(options.sevenZip ? ["Programa conhecido, abre quase tudo."] : [])]}
                cons={["Precisa de espaço para o arquivo e para o jogo ao mesmo tempo."]}
                autoFocus={!tight && (options.sevenZip || isZip)}
                disabled={!options.sevenZip && !isZip}
                onConfirm={() => run(options.sevenZip ? "sevenZip" : "simple")}
              />
              <MethodCard
                id="ex:hatch"
                name="HatchZip"
                tagline="Para disco quase cheio"
                pros={["Apaga o arquivo aos poucos enquanto extrai. Só precisa de espaço para o jogo."]}
                cons={["O arquivo baixado some. Se ele estiver com defeito, será preciso baixar de novo.", "Projeto novo, de 2026. Não extrai .rar do tipo sólido."]}
                autoFocus={tight || (!options.sevenZip && !isZip)}
                onConfirm={() => run("hatchZip")}
              />
            </div>
            {tight && <p class="t-caption">O disco está com pouco espaço para o 7-Zip. O HatchZip tem mais chance de caber.</p>}
            {!options.sevenZip && <ActionRow id="ex:get" label="Instalar o 7-Zip" desc="Abre o site oficial no navegador. Depois de instalar, volte aqui." hint="Abrir site" onConfirm={() => void api.openExternalUrl(SEVEN_ZIP_SITE)} />}
          </>
        )}
      </div>
    </>
  );
}
