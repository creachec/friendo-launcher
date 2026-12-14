# Friendo Launcher — Guia de Engenharia e Fluxo com CodeRabbit

Este documento orienta tanto agentes de IA quanto o **CodeRabbit** (`reviews.behavior.code_guidelines`) em todo Pull Request deste repositório.

## Stack e arquitetura

- **Runtime:** Tauri v2 (Rust em `src-tauri/src/`) + WebView2 no Windows 10/11 (x64).
- **Frontend:** Preact + Signals + TypeScript (`src/`), Vite e Vitest. **Não é React**: não introduzir dependências ou regras específicas de React.
- **Interface 10-foot:** controle em primeiro lugar (foco espacial via `useFocusable`, `useScreenActions`, `useHints`), com suporte completo a teclado e mouse.
- **Persistência e segredos:** SQLite WAL local + cofre Windows DPAPI (`src-tauri/src/vault.rs`) para tokens e chaves de API.
- **Verificação única:** `powershell -NoProfile -ExecutionPolicy Bypass -File scripts/verify.ps1` (`tsc --noEmit`, Vitest, `vite build`, `cargo test`).

## Regras obrigatórias de código

1. **Zero segredos ou dados pessoais:** nunca commitar chaves privadas (`.key`, `.pass`), tokens de sessão, chaves API (SteamGridDB, IGDB, RetroAchievements, Friendo Voice), caminhos locais pessoais ou ativos proprietários de terceiros.
2. **Simetria IPC Tauri:** todo `#[tauri::command]` novo precisa estar em `tauri::generate_handler!` (`src-tauri/src/lib.rs`) e tipado em `src/api/tauri.ts` com fallback seguro fora do Tauri.
3. **Resiliência Windows:** ao ler arquivos externos (LevelDB/WebView2, Steam, bancos de outros apps), usar leitura compartilhada (`FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE`) e evitar `unwrap()`/`expect()` fora de testes. Scanners de jogos/ROMs devem suportar múltiplos discos (`C:`–`Z:`).
4. **UI 10-foot, temas claros e HDR:**
   - Nunca aplicar mudanças destrutivas ou trocar tema apenas no `onFocus`; confirmar no `onConfirm`.
   - Em temas claros (`isLight`, ex.: **Cristal**), manter contraste alto nos glifos e desativar superfície WebGPU HDR `rgba16float` (`extended`).
   - Evitar `ctx.unconfigure()`/`ctx.configure()` por movimento de foco e evitar `filter: blur()` animado em tela cheia (causam blackout DWM/MPO no Windows 11 com HDR).
   - Manter arte/hero de jogos restrita a telas de jogo (`Início`, `Biblioteca`, ficha do jogo e resumo), nunca atrás de `Ajustes`, `Assistente`, `Contas` ou `Mídia`.
5. **Scripts PowerShell e UTF-8:** em `scripts/*.ps1`, checar `$LASTEXITCODE` e sempre ler/gravar arquivos com acentuação usando UTF-8 explícito.

## Processo oficial de desenvolvimento (com CodeRabbit no meio)

```mermaid
flowchart LR
  A["1. Tarefa<br/>AgEnFK + Obsidian"] --> B["2. Branch dedicada<br/>feat/ ou fix/"]
  B --> C["3. Código + testes<br/>verify.ps1 local"]
  C --> D["4. Pull Request<br/>para main"]
  D --> E["5. Portão Duplo<br/>CI Windows + CodeRabbit V3"]
  E -->|Achados válidos| F["6. Correção + push<br/>revisão incremental"]
  F --> E
  E -->|Verde + revisado| G["7. Squash & Merge<br/>na main"]
  G --> H["8. Release opcional<br/>tag vX.Y.Z + Sigstore + .sig"]
```

### Passo a passo

1. **Planejar e rastrear:** criar ou retomar o cartão no quadro do projeto (AgEnFK) e a nota consolidada (e ADR para decisões arquiteturais).
2. **Criar branch a partir de `main`:** usar `feat/<slug>`, `fix/<slug>` ou `chore/<slug>`. Evitar commits diretos na `main` para código de produto.
3. **Implementar e testar localmente:** rodar `powershell -NoProfile -ExecutionPolicy Bypass -File scripts/verify.ps1` e garantir `tsc`, Vitest, `vite build` e `cargo test` 100% verdes.
4. **Abrir Pull Request para `main`:**
   - **Abrir pela conta humana (`gh pr create`):** no plano Free OSS do CodeRabbit, PRs abertos por contas `[bot]` são pulados (`Bot user detected`). Abra o PR sempre como usuário humano (`creachec`) para ativar a revisão automática completa.
   - Usar o template `.github/PULL_REQUEST_TEMPLATE.md` (mantendo o marcador `@coderabbitai summary`).
   - Se o trabalho ainda estiver em rascunho, abrir como **Draft PR** (o CodeRabbit aguarda você marcar como *Ready for review* sem gastar revisão antes da hora).
   - Para pular revisão automática em um PR específico, aplicar a label `wip`.
5. **Aguardar o Portão Duplo:**
   - **CI (`Typecheck, Tests & Build (Windows)`):** valida compilação, testes e build em `windows-latest`.
   - **CodeRabbit V3:** revisa em `pt-BR` com perfil `assertive`, executa `clippy`, `oxc`, `stylelint`, `psscriptanalyzer`, `actionlint`, `zizmor`, `gitleaks`, `trufflehog`, `osvScanner`, `opengrep`, `markdownlint`, `yamllint` e checa as regras em `.coderabbit/`.
6. **Loop de correção assistido por IA:**
   - Ler todos os comentários do CodeRabbit (incluindo os blocos *Prompt for AI Agents* ativados via `agent_fixes: true`).
   - Corrigir bugs reais, regressões e alertas de segurança em novos commits na mesma branch (o CodeRabbit dispara revisão incremental automaticamente a cada push).
   - Para falsos positivos, responder diretamente no fio do comentário explicando o motivo técnico.
7. **Merge limpo:** com CI verde e achados críticos/importantes resolvidos, fazer **Squash and merge** na `main` (o GitHub apaga a branch automaticamente).
8. **Release (quando publicar nova versão):** a partir da `main` já revisada, atualizar a versão (`package.json`, `src-tauri/Cargo.toml`, `src-tauri/tauri.conf.json`, `src/system/autoUpdater.ts`), publicar a tag `vX.Y.Z`, conferir `Release Windows` + atestações Sigstore, assinar o `.exe` com `tauri signer sign --app-version X.Y.Z`, subir `.sig` + `latest.json` e validar a assinatura contra o manifesto publicado.

## Comandos úteis do CodeRabbit nos PRs

| Comando no comentário do PR | O que faz |
|---|---|
| `@coderabbitai review` | Dispara nova revisão incremental |
| `@coderabbitai full review` | Refaz a revisão completa do PR do zero |
| `@coderabbitai summary` | Regenera o resumo do PR |
| `@coderabbitai resolve` | Marca como resolvidos os comentários já atendidos |
| `@coderabbitai configuration` | Mostra a configuração efetiva resolvida (YAML + painel) |
| `@coderabbitai pause` / `resume` | Pausa ou retoma revisões automáticas neste PR |
