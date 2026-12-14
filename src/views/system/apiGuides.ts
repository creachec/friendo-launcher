import * as api from "../../api/tauri";
import { askConfirm } from "./ConfirmDialog";

export function showSteamGridDbGuide(): void {
  askConfirm({
    title: "Como pegar a chave do SteamGridDB",
    body: [
      "Para que serve: baixa capas, wallpapers widescreen, logos transparentes e ícones em alta resolução para jogos de todas as lojas e emuladores.",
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
      "Para que serve: preenche sinopses, gêneros, desenvolvedora, ano de lançamento e artes extras nos detalhes dos seus jogos.",
      "",
      "Passo a passo (grátis via conta Twitch com 2FA):",
      "1. Abra o console da Twitch (o botão abaixo abre direto).",
      "2. Clique em Register Your Application, dê o nome Friendo Launcher e use http://localhost em OAuth Redirect URLs.",
      "3. Abra o app criado, copie o Client ID e clique em New Secret para gerar o Client Secret.",
      "4. Cole os dois campos aqui usando Ctrl+V.",
    ].join("\n"),
    confirmLabel: "Abrir Twitch Console",
    onConfirm: () => api.openExternalUrl("https://dev.twitch.tv/console/apps"),
  });
}
