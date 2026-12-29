<div align="center">

# Créditos

**Friendo Launcher** existe graças a muita gente boa e a muito software livre.

[Autor](#autor) ·
[Inspirações](#inspirações-de-design-e-conceito) ·
[Fontes](#fontes) ·
[Áudio e artes](#áudio-e-artes-originais) ·
[Open source](#ecossistema-open-source) ·
[Catálogo e serviços](#catálogo-serviços-e-apis) ·
[Recomps](#projetos-de-recompilação-e-descompilação-recomps) ·
[Emuladores](#emuladores-suportados)

</div>

---

## Autor

**Binho** ([@creachec](https://github.com/creachec)): criação, design e desenvolvimento.

---

## Inspirações de design e conceito

> **Nenhum ativo proprietário é redistribuído.** As referências abaixo inspiraram ideias de interação, layout e formato. Todo código, som, imagem e ícone do Friendo Launcher é original ou vem de fontes de licença aberta listadas neste arquivo.

| Referência | O que inspirou |
|---|---|
| **XOrA** | A Barra Cruzada com ondas, o formato de tema `.zip` com `COLOR.txt` e o conceito dos Chirpers |
| **iiSU** | O carrossel de capas no estilo portátil e o fallback público iiDB |
| **Dashboards de console** | A ergonomia do PlayStation (XMB, Vita, PS5) e do Xbox Series |
| **Playnite** | A organização da biblioteca, o uso próximo ao monitor e a compatibilidade com a importação JSON |

---

## Fontes

Todas sob a **SIL Open Font License 1.1**. Os textos das licenças estão em [`public/fonts/`](./public/fonts/).

| Fonte | Autoria | Licença |
|---|---|---|
| **Sora** | The Sora Project Authors | [OFL-Sora.txt](./public/fonts/OFL-Sora.txt) |
| **Newsreader** | Production Type / The Newsreader Project Authors | [OFL-Newsreader.txt](./public/fonts/OFL-Newsreader.txt) |
| **Antonio** | The Antonio Project Authors | [OFL-Antonio.txt](./public/fonts/OFL-Antonio.txt) |

---

## Áudio e artes originais

Criados para o Friendo Launcher e distribuídos sob a **Licença MIT** do projeto.

| Item | Onde fica |
|---|---|
| [Partituras, síntese de efeitos e trilhas de menu](scripts/audio/README.md) (incl. pacote de som do tema Mesa) | `public/sounds/friendo/` |
| Papéis de parede dos temas Órbita, Lúmen e Mesa | `public/themes/orbita.webp`, `public/themes/lumen.webp` e `public/themes/mesa.webp` |
| Artes editoriais da tela Baixar jogos e da configuração inicial | `public/art/` |
| Cena 3D do tema Nuke e suas quatro imagens | `src/theme/webgl/nuke/` e `public/themes/nuke-*.webp` |
| Ícone do Friendo Launcher | `src-tauri/icons/` |

---

## Ecossistema open source

### Base do app

| Projeto | Uso |
|---|---|
| [Tauri v2](https://v2.tauri.app) | Shell nativo do app (Rust + WebView2) |
| [Rust](https://www.rust-lang.org) | Backend, integração com o sistema e descoberta de jogos |
| [Preact](https://preactjs.com) e [`@preact/signals`](https://github.com/preactjs/signals) | Interface e estado reativo |
| [Vite](https://vite.dev) | Build e servidor de desenvolvimento |
| [TypeScript](https://www.typescriptlang.org) | Tipagem do frontend |
| [Vitest](https://vitest.dev) | Testes |
| [Lucide](https://lucide.dev) (`lucide-preact`) | Ícones da interface |

### Bibliotecas Rust

| Crate | Uso |
|---|---|
| [`rusqlite`](https://github.com/rusqlite/rusqlite) (SQLite) | Banco local em modo WAL |
| [`brotli-decompressor`](https://github.com/dropbox/rust-brotli-decompressor) | Leitura do catálogo offline compactado (`catalog.br`) |
| [`gilrs`](https://gitlab.com/gilrs-project/gilrs) | Leitura de controles |
| [`sysinfo`](https://github.com/GuillaumeGomez/sysinfo) | Processos, memória e discos |
| [`reqwest`](https://github.com/seanmonstar/reqwest) | Requisições HTTP |
| [`librqbit`](https://github.com/ikatson/rqbit) (Apache-2.0) | Motor de torrent dos downloads |
| [`hatchzip-core`](https://github.com/xevrion/hatchzip) (MIT ou Apache-2.0) | Extração que libera espaço enquanto extrai. Para `.rar` usa o código do [UnRAR](https://www.rarlab.com), de Alexander Roshal, sob licença própria: não pode ser usado para criar um compactador RAR |
| [`tokio`](https://tokio.rs) | Runtime assíncrono |
| [`windows-rs`](https://github.com/microsoft/windows-rs) | APIs nativas do Windows |
| [`lofty`](https://github.com/Serial-ATA/lofty-rs) | Metadados de áudio |
| [`image`](https://github.com/image-rs/image) | Processamento de imagens |
| [`discord-rich-presence`](https://github.com/vionya/discord-rich-presence) | Discord Rich Presence |

### Comunicação e social

| Projeto | Uso |
|---|---|
| [LiveKit](https://livekit.io) (`livekit-client`) | Voz e vídeo nos servidores compatíveis |
| [Spacebar](https://spacebar.chat) | Protocolo dos servidores sociais compatíveis |

---

## Catálogo, serviços e APIs

### Dados abertos e catálogos públicos

| Fonte | Licença / Termos | Uso |
|---|---|---|
| [Steam](https://store.steampowered.com) (Valve) | Termos da loja pública Steam | Biblioteca local, conquistas, metadados e capas públicas, prévias de vídeo em silêncio e disparo da instalação oficial pelo cliente Steam (`steam://install`) |
| [Wikidata](https://www.wikidata.org) | [CC0 1.0 Universal](https://creativecommons.org/publicdomain/zero/1.0/) | Dados estruturados usados na montagem do catálogo offline de clássicos e consoles |
| [libretro-database](https://github.com/libretro/libretro-database) e [libretro-thumbnails](https://github.com/libretro/libretro-thumbnails) | [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/) | Lista de jogos clássicos, plataformas, anos, suporte a jogadores no sofá e capas no catálogo **Baixar jogos** |
| [Thunderstore](https://thunderstore.io) | API pública comunitária | Listagem e instalação opcional de mods comunitários para projetos de recompilação compatíveis |

### Integrações e programas opcionais

Usados apenas quando o usuário ativa a integração correspondente ou já possui o programa instalado.

| Serviço / Programa | Uso |
|---|---|
| [RetroAchievements](https://retroachievements.org) (`rcheevos`) | Conquistas de jogos retrô e identificação de ROMs por hash |
| [Google Drive](https://developers.google.com/workspace/drive) | Backup dos saves (permissão restrita `drive.file`) |
| [SteamGridDB](https://www.steamgriddb.com) | Capas e artes |
| [IGDB](https://www.igdb.com) | Metadados de jogos |
| Xbox DisplayCatalog | Metadados de jogos da Microsoft Store e Game Pass |
| [Wikipedia](https://www.wikipedia.org) | Resumos editoriais dos jogos e artes públicas de fallback |
| [Speedrun.com](https://www.speedrun.com) | Recordes mundiais de speedrun por jogo |
| [LRCLIB](https://lrclib.net) | Letras sincronizadas para o player de música local |
| [LiveKit](https://livekit.io) e [Pion](https://pion.ly) | Transmissão do jogo (`friendo-stream.exe`; licenças em `friendo-stream-licenses.txt`) |
| [Tailscale](https://tailscale.com) | Rede privada para o lobby de Netplay |
| [7-Zip](https://www.7-zip.org) | Extração, quando já está instalado no PC (não é distribuído com o launcher) |
| [FFmpeg](https://ffmpeg.org) | Processamento de vídeo e miniaturas |
| [yt-dlp](https://github.com/yt-dlp/yt-dlp) | Prévias musicais por jogo |

---

## Projetos de recompilação e descompilação (Recomps)

A aba **Recomps** em **Baixar jogos** apenas baixa o pacote oficial de código aberto publicado no GitHub Releases de cada projeto abaixo (com conferência de origem e digest SHA-256 quando fornecido). **O Friendo Launcher não distribui ROMs, ISOs, discos nem ativos protegidos por direitos autorais**: o usuário sempre fornece a sua própria cópia legal do jogo.

| Projeto | Jogo de origem | Repositório | Licença |
|---|---|---|---|
| **Zelda 64: Recompiled** | The Legend of Zelda: Majora's Mask (N64) | [Zelda64Recomp/Zelda64Recomp](https://github.com/Zelda64Recomp/Zelda64Recomp) | GPL-3.0 |
| **Starfox 64: Recompiled** | Star Fox 64 (N64) | [sonicdcer/Starfox64Recomp](https://github.com/sonicdcer/Starfox64Recomp) | GPL-3.0 |
| **Unleashed Recompiled** | Sonic Unleashed (Xbox 360) | [hedge-dev/UnleashedRecomp](https://github.com/hedge-dev/UnleashedRecomp) | GPL-3.0 |
| **Ship of Harkinian** | The Legend of Zelda: Ocarina of Time (N64) | [HarbourMasters/Shipwright](https://github.com/HarbourMasters/Shipwright) | Ver repositório |
| **2 Ship 2 Harkinian** | The Legend of Zelda: Majora's Mask (N64) | [2ship2harkinian/2ship2harkinian](https://github.com/2ship2harkinian/2ship2harkinian) | CC0-1.0 |
| **SpaghettiKart** | Mario Kart 64 (N64) | [HarbourMasters/SpaghettiKart](https://github.com/HarbourMasters/SpaghettiKart) | Ver repositório |
| **Starship** | Star Fox 64 (N64) | [HarbourMasters/Starship](https://github.com/HarbourMasters/Starship) | CC0-1.0 |
| **Ghostship** | Super Mario 64 (N64) | [HarbourMasters/Ghostship](https://github.com/HarbourMasters/Ghostship) | MIT |
| **Lighthouse** | Banjo-Kazooie (N64) | [HarbourMasters/Lighthouse](https://github.com/HarbourMasters/Lighthouse) | CC0-1.0 |
| **Dr. Mario 64: Recompiled+** | Dr. Mario 64 (N64) | [theboy181/drmario64_recomp_plus](https://github.com/theboy181/drmario64_recomp_plus) | GPL-3.0 |
| **Banjo: Recompiled** | Banjo-Kazooie (N64) | [BanjoRecomp/BanjoRecomp](https://github.com/BanjoRecomp/BanjoRecomp) | GPL-3.0 |
| **Donkey Kong 64: Recompiled** | Donkey Kong 64 (N64) | [Rainchus/Donkey-Kong-64-Recompiled](https://github.com/Rainchus/Donkey-Kong-64-Recompiled) | GPL-3.0 |
| **Mario Kart 64: Recompiled** | Mario Kart 64 (N64) | [sonicdcer/MarioKart64Recomp](https://github.com/sonicdcer/MarioKart64Recomp) | GPL-3.0 |
| **sm64coopdx** | Super Mario 64 (N64) | [coop-deluxe/sm64coopdx](https://github.com/coop-deluxe/sm64coopdx) | Ver repositório |
| **Perfect Dark PC Port** | Perfect Dark (N64) | [perfect-dark-pc-port/perfect_dark](https://github.com/perfect-dark-pc-port/perfect_dark) | MIT |
| **OpenGOAL** | Jak and Daxter: The Precursor Legacy (PS2) | [open-goal/jak-project](https://github.com/open-goal/jak-project) | ISC |
| **RSDKv3 Decompilation** | Sonic CD | [RSDKModding/RSDKv3-Decompilation](https://github.com/RSDKModding/RSDKv3-Decompilation) | Ver repositório |
| **RSDKv4 Decompilation** | Sonic the Hedgehog 1 & 2 (2013) | [RSDKModding/RSDKv4-Decompilation](https://github.com/RSDKModding/RSDKv4-Decompilation) | Ver repositório |
| **Sonic Mania Decompilation** | Sonic Mania | [RSDKModding/Sonic-Mania-Decompilation](https://github.com/RSDKModding/Sonic-Mania-Decompilation) | Ver repositório |
| **Dusklight** | The Legend of Zelda: Twilight Princess (GC/Wii) | [TwilitRealm/dusklight](https://github.com/TwilitRealm/dusklight) | CC0-1.0 |
| **re:Blue** | Blue Dragon (Xbox 360) | [zolaware/reblue](https://github.com/zolaware/reblue) | BSD-3-Clause |
| **Marathon Recompiled** | Sonic the Hedgehog (2006) (Xbox 360) | [sonicnext-dev/MarathonRecomp](https://github.com/sonicnext-dev/MarathonRecomp) | GPL-3.0 |
| **Goemon 64: Recompiled** | Mystical Ninja Starring Goemon (N64) | [klorfmorf/Goemon64Recomp](https://github.com/klorfmorf/Goemon64Recomp) | GPL-3.0 |
| **Wind Waker HD Recomp** | The Legend of Zelda: The Wind Waker HD (Wii U) | [ZeldaWWHDRecomp/ZeldaWWHDRecomp](https://github.com/ZeldaWWHDRecomp/ZeldaWWHDRecomp) | MPL-2.0 |
| **Skate 3 Recomp** | Skate 3 (Xbox 360) | [mchughalex/skate3recomp](https://github.com/mchughalex/skate3recomp) | BSD-3-Clause |
| **Symphony Recomp** | Castlevania: Symphony of the Night (PS1) | [BlackLabelHQ/SymphonyRecomp](https://github.com/BlackLabelHQ/SymphonyRecomp) | Ver repositório |
| **Lost Odyssey Recomp** | Lost Odyssey (Xbox 360) | [freefrank/LostOdysseyRecomp](https://github.com/freefrank/LostOdysseyRecomp) | GPL-3.0 |
| **Hell's Gate** | Dante's Inferno (Xbox 360) | [florinp93/hells-gate-recomp](https://github.com/florinp93/hells-gate-recomp) | Ver repositório |
| **VCS Recomp** | Grand Theft Auto: Vice City Stories (PS2) | [gothamor/gta-vcs-recomp](https://github.com/gothamor/gta-vcs-recomp) | GPL-3.0 |
| **GoldenEye Recomp** | GoldenEye 007 (Xbox 360 / XBLA) | [SunJaycy/GoldenEye-Recomp](https://github.com/SunJaycy/GoldenEye-Recomp) | Unlicense |
| **zelda3** | The Legend of Zelda: A Link to the Past (SNES) | [snesrev/zelda3](https://github.com/snesrev/zelda3) | Ver repositório |
| **smw** | Super Mario World (SNES) | [snesrev/smw](https://github.com/snesrev/smw) | Ver repositório |

---

## Emuladores suportados

Detectados automaticamente. O Friendo Launcher apenas inicia os emuladores instalados pelo usuário e não distribui nenhum deles nem qualquer ROM ou BIOS.

| | | |
|---|---|---|
| [RetroArch](https://www.retroarch.com) | [PCSX2](https://pcsx2.net) | [RPCS3](https://rpcs3.net) |
| [Dolphin](https://dolphin-emu.org) | [DuckStation](https://www.duckstation.org) | [PPSSPP](https://www.ppsspp.org) |
| [Cemu](https://cemu.info) | Azahar / Citra | Ryujinx |
| Eden | [Xenia](https://xenia.jp) | [Flycast](https://github.com/flyinghead/flycast) |
| [melonDS](https://melonds.kuribo64.net) | [Vita3K](https://vita3k.org) | [shadPS4](https://shadps4.net) |
| [xemu](https://xemu.app) | [MAME](https://www.mamedev.org) | |

---

<div align="center">

<sub>Todas as marcas citadas pertencem aos seus respectivos donos. O Friendo Launcher não é afiliado a nenhuma delas.</sub>

</div>
