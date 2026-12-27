<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- The card being asked, on a pile of sheets that thins as cards go. Once
     the answer shows, the card can be dragged to grade: it lifts and tilts
     with the hand, a tint grows towards the grade, and past the line the
     tint goes full. -->
<script lang="ts">
  import { askedCloze } from "../card/ask";
  import AskedNames from "../card/AskedNames.svelte";
  import CardHtml from "../card/CardHtml.svelte";
  import { PINCH } from "../card/zoom-gestures";
  import type { StudyPrompt } from "../core/api";
  import { hash, seeded } from "../home/seeded";
  import { STATE_NAMES } from "../list/states";
  import { DURATION } from "../motion/spring";
  import { DEAD, feel, release, speed, tilt, type Feel } from "./drag";

  interface Props {
    prompt: StudyPrompt;
    /** Prompts left, this one included: the pile's thickness. */
    left: number;
    revealed: boolean;
    /** The card's deck, when the session mixes decks. */
    deckName: string | null;
    reduced: boolean;
    /** Whether a drag grades: in the modes graded by buttons. */
    draggable: boolean;
    /** Review is closing: a drag already under way springs home, ungraded. */
    frozen: boolean;
    onfeel: (feel: Feel) => void;
    ongrade: (grade: "good" | "again") => void;
    card?: HTMLElement | undefined;
  }

  let { prompt, left, revealed, deckName, reduced, draggable, frozen, onfeel, ongrade, card = $bindable() }: Props = $props();
  /** Names the card for screen readers by what it says. */
  const uid = $props.id();

  const MAX_SHEETS = 6;
  const MAX_THICK = 26;

  /** Sheets under the card: up to six, seeded by the count, so a pile never jumps on redraw. */
  const pile = $derived.by(() => {
    const under = Math.max(0, left - 1);
    const thick = Math.min(MAX_THICK, under * 2);
    const count = Math.min(under, MAX_SHEETS);
    const random = seeded(hash(`rv${String(left)}`));
    const sheets = [];
    for (let i = count; i >= 1; i -= 1) {
      sheets.push({ x: (random() - 0.5) * 4, y: (thick * i) / count, turn: (random() - 0.5) * 1.6 });
    }
    return { thick, sheets };
  });

  const stamp = $derived(STATE_NAMES[prompt.state]);
  /** The cloze this prompt asks: blanked on the front until the answer shows. */
  const asked = $derived(askedCloze(prompt.view.prompt.key));
  const pictured = $derived(prompt.view.frontHtml.includes("kata-picture"));
  const answerHtml = $derived([prompt.view.backHtml, prompt.view.extraHtml].filter((h) => h !== "").join(""));

  /** Pick the card up; letting go past the line grades it, anywhere else it springs home. */
  function grab(el: HTMLElement) {
    let start: { x: number; y: number } | null = null;
    /** The pointer that pressed the card: no other finger moves it or lets it go. */
    let pointer = -1;
    /** Taken once the pointer moves past the dead zone, so a plain click reaches what's under it. */
    let captured = false;
    let dx = 0;
    let last = 0;
    let velocity = 0;
    let far = false;

    const show = (now: Feel) => {
      if (now.far && !far && "vibrate" in navigator) {
        try {
          navigator.vibrate(8);
        } catch {
          // No haptics here.
        }
      }
      far = now.far;
      el.style.setProperty("--tint", String(now.strength));
      el.dataset["side"] = now.side > 0 ? "good" : now.side < 0 ? "again" : "";
      onfeel(now);
    };

    const down = (event: PointerEvent) => {
      if (!draggable || event.button > 0) {
        return;
      }
      if (start) {
        // Another finger: it doesn't move the card.
        if (event.pointerId !== pointer) {
          return;
        }
        // The same pointer pressing again: its release went unseen, so that drag is over.
        letGo();
        home();
      }
      // A code block that scrolls sideways takes the drag itself.
      const code = event.target instanceof Element ? event.target.closest("pre") : null;
      if (code && code.scrollWidth > code.clientWidth + 1) {
        return;
      }
      start = { x: event.clientX, y: event.clientY };
      pointer = event.pointerId;
      dx = 0;
      last = event.clientX;
      velocity = 0;
      far = false;
      captured = false;
      // Follow the press wherever it goes: the pointer is only taken past the dead zone.
      window.addEventListener("pointermove", move);
      window.addEventListener("pointerup", up);
      window.addEventListener("pointercancel", up);
      el.classList.add("lifted");
      el.style.transition = "box-shadow 180ms";
      if (!reduced) {
        el.style.transform = "scale(1.03)";
      }
    };

    const move = (event: PointerEvent) => {
      if (!start || event.pointerId !== pointer) {
        return;
      }
      // A mouse or pen whose release went unseen (the window lost focus): spring home, ungraded.
      if ((event.pointerType === "mouse" || event.pointerType === "pen") && event.buttons === 0) {
        letGo();
        home();
        return;
      }
      // Closing waits for a save: the card goes back, and promises no grade.
      if (frozen) {
        letGo();
        home();
        return;
      }
      dx = event.clientX - start.x;
      const dy = event.clientY - start.y;
      if (!captured && Math.hypot(dx, dy) >= DEAD) {
        el.setPointerCapture(event.pointerId);
        captured = true;
      }
      velocity = speed(velocity, event.clientX - last);
      last = event.clientX;
      if (!reduced) {
        el.style.transform = `translate(${dx.toFixed(1)}px, ${(dy * 0.18).toFixed(1)}px) rotate(${tilt(dx, velocity).toFixed(2)}deg) scale(1.03)`;
      }
      show(feel(dx, revealed));
    };

    const letGo = () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      window.removeEventListener("pointercancel", up);
    };

    /** Put the card down where it lies on the pile, ungraded. */
    const home = () => {
      start = null;
      el.classList.remove("lifted");
      dx = 0;
      show(feel(0, revealed));
      el.style.transition = `transform ${String(DURATION)}ms cubic-bezier(.3,1.4,.5,1), box-shadow 200ms`;
      el.style.transform = "";
    };

    const up = (event: PointerEvent) => {
      if (event.pointerId !== pointer) {
        return;
      }
      letGo();
      if (!start) {
        return;
      }
      // A cancelled gesture (the system took it) or a closing review never grades.
      const grade = event.type === "pointercancel" || frozen ? null : release(dx, revealed);
      if (grade) {
        start = null;
        el.classList.remove("lifted");
        ongrade(grade);
        return;
      }
      home();
    };

    /** Two fingers took hold of the card's picture: the one that began a drag no longer grades. */
    const pinch = () => {
      if (start) {
        letGo();
        home();
      }
    };

    el.addEventListener("pointerdown", down);
    el.addEventListener(PINCH, pinch);
    return () => {
      el.removeEventListener("pointerdown", down);
      el.removeEventListener(PINCH, pinch);
      letGo();
    };
  }

  /** The answer opens down from the rule. */
  function opens(el: HTMLElement) {
    if (!reduced) {
      el.animate([{ height: "0px", opacity: 0 }, { height: `${String(el.scrollHeight)}px`, opacity: 1 }], { duration: DURATION, easing: "ease-out" });
    }
  }
