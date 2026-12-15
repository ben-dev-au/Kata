// SPDX-License-Identifier: AGPL-3.0-or-later
import { Channel, invoke } from "@tauri-apps/api/core";
import {
  CoreError,
  EVERY_CAPABILITY,
  type SyncStatus,
  type RewindDone,
  type RewindPoint,
  type RewindPreview,
  type RewindProgress,
  type RewindReport,
  type UnusedImages,
  type BackupInfo,
  type LibraryInfo,
  type RestoredLibrary,
  type Stats,
  type Accents,
  type AppInfo,
  type Archived,
  type Connections,
  type DraftCard,
  type DraftCounts,
  type Installed,
  type KeepCounts,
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
  type ImportId,
  type ImportPlan,
  type ImportRun,
  type PlanOptions,
  type Workload,
} from "./api";

import errorKinds from "./error-kinds.json";

/** Every kind of error a command can send: the core's tests check this list against its own. */
const KINDS: ReadonlySet<string> = new Set(errorKinds);

function isDetail(value: unknown): value is CoreErrorDetail {
  return typeof value === "object" && value !== null && KINDS.has(String((value as { kind?: unknown }).kind));
}

/** Call a command, turning the core's errors into `CoreError`. */
async function call<T>(command: string, args?: Record<string, unknown> | Uint8Array, headers?: Record<string, string>): Promise<T> {
  try {
    return await invoke<T>(command, args, headers === undefined ? undefined : { headers });
  } catch (error) {
    throw new CoreError(isDetail(error) ? error : { kind: "failed", message: String(error) });
  }
}

/** A chosen file goes to the core in pieces this size, so a large one never sits whole in memory. */
const IMPORT_CHUNK = 8 * 1024 * 1024;

/** The header a chunk names its import by, as the core reads it. */
const IMPORT_HEADER = "kata-import";

/** What the window hears from other apps through Connections. */
type Elsewhere = { kind: "changed" } | { kind: "browse"; query: string; card: string | null };

export class TauriCore implements CoreApi {
  readonly capabilities = EVERY_CAPABILITY;
  /** Told when another app changes the library. */
  readonly #elsewhere = new Set<() => void>();
  readonly #browseAsked = new Set<(query: string, card: string | null) => void>();
  #watching = false;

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

