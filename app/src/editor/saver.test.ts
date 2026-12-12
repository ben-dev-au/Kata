// SPDX-License-Identifier: AGPL-3.0-or-later
// An open card saves half a second after typing stops, and at once when
// asked (on leaving). A change made elsewhere since it was read is never
// overwritten: the saver stops and says so, and keeps whichever is chosen.
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { EDIT_DELAY_MS, type EditableCard } from "../core/api";
import { FakeCore } from "../core/fake";
import { draftOf, type Draft } from "./draft";
import { LeaveGuard } from "./leave.svelte";
import { CardSaver, RECHECK_MS } from "./saver.svelte";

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

/** The card's back as stored now, without waiting for what is queued. */
function backOf(core: FakeCore, id: string): string | undefined {
  return core.stored(id)?.back;
}

test("saves_half_a_second_after_typing_stops", async () => {
  const { core, card, saver } = await opened();
  expect(EDIT_DELAY_MS).toBe(500);
  saver.change(typed(card, { back: "Pari" }), card.deck);
  await vi.advanceTimersByTimeAsync(300);
  saver.change(typed(card, { back: "Paris, on the Seine" }), card.deck);
  expect(saver.state).toBe("waiting");
  await vi.advanceTimersByTimeAsync(499);
  expect(backOf(core, card.id)).toBe("Paris");
  await vi.advanceTimersByTimeAsync(1);
  expect(backOf(core, card.id)).toBe("Paris, on the Seine");
  expect(saver.state).toBe("saved");
  // Saving again goes from the newer stamp.
  saver.change(typed(card, { back: "Paris!" }), card.deck);
  await vi.advanceTimersByTimeAsync(EDIT_DELAY_MS);
  expect(backOf(core, card.id)).toBe("Paris!");
  expect(saver.state).toBe("saved");
});

test("flush_saves_at_once_and_nothing_unchanged_is_sent", async () => {
  const { core, card, saver } = await opened();
  const edit = vi.spyOn(core, "editCardLater");
  await saver.flush();
  expect(edit).not.toHaveBeenCalled();
  saver.change(typed(card, { front: "La France" }), card.deck);
  await saver.flush();
  expect(core.stored(card.id)?.front).toBe("La France");
  expect(edit).toHaveBeenCalledTimes(1);
  expect(edit.mock.calls[0]?.[3]).toEqual({ front: "La France" });
  await vi.advanceTimersByTimeAsync(EDIT_DELAY_MS);
  expect(edit).toHaveBeenCalledTimes(1);
});

test("the_nice_mark_is_saved_and_a_later_edit_keeps_it_set", async () => {
  const { core, card, saver } = await opened();
  const edit = vi.spyOn(core, "editCardLater");
  saver.change(typed(card, { nice: true }), card.deck);
  saver.change(typed(card, { nice: true, back: "Paris, France" }), card.deck);
  await saver.flush();
  expect(edit.mock.calls.at(-1)?.[3]).toEqual({ back: "Paris, France", nice: true });
  expect((await core.cardForEdit(card.id))?.nice).toBe(true);
});

test("a_move_to_another_deck_is_saved", async () => {
  const { core, card, saver } = await opened();
  const other = await core.createDeck("Rivers", null);
  saver.change(draftOf(card), other);
  await saver.flush();
  expect(core.stored(card.id)?.deck).toBe(other);
});

test("a_change_elsewhere_is_never_overwritten_and_mine_can_be_kept", async () => {
  const { core, card, saver } = await opened();
  core.editBack(card.id, "Theirs");
  saver.change(typed(card, { back: "Mine" }), card.deck);
  await vi.advanceTimersByTimeAsync(EDIT_DELAY_MS);
  expect(saver.state).toBe("changedElsewhere");
  expect(saver.theirs?.back).toBe("Theirs");
  expect(backOf(core, card.id)).toBe("Theirs");
  // Typing on doesn't save over theirs either, nor put the question away.
  saver.change(typed(card, { back: "Mine, still" }), card.deck);
  expect(saver.state).toBe("changedElsewhere");
  await vi.advanceTimersByTimeAsync(EDIT_DELAY_MS * 2);
  expect(backOf(core, card.id)).toBe("Theirs");
  await saver.keepMine();
  expect(backOf(core, card.id)).toBe("Mine, still");
  expect(saver.state).toBe("saved");
  expect(saver.theirs).toBeNull();
});