</script>

<div class="pile" style:padding-bottom="{pile.thick}px">
  {#each pile.sheets as sheet, i (i)}
    <span
      class="sheet"
      aria-hidden="true"
      style:bottom="{pile.thick}px"
      style:transform="translate({sheet.x.toFixed(1)}px, {sheet.y.toFixed(1)}px) rotate({sheet.turn.toFixed(2)}deg)"
    ></span>
  {/each}
  {#key prompt}
    <article
      class="card"
      class:rise={!reduced}
      class:pictured
      data-review-card
      data-prompt="{prompt.view.prompt.card}/{prompt.view.prompt.key}"
      data-shown={revealed ? "" : undefined}
      tabindex="-1"
      aria-labelledby={revealed ? `${uid}-front ${uid}-answer` : `${uid}-front`}
      bind:this={card}
      {@attach grab}
    >
      <span class="stamp" data-card-state>{stamp.toUpperCase()}</span>
      {#if deckName !== null}<p class="deck" data-card-deck dir="auto">{deckName}</p>{/if}
      <div class="front" id="{uid}-front" data-front><CardHtml html={prompt.view.frontHtml} ask={asked === null ? null : { cloze: asked, shown: revealed }} /></div>
      {#if revealed}
        <div class="answer" id="{uid}-answer" data-answer {@attach opens}><div class="words"><AskedNames html={prompt.view.frontHtml} {asked} />{#if answerHtml !== "" || !pictured}<CardHtml html={answerHtml} />{/if}</div></div>
      {/if}
      <span class="tint" aria-hidden="true"></span>
    </article>
  {/key}
</div>

<style>
  .pile {
    position: relative;
    z-index: 1;
  }

  .sheet {
    position: absolute;
    inset: 0;
    border-radius: var(--radius);
    background: var(--soft);
    box-shadow: var(--shadow);
  }

  .card {
    --tint: 0;
    position: relative;
    max-height: min(26rem, calc(100dvh - 15rem));
    padding: 1rem 1rem 1.125rem;
    overflow-y: auto;
    border-radius: var(--radius);
    background: var(--surface);
    box-shadow: var(--shadow);
    font-size: 1.0625rem;
    line-height: 1.5;
    touch-action: pan-y;
    user-select: none;
    -webkit-user-select: none;
    outline: none;
    transition: box-shadow 180ms;
  }

  /* A picture is worth the room there is: the whole of it, without scrolling where it fits. */
  .pictured {
    --picture-tallest: max(11rem, calc(100dvh - 27rem));
    max-height: calc(100dvh - 15rem);
  }

  .card:global(.lifted) {
    box-shadow: var(--shadow-raised);
    cursor: grabbing;
  }

  .rise {
    animation: rise 200ms cubic-bezier(0.2, 0.8, 0.2, 1);
  }

  @keyframes rise {
    from {
      transform: translateY(8px) scale(0.985);
    }
  }

  .stamp {
    float: right;
    margin: 0.125rem -0.125rem 0.5rem 0.75rem;
    padding: 0.125rem 0.5rem;
    border: 2px solid currentColor;
    border-radius: 5px;
    color: var(--stamp);
    font-family: var(--font-mono);
    font-weight: 700;
    font-size: 0.75rem;
    letter-spacing: 0.06em;
    transform: rotate(-3deg);
    mask-image: url("/ink.png");
    mask-size: 140px 48px;
  }

  .deck {
    margin: 0 0 0.625rem;
    color: var(--muted);
    font-size: 0.84375rem;
  }

  .answer {
    overflow: hidden;
  }

  .words {
    margin-top: 0.875rem;
    padding-top: 0.875rem;
    box-shadow: inset 0 1.5px 0 var(--danger);
  }

  .words > :global(* + .card-html) {
    margin-top: 0.625rem;
  }

  .tint {
    position: absolute;
    inset: 0;
    border-radius: var(--radius);
    opacity: var(--tint);
    pointer-events: none;
    transition: opacity 120ms;
  }

  .card:global([data-side="good"]) .tint {
    background: color-mix(in srgb, var(--done) 22%, transparent);
  }

  .card:global([data-side="again"]) .tint {
    background: color-mix(in srgb, var(--danger) 22%, transparent);
  }

  .card :global(pre) {
    touch-action: auto;
  }

  @media (min-width: 760px) {
    .card:not(.pictured) {
      max-height: 25rem;
    }

    .pictured {
      --picture-tallest: max(11rem, calc(100dvh - 30.5rem));
    }

    .card {
      padding: 1.625rem 1.75rem 1.75rem;
      font-size: 1.1875rem;
    }
  }
</style>
