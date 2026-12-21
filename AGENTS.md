# Friendo Launcher — Guia de Engenharia e Fluxo com CodeRabbit

Este documento orienta tanto agentes de IA quanto o **CodeRabbit** (`reviews.behavior.code_guidelines`) em todo Pull Request deste repositório.

## Stack e arquitetura

- **Runtime:** Tauri v2 (Rust em `src-tauri/src/`) + WebView2 no Windows 10/11 (x64).
- **Frontend:** Preact + Signals + TypeScript (`src/`), Vite e Vitest. **Não é React**: não introduzir dependências ou regras específicas de React.
- **Interface 10-foot:** controle em primeiro lugar (foco espacial via `useFocusable`, `useScreenActions`, `useHints`), com suporte completo a teclado e mouse.
- **Persistência e segredos:** SQLite WAL local + cofre Windows DPAPI (`src-tauri/src/vault.rs`) para tokens e chaves de API.
- **HDR (ADR-0043):** compositor unificado Skia/DirectComposition no WebView2, com CSS/cICP, Display-P3 e WebGL2 Display-P3; referência em `src/ui/HdrSurface.tsx`.
- **Metadados:** integração híbrida SteamGridDB/IGDB com prioridade para chaves pessoais e proxy compartilhado configurável (`workers/metadata-proxy/`).
- **Verificação única:** `powershell -NoProfile -ExecutionPolicy Bypass -File scripts/verify.ps1` (`tsc --noEmit`, Vitest, `vite build`, `cargo test`).

## Regras obrigatórias de código

1. **Zero segredos ou dados pessoais:** nunca commitar chaves privadas (`.key`, `.pass`), tokens de sessão, chaves API (SteamGridDB, IGDB, RetroAchievements, Friendo Voice), caminhos locais pessoais ou ativos proprietários de terceiros.
2. **Simetria IPC Tauri:** todo `#[tauri::command]` novo precisa estar em `tauri::generate_handler!` (`src-tauri/src/lib.rs`) e tipado em `src/api/tauri.ts` com fallback seguro fora do Tauri.
3. **Resiliência Windows:** ao ler arquivos externos (LevelDB/WebView2, Steam, bancos de outros apps), usar leitura compartilhada (`FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE`) e evitar `unwrap()`/`expect()` fora de testes. Scanners de jogos/ROMs devem suportar múltiplos discos (`C:`–`Z:`).
4. **UI 10-foot, temas claros e HDR:**
   - Nunca aplicar mudanças destrutivas ou trocar tema apenas no `onFocus`; confirmar no `onConfirm`.
  - Manter HDR disponível nos nove temas, inclusive **Cristal** (`isLight`), com luminância calibrada e contraste alto nos glifos; preservar fallback SDR.

  - Não reintroduzir swapchains WebGPU `rgba16float` para arte ou foco.

  - Preservar o compositor unificado e a identidade da âncora `img.hdr-anchor` de 1 px em PNG 16-bit cICP BT.2020/PQ durante a navegação e as trocas de tema.

  - Usar tokens Display-P3 e a hierarquia CSS `dynamic-range-limit`: texto de leitura em `standard`, realces calibrados na UI e `no-limit` no visualizador de mídia.

  - Evitar blur animado em tela cheia e alternâncias SDR/HDR causadas por foco ou tema.

  - Separar a detecção HDR em eventos de ciclo de vida/tela da atualização síncrona das cores do tema, sem repetir IPC a cada troca de paleta.
   - Manter arte/hero de jogos restrita a telas de jogo (`Início`, `Biblioteca`, ficha do jogo e resumo), nunca atrás de `Ajustes`, `Assistente`, `Contas` ou `Mídia`.
5. **Scripts PowerShell e UTF-8:** em `scripts/*.ps1`, checar `$LASTEXITCODE` e sempre ler/gravar arquivos com acentuação usando UTF-8 explícito.
6. **Boot, entrada e bandeja:**
  - Preservar BootSplash desde o primeiro quadro.
  - Manter a hidratação local independente da rede.
  - Permitir pular a animação por botão não direcional, exceto Guide.
  - XInput nativo só deve emitir ações no HUD aberto ou com launcher visível em primeiro plano sem jogo em execução.
  - Evitar duplicação com W3C.
  - Restaurar foco pelo MoveFocus.
  - Ocultar na bandeja apenas quando o ícone existir.
  - Preservar pausa e retomada da música.

7. **Metadados e capturas:**
  - Manter segredos do proxy no Cloudflare Secrets.
  - Honrar o kill-switch.
  - Não cachear falhas transitórias.
  - Preservar edições concorrentes do usuário na mesclagem SQLite.
  - Preservar captura nativa DXGI/D3D11.
  - Notificar após aquisição dos pixels.
  - Realizar codificação assíncrona com fallback seguro.

## Processo oficial de desenvolvimento (com CodeRabbit no meio)

