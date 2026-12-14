---
id: rust-tauri-backend
name: Rust & Tauri v2 backend
paths:
  - "src-tauri/src/**"
  - "src-tauri/Cargo.toml"
  - "src-tauri/tauri.conf.json"
exclude:
  - "src-tauri/target/**"
---

Ao revisar código Rust e Tauri v2 neste repositório:

1. **Contratos IPC:** todo novo `#[tauri::command]` precisa estar registrado em `tauri::generate_handler!` em `src-tauri/src/lib.rs` e espelhado em `src/api/tauri.ts` (com fallback seguro para preview/testes fora do runtime Tauri).
2. **Segredos e privacidade:** tokens, senhas e chaves de API (Friendo Voice, SteamGridDB, IGDB, RetroAchievements) devem ficar somente no cofre DPAPI (`vault.rs`). Nunca logar, imprimir em erro nem derivar `Debug` expondo tokens em texto puro.
3. **Resiliência Windows:** ao ler arquivos que podem estar abertos por outros apps (WebView2/LevelDB do Friendo Voice, Steam, SQLite externo), usar abertura somente leitura com flags de compartilhamento (`FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE`) e evitar `unwrap()`/`expect()` fora de testes.
4. **Escopo de arquivos e segurança:** validar URLs/caminhos antes de abrir no shell (`system/open.rs`) e chamar `allow_asset_files`/`allow_game_assets` quando novos caminhos de mídia precisarem ser servidos pelo `asset://` protocol.
5. **Descoberta multi-disco:** scanners de jogos e ROMs não devem assumir apenas o disco `C:`.
