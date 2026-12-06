// SPDX-License-Identifier: AGPL-3.0-or-later
import { invoke } from "@tauri-apps/api/core";
import { CoreError, type AppInfo, type CollectionSummary, type CoreApi, type CoreErrorDetail, type DeckSummary } from "./api";

const KINDS = new Set(["openFailed", "badId", "failed"]);

function isDetail(value: unknown): value is CoreErrorDetail {
  return typeof value === "object" && value !== null && KINDS.has(String((value as { kind?: unknown }).kind));
}

/** Call a command, turning the core's errors into `CoreError`. */
async function call<T>(command: string): Promise<T> {
  try {
    return await invoke<T>(command);
  } catch (error) {
    throw new CoreError(isDetail(error) ? error : { kind: "failed", message: String(error) });
  }
}

export class TauriCore implements CoreApi {
  appInfo(): Promise<AppInfo> {
    return call("app_info");
  }

  decks(): Promise<DeckSummary[]> {
    return call("decks");
  }

  collections(): Promise<CollectionSummary[]> {
    return call("collections");
  }

  launched(): Promise<void> {
    return call("launched");
  }
}
