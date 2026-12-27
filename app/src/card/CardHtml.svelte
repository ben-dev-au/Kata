<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- A card's HTML from the core, sanitised again here before it is shown. -->
<script lang="ts">
  import "./card.css";
  import { askCloze, type Ask } from "./ask";
  import { appIfAny } from "../nav/context";
  import Picture from "./Picture.svelte";
  import { sanitise } from "./sanitise";
  import { takePicture } from "./shown-picture";
  import TextSheet from "./TextSheet.svelte";

  /** A long field's text kept as a file when it was imported: "Show all" opens it. */
  const TEXT_LINK = /^media\/[0-9a-f]{64}\.txt$/;

  /**
   * `ask`: the cloze or picture's box a prompt asks, hidden until its answer
   * shows. `plain`: shown inside a button, so with none of its own.
   */
  const { html, ask = null, plain = false }: { html: string; ask?: Ask | null; plain?: boolean } = $props();
  const parts = $derived(takePicture(sanitise(html)));
  const clean = $derived(ask === null ? parts.html : askCloze(parts.html, ask));
  const app = appIfAny();
  let showing = $state<{ name: string; opener: HTMLElement } | null>(null);

  /** Links never take the window away from Kata; in-card ones scroll to their target. */
  function guardLinks(card: HTMLElement) {
    const click = (event: MouseEvent) => {
      const link = event.target instanceof Element ? event.target.closest("a[href]") : null;
      if (!link) {
        return;
      }
      event.preventDefault();
      const href = link.getAttribute("href") ?? "";
      if (TEXT_LINK.test(href) && app && link instanceof HTMLElement) {
        showing = { name: href, opener: link };
      } else if (href.startsWith("#")) {
        const id = href.slice(1);
        [...card.querySelectorAll("[id]")].find((el) => el.id === id)?.scrollIntoView({ block: "nearest" });
      }
    };
    card.addEventListener("click", click);
    return () => card.removeEventListener("click", click);
  }
</script>

<!-- eslint-disable-next-line svelte/no-at-html-tags -- sanitised just above, and by the core before it. -->
<div class="card-html" {@attach guardLinks}>{@html clean}{#if parts.picture}<Picture picture={parts.picture} {ask} {plain} />{/if}</div>{#if showing && app}
  <TextSheet name={showing.name} read={(name) => app.library.core.mediaText(name)} onclose={() => {
    showing?.opener.focus();
    showing = null;
  }} />
{/if}
