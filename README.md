<div align="center">

<img src="./src-tauri/icons/128x128.png" alt="Friendo Launcher" width="112" height="112" />

# Friendo Launcher

**Sua biblioteca inteira, do sofá. Um launcher console-grade para Windows, feito para TV e controle.**

Todas as suas lojas, emuladores, conquistas e mídias em uma interface HDR rápida, bonita e local-first.

[![Download](https://img.shields.io/github/v/release/creachec/friendo-launcher?style=for-the-badge&label=Download&color=d8304b)](https://github.com/creachec/friendo-launcher/releases/latest)
[![Windows 10/11](https://img.shields.io/badge/Windows-10%20%7C%2011-d8304b?style=for-the-badge&logo=windows&logoColor=white)](#-instalação)
[![Tauri v2](https://img.shields.io/badge/Tauri-v2-d8304b?style=for-the-badge&logo=tauri&logoColor=white)](https://v2.tauri.app)
[![Licença MIT](https://img.shields.io/badge/Licen%C3%A7a-MIT-d8304b?style=for-the-badge)](./LICENSE)

[Recursos](#-recursos) ·
[Temas](#-temas-e-layouts) ·
[Visual](#-visual) ·
[Instalação](#-instalação) ·
[Verificação](#-verificação-e-segurança) ·
[Privacidade](#-privacidade) ·
[Desenvolvimento](#-desenvolvimento) ·
[Créditos](#-créditos)

</div>

---

## ✦ Em resumo

| | |
|---|---|
| **O que é** | Launcher de jogos e hub de mídia em tela cheia para Windows 10/11 |
| **Feito para** | TV e controle, com suporte total a teclado e mouse |
| **Tecnologia** | Tauri v2 (Rust + WebView2) · Preact · HDR unificado (CSS/cICP/Display P3) · SQLite WAL |
| **Lojas e emuladores** | Descoberta automática, sem configuração manual |
| **Visual** | 9 temas completos e 7 layouts, com sons e animações próprios |
| **Privacidade** | Biblioteca local, sem telemetria e sem contas obrigatórias; busca automática de metadados ativa por padrão via proxy compartilhado |

---

## ✦ Recursos

### 🎮 Descoberta automática multi-loja

O Friendo encontra seus jogos sozinho, onde quer que estejam:

| Lojas | Outras fontes |
|---|---|
| Steam · Epic Games · Xbox / PC Game Pass | Jogos locais (`C:\Games` e as pastas que você adicionar em **Ajustes › Bibliotecas**) |
| GOG · EA App · Ubisoft Connect | Windows Apps (separados na aba **Apps**) |
| Battle.net · Riot Games · itch.io | Importação JSON do Playnite |

**Emuladores detectados automaticamente**, junto com as pastas de ROMs:
RetroArch · PCSX2 · RPCS3 · Dolphin · DuckStation · PPSSPP · Cemu · Azahar/Citra · Ryujinx · Eden

### 🕹️ 100% controle, interface HDR

- **Foco espacial unificado**: navegue por qualquer tela só com o direcional.
- **Glifos automáticos** de Xbox, PlayStation e Nintendo, conforme o controle conectado.
- **Troca de A/B** opcional, no estilo Nintendo.
- **Bateria do controle** na barra do topo e no HUD em todos os temas (com leitura Bluetooth nativa no Windows), com aviso quando um controle sem fio fica com bateria fraca (inclusive por cima do jogo).
- **Remapeamento de botões e atalhos com o Guide** em **Ajustes › Controle**, com troca automática de conflitos, atualização dos glifos e verificação de 10 s ao mudar Confirmar/Voltar.
- **Área segura para TV** calibrável de 0 a 10%.
- **HDR unificado nos 9 temas**, inclusive Cristal: PNGs de 16 bits cICP (BT.2020/PQ), Display-P3 e controle de luminância via CSS, com fallback automático para SDR.
- **Controle desde a inicialização**: XInput nativo e foco imediato no WebView2, sem exigir clique prévio do mouse.

### 📚 Organização da biblioteca

- **Favoritos**, fila **Jogar depois** e status **Zerados**.
- **Avaliação pessoal** de 1 a 5 estrelas.
- **Coleções automáticas** por loja, gênero, progresso, nota, favoritos e **modo de jogo** (co-op no sofá, tela dividida, competitivo local ou online, Remote Play Together, para jogar sozinho), número de pessoas e suporte completo a controle.
- **No sofá**: lista pronta com os jogos de PC e emuladores para jogar junto na mesma TV. Os modos vêm da loja Steam, do IGDB, do `gamelist.xml` (Skraper) e de ajuste manual em **Opções do jogo**.
- **Opções de inicialização** por jogo.
- **Busca instantânea** tolerante a erros de digitação (botão `Y`).
- **Armazenamento**: tamanho de instalação de cada jogo e espaço livre por unidade de disco.
- **Metadados e artes**: integração SteamGridDB/IGDB com proxy compartilhado quando habilitado, prioridade para chaves pessoais e galeria online em **Editar mídia** (capa, fundo, logo, banner e ícone).
- **Ficha do jogo**: nota IGDB, trailer oficial quando disponível e enriquecimento automático de metadados.

### ⬇️ Downloads

- **Fontes do usuário**: adicione por endereço as suas listas de downloads, em JSON e no mesmo formato que o [Hydra](https://github.com/hydralauncher/hydra) lê. O launcher não traz nem indica nenhuma fonte: ter o direito de baixar o que uma fonte oferece é responsabilidade de quem a adiciona.
- **Na ficha do jogo e na Biblioteca**: o botão **Baixar** aparece quando uma das suas fontes tem aquele jogo. Também dá para abrir a fila pelo atalho **Downloads** na **Biblioteca** ou em **Menu rápido › Downloads**.
- **Fila própria**: torrent (magnet e `.torrent`) e links diretos, com progresso, pausa, retomada depois de fechar o launcher, escolha da pasta, até 3 ao mesmo tempo, limite de velocidade e escolha dos arquivos de um torrent. Links que são páginas abrem no navegador.
- **Extração à sua escolha**: `.zip`, `.7z` e `.rar` pelo 7-Zip instalado no PC (o arquivo continua inteiro) ou pelo [HatchZip](https://github.com/xevrion/hatchzip) (vai apagando o arquivo enquanto extrai e só precisa de espaço para o jogo). O launcher explica a vantagem e a desvantagem de cada um na hora.
- **Descobrir**: listas públicas e busca da loja Steam, com preço, descrição e imagens. O botão de baixar só aparece para o que existir nas suas fontes.
- **Do download à biblioteca**: após concluir o download, permite adicionar à biblioteca, escolher um executável ou atalho instalado (`.exe`/`.lnk`), abrir a pasta ou clicar em **Jogar agora** direto da tela de Downloads. Nenhum arquivo baixado é executado sem a sua confirmação.

### 💾 Backup dos saves

- **Por jogo**: em **Opções do jogo › Backup dos saves**, o launcher sugere onde o jogo guarda os saves (ignorando pastas e arquivos de cache por padrão), mostra prévia antes de confirmar e aceita exclusões personalizadas por jogo. Guarda sozinho quando o jogo fecha, só se algo mudou, e mantém os 5 últimos.
- **Google Drive em 1 clique** (opcional): conecte em **Ajustes › Contas** clicando em **Entrar com o Google** (ou use uma chave própria no modo avançado). O launcher usa a permissão `drive.file`, que só dá acesso aos arquivos que ele mesmo criou.
- **Restaurar com segurança**: se os saves deste PC forem mais novos que o backup, o launcher avisa e pergunta de novo. Os saves atuais sempre são guardados antes da troca e itens excluídos manualmente são preservados.

### ⏸️ Standby, HUD e Resumo da Sessão

- **Standby**: ao abrir um jogo, o launcher pausa animações e música e retoma no segundo exato em que parou.
- **Modo Gamer** (opcional): lista os programas gerenciados com uso de memória antes de pausar, permite desmarcar qualquer app, protege processos essenciais do sistema e do Friendo Voice, pede confirmação e restaura tudo ao desligar ou fechar o jogo.
- **HUD sobre o jogo** pelo botão `Guide` ou `Alt+Shift+G`: relógio, volume do jogo e do sistema, conquistas, capturas, gravação e repetição instantânea (NVIDIA App, AMD Adrenalin e Xbox Game Bar), além de pausa opcional para jogos offline.
- **Resumo da Sessão**: uma tela com o que rolou, assim que você fecha o jogo.
- **Minhas sessões**: histórico local com filtro por período, duração e acesso às capturas ainda disponíveis na Galeria. Abra em **Perfil › Minhas sessões neste PC**, em **Atividade › Minhas sessões neste PC** ou em **Opções do jogo › Histórico de sessões**. Não exige conta nem mistura dados do Friendo Voice.
- **Capturas HDR nativas** via D3D11/DXGI, com notificação imediata e gravação em segundo plano (AVIF HDR10 ou PNG como fallback SDR).
- **Boot e bandeja**: tela de loading desde o primeiro quadro, inicialização independente da sincronização social e música pausada ao ocultar a janela na bandeja, quando disponível.

### 🏆 Conquistas, mídia e social

Tudo opcional e local-first:

| Área | O que tem |
|---|---|
| **Conquistas** | Steam + RetroAchievements unificados (hash `rcheevos`, modo hardcore) |
| **Música** | Player local com letras `.lrc` sincronizadas e controle pelo SMTC do Windows; 9 trilhas originais de menu e 122 efeitos sonoros no conjunto dos temas |
| **Prévias** | Trilhas de prévia por jogo |
| **Galeria** | Capturas e vídeos com miniaturas HDR e editor de recorte |
| **Notícias** | Leitor de feeds RSS de games |
| **Netplay** | Lobby para emuladores via Tailscale ou WireGuard |
| **Backup** | Backup e restauração completos em `.zip` |
| **Social** | Discord Rich Presence e integração opcional com o Friendo Voice (via app instalado ou login) |

> A conta do Friendo Voice é totalmente opcional e só se conecta quando você escolhe entrar ou importar a sessão do app já instalado.

### 🧭 Assistente de configuração inicial

Cinco passos e você está no sofá:

1. **Perfil e tela cheia**
2. **Tema**, escolhido com prévia ao vivo
3. **Teste de controle** e ícones dos botões
4. **Varredura** de bibliotecas e ROMs
5. **Contas opcionais**

---

## ✦ Temas e layouts

Oito temas completos, apoiados em seis layouts. Cada tema muda **layout, proporção de capa, tipografia, pacote de sons originais, fundo e animação**.

| Tema | Estilo | Destaques |
|---|---|---|
| **Cristal** | Claro, vidro | Grade + Dock, capas quadradas |
| **Palco** | Escuro carmim e creme | Capas retrato, arte do jogo em tela cheia, shader WebGL de seda |
| **Onda** | Barra Cruzada (XMB) | 18 paletas, shader WebGL animado |
| **Bolhas** | Bolhas paginadas | Navegação com `LB`/`RB`, shader WebGL animado |
| **Capas** | Carrossel portátil | Capas retrato grandes + dock, arte em tela cheia |
| **Fliperama** | Arcade CRT retrô | Cantos retos, pacote de som chiptune |
| **Órbita** | Home de console estilo Xbox Series | Papel de parede de mapa estelar + rotação dinâmica de artes |
| **Lúmen** | Home de console estilo PS5 | Trilho superior de jogos, destaque em tela cheia, painel Boas-vindas |

<details>
<summary><b>Importar temas <code>.zip</code></b></summary>

<br />

O tema **Nuke** desenha uma explosão 3D em tempo real atrás da fila de jogos, com quatro cores. O fundo "Automático" gasta menos, o modo "Desempenho" usa uma imagem parada, e tudo é desligado quando um jogo abre.

Além dos nove temas nativos, o Friendo importa temas em `.zip` compatíveis com o formato `COLOR.txt`.

</details>

---

## ✦ Visual

| Tema **Lúmen** (home de console) | Tema **Órbita** (mapa estelar + faixa inferior) |
|---|---|
| ![Tema Lúmen](./docs/screenshots/lumen.png) | ![Tema Órbita](./docs/screenshots/orbita.png) |

<p align="center">
  <img src="./docs/screenshots/nuke.png" alt="Tema Nuke: explosão 3D em tempo real atrás da fila de jogos" width="78%" />
</p>

<p align="center">
  <img src="./docs/screenshots/onboarding.png" alt="Assistente de configuração inicial" width="78%" />
  <br />
  <sub>Assistente de configuração inicial em 5 passos, feito para controle e TV.</sub>
</p>

---

## ✦ Instalação

### Download

Baixe a versão mais recente na página de **[Releases](https://github.com/creachec/friendo-launcher/releases/latest)**:

| Arquivo | Para que serve |
|---|---|
| `Friendo-Launcher_1.2.0_x64-setup.exe` | Instalador para Windows 10/11 (x64) |
| `Friendo-Launcher_1.2.0_x64-setup.zip` | O mesmo instalador, compactado |
| `SHA256SUMS.txt` | Hashes SHA-256 para conferir os arquivos |
| `latest.json` + `Friendo-Launcher_1.2.0_x64-setup.exe.sig` | Metadados assinados da atualização automática |

### Atualização automática

O Friendo usa o **Tauri v2 Updater** conectado às GitHub Releases:

- Verifica se há versão nova ao iniciar.
- Em **Ajustes › Sistema**, baixa a atualização, **valida a assinatura** e instala.

---

## ✦ Verificação e segurança

Cada release passa por duas camadas de verificação criptográfica.

**1. Atestação de proveniência do GitHub** (Sigstore / Artifact Attestations)

Prova que o instalador foi gerado pelo CI deste repositório, a partir do código público. Para conferir, com o [GitHub CLI](https://cli.github.com):

```powershell
gh attestation verify Friendo-Launcher_1.2.0_x64-setup.exe -R creachec/friendo-launcher
```

**2. Assinatura do updater**

Cada pacote de atualização é assinado. O launcher recusa qualquer atualização cuja assinatura não confira.

**Conferência manual do hash**

```powershell
Get-FileHash .\Friendo-Launcher_1.2.0_x64-setup.exe -Algorithm SHA256
```

Compare o resultado com a linha correspondente em `SHA256SUMS.txt`.

<details>
<summary><b>Por que o Windows SmartScreen pode mostrar um aviso?</b></summary>

<br />

O SmartScreen confia em instaladores assinados com um **certificado Authenticode**, emitido por uma autoridade certificadora externa e paga. A atestação do GitHub e a assinatura do updater são criptográficas e verificáveis, mas **não são Authenticode**, então o Windows ainda pode exibir "O Windows protegeu o computador".

Isso não indica que o arquivo foi alterado. Confira a atestação ou o hash acima e, se tudo bater, clique em **Mais informações › Executar assim mesmo**.

</details>

---

## ✦ Privacidade

| | |
|---|---|
| **Dados** | Biblioteca e configurações armazenadas localmente, em SQLite (modo WAL) |
| **Chaves opcionais** | Guardadas em cofre criptografado pelo Windows DPAPI |
| **Telemetria** | Nenhuma |
| **Contas obrigatórias** | Nenhuma |

Integrações externas (conquistas, Discord e serviços sociais) dependem de suas configurações. O proxy compartilhado vem ativado por padrão. Com a busca automática após o scan ativa (também padrão), a busca de artes e metadados envia o título do jogo, o identificador Steam e a plataforma ao proxy ou aos provedores, sem ação adicional do usuário. A tela Descobrir consulta a loja pública da Steam, sem a sua conta. Os backups de saves ficam na pasta de dados do launcher neste PC e, se você ligar o Google Drive, vão só para o seu Drive, com o nome do PC; a ligação fica cifrada com o DPAPI. Fontes de download ficam só neste PC, e o launcher fala direto com o endereço delas e dos arquivos; num torrent, o seu endereço IP fica visível para quem participa dele, como em qualquer programa de torrent. Chaves pessoais têm prioridade; para desativar o proxy, use Ajustes. Consulte a [documentação do proxy](./workers/metadata-proxy/README.md).

---

## ✦ Desenvolvimento

### Pré-requisitos

- Windows 10 ou 11
- [Node.js 22](https://nodejs.org) e [pnpm](https://pnpm.io)
- [Rust toolchain](https://rustup.rs)
- [WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/) (já vem no Windows 11)

### Comandos

```powershell
pnpm install        # instala as dependências
pnpm dev            # só o frontend, no navegador (Vite)
pnpm tauri dev      # app completo em modo de desenvolvimento
pnpm tauri build    # gera o instalador de produção
.\scripts\verify.ps1  # verificação do projeto
```

### Fluxo de Pull Requests

Mudanças entram via branch + Pull Request para `main`, passando pelo **CI no Windows** (`scripts/verify.ps1`) e pela revisão automática do **CodeRabbit** (`.coderabbit.yaml` + `.coderabbit/`). O processo completo está documentado em **[AGENTS.md](./AGENTS.md)**.

---

## ✦ Créditos

Criado por **Binho** ([@creachec](https://github.com/creachec)).

O Friendo Launcher se inspira em XOrA, iiSU, nos dashboards de PlayStation e Xbox e no Playnite, **sem redistribuir nenhum ativo proprietário**. As fontes Sora, Newsreader e Antonio seguem a SIL OFL 1.1, e sons, papéis de parede e ícone são originais.

A lista completa de inspirações, fontes, bibliotecas e serviços está em **[CREDITS.md](./CREDITS.md)**.

---

<div align="center">

Distribuído sob a [Licença MIT](./LICENSE).

<sub>Friendo Launcher não é afiliado a Valve, Microsoft, Sony, Nintendo, Epic Games ou a qualquer outra loja ou fabricante citado. Marcas pertencem aos seus donos.</sub>

</div>
