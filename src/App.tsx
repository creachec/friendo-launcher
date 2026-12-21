import "./theme/tokens.css";
import "./ui/base.css";
import "./ui/screens.css";
import "./ui/remap.css";
import "./ui/themes.css";
import "./ui/console.css";
import "./ui/collections.css";
import "./ui/nuke.css";

// Each native window parses only its own UI and shared dependencies.
export async function loadWindow() {
  const kind = new URLSearchParams(window.location.search).get("window");
  if (kind === "overlay") return (await import("./views/overlay/OverlayApp")).OverlayApp;
  if (kind === "toast") return (await import("./views/overlay/ToastWindowApp")).ToastWindowApp;
  return (await import("./shell/Shell")).Shell;
}
