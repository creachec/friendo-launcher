import { computed, signal } from "@preact/signals";
import { games } from "../state/appStore";

/** Game whose art the background shows (the focused tile / hero). */
export const stageGameId = signal<string | null>(null);

export const stageGame = computed(() => {
  const id = stageGameId.value;
  return id ? (games.value.find((g) => g.id === id) ?? null) : null;
});