  stats(day: Day): Promise<Stats> {
    return call("stats", { day });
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

  async importFile(file: File, sent?: (bytes: number) => void): Promise<ImportId> {
    const id = await call<ImportId>("import_begin", { name: file.name, size: file.size });
    try {
      for (let at = 0; at < file.size; at += IMPORT_CHUNK) {
        const end = Math.min(file.size, at + IMPORT_CHUNK);
        const bytes = new Uint8Array(await file.slice(at, end).arrayBuffer());
        await call<undefined>("import_chunk", bytes, { [IMPORT_HEADER]: String(id) });
        sent?.(end);
      }
    } catch (error) {
      await call<undefined>("import_forget", { id }).catch(() => undefined);
      throw error;
    }
    return id;
  }

  importDropped(): Promise<ImportId | null> {
    return call("import_dropped");
  }

  importText(text: string): Promise<ImportId> {
    return call("import_text", { text });
  }

  importPlan(id: ImportId, options: PlanOptions): Promise<ImportPlan> {
    return call("import_plan", { id, options });
  }

  importStart(id: ImportId, version: number): Promise<void> {
    return call("import_start", { id, version });
  }

  importProgress(id: ImportId): Promise<ImportRun> {
    return call("import_progress", { id });
  }

  importStop(id: ImportId): Promise<void> {
    return call("import_stop", { id });
  }

  importForget(id: ImportId): Promise<void> {
    return call("import_forget", { id });
  }

  mediaText(name: string): Promise<string> {
    return call("media_text", { name });
  }

  syncStatus(): Promise<SyncStatus> {
    return call("sync_status");
  }

  syncChoose(): Promise<SyncStatus> {
    return call("sync_choose");
  }

  syncIcloud(): Promise<SyncStatus | null> {
    return call("sync_icloud");
  }

  firstLaunch(): Promise<boolean> {
    return call("first_launch");
  }

  syncDeviceOnly(): Promise<SyncStatus> {
    return call("sync_device_only");
  }

  syncNow(): Promise<void> {
    return call("sync_now");
  }

  syncUseFolder(): Promise<void> {
    return call("sync_use_folder");
  }

  rewindPoints(): Promise<RewindPoint[]> {
    return call("rewind_points");
  }

  rewindPreview(point: string): Promise<RewindPreview> {
    return call("rewind_preview", { point });
  }

  rewind(point: string): Promise<RewindReport> {
    return call("rewind", { point });
  }

  rewindProgress(): Promise<RewindProgress | null> {
    return call("rewind_progress");
  }

  rewinds(): Promise<RewindDone[]> {
    return call("rewinds");
  }

  unusedMedia(): Promise<UnusedImages> {
    return call("unused_media");
  }

  removeUnused(): Promise<number> {
    return call("remove_unused");
  }

  exportLibrary(): Promise<string | null> {
    return call("export_library");
  }

  backups(): Promise<BackupInfo[]> {
    return call("backups");
  }

  restoreBackup(id: string): Promise<RestoredLibrary> {
    return call("restore_backup", { id });
  }

  libraries(): Promise<LibraryInfo[]> {
    return call("libraries");
  }

  openLibrary(id: string): Promise<void> {
    return call("open_library", { id });
  }

  rustfmt(code: string, width: 60 | 80 | 100): Promise<RustfmtOutcome> {
    return call("rustfmt", { code, width });
  }

  previewCard(card: CardInput): Promise<CardPreview> {
    return call("preview_card", { card });
  }

  onChangedElsewhere(listener: () => void): () => void {
    this.#elsewhere.add(listener);
    this.#watch();
    return () => {
      this.#elsewhere.delete(listener);
    };
  }

  onBrowseAsked(listener: (query: string, card: string | null) => void): () => void {
    this.#browseAsked.add(listener);
    this.#watch();
    return () => {
      this.#browseAsked.delete(listener);
    };
  }

  /** Opens the channel other apps' changes come by, once. */
  #watch(): void {
    if (this.#watching) return;
    this.#watching = true;
    // A channel opened by a command of Kata's own: the window needs no
    // permission to listen beyond Kata's commands.
    const channel = new Channel<Elsewhere>();
    channel.onmessage = (event) => {
      if (event.kind === "changed") {
        for (const told of this.#elsewhere) told();
      } else {
        for (const told of this.#browseAsked) told(event.query, event.card);
      }
    };
    call("watch_library", { onEvent: channel }).catch(() => {
      // Without it the window still reads again on focus; the next listener asks again.
      this.#watching = false;
    });
  }

  connections(): Promise<Connections | null> {
    return call("connections_get");
  }

  setConnections(on: boolean, port: number, allowed: string[]): Promise<Connections> {
    return call("connections_set", { on, port, allowed });
  }

  newConnectionsKey(): Promise<Connections> {
    return call("connections_new_key");
  }

  installCli(): Promise<Installed> {
    return call("install_cli");
  }

  draftCounts(): Promise<DraftCounts> {
    return call("draft_counts");
  }

  draftIds(): Promise<string[]> {
    return call("draft_ids");
  }

  draftCards(ids: string[]): Promise<DraftCard[]> {
    return call("draft_cards", { ids });
  }

  keepCards(ids: string[], shown: Record<string, string>): Promise<KeepCounts> {
    return call("keep_cards", { ids, shown });
  }

  discardCards(ids: string[], shown: Record<string, string>): Promise<KeepCounts> {
    return call("discard_cards", { ids, shown });
  }
}