test("a_change_elsewhere_to_another_field_is_saved_beside_mine", async () => {
  const { core, card, saver } = await opened();
  core.editBack(card.id, "Theirs");
  saver.change(typed(card, { front: "Mine" }), card.deck);
  await saver.flush();
  expect(saver.state).toBe("saved");
  expect(core.stored(card.id)).toMatchObject({ front: "Mine", back: "Theirs" });
  // Never seen here, their back is still met by an edit of it.
  saver.change(typed(card, { front: "Mine", back: "Mine too" }), card.deck);
  await saver.flush();
  expect(saver.state).toBe("changedElsewhere");
  expect(core.stored(card.id)?.back).toBe("Theirs");
});

test("theirs_can_be_used_and_saving_goes_on_from_it", async () => {
  const { core, card, saver } = await opened();
  core.editBack(card.id, "Theirs");
  saver.change(typed(card, { back: "Mine" }), card.deck);
  await saver.flush();
  const theirs = saver.useTheirs();
  expect(theirs).toMatchObject({ front: "France", back: "Theirs" });
  expect(saver.state).toBe("saved");
  saver.change({ ...theirs, extra: "Later" }, card.deck);
  await saver.flush();
  expect(core.stored(card.id)).toMatchObject({ front: "France", back: "Theirs", extra: "Later" });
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
  const edit = vi.spyOn(core, "editCardLater");
  gone.change(typed(card, { back: "Mine" }), rivers);
  await gone.flush();
  expect(gone.state).toBe("deckGone");
  expect(edit).toHaveBeenCalledTimes(1);
  // More typing can't save into that deck: nothing is sent, nothing read again.
  gone.change(typed(card, { back: "Mine, more" }), rivers);
  await vi.advanceTimersByTimeAsync(EDIT_DELAY_MS * 3);
  expect(edit).toHaveBeenCalledTimes(1);
  expect(reads).toBe(1);
  expect(gone.state).toBe("deckGone");
  // Another deck saves the move and the typing together.
  gone.change(typed(card, { back: "Mine, more" }), card.deck);
  await vi.advanceTimersByTimeAsync(EDIT_DELAY_MS);
  expect(backOf(core, card.id)).toBe("Mine, more");
  expect(gone.state).toBe("saved");
});

test("typing_while_a_move_into_a_gone_deck_is_written_sends_nothing_more", async () => {
  const { core, card } = await opened();
  const rivers = await core.createDeck("Rivers", null);
  core.deleteDeck(rivers);
  core.slowWrites(EDIT_DELAY_MS * 4);
  const saver = new CardSaver(core, card);
  const edit = vi.spyOn(core, "editCardLater");
  saver.change(typed(card, { back: "Mine" }), rivers);
  void saver.flush();
  await vi.advanceTimersByTimeAsync(0);
  // Typed while the move is slow to be written: it waits behind it.
  saver.change(typed(card, { back: "Mine, more" }), rivers);
  await vi.advanceTimersByTimeAsync(EDIT_DELAY_MS * 12);
  expect(saver.state).toBe("deckGone");
  const sent = edit.mock.calls.length;
  saver.change(typed(card, { back: "Mine, more still" }), rivers);
  await vi.advanceTimersByTimeAsync(EDIT_DELAY_MS * 3);
  expect(edit).toHaveBeenCalledTimes(sent);
  expect(backOf(core, card.id)).toBe("Paris");
});

test("a_move_into_a_gone_deck_already_taken_back_leaves_the_card_saved", async () => {
  const { core, card } = await opened();
  const rivers = await core.createDeck("Rivers", null);
  core.deleteDeck(rivers);
  core.slowWrites(EDIT_DELAY_MS * 4);
  const saver = new CardSaver(core, card);
  saver.change(draftOf(card), rivers);
  void saver.flush();
  await vi.advanceTimersByTimeAsync(0);
  expect(saver.state).toBe("saving");
  // The card's own deck chosen again before the move is refused: nothing is left to save.
  saver.change(draftOf(card), card.deck);
  await vi.advanceTimersByTimeAsync(EDIT_DELAY_MS * 12);
  expect(saver.state).toBe("saved");
  expect(core.stored(card.id)?.deck).toBe(card.deck);
});

