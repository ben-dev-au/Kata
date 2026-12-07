// SPDX-License-Identifier: AGPL-3.0-or-later
// One contract, run against both implementations: the screens can't tell
// `FakeCore` from the real commands.
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { afterEach, describe, expect, test } from "vitest";
import { CoreError, MAX_PAGE, type BrowseQuery, type BrowseRow, type CardState, type CoreApi, type CoreErrorDetail } from "./api";
import { FakeCore, LARGE, SCREENSHOT } from "./fake";
import { TauriCore } from "./tauri";

const ID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;
const HOUR_MS = 3_600_000;

/** Today's start, as the app sends it. */
function today(): number {
  const day = new Date();
  day.setHours(0, 0, 0, 0);
  return day.getTime();
}

/** A `TauriCore` whose commands answer as `fake` does, its errors crossing as the bridge sends them. */
function tauriOver(fake: FakeCore): TauriCore {
  mockIPC(async (command, args) => {
    const a = (args ?? {}) as Record<string, unknown>;
    const text = (key: string) => a[key] as string;
    const maybe = (key: string) => a[key] as string | null;
    try {
      switch (command) {
        case "app_info":
          return await fake.appInfo();
        case "decks":
          return await fake.decks(a["dayStart"] as number);
        case "collections":
          return await fake.collections();
        case "browse":
          return await fake.browse(a["query"] as BrowseQuery, maybe("after"), a["limit"] as number);
        case "browse_at":
          return await fake.browseAt(a["query"] as BrowseQuery, a["index"] as number, a["limit"] as number);
        case "card":
          return await fake.card(text("id"));
        case "create_deck":
          return await fake.createDeck(text("name"), maybe("collection"));
        case "create_collection":
          return await fake.createCollection(text("name"));
        case "rename_deck":
          return await fake.renameDeck(text("id"), text("name"));
        case "move_deck":
          return await fake.moveDeck(text("id"), maybe("collection"));
        case "launched":
          return await fake.launched();
        default:
          throw new Error(`no command ${command}`);
      }
    } catch (error) {
      // The bridge sends the core's error as plain data.
      throw error instanceof CoreError ? error.detail : error;
    }
  });
  return new TauriCore();
}

const ALL: BrowseQuery = { text: "", state: null, deck: null };

/** Every row `query` matches, page by page. */
async function everyRow(core: CoreApi, query: BrowseQuery, limit: number): Promise<BrowseRow[]> {
  const rows: BrowseRow[] = [];
  let after: string | null = null;
  for (let pages = 0; pages < 1_000; pages += 1) {
    const page = await core.browse(query, after, limit);
    expect(page.rows.length).toBeLessThanOrEqual(limit);
    expect(page.total === null).toBe(after !== null);
    rows.push(...page.rows);
    if (page.next === null) {
      return rows;
    }
    after = page.next;
  }
  throw new Error("more than 1,000 pages");
}

/** The detail a failed call rejects with. */
async function failure(call: Promise<unknown>): Promise<CoreErrorDetail> {
  const error: unknown = await call.then(
    () => null,
    (e: unknown) => e,
  );
  expect(error).toBeInstanceOf(CoreError);
  return (error as CoreError).detail;
}

