---
id: preact-ui-10foot-hdr
name: Preact UI, controle 10-foot e HDR
paths:
  - "src/**"
exclude:
  - "**/*.test.ts"
  - "**/*.test.tsx"
---

Ao revisar frontend em `src/`:

1. **Preact + Signals (não React):** não sugira APIs exclusivas do React ou otimizações desnecessárias para Preact/Signals (`class` é válido em Preact).
2. **Navegação 10-foot (controle e TV):** toda ação interativa precisa ser alcançável pelo foco espacial (`useFocusable`, `useScreenActions`, `useHints`), com contraste legível tanto em temas escuros quanto no tema claro (`Cristal`). Nunca altere configurações destrutivas ou troque tema apenas no evento `onFocus`; aplique no `onConfirm`.
3. **HDR no Windows 11 (ADR-0043):** manter HDR nos oito temas, inclusive Cristal, com contraste alto e fallback SDR. Preservar o compositor unificado Skia/DirectComposition no WebView2 e a âncora `img.hdr-anchor` de 1 px em PNG 16-bit cICP BT.2020/PQ. Não reintroduzir swapchains WebGPU `rgba16float` para arte ou foco. Usar tokens Display-P3 e a hierarquia CSS `dynamic-range-limit` conforme AGENTS.md; evitar blur animado em tela cheia e alternâncias SDR/HDR causadas por foco ou tema. Separar a detecção HDR em eventos de ciclo de vida/tela da atualização síncrona das cores do tema.
4. **Isolamento de backdrop:** artes/hero de jogos devem aparecer apenas em telas de jogo (`Início`, `Biblioteca`, ficha de jogo, resumo), nunca vazando atrás de `Ajustes`, `Assistente`, `Contas` ou `Mídia`.
5. **Teclado virtual e entradas:** preservar suporte a `Ctrl+V` / área de transferência e feedback sonoro coerente sem bloquear navegação por controle.
