import * as api from "../../api/tauri";
import { askConfirm } from "./ConfirmDialog";

export function showSteamGridDbGuide(): void {
  askConfirm({
    title: "Como pegar a chave do SteamGridDB",
    body: [
      "O Friendo Launcher já traz artes do SteamGridDB pelo serviço compartilhado. Só crie sua chave pessoal se quiser cota dedicada.",
      "",
      "Passo a passo (grátis, leva 1 minuto):",
      "1. Entre no SteamGridDB usando sua conta Steam.",
      "2. Abra Preferences › API (o botão abaixo já abre direto).",
      "3. Clique em Generate API Key, copie a chave e cole aqui com Ctrl+V.",
    ].join("\n"),
    confirmLabel: "Abrir SteamGridDB",
    onConfirm: () => api.openExternalUrl("https://www.steamgriddb.com/profile/preferences/api"),
  });
}

export function showIgdbGuide(): void {
  askConfirm({
    title: "Como pegar as chaves da IGDB",
    body: [
      "O Friendo Launcher já busca sinopses, notas, capturas e trailers da IGDB pelo serviço compartilhado. Só crie suas chaves pessoais se preferir cota dedicada.",
      "",
      "Passo a passo (grátis via conta Twitch com 2FA):",
      "1. Abra o console da Twitch (o botão abaixo abre direto).",
      "2. Clique em Register Your Application, dê um nome (ex.: Friendo Launcher), use https://localhost em OAuth Redirect URLs, escolha Application Integration e deixe Confidencial.",
      "3. Abra o app criado, copie o Client ID e clique em New Secret para gerar o Client Secret.",
      "4. Cole os dois campos aqui usando Ctrl+V.",
    ].join("\n"),
    confirmLabel: "Abrir Twitch Console",
    onConfirm: () => api.openExternalUrl("https://dev.twitch.tv/console/apps"),
  });
}