test("typing_taken_back_before_it_is_written_leaves_the_card_as_it_was", async () => {
  const { core, card, saver } = await opened();
  saver.change(typed(card, { back: "Pari" }), card.deck);
  await saver.flush();
  expect(backOf(core, card.id)).toBe("Pari");
  core.slowWrites(EDIT_DELAY_MS);
  saver.change(typed(card, { back: "Paris, on" }), card.deck);
  // Back to what is saved, before the core says the last edit is written.
  saver.change(typed(card, { back: "Pari" }), card.deck);
  await vi.advanceTimersByTimeAsync(EDIT_DELAY_MS * 4);
  expect(backOf(core, card.id)).toBe("Pari");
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
  await vi.advanceTimersByTimeAsync(EDIT_DELAY_MS);
  expect(backOf(core, card.id)).toBe("Mine again");
  expect(saver.state).toBe("saved");
});

test("try_again_after_a_failed_save_saves_with_no_new_change", async () => {
  const { core, card, saver } = await opened();
  core.failWrites(true);
  saver.change(typed(card, { back: "Mine" }), card.deck);
  await saver.flush();
  expect(saver.state).toBe("failed");
  core.failWrites(false);
  // "Try again" saves at once.
  await saver.flush();
  expect(backOf(core, card.id)).toBe("Mine");
  expect(saver.state).toBe("saved");
});

test("leaving_without_saving_drops_the_change_the_core_still_holds", async () => {
  const { core, card, saver } = await opened();
  core.failWrites(true);
  saver.change(typed(card, { back: "Mine" }), card.deck);
  await saver.flush();
  expect(saver.state).toBe("failed");
  new LeaveGuard(saver).leaveAnyway();
  await vi.advanceTimersByTimeAsync(0);
  core.failWrites(false);
  // Trying an answer again, or quitting, writes whatever is still queued.
  await core.retryWrites();
  await core.drain();
  expect(backOf(core, card.id)).toBe("Paris");
  expect(await core.settleWrites()).toEqual({ saving: false, failed: null, gone: [] });
});

test("typing_while_a_save_runs_is_saved_after_it", async () => {
  const { core, card, saver } = await opened();
  core.slowWrites(100);
  saver.change(typed(card, { back: "One" }), card.deck);
  const first = saver.flush();
  await vi.advanceTimersByTimeAsync(50);
  // Typed while the first save is being written.
  saver.change(typed(card, { back: "Two" }), card.deck);
  await vi.advanceTimersByTimeAsync(EDIT_DELAY_MS * 2);
  await first;
  expect(backOf(core, card.id)).toBe("Two");
  expect(saver.state).toBe("saved");
});

test("a_change_is_queued_at_once_and_written_by_the_core_after_the_window_goes", async () => {
  const { core, card, saver } = await opened();
  saver.change(typed(card, { back: "Mine" }), card.deck);
  saver.dispose();
  await vi.advanceTimersByTimeAsync(0);
  // Quitting writes what is queued at once.
  await core.drain();
  expect(backOf(core, card.id)).toBe("Mine");
});

test("two_saves_in_a_row_run_one_after_the_other", async () => {
  const { core, card, saver } = await opened();
  saver.change(typed(card, { back: "One" }), card.deck);
  const first = saver.flush();
  saver.change(typed(card, { back: "Two" }), card.deck);
  const second = saver.flush();
  await Promise.all([first, second]);
  expect(saver.state).toBe("saved");
  expect(backOf(core, card.id)).toBe("Two");
});

