---
id: release-ci-security
name: CI, Release Windows e scripts PowerShell
paths:
  - ".github/**"
  - "scripts/**"
  - "src-tauri/tauri.conf.json"
---

Ao revisar workflows do GitHub Actions, scripts PowerShell e configuração de bundle/updater:

1. **Segurança de CI e Release:** verificar permissões mínimas (`permissions:`), ausência de segredos ou chaves privadas commitadas e cobertura de atestação Sigstore (`actions/attest-build-provenance`) tanto para o instalador `.exe` quanto para o `.zip`.
2. **Compatibilidade PowerShell 5.1 / UTF-8:** em scripts PowerShell locais (`scripts/*.ps1`), checar `$LASTEXITCODE` após comandos nativos e evitar leitura/escrita sem UTF-8 explícito em arquivos com acentuação.
3. **Tauri Updater:** conferir se `version` bate entre `package.json`, `src-tauri/Cargo.toml`, `src-tauri/tauri.conf.json` e `src/system/autoUpdater.ts`, e se o endpoint e a `pubkey` do updater continuam válidos.
