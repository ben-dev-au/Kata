<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- Many cards at once: a ruled table, question and answer columns with the
     red rule between. Enter goes down a column, Shift+Enter starts a line,
     and Tab goes across by the page's own order (each cell is a stop). Cells show as text; only the one in use is an editor.
     Rows from a spreadsheet paste as rows. Add takes the ready rows and
     keeps the rest, each marked with what it needs. -->
<script lang="ts">
  import { isGone, type CardKind } from "../core/api";
  import { useApp } from "../nav/context";
  import ChooseCard from "./ChooseCard.svelte";
  import { nextClozeNumber } from "./cloze";
  import { inputOf, kindOf } from "./draft";
  import type { FieldHandle } from "./field";
  import CellEditor from "./CellEditor.svelte";
  import ToolRow from "./ToolRow.svelte";
  import type { FieldHooks } from "./hooks";
  import { commands } from "./commands";
  import { ImagesInFlight, insertImages } from "./images";
  import { ManyRows, type CellKey } from "./many.svelte";
  import { parseRows } from "./rows";
  import { DECK_GONE } from "./saver.svelte";

  const { deck: startDeck }: { deck: string } = $props();
  const { library, editor } = useApp();
  const PAST_LIMIT = "That would take this cell past 256 KB, so it wasn't added.";

  const many = new ManyRows();
  let deck = $state((() => startDeck)());
  let at = $state<{ row: number; key: CellKey } | null>(null);
  let field: FieldHandle | null = null;
  // The cell in use, for the phone's tool row; `moved` counts its cursor's moves.
  let place = $state.raw<FieldHandle["view"] | null>(null);
  let moved = $state(0);
  let offer = $state.raw<{ rows: string[][]; text: string; field: FieldHandle } | null>(null);
  let note = $state("");
  let adding = $state(false);

  const labels = $derived(kindOf(many.kind));
  const columns = $derived(
    many.keys.map((key) => ({ key, label: key === "front" ? labels.front : key === "back" ? labels.back : "Wrong options" })),
  );
  const ready = $derived(many.ready.length);
  const deckName = $derived(library.deck(deck)?.name ?? "");

  function go(row: number, key: CellKey) {
    offer = null;
    at = { row, key };
  }

  /** Enter: the same column, a row down. */
  function down(): boolean {
    if (!at) {
      return false;
    }
    if (at.row + 1 >= many.rows.length) {
      return true;
    }
    go(at.row + 1, at.key);
    return true;
  }

  const inFlight = new ImagesInFlight();

  const hooks: FieldHooks = {
    enter: () => down(),
    cursor: (view) => {
      place = view.hasFocus ? view : place === view ? null : place;
      moved += 1;
    },
    save: () => {
      void add();
      return true;
    },
    nextCloze: (same) => nextClozeNumber(at ? (many.rows[at.row]?.draft.front ?? "") : "", same),
    defaultLanguage: () => library.deck(deck)?.codeLanguage ?? "",
    files: (view, files) => {
      // A build that keeps no files (the web demo) leaves the image alone.
      if (!library.core.capabilities.files) {
        return false;
      }
      // Storing an image takes a moment: if its cell is left meanwhile, the cell's editor
      // is gone, so the Markdown goes onto the end of that cell's text instead.
      const row = at ? many.rows[at.row]?.id : undefined;
      const key = at?.key;
      void inFlight.track(
        insertImages(library.core, view, files, (why) => (note = why), (markdown) => {
          // The cell may have been closed and opened again: use the editor open on it now.
          const open = at && at.key === key && many.rows[at.row]?.id === row && field?.view.dom.isConnected ? field.view : null;
          if (view.dom.isConnected || open) {
            commands.insert(open ?? view, markdown);
          } else if (row === undefined || key === undefined || !many.append(row, key, markdown)) {
            note = "That picture's row has gone. Paste the picture again.";
          }
        }),
      );
      return true;
    },
    paste: (_view, text) => {
      const rows = parseRows(text);
      // A row is cells a tab apart. One row counts when it ends as a spreadsheet's copy does,
      // with a line break; one tab-indented line of code doesn't.
      const one = rows.length === 1 && /\r?\n$/.test(text);
      if (!field || !(rows.length >= 2 || one) || !rows.some((cells) => cells.length > 1)) {
        return false;
      }
      offer = { rows, text, field };
      return true;
    },
  };

  function rowsCount(count: number): string {
    return `${String(count)} ${count === 1 ? "row" : "rows"}`;
  }

  function pasteRows() {
    if (!offer) {
      return;
    }
    const count = offer.rows.length;
    many.paste(offer.rows);
    offer = null;
    at = null;
    note = `${rowsCount(count)} added. Check ${count === 1 ? "it, then add the card" : "them, then add the cards"}.`;
  }

  function pasteIntoCell() {
    if (!offer) {
      return;
    }
    const { view } = offer.field;
    view.dispatch(view.state.replaceSelection(offer.text));
    offer.field.focus();
    offer = null;
  }

  function setKind(kind: CardKind) {
    many.setKind(kind);
  }

  async function add() {
    if (adding) {
      return;
    }
    // An image pasted just before Add goes in its card, not left in the row.
    adding = true;
    await inFlight.settled();
    adding = false;
    const batch = many.readyToAdd();
    if (batch.drafts.length === 0) {
      note = "No row is ready: each needs both sides.";
      return;
    }
    adding = true;
    try {
      await library.core.addCards(deck, batch.drafts.map(inputOf));
      at = null;
      batch.added();
      const left = many.rows.filter((row) => row.needs && row.needs.length > 0).length;
      const count = batch.drafts.length;
      note = `Added ${String(count)} ${count === 1 ? "card" : "cards"} to ${deckName}.`;
      if (left > 0) {
        note += ` ${String(left)} ${left === 1 ? "row needs" : "rows need"} something first, marked.`;
      }
      void library.reload().catch(() => undefined);
    } catch (error) {
      if (isGone(error)) {
        note = DECK_GONE;
        void library.settle();
      } else {
        note = "Kata couldn't add these cards. Try again.";
      }
    } finally {
      adding = false;
    }
  }
