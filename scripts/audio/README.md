# Música e efeitos do Friendo Launcher

A partitura, os instrumentos, os ruídos de contato e os gestos estão nestes scripts. A renderização é local e não usa gravações, bibliotecas de samples ou MIDI externo. Os arquivos prontos ficam em `public/sounds/friendo`. O aplicativo e o build de distribuição não dependem de Python.

| Tema | Faixa | BPM | Timbres principais |
| --- | --- | ---: | --- |
| Órbita | Depois da chuva | 84 | Teclas elétricas e corda de aço |
| Lúmen | Maré de vidro | 68 | Piano com feltro e vidro |
| Palco | Luz de camarim | 78 | Violão de nylon e teclas elétricas |
| Onda | Entre antenas | 74 | Corda de aço e flauta |
| Bolhas | Pulo de pedra | 96 | Porcelana e nylon |
| Capas | Última sessão | 72 | Cordas com arco e piano |
| Fliperama | Crédito extra | 104 | Pulsos digitais e teclas |
| Cristal | Sol na janela | 88 | Vidro e madeira |
| Nuke | Massa crítica | 90 | Sintetizador grave, cordas com arco e contador |
| Mesa | Abajur aceso | 80 | Piano com feltro e violão de nylon |

Cada faixa tem 32 compassos. As caudas de notas, ecos e reverberação atravessam a emenda. A frase Fá♯, Lá, Mi, Ré acompanha a abertura, com ataques aos 650 e 1450 ms. As seis ações de navegação de cada tema compartilham o material sonoro da respectiva faixa.

## Como renderizar

Na raiz do projeto, use um ambiente Python isolado com NumPy, SciPy, SoundFile e FFmpeg com libmp3lame no PATH. Os dois primeiros comandos substituem os áudios gerados. O último só lê e verifica os arquivos.

```sh
python -B scripts/audio/score.py
python -B scripts/audio/cues.py
python -B scripts/audio/check.py
```

Para recriar uma faixa específica, passe o nome do arquivo sem extensão, por exemplo `python -B scripts/audio/score.py orbit`. Para refazer só os efeitos de um tema, passe o nome do pacote: `python -B scripts/audio/cues.py nuke`. A semente de síntese é estável. Versões dos codificadores podem alterar os bytes finais. Confira a intensidade integrada das trilhas com EBU R128 e teste as transições em `src/audio/soundEngine.test.ts`.

Os nomes internos conservam compatibilidade com o aplicativo. Os arquivos de música das capas dos jogos ficam fora deste pacote.
