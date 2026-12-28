<a id="english"></a>

<div align="center">

<img src="./src-tauri/icons/128x128.png" alt="Friendo Launcher" width="112" height="112" />

# Friendo Launcher

**Your whole library, from the couch. A console-grade launcher for Windows, built for TV and controller.**

All your stores, emulators, achievements and media in one fast, beautiful, local-first HDR interface.

[![Download](https://img.shields.io/github/v/release/creachec/friendo-launcher?style=for-the-badge&label=Download&color=d8304b)](https://github.com/creachec/friendo-launcher/releases/latest)
[![Windows 10/11](https://img.shields.io/badge/Windows-10%20%7C%2011-d8304b?style=for-the-badge&logo=windows&logoColor=white)](#-installation)
[![Tauri v2](https://img.shields.io/badge/Tauri-v2-d8304b?style=for-the-badge&logo=tauri&logoColor=white)](https://v2.tauri.app)
[![MIT License](https://img.shields.io/badge/License-MIT-d8304b?style=for-the-badge)](./LICENSE)

**English** · [Português](#portugues)

[Features](#-features) ·
[Friendo Voice](#-friendo-voice-invite-only) ·
[Themes](#-themes-and-layouts) ·
[Screenshots](#-screenshots) ·
[Installation](#-installation) ·
[Verification](#-verification-and-security) ·
[Privacy](#-privacy) ·
[Development](#-development) ·
[Credits](#-credits)

</div>

> [!IMPORTANT]
> **Friendo Voice is invite-only.** Only invited people can test it, so its features (friends, chat, voice rooms and streaming) can't be tried inside Friendo Launcher without an invite. The rest of the launcher works without it. [See what changes](#-friendo-voice-invite-only).

> [!NOTE]
> The app's interface is currently in Brazilian Portuguese only. This guide keeps menu names as they appear on screen, with the English meaning next to them.

---

## ✦ At a glance

| | |
|---|---|
| **What it is** | A full-screen game launcher and media hub for Windows 10/11 |
| **Made for** | TV and controller, with full keyboard and mouse support |
| **Technology** | Tauri v2 (Rust + WebView2) · Preact · unified HDR (CSS/cICP/Display P3) · SQLite WAL |
| **Stores and emulators** | 9 stores and 17 emulators, discovered automatically |
| **Look** | 9 complete themes and 7 layouts, with their own sounds and animations |
| **Interface language** | Brazilian Portuguese |
| **Friendo Voice** | Optional and [invite-only](#-friendo-voice-invite-only) |
| **Privacy** | Local library, no telemetry and no required accounts; automatic metadata search is on by default through a shared proxy |

---

## ✦ Features

### 🎮 Automatic multi-store discovery

Friendo finds your games on its own, wherever they are:

| Stores | Other sources |
|---|---|
| Steam · Epic Games · Xbox / PC Game Pass | Local games (`C:\Games` and the folders you add in **Ajustes › Bibliotecas** (Settings › Libraries)) |
| GOG · EA App · Ubisoft Connect | Windows apps such as Discord, Spotify, browsers and OBS (kept apart in the **Apps** tab) |
| Battle.net · Riot Games · itch.io | Playnite library import (JSON) |

**Emulators detected automatically**, along with their ROM folders:
RetroArch · PCSX2 · RPCS3 · Dolphin · DuckStation · PPSSPP · Cemu · Azahar/Citra · Ryujinx · Eden · Xenia · Flycast · melonDS · Vita3K · shadPS4 · xemu · MAME

The launcher only opens emulators you have already installed. It doesn't distribute emulators, ROMs or BIOS files.

### 🕹️ 100% controller, HDR interface

- **Unified spatial focus**: move through any screen with just the D-pad.
- **Automatic glyphs** for Xbox, PlayStation and Nintendo, based on the connected controller.
- **Optional A/B swap**, Nintendo style.
- **Controller battery** in the top bar and in the HUD on every theme (with native Bluetooth reading on Windows), plus a warning when a wireless controller runs low, even on top of the game.
- **Button and Guide shortcut remapping** in **Ajustes › Controle** (Settings › Controller), with automatic conflict swapping, updated glyphs and a 10-second check when you change Confirm/Back.
- **TV safe area** adjustable from 0 to 10%.
- **Unified HDR on all 9 themes**, including the light Cristal: 16-bit cICP PNGs (BT.2020/PQ), Display-P3 and luminance control through CSS, with automatic fallback to SDR.
- **Controller from the first second**: native XInput and immediate focus in WebView2, with no mouse click needed first.

### 📚 Library organization

- **Favorites**, a **Jogar depois** (play later) queue and a **Zerados** (finished) status.
- **Personal rating** from 1 to 5 stars.
- **Automatic collections** by store, genre, progress, rating, favorites and **play mode** (couch co-op, split screen, local or online versus, Remote Play Together, single player), number of people and full controller support.
- **No sofá** (on the couch): a ready-made list of PC and emulator games to play together on the same TV. Modes come from the Steam store, IGDB, `gamelist.xml` (Skraper) and manual adjustment in **Opções do jogo** (game options).
- **Launch options** per game.
- **Instant search** that tolerates typos (`Y` button).
- **Storage**: install size of each game and free space per drive.
- **Metadata and artwork**: SteamGridDB/IGDB integration with a shared proxy when enabled, priority for personal keys and an online gallery in **Editar mídia** (edit media) for cover, background, logo, banner and icon.
- **Game page**: IGDB rating, official trailer when available and automatic metadata.

### ⬇️ Built-in downloads

- **Your own sources**: add your download lists by address, in JSON and in the same format that [Hydra](https://github.com/hydralauncher/hydra) reads. The launcher doesn't include or recommend any source: having the right to download what a source offers is the responsibility of whoever adds it.
- **On the game page and in the library**: the **Baixar** (download) button appears when one of your sources has that game. You can also open the queue from the **Downloads** shortcut in **Biblioteca** (library) or in **Menu rápido › Downloads** (quick menu).
- **Its own queue**: torrents (magnet and `.torrent`) and direct links, with progress, pause, resume after closing the launcher, folder choice, up to 3 at a time, speed limit and file selection inside a torrent. Links that are web pages open in the browser.
- **Extraction your way**: `.zip`, `.7z` and `.rar` with 7-Zip 25.01 or newer installed on the PC (the archive stays whole) or with [HatchZip](https://github.com/xevrion/hatchzip) (it deletes the archive as it extracts and only needs space for the game). The launcher explains the pros and cons of each one when you choose.
- **Descobrir** (discover): public lists and search from the Steam store, with price, description and images. The download button only appears for what exists in your sources.
- **From download to library**: once a download finishes, you can add it to the library, pick an installed executable or shortcut (`.exe`/`.lnk`), open the folder or press **Jogar agora** (play now) right from the Downloads screen. No downloaded file runs without your confirmation.

### 💾 Save backup

- **Per game**: in **Opções do jogo › Backup dos saves** (game options › save backup), the launcher suggests where the game keeps its saves (ignoring cache files and folders by default), shows a preview before you confirm and accepts custom exclusions per game. It backs up on its own when the game closes, only if something changed, and keeps the last 5.
- **Google Drive in 1 click** (optional): connect in **Ajustes › Contas** (Settings › Accounts) by choosing **Entrar com o Google** (sign in with Google), or use your own key in the advanced mode. The launcher uses the `drive.file` permission, which only gives access to files it created itself.
- **Safe restore**: if the saves on this PC are newer than the backup, the launcher warns you and asks again. Your current saves are always kept before the swap, and items you excluded by hand are preserved.

### ⏸️ Standby, HUD and session recap

- **Standby**: when a game opens, the launcher pauses animations and music, then resumes at the exact second where it stopped.
- **Modo Gamer** (gamer mode, optional): lists the managed programs with their memory use before pausing them, lets you uncheck any app, protects essential system and Friendo Voice processes, asks for confirmation and restores everything when you turn it off or close the game.
- **HUD over the game** with the `Guide` button or `Alt+Shift+G`: clock, game and system volume, achievements, screenshots, recording and instant replay (NVIDIA App, AMD Adrenalin and Xbox Game Bar), plus optional pause for offline games. It shows over games in borderless windows, not in exclusive full screen.
- **Session recap**: one screen with what happened, as soon as you close the game.
- **Minhas sessões** (my sessions): local history with filters by period, playtime and access to the captures still available in the gallery. Open it from **Perfil** (profile), **Atividade** (activity) or **Opções do jogo › Histórico de sessões** (game options › session history). It needs no account and doesn't mix in Friendo Voice data.
- **Native HDR captures** through D3D11/DXGI, with an instant notification and background saving (HDR10 AVIF, or PNG as the SDR fallback).
- **Boot and tray**: loading screen from the first frame, startup that doesn't wait for social sync, and music paused when the window is hidden in the tray, when available.

### 🏆 Achievements, media and social

All optional and local-first:

| Area | What you get |
|---|---|
| **Achievements** | Steam + RetroAchievements in one place (`rcheevos` hash, hardcore mode) |
| **Music** | Local player with synced lyrics and control through Windows SMTC; 9 original menu tracks and 122 sound effects across the themes |
| **Game music** | Music for the selected game: your own file or automatic search (see [Optional programs](#-optional-programs)) |
| **Gallery** | Screenshots and videos with thumbnails, HDR files included |
| **News** | RSS reader for gaming feeds |
| **Netplay** | Emulator rooms over Tailscale, with an invite code |
| **Full backup** | Library, settings, themes and artwork in one `.zip`, with restore |
| **Discord** | Rich Presence with the current game |
| **Friendo Voice** | Friends, chat and voice rooms, [invite-only](#-friendo-voice-invite-only) |

### 🎧 Friendo Voice: invite-only

> [!IMPORTANT]
> Only invited people can test Friendo Voice. **Without an invite, you can't try this feature inside Friendo Launcher.** The Friendo Voice screens do show up in the launcher, but they ask for an account.

| Needs a Friendo Voice invite | Works without Friendo Voice |
|---|---|
| Friends list, chat, servers and voice rooms | Library, stores, emulators, themes, HDR and controller |
| Streaming your game and watching friends stream | HUD over the game, screenshots, recording and Modo Gamer |
| Sending a netplay invite through the chat | Netplay by copying the room code and sending it any way you like |
| Trophies and playtime from accounts linked in Friendo Voice, such as Xbox and Nintendo | Steam and RetroAchievements achievements, and this PC's session history |

If you do have an invite, the account is still optional: it only connects when you choose to sign in or import the session from the installed app.

### 🧩 Optional programs

The launcher runs without them. Each one unlocks something extra:

| Program | What it is for |
|---|---|
| [FFmpeg](https://ffmpeg.org) | Video thumbnails in the gallery, HDR10 AVIF captures and music for the selected game |
| [yt-dlp](https://github.com/yt-dlp/yt-dlp) | Finding music for the selected game, together with FFmpeg |
| [7-Zip](https://www.7-zip.org) 25.01 or newer | Extracting downloads without deleting the original archive |
| [Tailscale](https://tailscale.com) | Netplay between two PCs |

### 🧭 First-run setup

Five steps and you're on the couch:

1. **Profile and full screen**
2. **Theme**, chosen with a live preview
3. **Controller test** and button icons
4. **Scan** of libraries and ROMs
5. **Optional accounts**

---

## ✦ Themes and layouts

Nine complete themes built on seven layouts. Each theme changes the **layout, cover shape, typography, original sound pack, background and animation**. In **Ajustes › Aparência** (Settings › Appearance) you can also change the color and use one theme's layout with another theme's look.

| Theme | Style | Highlights |
|---|---|---|
| **Cristal** | Light, glass | Grid + Dock, square covers |
| **Palco** | Dark crimson and cream | Portrait covers, full-screen game art, silk WebGL shader |
| **Onda** | Cross bar (XMB) | 18 palettes, animated WebGL shader |
| **Bolhas** | Paged bubbles | `LB`/`RB` navigation, animated WebGL shader |
| **Capas** | Handheld-style carousel | Large portrait covers + dock, full-screen art |
| **Fliperama** | Retro CRT arcade | Square corners, chiptune sound pack |
| **Órbita** | Xbox Series-style console home | Star map wallpaper + rotating artwork |
| **Lúmen** | PS5-style console home | Top game rail, full-screen highlight, welcome panel |
| **Nuke** | Dark, reactor | Real-time 3D explosion behind the game row, 4 colors |

In **Nuke**, the "Automático" (automatic) background uses less power, the "Desempenho" (performance) mode shows a still image, and everything shuts off when a game opens.

<details>
<summary><b>Import <code>.zip</code> themes</b></summary>

<br />

Besides the nine built-in themes, Friendo imports `.zip` themes compatible with the `COLOR.txt` format. Use **Ajustes › Aparência › Importar tema (.zip)** (Settings › Appearance › Import theme): the imported theme joins the color list.

</details>

---

## ✦ Screenshots

| **Lúmen** theme (console home) | **Órbita** theme (star map + bottom strip) |
|---|---|
| ![Lúmen theme](./docs/screenshots/lumen.png) | ![Órbita theme](./docs/screenshots/orbita.png) |

<p align="center">
  <img src="./docs/screenshots/nuke.png" alt="Nuke theme: real-time 3D explosion behind the game row" width="78%" />
</p>

<p align="center">
  <img src="./docs/screenshots/onboarding.png" alt="First-run setup" width="78%" />
  <br />
  <sub>First-run setup in 5 steps, made for controller and TV.</sub>
</p>

---

## ✦ Installation

### Get the installer

Download the latest version from the **[Releases](https://github.com/creachec/friendo-launcher/releases/latest)** page:

| File | What it is for |
|---|---|
| `Friendo-Launcher_1.2.0_x64-setup.exe` | Installer for Windows 10/11 (x64) |
| `Friendo-Launcher_1.2.0_x64-setup.zip` | The same installer, zipped |
| `SHA256SUMS.txt` | SHA-256 hashes to check the files |
| `latest.json` + `Friendo-Launcher_1.2.0_x64-setup.exe.sig` | Signed metadata for automatic updates |

### Automatic updates

Friendo uses the **Tauri v2 Updater** connected to GitHub Releases:

- It checks for a new version at startup and tells you on screen.
- In **Ajustes › Sistema** (Settings › System), it downloads the update, **validates the signature** and installs it.

---

## ✦ Verification and security

Every release goes through two layers of cryptographic verification.

**1. GitHub provenance attestation** (Sigstore / Artifact Attestations)

It proves that the installer was built by this repository's CI from the public code. To check it, with the [GitHub CLI](https://cli.github.com):

```powershell
gh attestation verify Friendo-Launcher_1.2.0_x64-setup.exe -R creachec/friendo-launcher
```

**2. Updater signature**

Every update package is signed. The launcher refuses any update whose signature doesn't match.

**Manual hash check**

```powershell
Get-FileHash .\Friendo-Launcher_1.2.0_x64-setup.exe -Algorithm SHA256
```

Compare the result with the matching line in `SHA256SUMS.txt`.

<details>
<summary><b>Why might Windows SmartScreen show a warning?</b></summary>

<br />

SmartScreen trusts installers signed with an **Authenticode certificate**, issued by an external, paid certificate authority. The GitHub attestation and the updater signature are cryptographic and verifiable, but they are **not Authenticode**, so Windows may still show "Windows protected your PC".

That doesn't mean the file was changed. Check the attestation or the hash above and, if everything matches, click **More info › Run anyway**.

</details>

---

## ✦ Privacy

| | |
|---|---|
| **Data** | Library and settings stored locally, in SQLite (WAL mode) |
| **Optional keys** | Kept in a vault encrypted by Windows DPAPI |
| **Telemetry** | None |
| **Required accounts** | None |

External integrations (achievements, Discord and Friendo Voice) depend on your settings. The shared proxy is on by default. With automatic search after a scan enabled (also the default), the artwork and metadata search sends the game title, the Steam identifier and the platform to the proxy or the providers, with no further action from you. When artwork or a description is missing, the launcher also looks at public sources such as the Steam store and Wikipedia. The Descobrir (discover) screen queries the public Steam store, without your account. Song lyrics come from LRCLIB, using the track's title and artist. If yt-dlp and FFmpeg are installed, music for the selected game is searched on YouTube by title; to turn it off, use **Ajustes › Som › Baixar músicas automaticamente** (Settings › Sound › Download music automatically). Save backups stay in the launcher's data folder on this PC and, if you connect Google Drive, go only to your own Drive, with the PC's name; the connection is encrypted with DPAPI. Download sources stay on this PC only, and the launcher talks directly to their address and to the files' address; in a torrent, your IP address is visible to everyone taking part in it, as in any torrent program. Personal keys take priority; to turn the proxy off, use Ajustes (Settings). See the [proxy documentation](./workers/metadata-proxy/README.md) (in Portuguese).

---

## ✦ Development

### Requirements

- Windows 10 or 11
- [Node.js 22](https://nodejs.org) and [pnpm](https://pnpm.io)
- [Rust toolchain](https://rustup.rs)
- [WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/) (already included in Windows 11)

### Commands

```powershell
pnpm install        # installs the dependencies
pnpm dev            # frontend only, in the browser (Vite)
pnpm tauri dev      # full app in development mode
pnpm tauri build    # builds the production installer
.\scripts\verify.ps1  # project checks
```

### Pull request flow

Changes go through a branch + pull request to `main`, passing the **Windows CI** (`scripts/verify.ps1`) and the **CodeRabbit** review (`.coderabbit.yaml` + `.coderabbit/`). The full process is documented in **[AGENTS.md](./AGENTS.md)** (in Portuguese).

---

## ✦ Credits

Created by **Binho** ([@creachec](https://github.com/creachec)).

Friendo Launcher takes inspiration from XOrA, iiSU, the PlayStation and Xbox dashboards and Playnite, **without redistributing any proprietary asset**. The Sora, Newsreader and Antonio fonts follow the SIL OFL 1.1, and the sounds, wallpapers and icon are original.

The full list of inspirations, fonts, libraries and services is in **[CREDITS.md](./CREDITS.md)** (in Portuguese).

---

<div align="center">

Distributed under the [MIT License](./LICENSE).

<sub>Friendo Launcher is not affiliated with Valve, Microsoft, Sony, Nintendo, Epic Games or any other store or manufacturer mentioned. Trademarks belong to their owners.</sub>

</div>

---

<a id="portugues"></a>

<div align="center">

# Friendo Launcher em português

**Sua biblioteca inteira, do sofá. Um launcher console-grade para Windows, feito para TV e controle.**

Todas as suas lojas, emuladores, conquistas e mídias em uma interface HDR rápida, bonita e local-first.

[English](#english) · **Português**

[Recursos](#-recursos) ·
[Friendo Voice](#-friendo-voice-só-para-convidados) ·
[Temas](#-temas-e-layouts) ·
[Visual](#-visual) ·
[Instalação](#-instalação) ·
[Verificação](#-verificação-e-segurança) ·
[Privacidade](#-privacidade) ·
[Desenvolvimento](#-desenvolvimento) ·
[Créditos](#-créditos)

</div>

> [!IMPORTANT]
> **O Friendo Voice é só para convidados.** Somente pessoas convidadas podem testar, então as funções dele (amigos, chat, salas de voz e transmissão) não podem ser testadas dentro do Friendo Launcher sem um convite. O resto do launcher funciona sem ele. [Veja o que muda](#-friendo-voice-só-para-convidados).

---

## ✦ Em resumo

| | |
|---|---|
| **O que é** | Launcher de jogos e hub de mídia em tela cheia para Windows 10/11 |
| **Feito para** | TV e controle, com suporte total a teclado e mouse |
| **Tecnologia** | Tauri v2 (Rust + WebView2) · Preact · HDR unificado (CSS/cICP/Display P3) · SQLite WAL |
| **Lojas e emuladores** | 9 lojas e 17 emuladores com descoberta automática |
| **Visual** | 9 temas completos e 7 layouts, com sons e animações próprios |
| **Idioma da interface** | Português do Brasil |
| **Friendo Voice** | Opcional e [só para convidados](#-friendo-voice-só-para-convidados) |
| **Privacidade** | Biblioteca local, sem telemetria e sem contas obrigatórias; busca automática de metadados ativa por padrão via proxy compartilhado |

---

## ✦ Recursos

### 🎮 Descoberta automática multi-loja

O Friendo encontra seus jogos sozinho, onde quer que estejam:

| Lojas | Outras fontes |
|---|---|
| Steam · Epic Games · Xbox / PC Game Pass | Jogos locais (`C:\Games` e as pastas que você adicionar em **Ajustes › Bibliotecas**) |
| GOG · EA App · Ubisoft Connect | Apps do Windows, como Discord, Spotify, navegadores e OBS (separados na aba **Apps**) |
| Battle.net · Riot Games · itch.io | Importação da biblioteca do Playnite (JSON) |

**Emuladores detectados automaticamente**, junto com as pastas de ROMs:
RetroArch · PCSX2 · RPCS3 · Dolphin · DuckStation · PPSSPP · Cemu · Azahar/Citra · Ryujinx · Eden · Xenia · Flycast · melonDS · Vita3K · shadPS4 · xemu · MAME

O launcher só abre os emuladores que você já instalou. Ele não distribui emuladores, ROMs nem BIOS.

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
- **Extração à sua escolha**: `.zip`, `.7z` e `.rar` pelo 7-Zip 25.01 ou mais novo instalado no PC (o arquivo continua inteiro) ou pelo [HatchZip](https://github.com/xevrion/hatchzip) (vai apagando o arquivo enquanto extrai e só precisa de espaço para o jogo). O launcher explica a vantagem e a desvantagem de cada um na hora.
- **Descobrir**: listas públicas e busca da loja Steam, com preço, descrição e imagens. O botão de baixar só aparece para o que existir nas suas fontes.
- **Do download à biblioteca**: após concluir o download, permite adicionar à biblioteca, escolher um executável ou atalho instalado (`.exe`/`.lnk`), abrir a pasta ou clicar em **Jogar agora** direto da tela de Downloads. Nenhum arquivo baixado é executado sem a sua confirmação.

### 💾 Backup dos saves

- **Por jogo**: em **Opções do jogo › Backup dos saves**, o launcher sugere onde o jogo guarda os saves (ignorando pastas e arquivos de cache por padrão), mostra prévia antes de confirmar e aceita exclusões personalizadas por jogo. Guarda sozinho quando o jogo fecha, só se algo mudou, e mantém os 5 últimos.
- **Google Drive em 1 clique** (opcional): conecte em **Ajustes › Contas** clicando em **Entrar com o Google** (ou use uma chave própria no modo avançado). O launcher usa a permissão `drive.file`, que só dá acesso aos arquivos que ele mesmo criou.
- **Restaurar com segurança**: se os saves deste PC forem mais novos que o backup, o launcher avisa e pergunta de novo. Os saves atuais sempre são guardados antes da troca e itens excluídos manualmente são preservados.

### ⏸️ Standby, HUD e Resumo da Sessão

- **Standby**: ao abrir um jogo, o launcher pausa animações e música e retoma no segundo exato em que parou.
- **Modo Gamer** (opcional): lista os programas gerenciados com uso de memória antes de pausar, permite desmarcar qualquer app, protege processos essenciais do sistema e do Friendo Voice, pede confirmação e restaura tudo ao desligar ou fechar o jogo.
- **HUD sobre o jogo** pelo botão `Guide` ou `Alt+Shift+G`: relógio, volume do jogo e do sistema, conquistas, capturas, gravação e repetição instantânea (NVIDIA App, AMD Adrenalin e Xbox Game Bar), além de pausa opcional para jogos offline. Aparece em jogos em janela sem bordas, não em tela cheia exclusiva.
- **Resumo da Sessão**: uma tela com o que rolou, assim que você fecha o jogo.
- **Minhas sessões**: histórico local com filtro por período, duração e acesso às capturas ainda disponíveis na Galeria. Abra em **Perfil › Minhas sessões neste PC**, em **Atividade › Minhas sessões neste PC** ou em **Opções do jogo › Histórico de sessões**. Não exige conta nem mistura dados do Friendo Voice.
- **Capturas HDR nativas** via D3D11/DXGI, com notificação imediata e gravação em segundo plano (AVIF HDR10 ou PNG como fallback SDR).
- **Boot e bandeja**: tela de loading desde o primeiro quadro, inicialização independente da sincronização social e música pausada ao ocultar a janela na bandeja, quando disponível.

### 🏆 Conquistas, mídia e social

Tudo opcional e local-first:

| Área | O que tem |
|---|---|
| **Conquistas** | Steam + RetroAchievements unificados (hash `rcheevos`, modo hardcore) |
| **Música** | Player local com letras sincronizadas e controle pelo SMTC do Windows; 9 trilhas originais de menu e 122 efeitos sonoros no conjunto dos temas |
| **Prévias** | Música do jogo selecionado: um arquivo seu ou a busca automática (veja [Programas opcionais](#-programas-opcionais)) |
| **Galeria** | Capturas e vídeos com miniaturas, inclusive de arquivos HDR |
| **Notícias** | Leitor de feeds RSS de games |
| **Netplay** | Salas para emuladores via Tailscale, com convite por código |
| **Backup** | Biblioteca, ajustes, temas e artes em um `.zip`, com restauração |
| **Discord** | Rich Presence com o jogo atual |
| **Friendo Voice** | Amigos, chat e salas de voz, [só para convidados](#-friendo-voice-só-para-convidados) |

### 🎧 Friendo Voice: só para convidados

> [!IMPORTANT]
> Somente pessoas convidadas podem testar o Friendo Voice. **Sem convite, não é possível testar essa função dentro do Friendo Launcher.** As telas do Friendo Voice aparecem no launcher, mas pedem uma conta.

| Precisa de convite para o Friendo Voice | Funciona sem o Friendo Voice |
|---|---|
| Lista de amigos, chat, servidores e salas de voz | Biblioteca, lojas, emuladores, temas, HDR e controle |
| Transmitir o seu jogo e assistir à transmissão de amigos | HUD sobre o jogo, capturas, gravação e Modo Gamer |
| Enviar o convite de netplay pelo chat | Netplay copiando o código da sala e mandando por onde quiser |
| Troféus e tempo de jogo das contas vinculadas no Friendo Voice, como Xbox e Nintendo | Conquistas da Steam e do RetroAchievements e o histórico de sessões deste PC |

Para quem tem convite, a conta continua opcional: ela só se conecta quando você escolhe entrar ou importar a sessão do app já instalado.

### 🧩 Programas opcionais

O launcher funciona sem eles. Cada um libera uma parte a mais:

| Programa | Para que serve |
|---|---|
| [FFmpeg](https://ffmpeg.org) | Miniaturas de vídeo na Galeria, capturas em AVIF HDR10 e música do jogo selecionado |
| [yt-dlp](https://github.com/yt-dlp/yt-dlp) | Busca da música do jogo selecionado, junto com o FFmpeg |
| [7-Zip](https://www.7-zip.org) 25.01 ou mais novo | Extrair downloads sem apagar o arquivo original |
| [Tailscale](https://tailscale.com) | Netplay entre dois PCs |

### 🧭 Assistente de configuração inicial

Cinco passos e você está no sofá:

1. **Perfil e tela cheia**
2. **Tema**, escolhido com prévia ao vivo
3. **Teste de controle** e ícones dos botões
4. **Varredura** de bibliotecas e ROMs
5. **Contas opcionais**

---

## ✦ Temas e layouts

Nove temas completos, apoiados em sete layouts. Cada tema muda **layout, proporção de capa, tipografia, pacote de sons originais, fundo e animação**. Em **Ajustes › Aparência** você também troca a cor e usa o layout de um tema com o visual de outro.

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
| **Nuke** | Escuro, reator | Explosão 3D em tempo real atrás da fila de jogos, 4 cores |

No **Nuke**, o fundo "Automático" gasta menos, o modo "Desempenho" usa uma imagem parada, e tudo é desligado quando um jogo abre.

<details>
<summary><b>Importar temas <code>.zip</code></b></summary>

<br />

Além dos nove temas nativos, o Friendo importa temas em `.zip` compatíveis com o formato `COLOR.txt`. Use **Ajustes › Aparência › Importar tema (.zip)**: o tema importado entra na lista de cores.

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

- Verifica se há versão nova ao iniciar e avisa na tela.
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

Integrações externas (conquistas, Discord e Friendo Voice) dependem de suas configurações. O proxy compartilhado vem ativado por padrão. Com a busca automática após o scan ativa (também padrão), a busca de artes e metadados envia o título do jogo, o identificador Steam e a plataforma ao proxy ou aos provedores, sem ação adicional do usuário. Quando falta arte ou descrição, o launcher também consulta fontes públicas, como a loja da Steam e a Wikipedia. A tela Descobrir consulta a loja pública da Steam, sem a sua conta. As letras de música vêm do LRCLIB, com o título e o artista da faixa. Se o yt-dlp e o FFmpeg estiverem instalados, a música do jogo selecionado é procurada no YouTube pelo título; para desligar, use **Ajustes › Som › Baixar músicas automaticamente**. Os backups de saves ficam na pasta de dados do launcher neste PC e, se você ligar o Google Drive, vão só para o seu Drive, com o nome do PC; a ligação fica cifrada com o DPAPI. Fontes de download ficam só neste PC, e o launcher fala direto com o endereço delas e dos arquivos; num torrent, o seu endereço IP fica visível para quem participa dele, como em qualquer programa de torrent. Chaves pessoais têm prioridade; para desativar o proxy, use Ajustes. Consulte a [documentação do proxy](./workers/metadata-proxy/README.md).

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

Mudanças entram via branch + Pull Request para `main`, passando pelo **CI no Windows** (`scripts/verify.ps1`) e pela revisão do **CodeRabbit** (`.coderabbit.yaml` + `.coderabbit/`). O processo completo está documentado em **[AGENTS.md](./AGENTS.md)**.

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
