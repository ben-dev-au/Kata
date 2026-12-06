// SPDX-License-Identifier: AGPL-3.0-or-later
// The one interface the screens talk to. `TauriCore` calls the app's
// commands; `FakeCore` answers with made-up data for tests and screenshots.

export interface AppInfo {
  version: string;
  renderVersion: number;
  schemaVersion: number;
}

export interface DeckSummary {
  id: string;
  name: string;
  /** `null` when the deck is in no collection. */
  collection: string | null;
  due: number;
  new: number;
  total: number;
}

export interface CollectionSummary {
  id: string;
  name: string;
}

/** Why the library couldn't be opened or read; `unknown` for any other failure. */
export type OpenFailure = "newer" | "locked" | "damaged" | "disk" | "unknown";

/** Why a command couldn't answer, as the core says it. */
export type CoreErrorDetail =
  | { kind: "openFailed"; reason: OpenFailure; folder: string }
  | { kind: "badId"; id: string }
  | { kind: "failed"; message: string };

export class CoreError extends Error {
  readonly detail: CoreErrorDetail;

  constructor(detail: CoreErrorDetail) {
    super(detail.kind);
    this.name = "CoreError";
    this.detail = detail;
  }
}

export interface CoreApi {
  appInfo(): Promise<AppInfo>;
  decks(): Promise<DeckSummary[]>;
  collections(): Promise<CollectionSummary[]>;
  /** Tell the core the first screen has painted, for launch timing. Only the first call counts. */
  launched(): Promise<void>;
}
