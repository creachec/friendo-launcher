# Friendo Play: aceite em dois PCs Windows

Um recibo do Voice prova o **envio**, não a entrega. “Sala preparada neste PC”
não prova uma partida. Registre as três etapas separadamente.

## Preparar o teste

- Use duas máquinas Windows com WebView2, mesmo commit do Launcher e dois
  perfis de teste autorizados, amigos no Friendo Voice e **sem conversa
  privada anterior**. A hospeda; B recebe. Só use conversas e canais de teste restritos aos participantes.
- Os dois PCs devem se enxergar no Tailscale. Não exponha portas na internet
  nem desative o firewall. Escolha um jogo local de dois jogadores com
  suporte a Netplay no RetroArch, mesma versão e mesmo núcleo nos dois PCs.
  O convite não fornece a cópia, o emulador ou acesso à rede.
- Em cada checkout limpo, confira `git rev-parse HEAD`, instale com
  `pnpm install --frozen-lockfile` e inicie com `pnpm tauri dev`.
  `pnpm dev` sozinho usa dados de demonstração, não é o aplicativo Windows.
- Antes da sessão, rode `.\scripts\verify.ps1` no Windows. A suíte automatizada
  não faz o papel do segundo PC. Para repetir só os cenários de convite, use:

```powershell
pnpm test src/social/netplay.test.ts src/social/socialService.test.ts src/views/social/NetplayScreen.test.tsx src/views/social/FriendoPlayIpc.test.tsx
```

## Executar

| ID | Ação | Critério de aprovação |
|---|---|---|
| A1 | B abre a conversa de A. Em **Amigos**, A abre a conversa de B, escolhe **Convidar para jogar** e seleciona a cópia local. Cancele a confirmação. | A sala de A continua aberta. B não recebe convite. Nenhum jogo abre. |
| A2 | A confere o nome de B, volta a convidá-lo e confirma uma vez. | A exibe “Convite enviado” só após o recibo. A prévia da notificação em B não mostra endereço ou código. |
| A3 | B verifica a conversa sem reiniciar. Sai e volta ao chat. | Uma única mensagem com cartão de convite, inclusive na primeira DM. Não aparece em canal compartilhado. Se a DM só chegar depois de reiniciar, registre falha e prossiga com o envio manual em A6. |
| A4 | B abre o cartão e escolhe **a própria cópia**. | Antes da escolha, nenhuma sala é criada em B. Depois, B vê a sala preparada, sem opção de reconvidar como anfitrião. Nenhum emulador inicia por conta própria. |
| A5 | A escolhe **Jogar**. Só quando o anfitrião estiver pronto, B também escolhe **Jogar**. | Cada PC abre apenas uma instância. Por 60 segundos, alterne ações de jogador 1 e 2 e confirme os efeitos nas duas telas, sem desconexão ou divergência visível. |
| A6 | Encerre os jogos e use **Sair da sala** nos dois PCs. A cria outra sala, copia o convite e passa o código a B em privado. Na ficha do jogo, B usa **Jogar com amigos → Entrar com convite**. | Teste primeiro só a parte antes de `@`: deve ser recusada. Com o código completo, B confere endereço e porta antes de escolher a cópia. Confira **Voltar** e repita A4 e A5 sem o chat. |
| A7 | Encerre a partida. Antes de confirmar um novo convite, desconecte só o Tailscale da máquina de teste de A. Tente confirmar e depois restabeleça a conexão e verifique de novo. | Sem falso sucesso nem envio automático na reconexão. Se o endereço mudar, A precisa abrir outra sala. |
| A8 | Em um canal de texto compartilhado apenas pelos dois perfis de teste, abra **Convidar para jogar** e cancele no aviso. | A confirmação explica que todos no canal veriam o endereço. Não há postagem. |
| A9 | Repita a navegação com controle e depois teclado/mouse, incluindo **Cancelar**, **Voltar**, busca e **Sair da sala**. | Foco visível em tema claro e escuro. Foco e cancelamento não enviam mensagens, não copiam o código nem iniciam o jogo. |

Ao terminar, feche as salas e descarte cópias do convite. Não publique
convites, IPs, nomes de contas, caminhos locais, capturas de chats ou logs
brutos no PR. Um erro de envio pode significar perda do recibo: confira a
conversa antes de tentar novamente.

## Resultado para o PR

Use **passou**, **falhou**, **bloqueado** ou **não executado** por linha.
Sem dois PCs ou sem teste de comandos nos dois sentidos, a partida continua
**não comprovada**. Não extrapole o resultado para outros emuladores.

```text
Commit A/B:
Windows A/B • versão do RetroArch e do núcleo:
Controle e tema:
A1 cancelamento:
A2 recibo e privacidade:
A3 primeira DM e reabertura:
A4 escolha local:
A5 partida de 60 s com comandos nos dois PCs:
A6 convite manual e partida:
A7 falha de rede e recuperação:
A8 canal compartilhado:
A9 foco e navegação:
Diferenças observadas, sem dados privados:
```
