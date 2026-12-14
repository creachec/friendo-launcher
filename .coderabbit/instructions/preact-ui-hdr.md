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
3. **WebGPU e HDR no Windows 11:** evite `ctx.unconfigure()`/`ctx.configure()` a cada movimento de foco e evite `filter: blur(...)` animado por frame em elementos de tela cheia (causam blackout DWM/MPO no Windows 11 com HDR ativo). Temas claros (`isLight`) não devem usar superfície WebGPU `rgba16float` em modo `extended`.
4. **Isolamento de backdrop:** artes/hero de jogos devem aparecer apenas em telas de jogo (`Início`, `Biblioteca`, ficha de jogo, resumo), nunca vazando atrás de `Ajustes`, `Assistente`, `Contas` ou `Mídia`.
5. **Teclado virtual e entradas:** preservar suporte a `Ctrl+V` / área de transferência e feedback sonoro coerente sem bloquear navegação por controle.
