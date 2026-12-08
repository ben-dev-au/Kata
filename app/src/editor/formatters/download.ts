// SPDX-License-Identifier: AGPL-3.0-or-later
// clang-format downloads the first time C, C++ or Java is formatted, after
// asking. Only the pinned file is kept: its SHA-256 is checked here and
// again by the app before it is written to the app's data folder.

import { Unavailable } from "./types";

export const CLANG_URL = "https://cdn.jsdelivr.net/npm/@wasm-fmt/clang-format@23.1.6/clang-format.wasm";
export const CLANG_SHA256 = "a2b6132d30d6e64f12a1a84955a43190a51ce27d22d16ec5d9646a08b8b93de6";
export const CLANG_QUESTION = "Download the C, C++ and Java formatter (2.6 MB)?";

export type ClangState = "ready" | "declined" | "failed";

export interface ClangDeps {
  /** The kept formatter, or `null` before it is kept. */
  stored(): Promise<Uint8Array | null>;
  keep(bytes: Uint8Array): Promise<void>;
  /** Ask the person; true to download. */
  ask(question: string): Promise<boolean>;
  fetch(url: string): Promise<Response>;
}

async function sha256(bytes: Uint8Array): Promise<string> {
  const digest = new Uint8Array(await crypto.subtle.digest("SHA-256", new Uint8Array(bytes)));
  return [...digest].map((b) => b.toString(16).padStart(2, "0")).join("");
}

/** One per app run: a "no" is remembered until the app restarts. */
export class ClangDownload {
  #declined = false;
  #bytes: Uint8Array | null = null;
  #why = "";

  async ensure(deps: ClangDeps): Promise<ClangState> {
    if (this.#bytes) {
      return "ready";
    }
    this.#bytes = await deps.stored().catch(() => null);
    if (this.#bytes) {
      return "ready";
    }
    if (this.#declined) {
      this.#why = "The C, C++ and Java formatter isn't downloaded.";
      return "declined";
    }
    if (!(await deps.ask(CLANG_QUESTION))) {
      this.#declined = true;
      this.#why = "The C, C++ and Java formatter isn't downloaded.";
      return "declined";
    }
    try {
      const response = await deps.fetch(CLANG_URL);
      if (!response.ok) {
        throw new Error(`HTTP ${String(response.status)}`);
      }
      const bytes = new Uint8Array(await response.arrayBuffer());
      if ((await sha256(bytes)) !== CLANG_SHA256) {
        this.#why = "The download wasn't the expected file, so it wasn't kept.";
        return "failed";
      }
      await deps.keep(bytes);
      this.#bytes = bytes;
      return "ready";
    } catch {
      this.#why = "The C, C++ and Java formatter couldn't be downloaded.";
      return "failed";
    }
  }

  /** The formatter's bytes, downloading first if need be; else `Unavailable` saying why. */
  async bytes(deps: ClangDeps): Promise<Uint8Array> {
    const state = await this.ensure(deps);
    if (state !== "ready" || !this.#bytes) {
      throw new Unavailable(this.#why);
    }
    return this.#bytes;
  }
}

/** The app's one: a "no" lasts until the app restarts. */
export const clangDownload = new ClangDownload();
