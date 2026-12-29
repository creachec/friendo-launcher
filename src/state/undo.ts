// ============================================================================
// Ctrl+Z: the last changes made to the library with one key (favourite, hide,
// lists). Only what can go back with no loss; nothing here touches files.
// ============================================================================

interface Undo {
  what: string;
  run: () => unknown;
}

const LIMIT = 30;
let stack: Undo[] = [];

/** `what` is the name the user sees when it goes back. */
export function rememberUndo(what: string, run: () => unknown): void {
  stack = [...stack.slice(1 - LIMIT), { what, run }];
}

/** Takes back the last change. Null with nothing to take back. */
export async function undoLast(): Promise<string | null> {
  const last = stack.pop();
  if (!last) return null;
  await last.run();
  return last.what;
}
