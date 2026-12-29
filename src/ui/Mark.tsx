/** The launcher's own mark, as in the app icon: the circle and the plus. */
export function Mark({ class: cls = "" }: { class?: string }) {
  return (
    <svg class={`mark ${cls}`} viewBox="0 0 48 48" fill="none" stroke="currentColor" aria-hidden="true">
      <circle cx="24" cy="24" r="19" stroke-width="4" />
      <path d="M24 14.5v19M14.5 24h19" stroke-width="7" />
    </svg>
  );
}
