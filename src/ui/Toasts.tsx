import { CircleCheck, Info, MessagesSquare, TriangleAlert, Trophy } from "lucide-preact";
import { toasts, type ToastKind } from "./toast";

const ICONS: Record<ToastKind, typeof Info> = {
  info: Info,
  success: CircleCheck,
  error: TriangleAlert,
  achievement: Trophy,
  social: MessagesSquare,
};

/** Non-interactive notifications in the top-right corner (never steal focus). */
export function Toasts() {
  return (
    <div class="toasts" aria-live="polite">
      {toasts.value.map((t) => {
        const Icon = ICONS[t.kind];
        return (
          <div class="toast panel-strong" key={t.id} role={t.kind === "error" ? "alert" : "status"}>
            <Icon />
            <div>
              <div class="toast-title">{t.title}</div>
              {t.body && <div class="toast-body">{t.body}</div>}
            </div>
          </div>
        );
      })}
    </div>
  );
}
