import type { ComponentChildren } from "preact";

/** The picture and the one sentence that say where the user is. */
export function Banner(p: { art: string; title: string; text: string; tall?: boolean; children?: ComponentChildren }) {
  return (
    <section class={`banner ${p.tall ? "banner-tall" : ""}`}>
      <img src={`/art/${p.art}.webp`} alt="" draggable={false} />
      <div class="banner-text">
        <h2 class="t-hero">{p.title}</h2>
        <p class="t-body">{p.text}</p>
        {p.children && <div class="hero-actions">{p.children}</div>}
      </div>
    </section>
  );
}