</script>

<div class="many" data-many>
  <div class="choose">
    <ChooseCard kind={many.kind} {deck} rows onkind={setKind} ondeck={(id) => (deck = id)} />
    <button class="add" disabled={adding || ready === 0} onclick={add}>
      Add {ready}
      {ready === 1 ? "card" : "cards"}<kbd aria-hidden="true">Cmd+Enter</kbd>
    </button>
  </div>

  {#if offer}
    <div class="offer" role="group" aria-label="Rows from a spreadsheet" data-paste-offer>
      <p>{rowsCount(offer.rows.length)} from a spreadsheet.</p>
      <button onclick={pasteRows}>Add as {rowsCount(offer.rows.length)}</button>
      <button onclick={pasteIntoCell}>Paste into this cell</button>
    </div>
  {/if}
  <p class="note" data-many-note aria-live="polite">{note}</p>

  <div class="table" role="table" aria-label="New cards" style:--columns={columns.length}>
    <div class="row head" role="row">
      {#each columns as column (column.key)}
        <span role="columnheader" class:answer={column.key === "back" && many.kind !== "cloze"}>{column.label}</span>
      {/each}
    </div>
    {#each many.rows as row, i (row.id)}
      <div class="row" role="row" data-row={i}>
        {#each columns as column (column.key)}
          <div class="cell" class:answer={column.key === "back" && many.kind !== "cloze"} role="cell" data-cell={column.key}>
            <span class="cell-label" aria-hidden="true">{column.label}</span>
            <div class="value" data-value>
            {#if at?.row === i && at.key === column.key}
              <CellEditor
                value={row.draft[column.key]}
                label="Row {i + 1}, {column.label}"
                live={!editor.source}
                {hooks}
                onchange={(text) => many.set(i, column.key, text)}
                onready={(made) => (field = made)}
                onrefused={() => (note = PAST_LIMIT)}
              />
            {:else}
              <div class="text" tabindex="0" role="textbox" aria-label="Row {i + 1}, {column.label}" onfocus={() => go(i, column.key)}>
                {row.draft[column.key]}
              </div>
            {/if}
            </div>
          </div>
        {/each}
        {#if row.needs && row.needs.length > 0}<p class="needs-note" data-needs>Needs {row.needs.join(" and ")}</p>{/if}
      </div>
    {/each}
  </div>
  <ToolRow view={at ? place : null} {moved} onnext={() => void down()} table />
</div>

<style>
  .many {
    display: grid;
    gap: 0.75rem;
  }

  .choose {
    display: flex;
    flex-wrap: wrap;
    align-items: end;
    gap: 0.5rem 0.75rem;
  }

  .add {
    display: inline-flex;
    align-items: center;
    gap: 0.5rem;
    min-height: 2.25rem;
    margin-inline-start: auto;
    padding: 0 1rem;
    border: 0;
    border-radius: 999px;
    background: var(--action);
    color: var(--action-ink);
    font-weight: 600;
    cursor: pointer;
  }

  .add:disabled {
    opacity: 0.5;
    cursor: default;
  }

  kbd {
    font: inherit;
    font-size: 0.75rem;
    font-weight: 500;
    opacity: 0.7;
  }

  :global(.app:not(.wide)) kbd {
    display: none;
  }

  .offer {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.5rem;
  }

  .offer p {
    margin: 0;
    flex-basis: 100%;
    font-weight: 600;
  }

  .note {
    min-height: 1.25rem;
    margin: 0;
    color: var(--muted);
  }

  .table {
    border-radius: var(--radius);
    background: var(--surface);
    box-shadow: var(--shadow);
  }

  .row {
    display: grid;
    grid-template-columns: repeat(var(--columns), minmax(0, 1fr));
    border-bottom: 1px solid var(--ruled);
  }

  .row:last-child {
    border-bottom: 0;
  }

  .head {
    color: var(--muted);
    font-size: 0.8125rem;
    font-weight: 600;
  }

  .head span,
  .cell {
    padding: 0.5rem 0.75rem;
    min-width: 0;
  }

  /* The red rule between question and answer. */
  .answer {
    border-inline-start: 1.5px solid var(--danger);
  }

  /* The cell being edited. */
  .cell:focus-within {
    outline: 2px solid var(--ink);
    outline-offset: -2px;
  }

  .text {
    min-height: 1.5rem;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    cursor: text;
  }

  .needs-note {
    grid-column: 1 / -1;
    margin: 0;
    padding: 0 0.75rem 0.5rem;
    color: var(--danger);
    font-size: 0.8125rem;
    font-weight: 600;
  }

  /* On phones, rows stack as small cards. */
  :global(.app:not(.wide)) .row {
    grid-template-columns: minmax(0, 1fr);
  }

  :global(.app:not(.wide)) .head {
    display: none;
  }

  :global(.app:not(.wide)) .answer {
    border-inline-start: 0;
    border-top: 1.5px solid var(--danger);
  }

  .cell-label {
    display: none;
  }

  :global(.app:not(.wide)) .cell-label {
    display: block;
    color: var(--muted);
    font-size: 0.75rem;
    font-weight: 600;
  }
</style>
