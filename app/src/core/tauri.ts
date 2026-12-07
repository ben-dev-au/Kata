// SPDX-License-Identifier: AGPL-3.0-or-later
import { invoke } from "@tauri-apps/api/core";
import {
  CoreError,
  type Accents,
  type AppInfo,
  type BrowsePage,
  type BrowseQuery,
  type CardView,
  type CollectionSummary,
  type CoreApi,
  type CoreErrorDetail,
  type DeckSummary,
  type Grade,
  type PromptRef,
  type Reviewed,
  type Scope,
  type StudyMode,
  type StudyPage,
  type StudyQuery,
  type TypedVerdict,
} from "./api";

const KINDS = new Set(["openFailed", "badId", "badName", "badInput", "gone", "failed"]);

function isDetail(value: unknown): value is CoreErrorDetail {
  return typeof value === "object" && value !== null && KINDS.has(String((value as { kind?: unknown }).kind));
}

/** Call a command, turning the core's errors into `CoreError`. */
async function call<T>(command: string, args?: Record<string, unknown>): Promise<T> {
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

  decks(dayStart: number): Promise<DeckSummary[]> {
    return call("decks", { dayStart });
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

  moveDeck(id: string, collection: string | null): Promise<void> {
    return call("move_deck", { id, collection });
  }

  study(query: StudyQuery, after: string | null, limit: number): Promise<StudyPage> {
    return call("study", { query, after, limit });
  }

  review(prompt: PromptRef, grade: Grade, mode: StudyMode, durationMs: number): Promise<Reviewed> {
    return call("review", { prompt, grade, mode, durationMs });
  }

  retract(review: string): Promise<void> {
    return call("retract", { review });
  }

  checkTyped(prompt: PromptRef, given: string, accents: Accents): Promise<TypedVerdict> {
    return call("check_typed", { prompt, given, accents });
  }

  nextDue(scope: Scope): Promise<number | null> {
    return call("next_due", { scope });
  }

  launched(): Promise<void> {
    return call("launched");
  }
}
