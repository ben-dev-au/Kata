// SPDX-License-Identifier: AGPL-3.0-or-later
import { invoke } from "@tauri-apps/api/core";
import {
  CoreError,
  type Accents,
  type AppInfo,
  type Archived,
  type BrowsePage,
  type BrowseQuery,
  type CardEdit,
  type CardInput,
  type CardPreview,
  type RustfmtOutcome,
  type CardView,
  type CollectionSummary,
  type CoreApi,
  type CoreErrorDetail,
  type Day,
  type DeckList,
  type DeckSummary,
  type DeleteCounts,
  type Deleted,
  type EntityRef,
  type NextDue,
  type EditableCard,
  type EditOutcome,
  type Grade,
  type PromptRef,
  type Queued,
  type SettledEdit,
  type OpeningNotice,
  type Unsaved,
  type WriteState,
  type Scope,
  type StudyMode,
  type StudyPage,
  type StudyPrompt,
  type StudyQuery,
  type Today,
  type TypedVerdict,
  type Workload,
} from "./api";

import errorKinds from "./error-kinds.json";

/** Every kind of error a command can send: the core's tests check this list against its own. */
const KINDS: ReadonlySet<string> = new Set(errorKinds);

function isDetail(value: unknown): value is CoreErrorDetail {
  return typeof value === "object" && value !== null && KINDS.has(String((value as { kind?: unknown }).kind));
}

/** Call a command, turning the core's errors into `CoreError`. */
async function call<T>(command: string, args?: Record<string, unknown> | Uint8Array): Promise<T> {
  try {
    return await invoke<T>(command, args);
  } catch (error) {
    throw new CoreError(isDetail(error) ? error : { kind: "failed", message: String(error) });
  }
}

export class TauriCore implements CoreApi {
  appInfo(): Promise<AppInfo> {
    return call("app_info");
  }

  decks(day: Day): Promise<DeckList> {
    return call("decks", { day });
  }

  hiddenDecks(day: Day): Promise<DeckSummary[]> {
    return call("hidden_decks", { day });
  }

  collections(): Promise<CollectionSummary[]> {
    return call("collections");
  }

  browse(query: BrowseQuery, after: string | null, limit: number): Promise<BrowsePage> {
    return call("browse", { query, after, limit });
  }

  browseAt(query: BrowseQuery, index: number, limit: number): Promise<BrowsePage> {
    return call("browse_at", { query, index, limit });
  }

  card(id: string): Promise<CardView | null> {
    return call("card", { id });
  }

  createDeck(name: string, collection: string | null): Promise<string> {
    return call("create_deck", { name, collection });
  }

  createCollection(name: string): Promise<string> {
    return call("create_collection", { name });
  }

  renameDeck(id: string, name: string): Promise<void> {
    return call("rename_deck", { id, name });
  }

  moveDeck(id: string, parent: string | null, collection: string | null): Promise<void> {
    return call("move_deck", { id, parent, collection });
  }

  setArchived(kind: "deck" | "collection", id: string, archived: boolean): Promise<void> {
    return call("set_archived", { kind, id, archived });
  }

  deleteCounts(id: string): Promise<DeleteCounts> {
    return call("delete_counts", { id });
  }

  deleteTree(id: string): Promise<DeleteCounts> {
    return call("delete_tree", { id });
  }

  archived(): Promise<Archived[]> {
    return call("archived");
  }

  recentlyDeleted(): Promise<Deleted[]> {
    return call("recently_deleted");
  }

  restoreDeleted(what: EntityRef): Promise<void> {
    return call("restore_deleted", { kind: what.kind, id: what.id });
  }

  study(query: StudyQuery, after: string | null, limit: number): Promise<StudyPage> {
    return call("study", { query, after, limit });
  }

  today(day: Day): Promise<Today> {
    return call("today", { day });
  }

  catchingUp(day: Day): Promise<number | null> {
    return call("catching_up", { day });
  }

  workload(): Promise<Workload> {
    return call("workload", {});
  }

  setSetting(name: string, value: string): Promise<void> {
    return call("set_setting", { name, value });
  }

  setDeckCourse(deck: string, change: { assessments?: string[]; nice?: boolean }): Promise<void> {
    return call("set_deck_course", { deck, assessments: change.assessments ?? null, nice: change.nice ?? null });
  }


  review(prompt: PromptRef, grade: Grade, mode: StudyMode, durationMs: number): Promise<Queued> {
    return call("review", { prompt, grade, mode, durationMs });
  }

  retract(ticket: string): Promise<void> {
    return call("retract", { ticket });
  }

  settleWrites(): Promise<WriteState> {
    return call("settle_writes");
  }

  retryWrites(): Promise<void> {
    return call("retry_writes");
  }

  quitHeld(): Promise<Unsaved> {
    return call("quit_held");
  }

  retryQuit(): Promise<Unsaved | null> {
    return call("retry_quit");
  }

  quitAnyway(): Promise<void> {
    return call("quit_anyway");
  }

  openingNotices(): Promise<OpeningNotice[]> {
    return call("opening_notices");
  }

  keptWritten(): Promise<OpeningNotice[]> {
    return call("kept_written");
  }

  checkTyped(prompt: PromptRef, given: string, accents: Accents): Promise<TypedVerdict> {
    return call("check_typed", { prompt, given, accents });
  }

  nextDue(scope: Scope, day: Day): Promise<NextDue | null> {
    return call("next_due", { scope, day });
  }

  launched(): Promise<void> {
    return call("launched");
  }

  addCards(deck: string, cards: CardInput[]): Promise<string[]> {
    return call("add_cards", { deck, cards });
  }

  cardForEdit(id: string): Promise<EditableCard | null> {
    return call("card_for_edit", { id });
  }

  editCard(id: string, seen: string, edit: CardEdit): Promise<EditOutcome> {
    return call("edit_card", { id, seen, edit });
  }

  editCardLater(id: string, editor: string, seen: string, edit: CardEdit): Promise<number> {
    return call("edit_card_later", { id, editor, seen, edit });
  }

  settleEdit(id: string, editor: string): Promise<SettledEdit | null> {
    return call("settle_edit", { id, editor });
  }

  flushEdit(id: string, editor: string): Promise<SettledEdit | null> {
    return call("flush_edit", { id, editor });
  }

  discardEdit(id: string, editor: string): Promise<void> {
    return call("discard_edit", { id, editor });
  }

  /** The image goes as the raw body: as JSON, 20 MB would be a list of 20 million numbers. */
  addMedia(bytes: Uint8Array): Promise<string> {
    return call("add_media", bytes);
  }

  setDeckLanguage(deck: string, language: string): Promise<void> {
    return call("set_deck_language", { deck, language });
  }

  studyCard(id: string, mode: StudyMode): Promise<StudyPrompt[]> {
    return call("study_card", { id, mode });
  }

  async clangFormat(): Promise<Uint8Array | null> {
    const bytes = new Uint8Array(await call<ArrayBuffer>("clang_format"));
    return bytes.length === 0 ? null : bytes;
  }

  keepClangFormat(bytes: Uint8Array): Promise<void> {
    return call("keep_clang_format", bytes);
  }

  rustfmt(code: string, width: 60 | 80 | 100): Promise<RustfmtOutcome> {
    return call("rustfmt", { code, width });
  }

  previewCard(card: CardInput): Promise<CardPreview> {
    return call("preview_card", { card });
  }
}