```mermaid
flowchart LR
  A["1. Tarefa<br/>AgEnFK + Obsidian"] --> B["2. Branch dedicada<br/>feat/ ou fix/"]
  B --> C["3. Código + verify.ps1<br/>+ CodeRabbit CLI local"]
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
3. **Implementar, testar e pré-revisar localmente:**
   - Rodar `powershell -NoProfile -ExecutionPolicy Bypass -File scripts/verify.ps1` e garantir `tsc`, Vitest, `vite build` e `cargo test` 100% verdes.
   - Rodar o **CodeRabbit CLI** localmente antes do push (`coderabbit review --agent --uncommitted --include-untracked` para alterações locais incluindo arquivos novos, ou `coderabbit review --agent --base main` após commitar na branch; no plano Free OSS do repositório há **3 revisões locais por hora**). Corrigir achados válidos já na máquina antes de abrir o PR.
4. **Abrir Pull Request para `main`:**
   - **Abrir pela conta humana (`gh pr create`):** no plano Free OSS do CodeRabbit, PRs abertos por contas `[bot]` são pulados (`Bot user detected`). Abra o PR sempre como usuário humano (`creachec`).
   - Usar o template `.github/PULL_REQUEST_TEMPLATE.md` (mantendo o marcador `@coderabbitai summary`).
   - Se o trabalho ainda estiver em rascunho, abrir como **Draft PR** (economiza a cota de **1 revisão por hora** do plano Free OSS enquanto você ainda está iterando).
   - Enquanto o repositório tiver menos de **10 estrelas**, o CodeRabbit não dispara sozinho na abertura do PR: comente `@coderabbitai review` pela conta humana quando o PR estiver pronto (a partir de 10 estrelas passa a ser automático).
   - Para pular revisão automática em um PR específico, aplicar a label `wip`.
5. **Aguardar o Portão Duplo:**
   - **CI (`Typecheck, Tests & Build (Windows)`):** valida compilação, testes e build em `windows-latest`.
   - **CodeRabbit V3:** revisa em `pt-BR` com perfil `assertive`, executa `clippy`, `oxc`, `stylelint`, `psscriptanalyzer`, `actionlint`, `zizmor`, `gitleaks`, `trufflehog`, `osvScanner`, `opengrep`, `markdownlint`, `yamllint` e checa as regras em `.coderabbit/`.
6. **Loop de correção assistido por IA:**
   - Ler todos os comentários do CodeRabbit (incluindo os blocos *Prompt to fix issue* ativados via `agent_fixes: true`).
   - Agrupar as correções dos bugs reais, regressões e alertas de segurança em um commit limpo na mesma branch (economiza a cota horária; em revisões automáticas, o `.coderabbit.yaml` pausa após **5 pushes revisados** até você comentar `@coderabbitai resume`).
   - Para falsos positivos, responder diretamente no fio do comentário explicando o motivo técnico.
7. **Merge limpo:** com CI verde e achados críticos/importantes resolvidos, fazer **Squash and merge** na `main` (o GitHub apaga a branch automaticamente).
8. **Release (quando publicar nova versão):** a partir da `main` já revisada:
   - Atualizar a versão nos 4 arquivos (`package.json`, `src-tauri/Cargo.toml`, `src-tauri/tauri.conf.json`, `src/system/autoUpdater.ts`), rodar `scripts/verify.ps1`, fazer **commit e push na `main`** antes de criar a tag (o workflow `Release Windows` faz checkout da tag e lê `package.json` desse commit).
   - Criar e enviar a tag anotada `vX.Y.Z` (`git tag -a vX.Y.Z -m "..."` e `git push origin vX.Y.Z`) e aguardar `Release Windows` + atestações Sigstore no `.exe` e `.zip`.
   - Se `TAURI_SIGNING_PRIVATE_KEY` não estiver configurado nos secrets do CI, baixar o `.exe` atestado da release, definir `TAURI_SIGNING_PRIVATE_KEY_PATH` e `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` via variáveis de ambiente, assinar com o arquivo posicional (`tauri signer sign --app-version X.Y.Z <caminho-do-instalador.exe>`), gerar `latest.json` com a assinatura e URL do instalador, subir `.exe.sig` + `latest.json` na release e validar a assinatura Ed25519 contra a `pubkey` embutida antes de anunciar.
   - O instalador oficial leva o `friendo-stream.exe` (transmissão do jogo), baixado por `scripts/fetch-stream.ps1` da release fixa indicada em `src-tauri/stream-component.json` e conferido por SHA-256. Ao atualizar o componente, **antes de criar a tag `vX.Y.Z`**: compilar com `-trimpath`, publicar a pré-release `stream-component-N` (nunca como *latest*) com os dois arquivos do manifesto (executável e `friendo-stream-licenses.txt`), trocar `tag` e os hashes em `src-tauri/stream-component.json` e levar essa mudança à `main`.
   - Revisar README.md no mesmo ciclo de release; alinhar exemplos de nomes dos instaladores e comandos de verificação à versão publicada, além de atualizar recursos e arquitetura quando houver mudanças.

## Comandos úteis do CodeRabbit nos PRs

| Comando no comentário do PR | O que faz |
|---|---|
| `@coderabbitai review` | Dispara nova revisão incremental |
| `@coderabbitai full review` | Refaz a revisão completa do PR do zero |
| `@coderabbitai summary` | Regenera o resumo do PR |
| `@coderabbitai resolve` | Marca como resolvidos os comentários já atendidos |
| `@coderabbitai configuration` | Mostra a configuração efetiva resolvida (YAML + painel) |
| `@coderabbitai pause` / `resume` | Pausa ou retoma revisões automáticas neste PR |

## Comandos úteis do CodeRabbit CLI (local, antes do PR)

| Comando | O que faz |
|---|---|
| `coderabbit review --agent --uncommitted --include-untracked` | Revisa alterações locais ainda não commitadas, incluindo arquivos novos (saída estruturada para agentes) |
| `coderabbit review --agent --base main` | Revisa toda a branch atual já commitada comparada com `main` antes de abrir PR |
| `coderabbit usage` | Mostra a cota restante de revisões incluídas no repositório |
| `coderabbit auth status` / `coderabbit update` | Confere login ativo ou atualiza o CLI nativo no Windows |
