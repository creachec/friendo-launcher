---
id: no-secrets-or-personal-data
name: Sem segredos, chaves ou dados pessoais
mode: warning
report: platform
exclude:
  - "docs/screenshots/**"
  - "**/*.lock"
---

Sinalize alerta (`warning`) neste check se o Pull Request introduzir qualquer um dos itens abaixo em arquivos rastreados pelo Git:

- Chaves privadas, tokens de sessão, senhas ou chaves de API reais (Tauri signing key, SteamGridDB, IGDB, Twitch, RetroAchievements, Friendo Voice).
- Caminhos pessoais absolutos de máquina local (como `C:\Users\<usuario>\...`) em código-fonte, configurações ou documentação pública.
- Ativos proprietários de terceiros não licenciados (ex.: sons/vídeos originais do XOrA ou binários de sidecar privados).
