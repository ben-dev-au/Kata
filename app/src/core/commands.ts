// SPDX-License-Identifier: AGPL-3.0-or-later
// The core reached by its commands: every CoreApi method as the command the
// core names it by, sent through `Send`. The apps send by Tauri's IPC
// (`TauriCore`); the web demo by its worker (`WasmCore`). One mapping, so
// both name every command alike.
import {
  CoreError,
  type Capabilities,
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
  type CardAs,
  type CardRow,
  type RowTag,
  type ImportPlan,
  type ImportNotes,
  type NotesOf,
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

/** A command's failure as the screens read it: the core's own error, or `failed` with its words. */
export function asCoreError(error: unknown): CoreError {
  return new CoreError(isDetail(error) ? error : { kind: "failed", message: String(error) });
}

/** Sends one command, resolving to its answer or rejecting with a `CoreError`. */
export type Send = <T>(command: string, args?: Record<string, unknown> | Uint8Array, headers?: Record<string, string>) => Promise<T>;

/** A chosen file goes to the core in pieces this size, so a large one never sits whole in memory. */
const IMPORT_CHUNK = 8 * 1024 * 1024;

/** The header a chunk names its import by, as the core reads it. */
const IMPORT_HEADER = "kata-import";

export class CommandCore implements CoreApi {
  constructor(
    /** How a command reaches the core: Tauri's IPC, or the demo's worker. */
    protected readonly send: Send,
    readonly capabilities: Capabilities,
  ) {}

  appInfo(): Promise<AppInfo> {
    return this.send("app_info");
  }

  decks(day: Day): Promise<DeckList> {
    return this.send("decks", { day });
  }

  hiddenDecks(day: Day): Promise<DeckSummary[]> {
    return this.send("hidden_decks", { day });
  }

  collections(): Promise<CollectionSummary[]> {
    return this.send("collections");
  }

  browse(query: BrowseQuery, after: string | null, limit: number): Promise<BrowsePage> {
    return this.send("browse", { query, after, limit });
  }

  browseAt(query: BrowseQuery, index: number, limit: number): Promise<BrowsePage> {
    return this.send("browse_at", { query, index, limit });
  }

  tagsUsed(deck: string | null): Promise<string[]> {
    return this.send("tags_used", { deck });
  }

  card(id: string): Promise<CardView | null> {
    return this.send("card", { id });
  }

  createDeck(name: string, collection: string | null): Promise<string> {
    return this.send("create_deck", { name, collection });
  }

  createCollection(name: string): Promise<string> {
    return this.send("create_collection", { name });
  }

  renameDeck(id: string, name: string): Promise<void> {
    return this.send("rename_deck", { id, name });
  }

  renameCollection(id: string, name: string): Promise<void> {
    return this.send("rename_collection", { id, name });
  }

  moveDecks(ids: readonly string[], parent: string | null, collection: string | null): Promise<void> {
    return this.send("move_decks", { ids, parent, collection });
  }

  moveDecksToNew(ids: readonly string[], name: string): Promise<string> {
    return this.send("move_decks_to_new", { ids, name });
  }

  archiveDecks(ids: readonly string[]): Promise<void> {
    return this.send("archive_decks", { ids });
  }

  setArchived(kind: "deck" | "collection", id: string, archived: boolean): Promise<void> {
    return this.send("set_archived", { kind, id, archived });
  }

  deleteCounts(ids: readonly string[]): Promise<DeleteCounts> {
    return this.send("delete_counts", { ids });
  }

  deleteDecks(ids: readonly string[]): Promise<DeleteCounts> {
    return this.send("delete_decks", { ids });
  }

  collectionCounts(id: string): Promise<DeleteCounts> {
    return this.send("collection_counts", { id });
  }

  deleteCollection(id: string, keepDecks: boolean): Promise<DeleteCounts> {
    return this.send("delete_collection", { id, keepDecks });
  }

  archived(): Promise<Archived[]> {
    return this.send("archived");
  }

  recentlyDeleted(): Promise<Deleted[]> {
    return this.send("recently_deleted");
  }

  restoreDeleted(what: EntityRef): Promise<void> {
    return this.send("restore_deleted", { kind: what.kind, id: what.id });
  }

  study(query: StudyQuery, after: string | null, limit: number): Promise<StudyPage> {
    return this.send("study", { query, after, limit });
  }

  today(day: Day): Promise<Today> {
    return this.send("today", { day });
  }

  catchingUp(day: Day): Promise<number | null> {
    return this.send("catching_up", { day });
  }

  workload(): Promise<Workload> {
    return this.send("workload", {});
  }

  stats(day: Day): Promise<Stats> {
    return this.send("stats", { day });
  }

  setSetting(name: string, value: string): Promise<void> {
    return this.send("set_setting", { name, value });
  }

  setDeckCourse(deck: string, change: { assessments?: string[]; nice?: boolean }): Promise<void> {
    return this.send("set_deck_course", { deck, assessments: change.assessments ?? null, nice: change.nice ?? null });
  }


  review(prompt: PromptRef, grade: Grade, mode: StudyMode, durationMs: number): Promise<Queued> {
    return this.send("review", { prompt, grade, mode, durationMs });
  }

  retract(ticket: string): Promise<void> {
    return this.send("retract", { ticket });
  }

  settleWrites(): Promise<WriteState> {
    return this.send("settle_writes");
  }

  retryWrites(): Promise<void> {
    return this.send("retry_writes");
  }

  quitHeld(): Promise<Unsaved> {
    return this.send("quit_held");
  }

  retryQuit(): Promise<Unsaved | null> {
    return this.send("retry_quit");
  }

  quitAnyway(): Promise<void> {
    return this.send("quit_anyway");
  }

  openingNotices(): Promise<OpeningNotice[]> {
    return this.send("opening_notices");
  }

  keptWritten(): Promise<OpeningNotice[]> {
    return this.send("kept_written");
  }

  checkTyped(prompt: PromptRef, given: string, accents: Accents): Promise<TypedVerdict> {
    return this.send("check_typed", { prompt, given, accents });
  }

  nextDue(scope: Scope, day: Day): Promise<NextDue | null> {
    return this.send("next_due", { scope, day });
  }

  launched(): Promise<void> {
    return this.send("launched");
  }

  addCards(deck: string, cards: CardInput[]): Promise<string[]> {
    return this.send("add_cards", { deck, cards });
  }

  cardForEdit(id: string): Promise<EditableCard | null> {
    return this.send("card_for_edit", { id });
  }

  editCard(id: string, seen: string, edit: CardEdit): Promise<EditOutcome> {
    return this.send("edit_card", { id, seen, edit });
  }

  suspendCard(id: string, on: boolean): Promise<void> {
    return this.send("suspend_card", { id, on });
  }

  editCardLater(id: string, editor: string, seen: string, edit: CardEdit): Promise<number> {
    return this.send("edit_card_later", { id, editor, seen, edit });
  }

  settleEdit(id: string, editor: string): Promise<SettledEdit | null> {
    return this.send("settle_edit", { id, editor });
  }

  flushEdit(id: string, editor: string): Promise<SettledEdit | null> {
    return this.send("flush_edit", { id, editor });
  }

  discardEdit(id: string, editor: string): Promise<void> {
    return this.send("discard_edit", { id, editor });
  }

  /** The image goes as the raw body: as JSON, 20 MB would be a list of 20 million numbers. */
  addMedia(bytes: Uint8Array): Promise<string> {
    return this.send("add_media", bytes);
  }

  setDeckLanguage(deck: string, language: string): Promise<void> {
    return this.send("set_deck_language", { deck, language });
  }

  studyCard(id: string, mode: StudyMode): Promise<StudyPrompt[]> {
    return this.send("study_card", { id, mode });
  }

  async clangFormat(): Promise<Uint8Array | null> {
    const bytes = new Uint8Array(await this.send<ArrayBuffer>("clang_format"));
    return bytes.length === 0 ? null : bytes;
  }

  keepClangFormat(bytes: Uint8Array): Promise<void> {
    return this.send("keep_clang_format", bytes);
  }

  async importFile(file: File, sent?: (bytes: number) => void): Promise<ImportId> {
    const id = await this.send<ImportId>("import_begin", { name: file.name, size: file.size });
    try {
      for (let at = 0; at < file.size; at += IMPORT_CHUNK) {
        const end = Math.min(file.size, at + IMPORT_CHUNK);
        const bytes = new Uint8Array(await file.slice(at, end).arrayBuffer());
        await this.send<undefined>("import_chunk", bytes, { [IMPORT_HEADER]: String(id) });
        sent?.(end);
      }
    } catch (error) {
      await this.send<undefined>("import_forget", { id }).catch(() => undefined);
      throw error;
    }
    return id;
  }

  importDropped(): Promise<ImportId | null> {
    return this.send("import_dropped");
  }

  importText(text: string): Promise<ImportId> {
    return this.send("import_text", { text });
  }

  importPlan(id: ImportId, options: PlanOptions): Promise<ImportPlan> {
    return this.send("import_plan", { id, options });
  }

  importRows(id: ImportId, path: string[], from: number, count: number): Promise<CardRow[]> {
    return this.send("import_cards", { id, path, from, count });
  }

  importCard(id: ImportId, path: string[], key: string): Promise<CardAs | null> {
    return this.send("import_card", { id, path, key });
  }

  importNotes(id: ImportId, of: NotesOf, from: number, count: number): Promise<ImportNotes> {
    return this.send("import_notes", { id, of, from, count });
  }

  importTags(id: ImportId, path: string[], card: string | null): Promise<RowTag[]> {
    return this.send("import_tags", { id, path, card });
  }

  importStart(id: ImportId, version: number): Promise<void> {
    return this.send("import_start", { id, version });
  }

  importProgress(id: ImportId): Promise<ImportRun> {
    return this.send("import_progress", { id });
  }

  importStop(id: ImportId): Promise<void> {
    return this.send("import_stop", { id });
  }

  importForget(id: ImportId): Promise<void> {
    return this.send("import_forget", { id });
  }

  mediaText(name: string): Promise<string> {
    return this.send("media_text", { name });
  }

  syncStatus(): Promise<SyncStatus> {
    return this.send("sync_status");
  }

  syncChoose(): Promise<SyncStatus> {
    return this.send("sync_choose");
  }

  syncIcloud(): Promise<SyncStatus | null> {
    return this.send("sync_icloud");
  }

  firstLaunch(): Promise<boolean> {
    return this.send("first_launch");
  }

  syncDeviceOnly(): Promise<SyncStatus> {
    return this.send("sync_device_only");
  }

  syncNow(): Promise<void> {
    return this.send("sync_now");
  }

  syncUseFolder(): Promise<void> {
    return this.send("sync_use_folder");
  }

  rewindPoints(): Promise<RewindPoint[]> {
    return this.send("rewind_points");
  }

  rewindPreview(point: string): Promise<RewindPreview> {
    return this.send("rewind_preview", { point });
  }

  rewind(point: string): Promise<RewindReport> {
    return this.send("rewind", { point });
  }

  rewindProgress(): Promise<RewindProgress | null> {
    return this.send("rewind_progress");
  }

  rewinds(): Promise<RewindDone[]> {
    return this.send("rewinds");
  }

  unusedMedia(): Promise<UnusedImages> {
    return this.send("unused_media");
  }

  removeUnused(): Promise<number> {
    return this.send("remove_unused");
  }

  exportLibrary(): Promise<string | null> {
    return this.send("export_library");
  }

  backups(): Promise<BackupInfo[]> {
    return this.send("backups");
  }

  restoreBackup(id: string): Promise<RestoredLibrary> {
    return this.send("restore_backup", { id });
  }

  libraries(): Promise<LibraryInfo[]> {
    return this.send("libraries");
  }

  openLibrary(id: string): Promise<void> {
    return this.send("open_library", { id });
  }

  rustfmt(code: string, width: 60 | 80 | 100): Promise<RustfmtOutcome> {
    return this.send("rustfmt", { code, width });
  }

  previewCard(card: CardInput): Promise<CardPreview> {
    return this.send("preview_card", { card });
  }

  /** Other apps' changes reach only the apps; elsewhere there are none to hear. */
  onChangedElsewhere(listener: () => void): () => void {
    void listener;
    return () => undefined;
  }

  onBrowseAsked(listener: (query: string, card: string | null) => void): () => void {
    void listener;
    return () => undefined;
  }

  connections(): Promise<Connections | null> {
    return this.send("connections_get");
  }

  setConnections(on: boolean, port: number, allowed: string[]): Promise<Connections> {
    return this.send("connections_set", { on, port, allowed });
  }

  newConnectionsKey(): Promise<Connections> {
    return this.send("connections_new_key");
  }

  installCli(): Promise<Installed> {
    return this.send("install_cli");
  }

  draftCounts(): Promise<DraftCounts> {
    return this.send("draft_counts");
  }

  draftIds(): Promise<string[]> {
    return this.send("draft_ids");
  }

  draftCards(ids: string[]): Promise<DraftCard[]> {
    return this.send("draft_cards", { ids });
  }

  keepCards(ids: string[], shown: Record<string, string>): Promise<KeepCounts> {
    return this.send("keep_cards", { ids, shown });
  }

  discardCards(ids: string[], shown: Record<string, string>): Promise<KeepCounts> {
    return this.send("discard_cards", { ids, shown });
  }
}
