// SPDX-License-Identifier: AGPL-3.0-or-later
// An open card saves half a second after typing stops, and at once when
// asked (on leaving). A change made elsewhere since it was read is never
// overwritten: the saver stops and says so, and keeps whichever is chosen.
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { EditableCard } from "../core/api";
import { FakeCore } from "../core/fake";
import { draftOf, type Draft } from "./draft";
import { CardSaver, SAVE_DELAY_MS } from "./saver.svelte";

beforeEach(() => {
  vi.useFakeTimers();
});
afterEach(() => {
  vi.useRealTimers();
});

async function opened(): Promise<{ core: FakeCore; card: EditableCard; saver: CardSaver }> {
  const core = new FakeCore({ specs: [] });
  const deck = await core.createDeck("Capitals", null);
  const [id] = await core.addCards(deck, [{ kind: "basic", front: "France", back: "Paris", extra: "", choices: [] }]);
  const card = await core.cardForEdit(id ?? "");
  if (!card) throw new Error("no card");
  return { core, card, saver: new CardSaver(core, card) };
}

function typed(card: EditableCard, change: Partial<Draft>): Draft {
  return { ...draftOf(card), ...change };
}

async function backOf(core: FakeCore, id: string): Promise<string | undefined> {
  return (await core.cardForEdit(id))?.back;
}

test("saves_half_a_second_after_typing_stops", async () => {
  const { core, card, saver } = await opened();
  expect(SAVE_DELAY_MS).toBe(500);
  saver.change(typed(card, { back: "Pari" }), card.deck);
  await vi.advanceTimersByTimeAsync(300);
  saver.change(typed(card, { back: "Paris, on the Seine" }), card.deck);
  expect(saver.state).toBe("waiting");
  await vi.advanceTimersByTimeAsync(499);
  expect(await backOf(core, card.id)).toBe("Paris");
  await vi.advanceTimersByTimeAsync(1);
  expect(await backOf(core, card.id)).toBe("Paris, on the Seine");
  expect(saver.state).toBe("saved");
  // Saving again goes from the newer stamp.
  saver.change(typed(card, { back: "Paris!" }), card.deck);
  await vi.advanceTimersByTimeAsync(SAVE_DELAY_MS);
  expect(await backOf(core, card.id)).toBe("Paris!");
  expect(saver.state).toBe("saved");
});

test("flush_saves_at_once_and_nothing_unchanged_is_sent", async () => {
  const { core, card, saver } = await opened();
  const edit = vi.spyOn(core, "editCard");
  await saver.flush();
  expect(edit).not.toHaveBeenCalled();
  saver.change(typed(card, { front: "La France" }), card.deck);
  await saver.flush();
  expect((await core.cardForEdit(card.id))?.front).toBe("La France");
  expect(edit).toHaveBeenCalledTimes(1);
  expect(edit.mock.calls[0]?.[2]).toEqual({ front: "La France" });
  await vi.advanceTimersByTimeAsync(SAVE_DELAY_MS);
  expect(edit).toHaveBeenCalledTimes(1);
});

test("a_move_to_another_deck_is_saved", async () => {
  const { core, card, saver } = await opened();
  const other = await core.createDeck("Rivers", null);
  saver.change(draftOf(card), other);
  await saver.flush();
  expect((await core.cardForEdit(card.id))?.deck).toBe(other);
});

test("a_change_elsewhere_is_never_overwritten_and_mine_can_be_kept", async () => {
  const { core, card, saver } = await opened();
  core.editBack(card.id, "Theirs");
  saver.change(typed(card, { back: "Mine" }), card.deck);
  await vi.advanceTimersByTimeAsync(SAVE_DELAY_MS);
  expect(saver.state).toBe("changedElsewhere");
  expect(saver.theirs?.back).toBe("Theirs");
  expect(await backOf(core, card.id)).toBe("Theirs");
  // Typing on doesn't save over theirs either, nor put the question away.
  saver.change(typed(card, { back: "Mine, still" }), card.deck);
  expect(saver.state).toBe("changedElsewhere");
  await vi.advanceTimersByTimeAsync(SAVE_DELAY_MS * 2);
  expect(await backOf(core, card.id)).toBe("Theirs");
  await saver.keepMine();
  expect(await backOf(core, card.id)).toBe("Mine, still");
  expect(saver.state).toBe("saved");
  expect(saver.theirs).toBeNull();
});

test("theirs_can_be_used_and_saving_goes_on_from_it", async () => {
  const { core, card, saver } = await opened();
  core.editBack(card.id, "Theirs");
  saver.change(typed(card, { front: "Mine" }), card.deck);
  await saver.flush();
  const theirs = saver.useTheirs();
  expect(theirs).toMatchObject({ front: "France", back: "Theirs" });
  expect(saver.state).toBe("saved");
  saver.change({ ...theirs, extra: "Later" }, card.deck);
  await saver.flush();
  expect(await core.cardForEdit(card.id)).toMatchObject({ front: "France", back: "Theirs", extra: "Later" });
});

test("a_card_deleted_elsewhere_is_gone", async () => {
  const { core, card, saver } = await opened();
  core.deleteCard(card.id);
  saver.change(typed(card, { back: "Mine" }), card.deck);
  await saver.flush();
  expect(saver.state).toBe("gone");
});

