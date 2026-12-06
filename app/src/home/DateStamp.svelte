<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- Today as a rubber stamp: THU 3 DEC, spoken as the whole date. -->
<script lang="ts">
  import { spokenDate, stampText } from "./stamp";

  const { day }: { day: Date } = $props();
</script>

<span class="stamp" role="img" aria-label={spokenDate(day)} data-date-stamp>{stampText(day)}</span>

<style>
  .stamp {
    display: inline-flex;
    align-items: center;
    padding: 0.125rem 0.5rem;
    border: 2px solid currentColor;
    border-radius: 5px;
    color: var(--stamp);
    font-family: var(--font-mono);
    font-weight: 700;
    font-size: 0.75rem;
    letter-spacing: 0.06em;
    white-space: nowrap;
    transform: rotate(-3deg);
    /* Worn ink: a file served with the app (made by scripts/ink-texture.py),
       as the content policy refuses images made at run time. */
    mask-image: url("/ink.png");
    mask-size: 140px 48px;
  }
</style>