/** Fold case and accents, as search does. */
function folded(text: string): string {
  return text.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();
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
    const decks = await make().decks(today());
    expect(decks).toHaveLength(12);
    for (const deck of decks) {
      expect(deck.id).toMatch(ID);
      // A card can ask more than one prompt, so prompts due can pass the cards.
      expect(deck.dueCards).toBeLessThanOrEqual(deck.total);
      expect(deck.dueCards).toBeLessThanOrEqual(deck.due);
      expect(deck.dueCards > 0).toBe(deck.due > 0);
      expect(deck.new).toBeLessThanOrEqual(deck.total);
      expect(deck.mastered + deck.learning + deck.unreviewed).toBe(deck.total);
      expect(deck.reviewedToday).toBeGreaterThanOrEqual(0);
    }
    const names = decks.map((d) => d.name);
    expect(names).toEqual([...names].sort((a, b) => a.localeCompare(b)));
  });

  test("each deck's collection is listed, or none", async () => {
    const core = make();
    const ids = new Set((await core.collections()).map((c) => c.id));
    for (const deck of await core.decks(today())) {
      expect(deck.collection === null || ids.has(deck.collection)).toBe(true);
    }
  });

  test("a day start more than 36 hours from now is refused", async () => {
    const core = make();
    for (const day of [Date.now() - 37 * HOUR_MS, Date.now() + 37 * HOUR_MS]) {
      expect((await failure(core.decks(day))).kind).toBe("badInput");
    }
  });

  test("pages list every card once, in deck order, and agree with the decks", async () => {
    const core = make();
    const decks = await core.decks(today());
    const rows = await everyRow(core, ALL, 97);
    expect(rows).toHaveLength(decks.reduce((sum, d) => sum + d.total, 0));
    expect(new Set(rows.map((r) => r.id)).size).toBe(rows.length);
    const order = decks.map((d) => d.id);
    const deckOrder = rows.map((r) => order.indexOf(r.deck));
    expect(deckOrder).toEqual([...deckOrder].sort((a, b) => a - b));
    const states = new Set(rows.map((r) => r.state));
    expect(states).toEqual(new Set<CardState>(["new", "learning", "mastered", "due"]));
    const first = decks[0];
    if (!first) throw new Error("no decks");
    const inDeck = rows.filter((r) => r.deck === first.id);
    expect(inDeck.filter((r) => r.state === "due")).toHaveLength(first.dueCards);
    expect(inDeck.filter((r) => r.state === "mastered").length).toBeLessThanOrEqual(first.mastered);
    const page = await core.browse({ ...ALL, deck: first.id }, null, 10);
    expect(page.total).toBe(first.total);
    expect(page.rows.every((r) => r.deck === first.id)).toBe(true);
  });

  test("a page at a row number is the page a walk reaches", async () => {
    const core = make();
    for (const query of [ALL, { ...ALL, state: "due" as const }, { ...ALL, text: "the" }]) {
      const rows = (await everyRow(core, query, 37)).map((r) => r.id);
      expect(rows.length).toBeGreaterThan(37);
      for (const at of [0, 1, 37, rows.length - 1, rows.length, rows.length + 9]) {
        const page = await core.browseAt(query, at, 37);
        expect(page.total).toBe(rows.length);
        expect(page.rows.map((r) => r.id)).toEqual(rows.slice(at, at + 37));
        if (page.next === null) {
          expect(at + 37).toBeGreaterThanOrEqual(rows.length);
        } else {
          const after = await core.browse(query, page.next, 37);
          expect(after.rows.map((r) => r.id)).toEqual(rows.slice(at + 37, at + 74));
        }
      }
    }
    expect((await failure(core.browseAt(ALL, -1, 10))).kind).toBe("badInput");
    expect((await failure(core.browseAt(ALL, 0, 0))).kind).toBe("badInput");
  });

  test("a state filter keeps only that state", async () => {
    const core = make();
    for (const state of ["new", "learning", "mastered", "due"] as const) {
      const rows = await everyRow(core, { ...ALL, state }, MAX_PAGE);
      expect(rows.length).toBeGreaterThan(0);
      expect(rows.every((r) => r.state === state)).toBe(true);
    }
  });

  test("search finds every word, ignoring case and accents", async () => {
    const core = make();
    const rows = await everyRow(core, ALL, MAX_PAGE);
    const sample = rows[3];
    if (!sample) throw new Error("no rows");
    const words = sample.front.split(/\s+/).filter((w) => w.length > 3);
    const word = words[0] ?? sample.front;
    const typed = word.slice(1, 5).toUpperCase();
    const found = await everyRow(core, { ...ALL, text: `  ${typed}  ` }, MAX_PAGE);
    expect(found.map((r) => r.id)).toContain(sample.id);
    for (const row of found) {
      const view = await core.card(row.id);
      const text = folded(`${view?.frontHtml ?? ""} ${view?.backHtml ?? ""} ${view?.extraHtml ?? ""}`);
      expect(text).toContain(folded(typed));
    }
    expect((await core.browse({ ...ALL, text: "zzqqxxnothing" }, null, 10)).total).toBe(0);
  });

  test("a card is shown by id, and a missing one is null", async () => {
    const core = make();
    const [row] = (await core.browse(ALL, null, 1)).rows;
    if (!row) throw new Error("no rows");
    const view = await core.card(row.id);
    expect(view).toMatchObject({ id: row.id, deck: row.deck, kind: row.kind, state: row.state });
    expect(view?.frontHtml).toContain(row.front.slice(0, 20).replace(/&/g, "&amp;").replace(/</g, "&lt;"));
    expect(await core.card("00000000-0000-7000-8000-000000000000")).toBeNull();
  });

  test("bad ids, list positions and page sizes are refused", async () => {
    const core = make();
    expect(await failure(core.card("x"))).toEqual({ kind: "badId", id: "x" });
    expect((await failure(core.browse({ ...ALL, deck: "x" }, null, 10))).kind).toBe("badId");
    expect((await failure(core.browse(ALL, "garbage", 10))).kind).toBe("badInput");
    expect((await failure(core.browse(ALL, null, 0))).kind).toBe("badInput");
    expect((await failure(core.browse(ALL, null, MAX_PAGE + 1))).kind).toBe("badInput");
    expect((await failure(core.browse({ ...ALL, text: "x".repeat(201) }, null, 10))).kind).toBe("badInput");
    expect((await failure(core.renameDeck("x", "Name"))).kind).toBe("badId");
    expect((await failure(core.moveDeck("x", null))).kind).toBe("badId");
  });

  test("decks and collections are made, named and moved", async () => {
    const core = make();
    const collection = await core.createCollection("  Japanese ");
    expect(collection).toMatch(ID);
    expect((await core.collections()).find((c) => c.id === collection)?.name).toBe("Japanese");
    const deck = await core.createDeck(" Kanji ", collection);
    let found = (await core.decks(today())).find((d) => d.id === deck);
    expect(found).toMatchObject({ name: "Kanji", collection, total: 0, due: 0 });
    await core.renameDeck(deck, "Kana");
    await core.moveDeck(deck, null);
    found = (await core.decks(today())).find((d) => d.id === deck);
    expect(found).toMatchObject({ name: "Kana", collection: null });
    const names = (await core.decks(today())).map((d) => d.name);
    expect(names).toEqual([...names].sort((a, b) => a.localeCompare(b)));
    const twin = await core.createDeck("Kana", null);
    expect(twin).not.toBe(deck);
  });

  test("bad names are refused with the reason", async () => {
    const core = make();
    const deck = (await core.decks(today()))[0]?.id ?? "";
    const cases: [string, string][] = [
      ["", "empty"],
      ["   ", "empty"],
      ["x".repeat(121), "long"],
      ["a\tb", "control"],
      ["a\nb", "control"],
      ["a\u202Eb", "control"],
    ];
    for (const [name, reason] of cases) {
      expect(await failure(core.createDeck(name, null))).toEqual({ kind: "badName", reason });
      expect(await failure(core.createCollection(name))).toEqual({ kind: "badName", reason });
      expect(await failure(core.renameDeck(deck, name))).toEqual({ kind: "badName", reason });
    }
    const long = "é".repeat(120);
    const made = await core.createDeck(long, null);
    expect((await core.decks(today())).find((d) => d.id === made)?.name).toBe(long);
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
  expect(await tauri.decks(today())).toEqual(await fake.decks(today()));
  expect(await tauri.browse(ALL, null, 50)).toEqual(await fake.browse(ALL, null, 50));
  expect(await tauri.collections()).toEqual(await fake.collections());
  expect(await tauri.appInfo()).toEqual(await fake.appInfo());
});

