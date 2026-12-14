<div align="center">

# CrÃ©ditos

**Friendo Launcher** existe graÃ§as a muita gente boa e a muito software livre.

[Autor](#autor) Â·
[InspiraÃ§Ãµes](#inspiraÃ§Ãµes-de-design-e-conceito) Â·
[Fontes](#fontes) Â·
[Ãudio e artes](#Ã¡udio-e-artes-originais) Â·
[Open source](#ecossistema-open-source) Â·
[ServiÃ§os e APIs](#serviÃ§os-e-apis) Â·
[Emuladores](#emuladores-suportados)

</div>

---

## Autor

**Binho** ([@creachec](https://github.com/creachec)): criaÃ§Ã£o, design e desenvolvimento.

---

## InspiraÃ§Ãµes de design e conceito

> **Nenhum ativo proprietÃ¡rio Ã© redistribuÃ­do.** As referÃªncias abaixo inspiraram ideias de interaÃ§Ã£o, layout e formato. Todo cÃ³digo, som, imagem e Ã­cone do Friendo Launcher Ã© original ou vem de fontes de licenÃ§a aberta listadas neste arquivo.

| ReferÃªncia | O que inspirou |
|---|---|
| **XOrA** | A Barra Cruzada com ondas, o formato de tema `.zip` com `COLOR.txt` e o conceito dos Chirpers |
| **iiSU** | O carrossel de capas no estilo portÃ¡til e o fallback pÃºblico iiDB |
| **Dashboards de console** | A ergonomia do PlayStation (XMB, Vita, PS5) e do Xbox Series |
| **Playnite** | A organizaÃ§Ã£o da biblioteca e a compatibilidade com a importaÃ§Ã£o JSON |

---

## Fontes

Todas sob a **SIL Open Font License 1.1**. Os textos das licenÃ§as estÃ£o em [`public/fonts/`](./public/fonts/).

| Fonte | Autoria | LicenÃ§a |
|---|---|---|
| **Sora** | The Sora Project Authors | [OFL-Sora.txt](./public/fonts/OFL-Sora.txt) |
| **Newsreader** | Production Type / The Newsreader Project Authors | [OFL-Newsreader.txt](./public/fonts/OFL-Newsreader.txt) |
| **Antonio** | The Antonio Project Authors | [OFL-Antonio.txt](./public/fonts/OFL-Antonio.txt) |

---

## Ãudio e artes originais

Criados para o Friendo Launcher e distribuÃ­dos sob a **LicenÃ§a MIT** do projeto.

| Item | Onde fica |
|---|---|
| Pacote de efeitos sonoros e trilhas ambientes | `public/sounds/friendo/` |
| PapÃ©is de parede dos temas Ã“rbita e LÃºmen | `public/themes/orbita.webp` e `public/themes/lumen.webp` |
| Ãcone do Friendo Launcher | `src-tauri/icons/` |

---

## Ecossistema open source

### Base do app

| Projeto | Uso |
|---|---|
| [Tauri v2](https://v2.tauri.app) | Shell nativo do app (Rust + WebView2) |
| [Rust](https://www.rust-lang.org) | Backend, integraÃ§Ã£o com o sistema e descoberta de jogos |
| [Preact](https://preactjs.com) e [`@preact/signals`](https://github.com/preactjs/signals) | Interface e estado reativo |
| [Vite](https://vite.dev) | Build e servidor de desenvolvimento |
| [TypeScript](https://www.typescriptlang.org) | Tipagem do frontend |
| [Vitest](https://vitest.dev) | Testes |
| [Lucide](https://lucide.dev) (`lucide-preact`) | Ãcones da interface |

### Bibliotecas Rust

| Crate | Uso |
|---|---|
| [`rusqlite`](https://github.com/rusqlite/rusqlite) (SQLite) | Banco local em modo WAL |
| [`gilrs`](https://gitlab.com/gilrs-project/gilrs) | Leitura de controles |
| [`sysinfo`](https://github.com/GuillaumeGomez/sysinfo) | Processos, memÃ³ria e discos |
| [`reqwest`](https://github.com/seanmonstar/reqwest) | RequisiÃ§Ãµes HTTP |
| [`tokio`](https://tokio.rs) | Runtime assÃ­ncrono |
| [`windows-rs`](https://github.com/microsoft/windows-rs) | APIs nativas do Windows |
| [`lofty`](https://github.com/Serial-ATA/lofty-rs) | Metadados de Ã¡udio |
| [`image`](https://github.com/image-rs/image) | Processamento de imagens |
| [`discord-rich-presence`](https://github.com/vionya/discord-rich-presence) | Discord Rich Presence |

### ComunicaÃ§Ã£o e social

| Projeto | Uso |
|---|---|
| [LiveKit](https://livekit.io) (`livekit-client`) | Voz e vÃ­deo nos servidores compatÃ­veis |
| [Spacebar](https://spacebar.chat) | Protocolo dos servidores sociais compatÃ­veis |

---

## ServiÃ§os e APIs

Usados apenas quando o usuÃ¡rio ativa a integraÃ§Ã£o correspondente.

| ServiÃ§o | Uso |
|---|---|
| [RetroAchievements](https://retroachievements.org) (`rcheevos`) | Conquistas de jogos retrÃ´ e identificaÃ§Ã£o de ROMs por hash |
| [Steam](https://store.steampowered.com) | Biblioteca e conquistas |
| [SteamGridDB](https://www.steamgriddb.com) | Capas e artes |
| [IGDB](https://www.igdb.com) | Metadados de jogos |
| Xbox DisplayCatalog | Metadados de jogos da Microsoft Store e Game Pass |
| [Wikipedia](https://www.wikipedia.org) | Resumos editoriais dos jogos e artes pÃºblicas de fallback |
| [Speedrun.com](https://www.speedrun.com) | Recordes mundiais de speedrun por jogo |
| [Tailscale](https://tailscale.com) | Rede privada para o lobby de Netplay |
| [FFmpeg](https://ffmpeg.org) | Processamento de vÃ­deo e miniaturas |
| [yt-dlp](https://github.com/yt-dlp/yt-dlp) | PrÃ©vias musicais por jogo |

---

## Emuladores suportados

Detectados automaticamente. O Friendo Launcher apenas inicia os emuladores instalados pelo usuÃ¡rio e nÃ£o distribui nenhum deles nem qualquer ROM ou BIOS.

| | | |
|---|---|---|
| [RetroArch](https://www.retroarch.com) | [PCSX2](https://pcsx2.net) | [RPCS3](https://rpcs3.net) |
| [Dolphin](https://dolphin-emu.org) | [DuckStation](https://www.duckstation.org) | [PPSSPP](https://www.ppsspp.org) |
| [Cemu](https://cemu.info) | Azahar / Citra | Ryujinx |
| Eden | | |

---

<div align="center">

<sub>Todas as marcas citadas pertencem aos seus respectivos donos. O Friendo Launcher nÃ£o Ã© afiliado a nenhuma delas.</sub>

</div>
