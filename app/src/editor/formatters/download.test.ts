// SPDX-License-Identifier: AGPL-3.0-or-later
// clang-format: asked for once a run, and kept only when it is the pinned file.
import { readFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import { expect, test } from "vitest";
import { CLANG_QUESTION, CLANG_SHA256, CLANG_URL, ClangDownload, type ClangDeps } from "./download";
import { Unavailable } from "./types";

async function hex(bytes: Uint8Array): Promise<string> {
  return [...new Uint8Array(await crypto.subtle.digest("SHA-256", new Uint8Array(bytes)))].map((b) => b.toString(16).padStart(2, "0")).join("");
}

function deps(body: Uint8Array<ArrayBuffer>, answers: boolean[]) {
  const log = { asked: [] as string[], fetched: [] as string[], kept: [] as Uint8Array[] };
  const d: ClangDeps = {
    stored: () => Promise.resolve(log.kept[0] ?? null),
    keep: (bytes) => {
      log.kept.push(bytes);
      return Promise.resolve();
    },
    ask: (question) => {
      log.asked.push(question);
      return Promise.resolve(answers.shift() ?? false);
    },
    fetch: (url) => {
      log.fetched.push(url);
      return Promise.resolve(new Response(body));
    },
  };
  return { d, log };
}

test("clang_is_asked_for_once_and_checked", async () => {
  // A wrong file is refused and not kept.
  const wrong = deps(new Uint8Array([1, 2, 3]), [true]);
  const first = new ClangDownload();
  expect(await first.ensure(wrong.d)).toBe("failed");
  expect(wrong.log.kept).toEqual([]);
  await expect(first.bytes({ ...wrong.d, ask: () => Promise.resolve(true) })).rejects.toEqual(
    new Unavailable("The download wasn't the expected file, so it wasn't kept."),
  );

  // Declined: asked once this run, then Re-indent without asking again.
  const declined = deps(new Uint8Array(), [false, true]);
  const second = new ClangDownload();
  expect(await second.ensure(declined.d)).toBe("declined");
  expect(await second.ensure(declined.d)).toBe("declined");
  expect(declined.log.asked).toEqual([CLANG_QUESTION]);
  expect(declined.log.fetched).toEqual([]);
  await expect(second.bytes(declined.d)).rejects.toEqual(new Unavailable("The C, C++ and Java formatter isn't downloaded."));
});

test("the_pinned_file_is_downloaded_kept_and_not_asked_for_again", async () => {
  // The installed package's file is the one pinned.
  const body = new Uint8Array(await readFile(fileURLToPath(import.meta.resolve("@wasm-fmt/clang-format/clang-format.wasm"))));
  expect(await hex(body)).toBe(CLANG_SHA256);
  const right = deps(body, [true]);
  const download = new ClangDownload();
  expect(await download.bytes(right.d)).toEqual(body);
  expect(right.log.fetched).toEqual([CLANG_URL]);
  expect(right.log.kept).toEqual([body]);
  expect(CLANG_URL).toBe("https://cdn.jsdelivr.net/npm/@wasm-fmt/clang-format@23.1.6/clang-format.wasm");

  // Already kept (another run): no question, no download.
  const kept = deps(body, []);
  kept.log.kept.push(body);
  const later = new ClangDownload();
  expect(await later.bytes(kept.d)).toEqual(body);
  expect(kept.log.asked).toEqual([]);
  expect(kept.log.fetched).toEqual([]);
});

test("a_failed_download_says_so_and_asks_again_next_time", async () => {
  const offline = deps(new Uint8Array(), [true, true]);
  const download = new ClangDownload();
  const d = { ...offline.d, fetch: () => Promise.reject(new TypeError("offline")) };
  await expect(download.bytes(d)).rejects.toEqual(new Unavailable("The C, C++ and Java formatter couldn't be downloaded."));
  expect(await download.ensure(d)).toBe("failed");
  expect(offline.log.asked).toEqual([CLANG_QUESTION, CLANG_QUESTION]);
  // A page that isn't there is a failed download, not a wrong file.
  const missingPage = { ...offline.d, ask: () => Promise.resolve(true), fetch: () => Promise.resolve(new Response("Not found", { status: 404 })) };
  await expect(new ClangDownload().bytes(missingPage)).rejects.toEqual(new Unavailable("The C, C++ and Java formatter couldn't be downloaded."));
});

test("the app's content policy lets it fetch exactly this download", async () => {
  const conf = JSON.parse(await readFile(fileURLToPath(import.meta.resolve("../../../../crates/kata-app/tauri.conf.json")), "utf8")) as {
    app: { security: { csp: string; devCsp: string } };
  };
  for (const policy of [conf.app.security.csp, conf.app.security.devCsp]) {
    const connect = policy.split(";").find((d) => d.trim().startsWith("connect-src")) ?? "";
    expect(connect.trim().split(/\s+/)).toContain(CLANG_URL);
  }
});
