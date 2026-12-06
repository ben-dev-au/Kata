// SPDX-License-Identifier: AGPL-3.0-or-later
// One contract, run against both implementations: the screens can't tell
// `FakeCore` from the real commands.
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { afterEach, describe, expect, test } from "vitest";
import { CoreError, type CoreApi } from "./api";
import { FakeCore, LARGE, SCREENSHOT } from "./fake";
import { TauriCore } from "./tauri";

const ID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;

/** A `TauriCore` whose commands answer as `fake` does. */
function tauriOver(fake: FakeCore): TauriCore {
  mockIPC(async (command) => {
    switch (command) {
      case "app_info":
        return fake.appInfo();
      case "decks":
        return fake.decks();
      case "collections":
        return fake.collections();
      case "launched":
        return fake.launched();
      default:
        throw new Error(`no command ${command}`);
    }
  });
  return new TauriCore();
}

afterEach(() => {
  clearMocks();
});

const implementations: [string, () => CoreApi][] = [
  ["FakeCore", () => new FakeCore(SCREENSHOT)],
  ["TauriCore", () => tauriOver(new FakeCore(SCREENSHOT))],
];

describe.each(implementations)("%s", (_, make) => {
  test("decks are sorted by name, with ids the core would write", async () => {
    const decks = await make().decks();
    expect(decks).toHaveLength(12);
    for (const deck of decks) {
      expect(deck.id).toMatch(ID);
      expect(deck.due).toBeLessThanOrEqual(deck.total);
      expect(deck.new).toBeLessThanOrEqual(deck.total);
    }
    const names = decks.map((d) => d.name);
    expect(names).toEqual([...names].sort((a, b) => a.localeCompare(b)));
  });

  test("each deck's collection is listed, or none", async () => {
    const core = make();
    const ids = new Set((await core.collections()).map((c) => c.id));
    for (const deck of await core.decks()) {
      expect(deck.collection === null || ids.has(deck.collection)).toBe(true);
    }
  });

  test("app info names the versions", async () => {
    const info = await make().appInfo();
    expect(info.version).toMatch(/^\d+\.\d+\.\d+/);
    expect(info.renderVersion).toBeGreaterThan(0);
    expect(info.schemaVersion).toBeGreaterThan(0);
  });
});

test("both give the same answers", async () => {
  const fake = new FakeCore(SCREENSHOT);
  const tauri = tauriOver(new FakeCore(SCREENSHOT));
  expect(await tauri.decks()).toEqual(await fake.decks());
  expect(await tauri.collections()).toEqual(await fake.collections());
  expect(await tauri.appInfo()).toEqual(await fake.appInfo());
});

test("the large library holds 35,000 cards", async () => {
  const decks = await new FakeCore(LARGE).decks();
  expect(decks.reduce((sum, d) => sum + d.total, 0)).toBe(35_000);
  expect(new Set(decks.map((d) => d.id)).size).toBe(decks.length);
});

test("a failed open reaches the screens as a CoreError", async () => {
  mockIPC(() => {
    throw { kind: "openFailed", reason: "locked", folder: "/somewhere" };
  });
  await expect(new TauriCore().decks()).rejects.toEqual(new CoreError({ kind: "openFailed", reason: "locked", folder: "/somewhere" }));
  await expect(new FakeCore({ failure: "locked" }).decks()).rejects.toBeInstanceOf(CoreError);
});

test("an error the core didn't shape is still a CoreError", async () => {
  mockIPC(() => {
    throw "the bridge broke";
  });
  const error: unknown = await new TauriCore().decks().catch((e: unknown) => e);
  expect(error).toBeInstanceOf(CoreError);
  expect((error as CoreError).detail).toEqual({ kind: "failed", message: "the bridge broke" });
});

test("the first paint reaches the app's launched command", async () => {
  const called: string[] = [];
  mockIPC((command) => {
    called.push(command);
    return null;
  });
  await new TauriCore().launched();
  expect(called).toEqual(["launched"]);
});
