<a id="english"></a>

<div align="center">

<img src="./src-tauri/icons/128x128.png" alt="Friendo Launcher" width="112" height="112" />

# Friendo Launcher

**Your whole library, at the desk or from the couch. A console-grade launcher for Windows, built for gaming PCs, TVs, controllers, and keyboard + mouse.**

All your stores, emulators, PC recomps, achievements, save backups and media in one fast, local-first HDR interface.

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
> **Friendo Voice is in testing and invite-only.** Only invited testers can sign in (invites are handled via [@binhoc on X](https://x.com/binhoc)), so its social features (friends, chat, voice rooms and streaming) can't be tried inside Friendo Launcher without an invite. Everything else in the launcher works offline and without an account. [See what changes](#-friendo-voice-invite-only).

---

## ✦ At a glance

| | |
|---|---|
| **What it is** | A full-screen game launcher, catalog explorer and media hub for Windows 10/11 |
| **Made for** | Gaming PCs — from the couch with a controller or up close with keyboard and mouse (**Desk** theme) |
| **Technology** | Tauri v2 (Rust + WebView2) · Preact · unified HDR (CSS/cICP/Display P3) · SQLite WAL |
| **Stores and emulators** | 9 stores, 17 emulators and 32 open-source PC recomps, with automatic discovery |
| **Look** | 10 complete themes and 8 layouts, with their own original sounds, palettes and animations |
| **Interface languages** | English and Brazilian Portuguese (auto-detects Windows locale; switch live in **Settings › System** or during first-run setup) |
| **Friendo Voice** | Optional and [invite-only](#-friendo-voice-invite-only) |
| **Privacy** | Local library, no telemetry and no required accounts; automatic metadata search is on by default through a shared proxy |

---

## ✦ Features

### 🎮 Automatic multi-store discovery

Friendo finds your games on its own, wherever they are:

| Stores | Other sources |
|---|---|
| Steam · Epic Games · Xbox / PC Game Pass | Local games (`C:\Games` and the folders you add in **Settings › Libraries**) |
| GOG · EA App · Ubisoft Connect | Windows apps such as Discord, Spotify, browsers and OBS (kept apart in the **Apps** tab) |
| Battle.net · Riot Games · itch.io | Playnite library import (JSON) |

**Emulators detected automatically**, along with their ROM folders:
RetroArch · PCSX2 · RPCS3 · Dolphin · DuckStation · PPSSPP · Cemu · Azahar/Citra · Ryujinx · Eden · Xenia · Flycast · melonDS · Vita3K · shadPS4 · xemu · MAME

The launcher only opens emulators you have already installed. It doesn't distribute emulators, ROMs or BIOS files.

### 🕹️ 100% controller + full keyboard & mouse (**Desk** theme)

- **Unified spatial focus**: move through any screen with just the D-pad, or switch seamlessly to keyboard and mouse with the **Desk (Mesa)** theme (`Ctrl+K` command palette, `Ctrl+F` search, double-click to launch, right-click context menus, cover size slider and keyboard shortcuts).
- **Automatic glyphs** for Xbox, PlayStation and Nintendo, based on the connected controller.
- **Optional A/B swap**, Nintendo style.
- **Controller battery** in the top bar and in the HUD on every theme (with native Bluetooth reading on Windows), plus a warning when a wireless controller runs low, even on top of the game.
- **Button and Guide shortcut remapping** in **Settings › Controller**, with automatic conflict swapping, updated glyphs and a 10-second check when you change Confirm/Back.
- **TV safe area** adjustable from 0 to 10%.
- **Unified HDR on all 10 themes**, including the light Crystal: 16-bit cICP PNGs (BT.2020/PQ), Display-P3 and luminance control through CSS, with automatic fallback to SDR.
- **Built for gaming PCs**: runs WebGL backgrounds and animations at full quality without arbitrary weak-PC caps, while preserving GPU fallback safety and full reduced-motion accessibility.
- **Controller from the first second**: native XInput and immediate focus in WebView2, with no mouse click needed first.

### 📚 Library organization & Game page

- **Silent gameplay previews**: Home and the **Game page** smoothly fade from the game's artwork into a muted gameplay clip with localized contrast scrims, instant focus switching (never showing stale video), automatic offscreen pause, reduced-motion respect, and zero video bleeding behind system menus.
- **Before you play**: a discreet strip on the Game page surfaces real local data before you launch — save backup count and date, remaining achievements, install size, emulator, launch options and HUD pause — while keeping **Play** front and center.
- **State restoration**: your search query, active filters, scroll position and focused game return cleanly when you come back from a game page or submenu.
- **Favorites**, a **Play later** queue, a **Completed** status and a **personal 1–5 star rating**.
- **Automatic collections** by store, genre, progress, rating, favorites and **play mode** (couch co-op, split screen, local or online versus, Remote Play Together, single player), number of people and full controller support.
- **Couch**: a ready-made list of PC and emulator games to play together on the same TV. Modes come from the Steam store, IGDB, `gamelist.xml` (Skraper) and manual adjustment in **Game options**.
- **Launch options** per game, **typo-tolerant instant search** (`Y` button or `Ctrl+K`) and **storage** overview per drive.
- **Metadata and artwork**: SteamGridDB/IGDB integration with a shared proxy when enabled, priority for personal keys and an online gallery in **Edit media** for cover, background, logo, banner and icon.

### 🧭 Get games: catalog, Steam library & PC recomps

Available directly from every theme's main navigation:

- **Offline catalog with 99,510 PC games and 32,551 console entries**: explore PC games and console classics (built from Steam public data, Wikidata CC0 and libretro CC BY-SA 4.0) with fast faceted filters by genre, tag, year range, developer, publisher, features, **Couch 2 / 3 / 4+ players**, plus a **Surprise me** picker.
- **Your Steam library**: view owned Steam games and trigger installation through the official Steam client (`steam://install`) — Steam handles the download and progress appears right inside the launcher.
- **PC Recomps & mods**: browse and install **32 open-source PC recompilation and decompilation projects** directly from their official GitHub Releases (with origin verification and SHA-256 checks when provided), manage optional **Thunderstore** mods, and point each project to your own legal ROM/disc files. Friendo never distributes ROMs, ISOs or copyrighted game assets.
- **Built-in download queue**: supports user-supplied JSON lists (the same format Hydra reads; add yours in *Settings → Download sources*), torrents (magnet and `.torrent`) and direct links with pause, resume after restart, folder choice, up to 3 concurrent transfers, speed limit, file selection inside a torrent, and extraction via **7-Zip 25.01+** or **[HatchZip](https://github.com/xevrion/hatchzip)** (in-place extraction). The launcher never ships or recommends download sources, and no downloaded file runs without your confirmation.

### 💾 Save backups

- **Stacked backup cards**: in **Game options › Save backups** (or directly from the **Before you play** strip), backups appear as controller-navigable stacked cards with readable dates and a **Latest** badge.
- **Per-game smart detection**: suggests where the game keeps its saves (ignoring cache files and folders by default), shows a preview before you confirm, accepts custom exclusions per game, backs up automatically when the game closes if anything changed, and keeps the last 5.
- **Google Drive in 1 click** (optional): connect in **Settings › Accounts** by choosing **Sign in with Google**, or use your own key in the advanced mode. Uses the narrow `drive.file` scope, accessing only files it created itself.
- **Safe restore**: asks for confirmation before restoring, warns again if this PC's saves are newer than the backup, always saves a safety copy of current files before swapping, and preserves manually excluded items.

### ⏸️ Standby, HUD and session recap

- **Standby**: when a game opens, the launcher pauses animations and music, then resumes at the exact second where it stopped.
- **Gamer Mode** (optional): lists managed background apps with RAM usage before pausing them, lets you uncheck any app, protects essential Windows and Friendo Voice processes, asks for confirmation and restores everything on exit.
- **HUD over the game** with the `Guide` button or `Alt+Shift+G`: clock, game and system volume, achievements, screenshots, recording and instant replay (NVIDIA App, AMD Adrenalin and Xbox Game Bar), plus optional pause for offline games. Keeps full 10-foot scale even when using the **Desk** theme. Shows over borderless windowed games, not exclusive full screen.
- **Session recap & My sessions**: instant post-game summary plus a local session history with period filters, playtime and gallery captures — no account required.
- **Native HDR captures** through D3D11/DXGI (HDR10 AVIF or SDR PNG fallback).

### 🏆 Achievements, media and social

All optional and local-first:

| Area | What you get |
|---|---|
| **Achievements** | Steam + RetroAchievements in one place (`rcheevos` hash, hardcore mode) |
| **Music** | Local player with synced lyrics (LRCLIB) and Windows SMTC control; original menu tracks and sound effects across all 10 themes |
| **Game music** | Music for the selected game: your own file or automatic search (see [Optional programs](#-optional-programs)) |
| **Gallery** | Screenshots and videos with thumbnails, HDR files included |
| **News** | RSS reader for gaming feeds |
| **Netplay** | Emulator rooms over Tailscale, with an invite code |
| **Full backup** | Library, settings, themes and artwork in one `.zip`, with restore |
| **Discord** | Rich Presence with the current game |
| **Friendo Voice** | Friends, chat and voice rooms, [invite-only](#-friendo-voice-invite-only) |

### 🎧 Friendo Voice: invite-only

> [!IMPORTANT]
> Friendo Voice is in testing and **invite-only** ([@binhoc on X](https://x.com/binhoc)). **Without an invite, you can't sign in to this area inside Friendo Launcher.** The Friendo Voice screens remain visible in the launcher with an invite notice, and everything else works normally without it.

| Needs a Friendo Voice invite | Works without Friendo Voice |
|---|---|
| Friends list, chat, servers and voice rooms | Library, stores, emulators, Get games catalog, Steam install, Recomps, themes, HDR and controller |
| Streaming your game and watching friends stream | HUD over the game, screenshots, recording, Save backups and Gamer Mode |
| Sending a netplay invite through the chat | Netplay by copying the room code and sending it any way you like |
| Trophies and playtime from accounts linked in Friendo Voice, such as Xbox and Nintendo | Steam and RetroAchievements achievements, and this PC's session history |

### 🧩 Optional programs

The launcher runs without them. Each one unlocks something extra:

| Program | What it is for |
|---|---|
| [FFmpeg](https://ffmpeg.org) | Video thumbnails in the gallery, HDR10 AVIF captures and music for the selected game |
| [yt-dlp](https://github.com/yt-dlp/yt-dlp) | Finding music for the selected game, together with FFmpeg |
| [7-Zip](https://www.7-zip.org) 25.01 or newer | Extracting downloads without deleting the original archive |
| [Tailscale](https://tailscale.com) | Netplay between two PCs |

### 🧭 First-run setup & interactive tour

A skippable intro animation leads into a 6-step setup, followed by an optional 5-stop interactive tour:

1. **Where you play** (Desk with keyboard & mouse vs. Couch with TV & controller) + language
2. **Theme**, chosen with a live preview
3. **You** (display name & avatar)
4. **Games** (automatic scan of stores, emulators and folders)
5. **Friendo Voice** (invite-only testing info)
6. **Optional accounts** (RetroAchievements, Google Drive, SteamGridDB/IGDB)

---

## ✦ Themes and layouts

Ten complete themes built on eight layouts. Each theme changes the **layout, cover shape, typography, original sound pack, background and animation**. In **Settings › Appearance** you can also switch color palettes and mix one theme's layout with another theme's look.

| Theme | Style | Highlights |
|---|---|---|
| **Desk (Mesa)** | Neutral dark (`#0A0B0E`), keyboard & mouse | Full grid/list library, sidebar filters, `Ctrl+K` palette, `Ctrl+F` search, 4 accent palettes (Crimson, Copper, Sage, Steel) |
| **Crystal** | Light, glass | Grid + Dock, square covers |
| **Stage** | Dark crimson and cream | Portrait covers, full-screen game art, silk WebGL shader |
| **Wave** | Cross bar (XMB) | 18 palettes, animated WebGL shader |
| **Bubbles** | Paged bubbles | `LB`/`RB` navigation, animated WebGL shader |
| **Covers** | Handheld-style carousel | Large portrait covers + dock, full-screen art |
| **Arcade** | Retro CRT arcade | Square corners, chiptune sound pack |
| **Orbit** | Xbox Series-style console home | Star map wallpaper + rotating artwork |
| **Lumen** | PS5-style console home | Top game rail, full-screen highlight + silent gameplay preview, welcome panel |
| **Nuke** | Dark, reactor | Real-time 3D explosion behind the game row, 4 colors (static still image when Reduced Motion is on; turns off while playing) |

<details>
<summary><b>Import <code>.zip</code> themes</b></summary>

<br />

Besides the ten built-in themes, Friendo imports `.zip` themes compatible with the `COLOR.txt` format. Use **Settings › Appearance › Import theme (.zip)**: the imported theme joins the color list.

</details>

---

## ✦ Screenshots

| **Desk (Mesa)** theme (keyboard & mouse) | **Get games** (99,510 PC games, Steam & Recomps) |
|---|---|
| ![Desk theme](./docs/screenshots/mesa.png) | ![Get games](./docs/screenshots/baixar-jogos.png) |

| **Game page** (gameplay preview + Before you play) | **First-run setup** (6 steps: Desk or Couch) |
|---|---|
| ![Game page](./docs/screenshots/ficha-jogo.png) | ![First-run setup](./docs/screenshots/onboarding.png) |

| **Lumen** theme (console home) | **Orbit** theme (star map + bottom strip) |
|---|---|
| ![Lumen theme](./docs/screenshots/lumen.png) | ![Orbit theme](./docs/screenshots/orbita.png) |

<p align="center">
  <img src="./docs/screenshots/nuke.png" alt="Nuke theme: real-time 3D explosion behind the game row" width="78%" />
</p>

---

## ✦ Installation

### Get the installer

Download the latest version from the **[Releases](https://github.com/creachec/friendo-launcher/releases/latest)** page:

| File | What it is for |
|---|---|
| `Friendo-Launcher_1.4.0_x64-setup.exe` | Installer for Windows 10/11 (x64) |
| `Friendo-Launcher_1.4.0_x64-setup.zip` | The same installer, zipped |
| `SHA256SUMS.txt` | SHA-256 hashes to check the files |
| `latest.json` + `Friendo-Launcher_1.4.0_x64-setup.exe.sig` | Signed metadata for automatic updates |

### Automatic updates

Friendo uses the **Tauri v2 Updater** connected to GitHub Releases:

- It checks for a new version at startup and tells you on screen.
- In **Settings › System**, it downloads the update, **validates the signature** and installs it.

---

## ✦ Verification and security

Every release goes through two layers of cryptographic verification.

**1. GitHub provenance attestation** (Sigstore / Artifact Attestations)

It proves that the installer was built by this repository's CI from the public code. To check it, with the [GitHub CLI](https://cli.github.com):

```powershell
gh attestation verify Friendo-Launcher_1.4.0_x64-setup.exe -R creachec/friendo-launcher
```

**2. Updater signature**

Every update package is signed. The launcher refuses any update whose signature doesn't match.

**Manual hash check**

```powershell
Get-FileHash .\Friendo-Launcher_1.4.0_x64-setup.exe -Algorithm SHA256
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

External integrations (achievements, Discord and Friendo Voice) depend on your settings. The shared metadata proxy is on by default; with automatic search after a scan enabled, artwork and metadata lookup sends the game title, Steam ID and platform to the proxy or providers. When artwork, clips or descriptions are missing, the launcher queries public endpoints such as the Steam Store, libretro thumbnails and Wikipedia without using your account. The **Get games** catalog runs locally from a bundled index (built with Steam public data, Wikidata CC0 and libretro CC BY-SA 4.0); **Recomps** fetches official packages from GitHub Releases and optional mods from Thunderstore only when you browse or install them. Song lyrics come from LRCLIB by title and artist. If yt-dlp and FFmpeg are installed, game preview music is searched on YouTube by title (disable under **Settings › Audio › Download game music automatically**). Save backups stay in the launcher's local data folder and, if you connect Google Drive, sync only to your own Drive under the restricted `drive.file` scope (encrypted with DPAPI). User-added download lists stay on this PC only; in torrents, your IP address is visible to peers as in any torrent client. Personal keys always take priority, and the shared proxy can be disabled in Settings. See the [proxy documentation](./workers/metadata-proxy/README.md) (in Portuguese).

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

Friendo Launcher takes inspiration from XOrA, iiSU, the PlayStation and Xbox dashboards and Playnite, **without redistributing any proprietary asset**. The Sora, Newsreader and Antonio fonts follow the SIL OFL 1.1; sounds, wallpapers, editorial art and icons are original; catalog metadata uses Steam public APIs, Wikidata (CC0 1.0), libretro (CC BY-SA 4.0), Thunderstore and 32 open-source recompilation projects.

The full list of inspirations, fonts, libraries, recomps and services is in **[CREDITS.md](./CREDITS.md)** (in Portuguese).

---

<div align="center">

Distributed under the [MIT License](./LICENSE).

<sub>Friendo Launcher is not affiliated with Valve, Microsoft, Sony, Nintendo, Epic Games or any other store or manufacturer mentioned. Trademarks belong to their owners.</sub>

</div>

---

<a id="portugues"></a>

<div align="center">

# Friendo Launcher em português

**Sua biblioteca inteira, na mesa ou no sofá. Um launcher console-grade para Windows, feito para PC gamer, TV, controle e teclado + mouse.**

Todas as suas lojas, emuladores, recomps de PC, conquistas, backups de saves e mídias em uma interface HDR rápida e local-first.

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
> **O Friendo Voice está em testes e é só para convidados.** Somente pessoas convidadas podem entrar (convites via [@binhoc no X](https://x.com/binhoc)), então as funções sociais dele (amigos, chat, salas de voz e transmissão) não podem ser testadas dentro do Friendo Launcher sem convite. Todo o restante do launcher funciona offline e sem conta. [Veja o que muda](#-friendo-voice-só-para-convidados).

---

## ✦ Em resumo

| | |
|---|---|
| **O que é** | Launcher de jogos, explorador de catálogo e hub de mídia em tela cheia para Windows 10/11 |
| **Feito para** | PC gamer — do sofá com controle ou perto do monitor com teclado e mouse (tema **Mesa**) |
| **Tecnologia** | Tauri v2 (Rust + WebView2) · Preact · HDR unificado (CSS/cICP/Display P3) · SQLite WAL |
| **Lojas e emuladores** | 9 lojas, 17 emuladores e 32 recomps open source de PC com descoberta automática |
| **Visual** | 10 temas completos e 8 layouts, com sons originais, paletas e animações próprios |
| **Idiomas da interface** | Inglês e português do Brasil (detecta o idioma do Windows; troca na hora em **Ajustes › Sistema** ou na configuração inicial) |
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

### 🕹️ 100% controle + teclado e mouse completos (tema **Mesa**)

- **Foco espacial unificado**: navegue por qualquer tela só com o direcional, ou use teclado e mouse no tema **Mesa** (paleta `Ctrl+K`, busca `Ctrl+F`, clique duplo para jogar, menu no botão direito, ajuste de tamanho das capas e atalhos de teclado).
- **Glifos automáticos** de Xbox, PlayStation e Nintendo, conforme o controle conectado.
- **Troca de A/B** opcional, no estilo Nintendo.
- **Bateria do controle** na barra do topo e no HUD em todos os temas (com leitura Bluetooth nativa no Windows), com aviso quando um controle sem fio fica com bateria fraca (inclusive por cima do jogo).
- **Remapeamento de botões e atalhos com o Guide** em **Ajustes › Controle**, com troca automática de conflitos, atualização dos glifos e verificação de 10 s ao mudar Confirmar/Voltar.
- **Área segura para TV** calibrável de 0 a 10%.
- **HDR unificado nos 10 temas**, inclusive Cristal: PNGs de 16 bits cICP (BT.2020/PQ), Display-P3 e controle de luminância via CSS, com fallback automático para SDR.
- **Feito para PC gamer**: fundos WebGL e animações rodam na qualidade máxima sem travas arbitrárias para PC fraco, mantendo fallback de segurança de GPU e acessibilidade de movimento reduzido.
- **Controle desde a inicialização**: XInput nativo e foco imediato no WebView2, sem exigir clique prévio do mouse.

### 📚 Organização da biblioteca e Ficha do jogo

- **Gameplay ao fundo em silêncio**: no **Início** e na **Ficha do jogo**, a arte faz transição suave para um clipe curto em silêncio com contraste localizado, troca imediata ao mudar de foco (sem vídeo atrasado), pausa automática fora da tela, respeito a movimento reduzido e nenhum vídeo atrás de telas de sistema.
- **Antes de jogar**: faixa discreta na ficha do jogo com dados reais antes de abrir — backups de saves com data legível, conquistas restantes, tamanho em disco, emulador, opções de inicialização e pausa no HUD — mantendo o botão **Jogar** em destaque.
- **Retorno inteligente**: busca, filtros, rolagem e jogo em foco voltam exatamente de onde você parou ao retornar de uma ficha ou subseção.
- **Favoritos**, fila **Jogar depois**, status **Zerados** e **avaliação pessoal** de 1 a 5 estrelas.
- **Coleções automáticas** por loja, gênero, progresso, nota, favoritos e **modo de jogo** (co-op no sofá, tela dividida, competitivo local ou online, Remote Play Together, para jogar sozinho), número de pessoas e suporte completo a controle.
- **No sofá**: lista pronta com os jogos de PC e emuladores para jogar junto na mesma TV. Os modos vêm da loja Steam, do IGDB, do `gamelist.xml` (Skraper) e de ajuste manual em **Opções do jogo**.
- **Opções de inicialização** por jogo, **busca instantânea** tolerante a erros de digitação (`Y` ou `Ctrl+K`) e **armazenamento** por unidade de disco.
- **Metadados e artes**: integração SteamGridDB/IGDB com proxy compartilhado quando habilitado, prioridade para chaves pessoais e galeria online em **Editar mídia** (capa, fundo, logo, banner e ícone).

### 🧭 Baixar jogos: catálogo, biblioteca Steam e recomps

Acessível direto no menu principal de todos os temas:

- **Catálogo offline com 99.510 jogos de PC e 32.551 registros de console**: explore jogos de PC e clássicos de console (montado com dados públicos da Steam, Wikidata CC0 e libretro CC BY-SA 4.0) com filtros combinados por gênero, tag, período, estúdio, publicadora, recursos, **Jogos de sofá (2, 3, 4 ou mais)** e botão **Surpreenda-me**.
- **Sua biblioteca Steam**: veja os jogos da sua conta e dispare a instalação pelo cliente oficial da Steam (`steam://install`) — a Steam faz o download e o progresso aparece no launcher.
- **Recomps e mods**: encontre e instale **32 projetos open source de recompilação e descompilação para PC** direto das GitHub Releases oficiais (com conferência de origem e digest SHA-256 quando disponível), gerencie mods opcionais do **Thunderstore** e aponte a sua própria cópia legal (ROM/disco). O Friendo não distribui ROMs, ISOs nem arquivos protegidos.
- **Fila de downloads própria**: aceita listas JSON do usuário (o mesmo formato que o Hydra lê; adicione as suas em *Ajustes → Fontes de download*), torrents (magnet e `.torrent`) e links diretos com pausa, retomada após reiniciar, escolha de pasta, até 3 simultâneos, limite de velocidade, seleção de arquivos no torrent e extração via **7-Zip 25.01+** ou **[HatchZip](https://github.com/xevrion/hatchzip)**. O launcher não traz nem indica fontes de download, e nenhum arquivo baixado é executado sem a sua confirmação.

### 💾 Backup dos saves

- **Cartas empilhadas**: em **Opções do jogo › Backup dos saves** (ou direto pelo atalho em **Antes de jogar**), os backups aparecem em cartas empilhadas navegáveis por controle, com data legível e selo **Mais recente**.
- **Detecção inteligente por jogo**: sugere onde o jogo guarda os saves (ignorando pastas e arquivos de cache por padrão), mostra prévia antes de confirmar, aceita exclusões personalizadas por jogo, salva sozinho quando o jogo fecha se algo mudou e mantém os 5 últimos.
- **Google Drive em 1 clique** (opcional): conecte em **Ajustes › Contas** clicando em **Entrar com o Google** (ou use uma chave própria no modo avançado). Usa a permissão restrita `drive.file`, que só acessa arquivos criados pelo próprio launcher.
- **Restaurar com segurança**: pede confirmação antes de restaurar, avisa novamente se os saves deste PC forem mais novos que o backup, guarda uma cópia de segurança dos arquivos atuais antes da troca e preserva itens excluídos manualmente.

### ⏸️ Standby, HUD e Resumo da Sessão

- **Standby**: ao abrir um jogo, o launcher pausa animações e música e retoma no segundo exato em que parou.
- **Modo Gamer** (opcional): lista os programas gerenciados com uso de memória antes de pausar, permite desmarcar qualquer app, protege processos essenciais do sistema e do Friendo Voice, pede confirmação e restaura tudo ao desligar ou fechar o jogo.
- **HUD sobre o jogo** pelo botão `Guide` ou `Alt+Shift+G`: relógio, volume do jogo e do sistema, conquistas, capturas, gravação e repetição instantânea (NVIDIA App, AMD Adrenalin e Xbox Game Bar), além de pausa opcional para jogos offline. Mantém a escala integral 10-foot mesmo quando o tema **Mesa** está ativo. Aparece em jogos em janela sem bordas, não em tela cheia exclusiva.
- **Resumo da Sessão e Minhas sessões**: resumo imediato ao fechar o jogo e histórico local por período, duração e capturas na Galeria — sem exigir conta.
- **Capturas HDR nativas** via D3D11/DXGI (AVIF HDR10 ou PNG como fallback SDR).

### 🏆 Conquistas, mídia e social

Tudo opcional e local-first:

| Área | O que tem |
|---|---|
| **Conquistas** | Steam + RetroAchievements unificados (hash `rcheevos`, modo hardcore) |
| **Música** | Player local com letras sincronizadas (LRCLIB) e controle pelo SMTC do Windows; trilhas originais de menu e efeitos sonoros nos 10 temas |
| **Prévias** | Música do jogo selecionado: um arquivo seu ou busca automática (veja [Programas opcionais](#-programas-opcionais)) |
| **Galeria** | Capturas e vídeos com miniaturas, inclusive de arquivos HDR |
| **Notícias** | Leitor de feeds RSS de games |
| **Netplay** | Salas para emuladores via Tailscale, com convite por código |
| **Backup** | Biblioteca, ajustes, temas e artes em um `.zip`, com restauração |
| **Discord** | Rich Presence com o jogo atual |
| **Friendo Voice** | Amigos, chat e salas de voz, [só para convidados](#-friendo-voice-só-para-convidados) |

### 🎧 Friendo Voice: só para convidados

> [!IMPORTANT]
> O Friendo Voice está em testes e é **só para convidados** ([@binhoc no X](https://x.com/binhoc)). **Sem convite, não é possível entrar nessa área dentro do Friendo Launcher.** As telas do Friendo Voice continuam visíveis com aviso de convite, e todo o restante do launcher funciona normalmente sem ele.

| Precisa de convite para o Friendo Voice | Funciona sem o Friendo Voice |
|---|---|
| Lista de amigos, chat, servidores e salas de voz | Biblioteca, lojas, emuladores, catálogo Baixar jogos, biblioteca Steam, Recomps, temas, HDR e controle |
| Transmitir o seu jogo e assistir à transmissão de amigos | HUD sobre o jogo, capturas, gravação, Backup dos saves e Modo Gamer |
| Enviar o convite de netplay pelo chat | Netplay copiando o código da sala e mandando por onde quiser |
| Troféus e tempo de jogo das contas vinculadas no Friendo Voice, como Xbox e Nintendo | Conquistas da Steam e do RetroAchievements e o histórico de sessões deste PC |

### 🧩 Programas opcionais

O launcher funciona sem eles. Cada um libera uma parte a mais:

| Programa | Para que serve |
|---|---|
| [FFmpeg](https://ffmpeg.org) | Miniaturas de vídeo na Galeria, capturas em AVIF HDR10 e música do jogo selecionado |
| [yt-dlp](https://github.com/yt-dlp/yt-dlp) | Busca da música do jogo selecionado, junto com o FFmpeg |
| [7-Zip](https://www.7-zip.org) 25.01 ou mais novo | Extrair downloads sem apagar o arquivo original |
| [Tailscale](https://tailscale.com) | Netplay entre dois PCs |

### 🧭 Primeira abertura, configuração inicial e tutorial

Uma animação inicial (que pode ser pulada) abre a configuração em 6 passos, seguida por um tutorial interativo opcional de 5 paradas:

1. **Onde você vai jogar** (Na mesa com teclado e mouse vs. No sofá com TV e controle) e idioma
2. **Tema**, escolhido com prévia ao vivo
3. **Você** (nome e avatar)
4. **Jogos** (varredura automática de lojas, emuladores e pastas)
5. **Friendo Voice** (aviso de testes por convite)
6. **Contas opcionais** (RetroAchievements, Google Drive, SteamGridDB/IGDB)

---

## ✦ Temas e layouts

Dez temas completos, apoiados em oito layouts. Cada tema muda **layout, proporção de capa, tipografia, pacote de sons originais, fundo e animação**. Em **Ajustes › Aparência** você também troca a cor e usa o layout de um tema com o visual de outro.

| Tema | Estilo | Destaques |
|---|---|---|
| **Mesa** | Base neutra `#0A0B0E`, teclado e mouse | Grade ou lista completa, barra lateral, `Ctrl+K`, `Ctrl+F`, 4 paletas (Carmim, Cobre, Sálvia, Aço) |
| **Cristal** | Claro, vidro | Grade + Dock, capas quadradas |
| **Palco** | Escuro carmim e creme | Capas retrato, arte do jogo em tela cheia, shader WebGL de seda |
| **Onda** | Barra Cruzada (XMB) | 18 paletas, shader WebGL animado |
| **Bolhas** | Bolhas paginadas | Navegação com `LB`/`RB`, shader WebGL animado |
| **Capas** | Carrossel portátil | Capas retrato grandes + dock, arte em tela cheia |
| **Fliperama** | Arcade CRT retrô | Cantos retos, pacote de som chiptune |
| **Órbita** | Home de console estilo Xbox Series | Papel de parede de mapa estelar + rotação dinâmica de artes |
| **Lúmen** | Home de console estilo PS5 | Trilho superior de jogos, destaque em tela cheia + clipe de gameplay em silêncio, painel Boas-vindas |
| **Nuke** | Escuro, reator | Explosão 3D em tempo real atrás da fila de jogos, 4 cores (imagem parada com Movimento reduzido; desliga ao jogar) |

<details>
<summary><b>Importar temas <code>.zip</code></b></summary>

<br />

Além dos dez temas nativos, o Friendo importa temas em `.zip` compatíveis com o formato `COLOR.txt`. Use **Ajustes › Aparência › Importar tema (.zip)**: o tema importado entra na lista de cores.

</details>

---

## ✦ Visual

| Tema **Mesa** (teclado e mouse) | **Baixar jogos** (99.510 jogos de PC, Steam e Recomps) |
|---|---|
| ![Tema Mesa](./docs/screenshots/mesa.png) | ![Baixar jogos](./docs/screenshots/baixar-jogos.png) |

| **Ficha do jogo** (gameplay ao fundo + Antes de jogar) | **Configuração inicial** (6 passos: Na mesa ou No sofá) |
|---|---|
| ![Ficha do jogo](./docs/screenshots/ficha-jogo.png) | ![Configuração inicial](./docs/screenshots/onboarding.png) |

| Tema **Lúmen** (home de console) | Tema **Órbita** (mapa estelar + faixa inferior) |
|---|---|
| ![Tema Lúmen](./docs/screenshots/lumen.png) | ![Tema Órbita](./docs/screenshots/orbita.png) |

<p align="center">
  <img src="./docs/screenshots/nuke.png" alt="Tema Nuke: explosão 3D em tempo real atrás da fila de jogos" width="78%" />
</p>

---

## ✦ Instalação

### Download

Baixe a versão mais recente na página de **[Releases](https://github.com/creachec/friendo-launcher/releases/latest)**:

| Arquivo | Para que serve |
|---|---|
| `Friendo-Launcher_1.4.0_x64-setup.exe` | Instalador para Windows 10/11 (x64) |
| `Friendo-Launcher_1.4.0_x64-setup.zip` | O mesmo instalador, compactado |
| `SHA256SUMS.txt` | Hashes SHA-256 para conferir os arquivos |
| `latest.json` + `Friendo-Launcher_1.4.0_x64-setup.exe.sig` | Metadados assinados da atualização automática |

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
gh attestation verify Friendo-Launcher_1.4.0_x64-setup.exe -R creachec/friendo-launcher
```

**2. Assinatura do updater**

Cada pacote de atualização é assinado. O launcher recusa qualquer atualização cuja assinatura não confira.

**Conferência manual do hash**

```powershell
Get-FileHash .\Friendo-Launcher_1.4.0_x64-setup.exe -Algorithm SHA256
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

Integrações externas (conquistas, Discord e Friendo Voice) dependem de suas configurações. O proxy compartilhado vem ativado por padrão; com a busca automática após o scan ativa, a busca de artes e metadados envia o título do jogo, o identificador Steam e a plataforma ao proxy ou aos provedores. Quando faltam arte, prévia ou descrição, o launcher consulta fontes públicas como a loja da Steam, miniaturas do libretro e Wikipedia, sem usar sua conta. O catálogo **Baixar jogos** roda localmente a partir de um índice embutido (montado com dados públicos da Steam, Wikidata CC0 e libretro CC BY-SA 4.0); **Recomps** consulta pacotes oficiais no GitHub Releases e mods opcionais no Thunderstore apenas quando você abre ou instala. Letras de música vêm do LRCLIB pelo título e artista. Se yt-dlp e FFmpeg estiverem instalados, a música do jogo selecionado é procurada no YouTube pelo título (desligue em **Ajustes › Som › Baixar músicas automaticamente**). Backups de saves ficam na pasta local do launcher e, se você conectar o Google Drive, sincronizam apenas com o seu Drive sob a permissão restrita `drive.file` (cifrada com DPAPI). Listas de download adicionadas pelo usuário ficam apenas neste PC; em torrents, o seu endereço IP fica visível para os participantes como em qualquer cliente torrent. Chaves pessoais têm prioridade e o proxy pode ser desativado em Ajustes. Consulte a [documentação do proxy](./workers/metadata-proxy/README.md).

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

O Friendo Launcher se inspira em XOrA, iiSU, nos dashboards de PlayStation e Xbox e no Playnite, **sem redistribuir nenhum ativo proprietário**. As fontes Sora, Newsreader e Antonio seguem a SIL OFL 1.1; sons, papéis de parede, artes editoriais e ícone são originais; o catálogo usa APIs públicas da Steam, Wikidata (CC0 1.0), libretro (CC BY-SA 4.0), Thunderstore e 32 projetos open source de recompilação.

A lista completa de inspirações, fontes, bibliotecas, recomps e serviços está em **[CREDITS.md](./CREDITS.md)**.

---

<div align="center">

Distribuído sob a [Licença MIT](./LICENSE).

<sub>Friendo Launcher não é afiliado a Valve, Microsoft, Sony, Nintendo, Epic Games ou a qualquer outra loja ou fabricante citado. Marcas pertencem aos seus donos.</sub>

</div>