test("typing_while_the_chosen_deck_is_gone_waits_for_another_deck", async () => {
  const { core, card } = await opened();
  const rivers = await core.createDeck("Rivers", null);
  core.deleteDeck(rivers);
  let reads = 0;
  const gone = new CardSaver(core, card, () => (reads += 1));
  const edit = vi.spyOn(core, "editCard");
  gone.change(typed(card, { back: "Mine" }), rivers);
  await gone.flush();
  expect(gone.state).toBe("deckGone");
  expect(edit).toHaveBeenCalledTimes(1);
  // More typing can't save into that deck: nothing is sent, nothing read again.
  gone.change(typed(card, { back: "Mine, more" }), rivers);
  await vi.advanceTimersByTimeAsync(SAVE_DELAY_MS * 3);
  expect(edit).toHaveBeenCalledTimes(1);
  expect(reads).toBe(1);
  expect(gone.state).toBe("deckGone");
  // Another deck saves the move and the typing together.
  gone.change(typed(card, { back: "Mine, more" }), card.deck);
  await vi.advanceTimersByTimeAsync(SAVE_DELAY_MS);
  expect(await backOf(core, card.id)).toBe("Mine, more");
  expect(gone.state).toBe("saved");
});

test("typing_while_a_move_into_a_gone_deck_is_sent_sends_nothing_more", async () => {
  const { core, card } = await opened();
  const rivers = await core.createDeck("Rivers", null);
  core.deleteDeck(rivers);
  const saver = new CardSaver(core, card);
  const edit = vi.spyOn(core, "editCard");
  saver.change(typed(card, { back: "Mine" }), rivers);
  const sent = saver.flush();
  // Typed while that save is on its way.
  saver.change(typed(card, { back: "Mine, more" }), rivers);
  await sent;
  await vi.advanceTimersByTimeAsync(SAVE_DELAY_MS * 3);
  expect(saver.state).toBe("deckGone");
  expect(edit).toHaveBeenCalledTimes(1);
});

/** `core`'s edits, each taking `ms`; what the spy counts. */
function slowEdits(core: FakeCore, ms: number) {
  const real = core.editCard.bind(core);
  return vi.spyOn(core, "editCard").mockImplementation((...args) => new Promise((done) => setTimeout(done, ms)).then(() => real(...args)));
}

test("a_save_queued_behind_a_move_into_a_gone_deck_sends_nothing_more", async () => {
  const { core, card } = await opened();
  const rivers = await core.createDeck("Rivers", null);
  core.deleteDeck(rivers);
  const edit = slowEdits(core, SAVE_DELAY_MS * 4);
  const saver = new CardSaver(core, card);
  saver.change(typed(card, { back: "Mine" }), rivers);
  void saver.flush();
  await vi.advanceTimersByTimeAsync(0);
  // Typed while the move is slow to answer: its own save queues behind it.
  saver.change(typed(card, { back: "Mine, more" }), rivers);
  await vi.advanceTimersByTimeAsync(SAVE_DELAY_MS * 12);
  expect(saver.state).toBe("deckGone");
  expect(edit).toHaveBeenCalledTimes(1);
});

test("a_move_into_a_gone_deck_already_taken_back_leaves_the_card_saved", async () => {
  const { core, card } = await opened();
  const rivers = await core.createDeck("Rivers", null);
  core.deleteDeck(rivers);
  slowEdits(core, SAVE_DELAY_MS * 4);
  const saver = new CardSaver(core, card);
  saver.change(draftOf(card), rivers);
  void saver.flush();
  await vi.advanceTimersByTimeAsync(0);
  expect(saver.state).toBe("saving");
  // The card's own deck chosen again before the move is refused: nothing is left to save.
  saver.change(draftOf(card), card.deck);
  await vi.advanceTimersByTimeAsync(SAVE_DELAY_MS * 12);
  expect(saver.state).toBe("saved");
});

test("a_failed_save_says_so_and_the_next_change_tries_again", async () => {
  const { core, card, saver } = await opened();
  core.failWrites(true);
  saver.change(typed(card, { back: "Mine" }), card.deck);
  await saver.flush();
  expect(saver.state).toBe("failed");
  core.failWrites(false);
  saver.change(typed(card, { back: "Mine again" }), card.deck);
  await vi.advanceTimersByTimeAsync(SAVE_DELAY_MS);
  expect(await backOf(core, card.id)).toBe("Mine again");
  expect(saver.state).toBe("saved");
});

test("typing_while_a_save_runs_is_saved_after_it", async () => {
  const { core, card, saver } = await opened();
  const save = core.editCard.bind(core);
  const sent: (string | undefined)[] = [];
  vi.spyOn(core, "editCard").mockImplementation(async (id, seen, edit) => {
    sent.push(edit.back);
    if (sent.length === 1) {
      // Typed while the first save is with the core.
      saver.change(typed(card, { back: "Two" }), card.deck);
    }
    return save(id, seen, edit);
  });
  saver.change(typed(card, { back: "One" }), card.deck);
  await saver.flush();
  expect(sent).toEqual(["One"]);
  expect(await backOf(core, card.id)).toBe("One");
  expect(saver.state).toBe("waiting");
  await vi.advanceTimersByTimeAsync(SAVE_DELAY_MS);
  expect(await backOf(core, card.id)).toBe("Two");
  expect(sent).toEqual(["One", "Two"]);
  expect(saver.state).toBe("saved");
});

test("two_saves_in_a_row_run_one_after_the_other", async () => {
  const { core, card, saver } = await opened();
  saver.change(typed(card, { back: "One" }), card.deck);
  const first = saver.flush();
  saver.change(typed(card, { back: "Two" }), card.deck);
  const second = saver.flush();
  await Promise.all([first, second]);
  expect(saver.state).toBe("saved");
  expect(await backOf(core, card.id)).toBe("Two");
});
