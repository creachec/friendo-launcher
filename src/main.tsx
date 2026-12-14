import { render } from "preact";
import { loadWindow } from "./App";

const root = document.getElementById("app");
if (root) {
  void loadWindow().then((App) => render(<App />, root)).catch((error) => {
    console.error("Friendo Launcher", error);
    root.textContent = "Não foi possível carregar a interface. Feche e abra o Friendo Launcher.";
  });
}
