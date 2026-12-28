import { render } from "preact";
import { loadWindow } from "./App";
import { t } from "./i18n";

const root = document.getElementById("app");
if (root) {
  void loadWindow().then((App) => render(<App />, root)).catch((error) => {
    console.error("Friendo Launcher", error);
    root.textContent = t("common.uiLoadFailed");
  });
}
