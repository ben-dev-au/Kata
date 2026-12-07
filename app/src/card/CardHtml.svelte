<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- A card's HTML from the core, sanitised again here before it is shown. -->
<script lang="ts">
  import "./card.css";
  import { askCloze, type Ask } from "./ask";
  import { sanitise } from "./sanitise";

  /** `ask`: the cloze a prompt asks, blanked until its answer shows. */
  const { html, ask = null }: { html: string; ask?: Ask | null } = $props();
  const clean = $derived(ask === null ? sanitise(html) : askCloze(sanitise(html), ask));

  /** Links never take the window away from Kata; in-card ones scroll to their target. */
  function guardLinks(card: HTMLElement) {
    const click = (event: MouseEvent) => {
      const link = event.target instanceof Element ? event.target.closest("a[href]") : null;
      if (!link) {
        return;
      }
      event.preventDefault();
      const href = link.getAttribute("href") ?? "";
      if (href.startsWith("#")) {
        const id = href.slice(1);
        [...card.querySelectorAll("[id]")].find((el) => el.id === id)?.scrollIntoView({ block: "nearest" });
      }
    };
    card.addEventListener("click", click);
    return () => card.removeEventListener("click", click);
  }
</script>

<!-- eslint-disable-next-line svelte/no-at-html-tags -- sanitised just above, and by the core before it. -->
<div class="card-html" {@attach guardLinks}>{@html clean}</div>
