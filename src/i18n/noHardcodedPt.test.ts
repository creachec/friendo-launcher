import fs from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";

/**
 * Static guardrail: fails if hardcoded Portuguese UI strings creep into
 * `src/views`, `src/ui`, or `src/shell`.
 *
 * Keep the allowlist below short and explicitly justified.
 */
const ACCENTED_RE = /[áàâãéêíóôõúçÁÀÂÃÉÊÍÓÔÕÚÇ]/;

const COMMON_UNACCENTED_PT_PHRASES = [
  "Voltar ao jogo",
  "Continuar jogando",
  "Procurar jogos",
  "Adicionar fonte",
  "Minhas fontes",
  "Meus downloads",
  "Meus jogos",
  "Jogos recentes",
  "Tempo de jogo",
  "Editar mídia",
  "Sem som",
  "Tela cheia",
  "Fazer backup",
  "Restaurar backup",
  "Encerrar jogo",
  "Capturar tela",
  "Modo mouse",
  "Modo Gamer",
];

/**
 * Justified exact literal exceptions:
 * - Native on-screen keyboard characters (must keep PT accents in both locales).
 * - Proper names that are never translated (e.g. "Modo Gamer" is translated in en.ts as "Gamer Mode" so it is NOT allowlisted).
 */
const ALLOWLIST_BY_FILE: Record<string, RegExp[]> = {
  // On-screen keyboard intentionally keeps Portuguese accented keys accessible in both pt-BR and en.
  "src/views/system/KeyboardScreen.tsx": [/^[áàâãéêíóôõúçÁÀÂÃÉÊÍÓÔÕÚÇñÑ]+$/],
};

function walkSourceFiles(dir: string): string[] {
  const out: string[] = [];
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) {
      out.push(...walkSourceFiles(full));
    } else if (
      (entry.name.endsWith(".ts") || entry.name.endsWith(".tsx")) &&
      !entry.name.endsWith(".test.ts") &&
      !entry.name.endsWith(".test.tsx") &&
      !entry.name.endsWith(".d.ts")
    ) {
      out.push(full);
    }
  }
  return out;
}

/**
 * Strips `// ...` and `/* ... *\/` comments while preserving string/template literals
 * and keeping line numbers intact so diagnostics point to the exact line.
 */
function stripCommentsPreservingLines(src: string): string {
  let out = "";
  let i = 0;
  let state: "code" | "single" | "double" | "template" | "lineComment" | "blockComment" = "code";
  while (i < src.length) {
    const ch = src[i];
    const next = src[i + 1];
    if (state === "code") {
      if (ch === "/" && next === "/") {
        state = "lineComment";
        out += "  ";
        i += 2;
      } else if (ch === "/" && next === "*") {
        state = "blockComment";
        out += "  ";
        i += 2;
      } else if (ch === "'") {
        state = "single";
        out += ch;
        i++;
      } else if (ch === '"') {
        state = "double";
        out += ch;
        i++;
      } else if (ch === "`") {
        state = "template";
        out += ch;
        i++;
      } else {
        out += ch;
        i++;
      }
    } else if (state === "lineComment") {
      if (ch === "\n") {
        state = "code";
        out += "\n";
      } else {
        out += " ";
      }
      i++;
    } else if (state === "blockComment") {
      if (ch === "*" && next === "/") {
        state = "code";
        out += "  ";
        i += 2;
      } else {
        out += ch === "\n" ? "\n" : " ";
        i++;
      }
    } else {
      out += ch;
      if (ch === "\\" && i + 1 < src.length) {
        out += next;
        i += 2;
        continue;
      }
      if (
        (state === "single" && ch === "'") ||
        (state === "double" && ch === '"') ||
        (state === "template" && ch === "`")
      ) {
        state = "code";
      }
      i++;
    }
  }
  return out;
}

function isAllowed(relPath: string, value: string): boolean {
  const rules = ALLOWLIST_BY_FILE[relPath];
  if (!rules) return false;
  return rules.some((re) => re.test(value.trim()));
}

describe("no hardcoded Portuguese strings in views, ui, or shell", () => {
  it("contains zero hardcoded Portuguese literals outside the justified allowlist", () => {
    const root = process.cwd();
    const dirs = ["src/views", "src/ui", "src/shell"];
    const violations: string[] = [];

    const literalRe = /(["'`])((?:\\.|(?!\1)[^\\])*)\1/g;
    const jsxTextRe = />([^<>{}]+)</g;

    for (const dir of dirs) {
      const absDir = path.join(root, dir);
      if (!fs.existsSync(absDir)) continue;
      for (const file of walkSourceFiles(absDir)) {
        const rel = path.relative(root, file).replace(/\\/g, "/");
        const raw = fs.readFileSync(file, "utf8");
        const cleaned = stripCommentsPreservingLines(raw);
        const lines = cleaned.split("\n");

        for (let lineIdx = 0; lineIdx < lines.length; lineIdx++) {
          const line = lines[lineIdx];
          // Skip import/export specifiers
          if (/^\s*(import|export)\b/.test(line)) continue;

          for (const m of line.matchAll(literalRe)) {
            const val = m[2];
            if (!val.trim() || isAllowed(rel, val)) continue;
            if (ACCENTED_RE.test(val)) {
              violations.push(`${rel}:${lineIdx + 1}: accented literal "${val}"`);
              continue;
            }
            for (const phrase of COMMON_UNACCENTED_PT_PHRASES) {
              if (val.includes(phrase)) {
                violations.push(`${rel}:${lineIdx + 1}: hardcoded PT phrase "${phrase}" in "${val}"`);
              }
            }
          }

          if (file.endsWith(".tsx")) {
            for (const m of line.matchAll(jsxTextRe)) {
              const txt = m[1].trim();
              if (!txt || isAllowed(rel, txt)) continue;
              if (ACCENTED_RE.test(txt)) {
                violations.push(`${rel}:${lineIdx + 1}: accented JSX text "${txt}"`);
                continue;
              }
              for (const phrase of COMMON_UNACCENTED_PT_PHRASES) {
                if (txt.includes(phrase)) {
                  violations.push(`${rel}:${lineIdx + 1}: hardcoded PT JSX text "${phrase}" in "${txt}"`);
                }
              }
            }
          }
        }
      }
    }

    expect(violations).toEqual([]);
  });
});
