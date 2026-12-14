<div align="center">

<img src="./src-tauri/icons/128x128.png" alt="Friendo Launcher" width="112" height="112" />

# Friendo Launcher

**Sua biblioteca inteira, do sofÃ¡. Um launcher console-grade para Windows, feito para TV e controle.**

Todas as suas lojas, emuladores, conquistas e mÃ­dias em uma interface HDR rÃ¡pida, bonita e 100% local.

[![Download](https://img.shields.io/github/v/release/creachec/friendo-launcher?style=for-the-badge&label=Download&color=d8304b)](https://github.com/creachec/friendo-launcher/releases/latest)
[![Windows 10/11](https://img.shields.io/badge/Windows-10%20%7C%2011-d8304b?style=for-the-badge&logo=windows&logoColor=white)](#-instalaÃ§Ã£o)
[![Tauri v2](https://img.shields.io/badge/Tauri-v2-d8304b?style=for-the-badge&logo=tauri&logoColor=white)](https://v2.tauri.app)
[![LicenÃ§a MIT](https://img.shields.io/badge/Licen%C3%A7a-MIT-d8304b?style=for-the-badge)](./LICENSE)

[Recursos](#-recursos) Â·
[Temas](#-temas-e-layouts) Â·
[Visual](#-visual) Â·
[InstalaÃ§Ã£o](#-instalaÃ§Ã£o) Â·
[VerificaÃ§Ã£o](#-verificaÃ§Ã£o-e-seguranÃ§a) Â·
[Privacidade](#-privacidade) Â·
[Desenvolvimento](#-desenvolvimento) Â·
[CrÃ©ditos](#-crÃ©ditos)

</div>

---

## âœ¦ Em resumo

| | |
|---|---|
| **O que Ã©** | Launcher de jogos e hub de mÃ­dia em tela cheia para Windows 10/11 |
| **Feito para** | TV e controle, com suporte total a teclado e mouse |
| **Tecnologia** | Tauri v2 (Rust + WebView2) Â· Preact Â· WebGPU HDR Â· SQLite WAL |
| **Lojas e emuladores** | Descoberta automÃ¡tica, sem configuraÃ§Ã£o manual |
| **Visual** | 8 temas completos e 6 layouts, com sons e animaÃ§Ãµes prÃ³prios |
| **Privacidade** | 100% local, zero telemetria, zero contas obrigatÃ³rias |

---

## âœ¦ Recursos

### ðŸŽ® Descoberta automÃ¡tica multi-loja

O Friendo encontra seus jogos sozinho, onde quer que estejam:

| Lojas | Outras fontes |
|---|---|
| Steam Â· Epic Games Â· Xbox / PC Game Pass | Jogos locais (`C:\Games`) |
| GOG Â· EA App Â· Ubisoft Connect | Windows Apps (separados na aba **Apps**) |
| Battle.net Â· Riot Games Â· itch.io | ImportaÃ§Ã£o JSON do Playnite |

**Emuladores detectados automaticamente**, junto com as pastas de ROMs:
RetroArch Â· PCSX2 Â· RPCS3 Â· Dolphin Â· DuckStation Â· PPSSPP Â· Cemu Â· Azahar/Citra Â· Ryujinx Â· Eden

### ðŸ•¹ï¸ 100% controle, interface HDR

- **Foco espacial unificado**: navegue por qualquer tela sÃ³ com o direcional.
- **Glifos automÃ¡ticos** de Xbox, PlayStation e Nintendo, conforme o controle conectado.
- **Troca de A/B** opcional, no estilo Nintendo.
- **Ãrea segura para TV** calibrÃ¡vel de 0 a 10%.
- **SuperfÃ­cie WebGPU HDR 16-bit extended**, com fallback automÃ¡tico para SDR.

### ðŸ“š OrganizaÃ§Ã£o da biblioteca

- **Favoritos**, fila **Jogar depois** e status **Zerados**.
- **AvaliaÃ§Ã£o pessoal** de 1 a 5 estrelas.
- **ColeÃ§Ãµes automÃ¡ticas** por loja, gÃªnero, progresso, nota e favoritos.
- **OpÃ§Ãµes de inicializaÃ§Ã£o** por jogo.
- **Busca instantÃ¢nea** tolerante a erros de digitaÃ§Ã£o (botÃ£o `Y`).
- **Armazenamento**: tamanho de instalaÃ§Ã£o de cada jogo e espaÃ§o livre por unidade de disco.

### â¸ï¸ Standby, HUD e Resumo da SessÃ£o

- **Standby**: ao abrir um jogo, o launcher pausa animaÃ§Ãµes e mÃºsica e retoma no segundo exato em que parou.
- **Modo Gamer** (opcional): libera RAM e processos e pode pausar o WSL.
- **HUD sobre o jogo** pelo botÃ£o `Guide` ou `Alt+Shift+G`: relÃ³gio, volume do jogo e do sistema, conquistas, capturas e NVIDIA Instant Replay, alÃ©m de pausa opcional para jogos offline.
- **Resumo da SessÃ£o**: uma tela com o que rolou, assim que vocÃª fecha o jogo.

### ðŸ† Conquistas, mÃ­dia e social

Tudo opcional e local-first:

| Ãrea | O que tem |
|---|---|
| **Conquistas** | Steam + RetroAchievements unificados (hash `rcheevos`, modo hardcore) |
| **MÃºsica** | Player local com letras `.lrc` sincronizadas e controle pelo SMTC do Windows |
| **PrÃ©vias** | Trilhas de prÃ©via por jogo |
| **Galeria** | Capturas e vÃ­deos com miniaturas HDR e editor de recorte |
| **NotÃ­cias** | Leitor de feeds RSS de games |
| **Netplay** | Lobby para emuladores via Tailscale ou WireGuard |
| **Backup** | Backup e restauraÃ§Ã£o completos em `.zip` |
| **Social** | Discord Rich Presence e servidores compatÃ­veis com Spacebar / Friendo Voice |

> O servidor social Ã© configurado pelo prÃ³prio usuÃ¡rio. Nenhum endereÃ§o de servidor vem fixo no cÃ³digo.

### ðŸ§­ Assistente de configuraÃ§Ã£o inicial

Cinco passos e vocÃª estÃ¡ no sofÃ¡:

1. **Perfil e tela cheia**
2. **Tema**, escolhido com prÃ©via ao vivo
3. **Teste de controle** e Ã­cones dos botÃµes
4. **Varredura** de bibliotecas e ROMs
5. **Contas opcionais**

---

## âœ¦ Temas e layouts

Oito temas completos, apoiados em seis layouts. Cada tema muda **layout, proporÃ§Ã£o de capa, tipografia, pacote de sons originais, fundo e animaÃ§Ã£o**.

| Tema | Estilo | Destaques |
|---|---|---|
| **Cristal** | Claro, vidro | Grade + Dock, capas quadradas |
| **Palco** | Escuro carmim e creme | Capas retrato, arte do jogo em tela cheia, shader WebGL de seda |
| **Onda** | Barra Cruzada (XMB) | 18 paletas, shader WebGL animado |
| **Bolhas** | Bolhas paginadas | NavegaÃ§Ã£o com `LB`/`RB`, shader WebGL animado |
| **Capas** | Carrossel portÃ¡til | Capas retrato grandes + dock, arte em tela cheia |
| **Fliperama** | Arcade CRT retrÃ´ | Cantos retos, pacote de som chiptune |
| **Ã“rbita** | Home de console estilo Xbox Series | Papel de parede de mapa estelar + rotaÃ§Ã£o dinÃ¢mica de artes |
| **LÃºmen** | Home de console estilo PS5 | Trilho superior de jogos, destaque em tela cheia, painel Boas-vindas |

<details>
<summary><b>Importar temas <code>.zip</code></b></summary>

<br />

AlÃ©m dos oito temas nativos, o Friendo importa temas em `.zip` compatÃ­veis com o formato `COLOR.txt`.

</details>

---

## âœ¦ Visual

| Tema **Lúmen** (home de console) | Tema **Órbita** (mapa estelar + faixa inferior) |
|---|---|
| ![Tema Lúmen](./docs/screenshots/lumen.png) | ![Tema Órbita](./docs/screenshots/orbita.png) |

<p align="center">
  <img src="./docs/screenshots/onboarding.png" alt="Assistente de configuração inicial" width="78%" />
  <br />
  <sub>Assistente de configuração inicial em 5 passos, feito para controle e TV.</sub>
</p>

---

## âœ¦ InstalaÃ§Ã£o

### Download

Baixe a versÃ£o mais recente na pÃ¡gina de **[Releases](https://github.com/creachec/friendo-launcher/releases/latest)**:

| Arquivo | Para que serve |
|---|---|
| `Friendo-Launcher_1.0.0_x64-setup.exe` | Instalador para Windows 10/11 (x64) |
| `Friendo-Launcher_1.0.0_x64-setup.zip` | O mesmo instalador, compactado |
| `SHA256SUMS.txt` | Hashes SHA-256 para conferir os arquivos |
| `latest.json` + `.sig` | Metadados assinados da atualizaÃ§Ã£o automÃ¡tica |

### AtualizaÃ§Ã£o automÃ¡tica

O Friendo usa o **Tauri v2 Updater** conectado Ã s GitHub Releases:

- Verifica se hÃ¡ versÃ£o nova ao iniciar.
- Em **Ajustes â€º Sistema**, baixa a atualizaÃ§Ã£o, **valida a assinatura** e instala.

---

## âœ¦ VerificaÃ§Ã£o e seguranÃ§a

Cada release passa por duas camadas de verificaÃ§Ã£o criptogrÃ¡fica.

**1. AtestaÃ§Ã£o de proveniÃªncia do GitHub** (Sigstore / Artifact Attestations)

Prova que o instalador foi gerado pelo CI deste repositÃ³rio, a partir do cÃ³digo pÃºblico. Para conferir, com o [GitHub CLI](https://cli.github.com):

```powershell
gh attestation verify Friendo-Launcher_1.0.0_x64-setup.exe -R creachec/friendo-launcher
```

**2. Assinatura do updater**

Cada pacote de atualizaÃ§Ã£o Ã© assinado. O launcher recusa qualquer atualizaÃ§Ã£o cuja assinatura nÃ£o confira.

**ConferÃªncia manual do hash**

```powershell
Get-FileHash .\Friendo-Launcher_1.0.0_x64-setup.exe -Algorithm SHA256
```

Compare o resultado com a linha correspondente em `SHA256SUMS.txt`.

<details>
<summary><b>Por que o Windows SmartScreen pode mostrar um aviso?</b></summary>

<br />

O SmartScreen confia em instaladores assinados com um **certificado Authenticode**, emitido por uma autoridade certificadora externa e paga. A atestaÃ§Ã£o do GitHub e a assinatura do updater sÃ£o criptogrÃ¡ficas e verificÃ¡veis, mas **nÃ£o sÃ£o Authenticode**, entÃ£o o Windows ainda pode exibir "O Windows protegeu o computador".

Isso nÃ£o indica que o arquivo foi alterado. Confira a atestaÃ§Ã£o ou o hash acima e, se tudo bater, clique em **Mais informaÃ§Ãµes â€º Executar assim mesmo**.

</details>

---

## âœ¦ Privacidade

| | |
|---|---|
| **Dados** | 100% locais, em SQLite (modo WAL) |
| **Chaves opcionais** | Guardadas em cofre criptografado pelo Windows DPAPI |
| **Telemetria** | Nenhuma |
| **Contas obrigatÃ³rias** | Nenhuma |

IntegraÃ§Ãµes externas (conquistas, Discord, servidores sociais, metadados) sÃ³ funcionam se vocÃª ativar.

---

## âœ¦ Desenvolvimento

### PrÃ©-requisitos

- Windows 10 ou 11
- [Node.js 22](https://nodejs.org) e [pnpm](https://pnpm.io)
- [Rust toolchain](https://rustup.rs)
- [WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/) (jÃ¡ vem no Windows 11)

### Comandos

```powershell
pnpm install        # instala as dependÃªncias
pnpm dev            # sÃ³ o frontend, no navegador (Vite)
pnpm tauri dev      # app completo em modo de desenvolvimento
pnpm tauri build    # gera o instalador de produÃ§Ã£o
.\scripts\verify.ps1  # verificaÃ§Ã£o do projeto
```

---

## âœ¦ CrÃ©ditos

Criado por **Binho** ([@creachec](https://github.com/creachec)).

O Friendo Launcher se inspira em XOrA, iiSU, nos dashboards de PlayStation e Xbox e no Playnite, **sem redistribuir nenhum ativo proprietÃ¡rio**. As fontes Sora, Newsreader e Antonio seguem a SIL OFL 1.1, e sons, papÃ©is de parede e Ã­cone sÃ£o originais.

A lista completa de inspiraÃ§Ãµes, fontes, bibliotecas e serviÃ§os estÃ¡ em **[CREDITS.md](./CREDITS.md)**.

---

<div align="center">

DistribuÃ­do sob a [LicenÃ§a MIT](./LICENSE).

<sub>Friendo Launcher nÃ£o Ã© afiliado a Valve, Microsoft, Sony, Nintendo, Epic Games ou a qualquer outra loja ou fabricante citado. Marcas pertencem aos seus donos.</sub>

</div>
