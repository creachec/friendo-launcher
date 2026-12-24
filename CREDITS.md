<div align="center">

# Créditos

**Friendo Launcher** existe graças a muita gente boa e a muito software livre.

[Autor](#autor) ·
[Inspirações](#inspirações-de-design-e-conceito) ·
[Fontes](#fontes) ·
[Áudio e artes](#áudio-e-artes-originais) ·
[Open source](#ecossistema-open-source) ·
[Serviços e APIs](#serviços-e-apis) ·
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
| **Playnite** | A organização da biblioteca e a compatibilidade com a importação JSON |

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
| [Partituras, síntese de efeitos e nove trilhas de menu](scripts/audio/README.md) | `public/sounds/friendo/` |
| Papéis de parede dos temas Órbita e Lúmen | `public/themes/orbita.webp` e `public/themes/lumen.webp` |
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

## Serviços e APIs

Usados apenas quando o usuário ativa a integração correspondente.

| Serviço | Uso |
|---|---|
| [RetroAchievements](https://retroachievements.org) (`rcheevos`) | Conquistas de jogos retrô e identificação de ROMs por hash |
| [Steam](https://store.steampowered.com) | Biblioteca, conquistas e catálogo da tela Descobrir |
| [Google Drive](https://developers.google.com/workspace/drive) | Backup dos saves, com a chave do próprio usuário |
| [SteamGridDB](https://www.steamgriddb.com) | Capas e artes |
| [IGDB](https://www.igdb.com) | Metadados de jogos |
| Xbox DisplayCatalog | Metadados de jogos da Microsoft Store e Game Pass |
| [Wikipedia](https://www.wikipedia.org) | Resumos editoriais dos jogos e artes públicas de fallback |
| [Speedrun.com](https://www.speedrun.com) | Recordes mundiais de speedrun por jogo |
| [LiveKit](https://livekit.io) e [Pion](https://pion.ly) | Transmissão do jogo (`friendo-stream.exe`; licenças em `friendo-stream-licenses.txt`) |
| [Tailscale](https://tailscale.com) | Rede privada para o lobby de Netplay |
| [7-Zip](https://www.7-zip.org) | Extração, quando já está instalado no PC (não é distribuído com o launcher) |
| [FFmpeg](https://ffmpeg.org) | Processamento de vídeo e miniaturas |
| [yt-dlp](https://github.com/yt-dlp/yt-dlp) | Prévias musicais por jogo |

---

## Emuladores suportados

Detectados automaticamente. O Friendo Launcher apenas inicia os emuladores instalados pelo usuário e não distribui nenhum deles nem qualquer ROM ou BIOS.

| | | |
|---|---|---|
| [RetroArch](https://www.retroarch.com) | [PCSX2](https://pcsx2.net) | [RPCS3](https://rpcs3.net) |
| [Dolphin](https://dolphin-emu.org) | [DuckStation](https://www.duckstation.org) | [PPSSPP](https://www.ppsspp.org) |
| [Cemu](https://cemu.info) | Azahar / Citra | Ryujinx |
| Eden | | |

---

<div align="center">

<sub>Todas as marcas citadas pertencem aos seus respectivos donos. O Friendo Launcher não é afiliado a nenhuma delas.</sub>

</div>
