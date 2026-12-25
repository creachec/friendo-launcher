# Friendo Metadata Proxy (Cloudflare Worker)

Micro proxy fechado em Cloudflare Worker para o **Friendo Launcher** consultar artes da **SteamGridDB** e metadados da **IGDB** sem expor nenhuma chave de API no aplicativo ou no repositório público.

## Rotas disponíveis

- `GET /v1/health` — estado do serviço e provedores ativos (nunca expõe chaves).
- `GET /v1/metadata?title=<nome>&steam_appid=<id>&platform=<plataforma>&sources=<all|sgdb|igdb>` — metadados consolidados (capa, hero, logo, banner, ícone, sinopse, desenvolvedora, ano, gêneros, capturas, trailer YouTube, nota IGDB, `playModes` e `maxLocalPlayers`).
- `GET /v1/artwork?title=<nome>&slot=<cover|hero|logo|banner|icon>&steam_appid=<id>&limit=<1..24>` — lista de opções de arte para escolha visual na tela **Editar mídia** do launcher.
- `GET /v1/oauth/google-drive/config`, `POST /v1/oauth/google-drive/exchange`, `POST /v1/oauth/google-drive/refresh` — broker leve de OAuth PKCE para o login em 1 clique do backup de saves no Google Drive (mantém `GOOGLE_DRIVE_CLIENT_ID` e `GOOGLE_DRIVE_CLIENT_SECRET` exclusivamente em Cloudflare Secrets; os arquivos de save trafegam diretamente entre o PC do usuário e o Google Drive).

## Segurança e resiliência

- **Zero segredos no repositório:** todas as chaves ficam somente como Cloudflare Secrets (`STEAMGRIDDB_API_KEY`, `IGDB_CLIENT_ID`, `IGDB_CLIENT_SECRET`, e opcionalmente `GOOGLE_DRIVE_CLIENT_ID` + `GOOGLE_DRIVE_CLIENT_SECRET` para o login 1-clique do Google Drive).
- **Rotas fechadas:** não existe proxy aberto para endpoints arbitrários.
- **Cache interno na borda (`caches.default`) + kill-switch imediato:** respostas completas ficam em cache interno na Cloudflare por 7 dias (metadados) e 3 dias (galeria de artes), buscas vazias sem erro por 6 horas, e respostas externas sempre enviam `Cache-Control: no-store` para que o kill-switch responda `503` imediatamente. Falhas transitórias de provedor nunca são gravadas no cache.
- **Kill-switch no painel (`PROXY_DISABLED`):** quando ausente, o padrão é ativo (`"false"`). Para pausar o serviço durante um incidente, defina `PROXY_DISABLED = "true"` no Cloudflare Dashboard (ou via `npx wrangler secret put PROXY_DISABLED`). O `wrangler.toml` ativa `keep_vars = true` e não redeclara `PROXY_DISABLED`, garantindo que deploys de manutenção não reativem o proxy por engano.
- **Imagens diretas do CDN oficial:** o Worker só retorna JSON com URLs HTTPS de domínios oficiais (`cdn2.steamgriddb.com`, `cdn.steamgriddb.com`, `images.igdb.com`).
- **Limite por IP (escopo por isolate) + cadência IGDB:** `RATE_LIMIT_PER_MIN` aplica proteção aproximada por isolate/data center preservando registros ativos em caso de saturação (para limite estritamente global, adicione uma regra de WAF Rate Limiting na zona Cloudflare). As chamadas de saída à IGDB são espaçadas internamente (`>= 260 ms`) com retry automático em `429` para respeitar a cota de 4 req/s.

## Como publicar

```powershell
cd workers/metadata-proxy
npx wrangler login
npx wrangler secret put STEAMGRIDDB_API_KEY
npx wrangler secret put IGDB_CLIENT_ID
npx wrangler secret put IGDB_CLIENT_SECRET
# Opcionais (habilitam o login 1-clique do Google Drive no launcher):
npx wrangler secret put GOOGLE_DRIVE_CLIENT_ID
npx wrangler secret put GOOGLE_DRIVE_CLIENT_SECRET
npx wrangler deploy
```

## Testes locais

Requer **Node.js >= 22.18.0** (execução nativa de TypeScript via `node --test` sem etapa de build):

```powershell
cd workers/metadata-proxy
npm test
```