test("leaving_without_saving_keeps_another_windows_edits_of_the_card", async () => {
  const { core, card, saver: mine } = await opened();
  mine.change(typed(card, { back: "One" }), card.deck);
  await mine.flush();
  // Another window, opened before that save, edits the same card.
  const theirs = new CardSaver(core, card);
  const real = core.settleEdit.bind(core);
  const asked = vi.spyOn(core, "settleEdit");
  // A watch that asks again and again without waiting would never end: stop it.
  asked.mockImplementation((id, editor) => (asked.mock.calls.length > 20 ? Promise.reject(new Error("asked too often")) : real(id, editor)));
  theirs.change({ ...draftOf(card), front: "Theirs" }, card.deck);
  mine.change(typed(card, { back: "Two" }), card.deck);
  await vi.advanceTimersByTimeAsync(0);
  const queued = vi.spyOn(core, "editCardLater");
  await mine.discard();
  await vi.advanceTimersByTimeAsync(EDIT_DELAY_MS * 2);
  expect(asked.mock.calls.length).toBeLessThanOrEqual(5);
  expect(theirs.state).toBe("saved");
  expect(core.stored(card.id)).toMatchObject({ front: "Theirs", back: "One" });
  // Their edit stayed queued: it was never dropped and sent again.
  expect(queued).not.toHaveBeenCalled();
});

test("two_windows_from_one_read_keep_their_own_edits_when_one_leaves_without_saving", async () => {
  const { core, card, saver: mine } = await opened();
  // Both windows read the card at once and edit it: the core keeps each
  // window's edit apart, so leaving drops only the leaving window's.
  const theirs = new CardSaver(core, card);
  const real = core.settleEdit.bind(core);
  const asked = vi.spyOn(core, "settleEdit");
  asked.mockImplementation((id, editor) => (asked.mock.calls.length > 20 ? Promise.reject(new Error("asked too often")) : real(id, editor)));
  theirs.change(typed(card, { front: "Theirs" }), card.deck);
  await vi.advanceTimersByTimeAsync(0);
  mine.change(typed(card, { back: "Mine" }), card.deck);
  await vi.advanceTimersByTimeAsync(0);
  await mine.discard();
  await vi.advanceTimersByTimeAsync(EDIT_DELAY_MS * 2);
  expect(asked.mock.calls.length).toBeLessThanOrEqual(5);
  expect(theirs.state).toBe("saved");
  expect(core.stored(card.id)).toMatchObject({ front: "Theirs", back: "Paris" });
});

test("a_save_refused_while_another_cards_failed_edit_held_the_queue_shows_saved_once_that_edit_is_dropped", async () => {
  const { core, card, saver: mine } = await opened();
  const [otherId] = await core.addCards(card.deck, [{ kind: "basic", front: "Spain", back: "Madrid", extra: "", choices: [] }]);
  const other = await core.cardForEdit(otherId ?? "");
  if (!other) throw new Error("no card");
  // Another window edits another card, queued behind this one's failed edit.
  const theirs = new CardSaver(core, other);
  core.failWrites(true);
  mine.change(typed(card, { back: "Mine" }), card.deck);
  await vi.advanceTimersByTimeAsync(0);
  theirs.change(typed(other, { back: "Theirs" }), other.deck);
  await vi.advanceTimersByTimeAsync(EDIT_DELAY_MS * 2);
  expect(mine.state).toBe("failed");
  expect(theirs.state).toBe("failed");
  core.failWrites(false);
  // Leaving without saving drops the failed head, and the queue goes on.
  await mine.discard();
  await vi.advanceTimersByTimeAsync(EDIT_DELAY_MS + RECHECK_MS);
  expect(backOf(core, other.id)).toBe("Theirs");
  expect(theirs.state).toBe("saved");
});

test("a_saver_left_while_the_queue_waits_on_a_failed_write_stops_asking_after_it", async () => {
  const { core, card, saver } = await opened();
  core.failWrites(true);
  saver.change(typed(card, { back: "Mine" }), card.deck);
  await vi.advanceTimersByTimeAsync(EDIT_DELAY_MS * 2);
  expect(saver.state).toBe("failed");
  const asked = vi.spyOn(core, "settleEdit");
  await vi.advanceTimersByTimeAsync(RECHECK_MS * 3);
  // Still watched while shown, in case another window lets the queue go on.
  expect(asked.mock.calls.length).toBeGreaterThanOrEqual(2);
  saver.dispose();
  asked.mockClear();
  await vi.advanceTimersByTimeAsync(RECHECK_MS * 5);
  expect(asked).not.toHaveBeenCalled();
});
