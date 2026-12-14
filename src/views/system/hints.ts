// "Dicas" in Ajustes: how the launcher works, written for the TV + controller design.

export interface HintPage {
  id: string;
  title: string;
  body: string;
  tip?: string;
}

export const HINTS: HintPage[] = [
  {
    id: "controle",
    title: "Tudo pelo controle",
    body: "Direcional ou analógico movem o foco. A confirma, B volta, X abre as opções do item, Y abre a busca, LB e RB trocam de seção, START abre o menu rápido e SELECT edita a mídia do jogo em foco.",
    tip: "A barra no rodapé sempre mostra o que cada botão faz naquela tela.",
  },
  {
    id: "inicio",
    title: "Início e Biblioteca",
    body: "O Início mostra o último jogo para continuar, os recentes, favoritos e adicionados. A Biblioteca tem todos os jogos, com filtro por loja e ordem por recentes, A–Z ou tempo de jogo.",
    tip: "Aperte X num jogo e escolha Favoritar para ele aparecer na fileira de favoritos.",
  },
  {
    id: "lojas",
    title: "Lojas e emuladores",
    body: "Steam, Epic, Xbox/Game Pass, GOG, EA, Ubisoft, Battle.net, Riot e itch.io entram sozinhos. Emuladores como RetroArch, PCSX2, Dolphin, DuckStation, PPSSPP, Cemu e Ryujinx são encontrados com as pastas de ROMs.",
    tip: "Pastas de ROMs em outro lugar? Adicione em Ajustes › Bibliotecas.",
  },
  {
    id: "midia",
    title: "Capas e artes",
    body: "O launcher baixa capa, arte de fundo e logo automaticamente. SELECT num jogo abre o editor: troque qualquer arte por um arquivo seu e ajuste o enquadramento.",
    tip: "Com uma chave do SteamGridDB (Ajustes › Contas) as artes ficam bem melhores.",
  },
  {
    id: "jogando",
    title: "Enquanto você joga",
    body: "Ao abrir um jogo o launcher entra em standby e para a animação de fundo, para não roubar desempenho. O botão Guide abre o menu sobre o jogo, com relógio, conquistas, música e voz.",
    tip: "O menu sobre o jogo só aparece em jogos em janela sem bordas, não em tela cheia exclusiva.",
  },
  {
    id: "conquistas",
    title: "Conquistas",
    body: "Conquistas da Steam e do RetroAchievements ficam em um só lugar, com progresso por jogo. Ao terminar uma sessão você vê o tempo jogado e o que desbloqueou.",
    tip: "Para jogos de emulador, informe usuário e chave do RetroAchievements em Ajustes › Contas.",
  },
  {
    id: "voice",
    title: "Friendo Voice",
    body: "Entre com sua conta do Friendo Voice para ver amigos, servidores, canais de texto e salas de voz. LT abre os amigos e RT o seu perfil.",
    tip: "Seu acesso fica guardado no cofre do Windows, nunca em texto aberto.",
  },
  {
    id: "musica",
    title: "Música",
    body: "Em Mídia › Música você ouve as músicas do PC, e a música continua tocando enquanto você navega. Quando um jogo abre ela pausa, e volta do mesmo ponto quando o jogo fecha.",
    tip: "Se o Spotify ou outro app estiver tocando, os controles da Mídia comandam ele.",
  },
  {
    id: "temas",
    title: "Temas",
    body: "Cristal é o tema claro de vidro; Palco é o escuro do Friendo Voice. Cada tema muda layout das capas, fontes, sons, fundo e movimento, não só as cores. Temas .zip podem ser importados em Ajustes › Aparência.",
    tip: "START › Tema troca de tema na hora.",
  },
  {
    id: "tv",
    title: "TV",
    body: "Se as bordas da imagem estiverem cortadas na TV, aumente a Área segura em Ajustes › Tela até a moldura aparecer inteira. Movimento reduzido diminui as animações.",
  },
];