test("the large library holds 35,000 cards", async () => {
  const decks = await new FakeCore(LARGE).decks(today());
  expect(decks.reduce((sum, d) => sum + d.total, 0)).toBe(35_000);
  expect(new Set(decks.map((d) => d.id)).size).toBe(decks.length);
});

test("a failed open reaches the screens as a CoreError", async () => {
  mockIPC(() => {
    throw { kind: "openFailed", reason: "locked", folder: "/somewhere" };
  });
  await expect(new TauriCore().decks(today())).rejects.toEqual(new CoreError({ kind: "openFailed", reason: "locked", folder: "/somewhere" }));
  await expect(new FakeCore({ failure: "locked" }).decks(today())).rejects.toBeInstanceOf(CoreError);
  await expect(new FakeCore({ failure: "locked" }).browse(ALL, null, 10)).rejects.toBeInstanceOf(CoreError);
});

test("an error the core didn't shape is still a CoreError", async () => {
  mockIPC(() => {
    throw "the bridge broke";
  });
  const error: unknown = await new TauriCore().decks(today()).catch((e: unknown) => e);
  expect(error).toBeInstanceOf(CoreError);
  expect((error as CoreError).detail).toEqual({ kind: "failed", message: "the bridge broke" });
});

test("each argument reaches its command by name", async () => {
  const calls: [string, unknown][] = [];
  mockIPC((command, args) => {
    calls.push([command, args]);
    return null;
  });
  const core = new TauriCore();
  await core.decks(5);
  await core.browse(ALL, "c", 9);
  await core.card("i");
  await core.createDeck("n", "c");
  await core.createCollection("n");
  await core.renameDeck("i", "n");
  await core.moveDeck("i", null);
  expect(calls).toEqual([
    ["decks", { dayStart: 5 }],
    ["browse", { query: ALL, after: "c", limit: 9 }],
    ["card", { id: "i" }],
    ["create_deck", { name: "n", collection: "c" }],
    ["create_collection", { name: "n" }],
    ["rename_deck", { id: "i", name: "n" }],
    ["move_deck", { id: "i", collection: null }],
  ]);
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
