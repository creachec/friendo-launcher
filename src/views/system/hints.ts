// "Dicas" in Ajustes: how the launcher works, written for the TV + controller design.
import { t, type TranslationKey } from "../../i18n";

export interface HintPage {
  id: string;
  readonly title: string;
  readonly body: string;
  readonly tip?: string;
}

function makeHint(
  id: string,
  titleKey: TranslationKey,
  bodyKey: TranslationKey,
  tipKey?: TranslationKey,
): HintPage {
  return {
    id,
    get title() {
      return t(titleKey);
    },
    get body() {
      return t(bodyKey);
    },
    get tip() {
      return tipKey ? t(tipKey) : undefined;
    },
  };
}

export const HINTS: HintPage[] = [
  makeHint("controle", "hints.controle.title", "hints.controle.body", "hints.controle.tip"),
  makeHint("inicio", "hints.inicio.title", "hints.inicio.body", "hints.inicio.tip"),
  makeHint("lojas", "hints.lojas.title", "hints.lojas.body", "hints.lojas.tip"),
  makeHint("midia", "hints.midia.title", "hints.midia.body", "hints.midia.tip"),
  makeHint("jogando", "hints.jogando.title", "hints.jogando.body", "hints.jogando.tip"),
  makeHint("conquistas", "hints.conquistas.title", "hints.conquistas.body", "hints.conquistas.tip"),
  makeHint("voice", "hints.voice.title", "hints.voice.body", "hints.voice.tip"),
  makeHint("musica", "hints.musica.title", "hints.musica.body", "hints.musica.tip"),
  makeHint("temas", "hints.temas.title", "hints.temas.body", "hints.temas.tip"),
  makeHint("tv", "hints.tv.title", "hints.tv.body"),
];
