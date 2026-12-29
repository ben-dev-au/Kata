// SPDX-License-Identifier: AGPL-3.0-or-later
// One contract, run against both implementations: the screens can't tell
// `FakeCore` from the real commands.
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { afterEach, describe, expect, test, vi } from "vitest";
import {
  answersWaiting,
  CoreError,
  MAX_FIELD_BYTES,
  MAX_MEDIA_BYTES,
  MAX_PAGE,
  type Accents,
  type BrowseQuery,
  type BrowseRow,
  type CardEdit,
  type CardInput,
  type CardState,
  type CoreApi,
  type CoreErrorDetail,
  type Day,
  type Grade,
  type PromptRef,
  type Scope,
  type StudyMode,
  type StudyPrompt,
  type StudyQuery,
} from "./api";
import { readyAll, readyIn } from "../home/ready";
import { todayHere } from "../nav/day";
import { FakeCore, LARGE, SCREENSHOT, type DeckSpec } from "./fake";
import { TauriCore } from "./tauri";
import errorKinds from "./error-kinds.json";
import svgCases from "./svg-cases.json";
import typedCases from "./typed-cases.json";

const ID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;
const HOUR_MS = 3_600_000;

/** Today, as the app sends it. */
function today(): Day {
  return todayHere();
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
          return await fake.decks(a["day"] as Day);
        case "collections":
          return await fake.collections();
        case "browse":
          return await fake.browse(a["query"] as BrowseQuery, maybe("after"), a["limit"] as number);
        case "tags_used":
          return await fake.tagsUsed(maybe("deck"));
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
        case "rename_collection":
          return await fake.renameCollection(text("id"), text("name"));
        case "move_decks":
          return await fake.moveDecks(a["ids"] as string[], a["parent"] as string | null, a["collection"] as string | null);
        case "move_decks_to_new":
          return await fake.moveDecksToNew(a["ids"] as string[], text("name"));
        case "archive_decks":
          return await fake.archiveDecks(a["ids"] as string[]);
        case "set_archived":
          return await fake.setArchived(text("kind") as "deck" | "collection", text("id"), a["archived"] as boolean);
        case "delete_counts":
          return await fake.deleteCounts(a["ids"] as string[]);
        case "delete_decks":
          return await fake.deleteDecks(a["ids"] as string[]);
        case "collection_counts":
          return await fake.collectionCounts(text("id"));
        case "delete_collection":
          return await fake.deleteCollection(text("id"), a["keepDecks"] as boolean);
        case "archived":
          return await fake.archived();
        case "recently_deleted":
          return await fake.recentlyDeleted();
        case "restore_deleted":
          return await fake.restoreDeleted({ kind: text("kind") as "deck" | "collection" | "card", id: text("id") });
        case "study":
          return await fake.study(a["query"] as StudyQuery, maybe("after"), a["limit"] as number);
        case "review":
          return await fake.review(a["prompt"] as PromptRef, a["grade"] as Grade, a["mode"] as StudyMode, a["durationMs"] as number);
        case "retract":
          return await fake.retract(text("ticket"));
        case "settle_writes":
          return await fake.settleWrites();
        case "retry_writes":
          return await fake.retryWrites();
        case "quit_held":
          return await fake.quitHeld();
        case "retry_quit":
          return await fake.retryQuit();
        case "quit_anyway":
          return await fake.quitAnyway();
        case "opening_notices":
          return await fake.openingNotices();
        case "kept_written":
          return await fake.keptWritten();
        case "check_typed":
          return await fake.checkTyped(a["prompt"] as PromptRef, text("given"), a["accents"] as Accents);
        case "next_due":
          return await fake.nextDue(a["scope"] as Scope, a["day"] as Day);
        case "launched":
          return await fake.launched();
        case "add_cards":
          return await fake.addCards(text("deck"), a["cards"] as CardInput[]);
        case "card_for_edit":
          return await fake.cardForEdit(text("id"));
        case "edit_card":
          return await fake.editCard(text("id"), text("seen"), a["edit"] as CardEdit);
        case "suspend_card":
          return await fake.suspendCard(text("id"), a["on"] as boolean);
        case "edit_card_later":
          return await fake.editCardLater(text("id"), text("editor"), text("seen"), a["edit"] as CardEdit);
        case "settle_edit":
          return await fake.settleEdit(text("id"), text("editor"));
        case "flush_edit":
          return await fake.flushEdit(text("id"), text("editor"));
        case "discard_edit":
          return await fake.discardEdit(text("id"), text("editor"));
        case "add_media":
          // The image comes as the raw body, not as named arguments.
          return await fake.addMedia(args as Uint8Array);
        case "set_deck_language":
          return await fake.setDeckLanguage(text("deck"), text("language"));
        case "today":
          return await fake.today(a["day"] as Day);
        case "stats":
          return await fake.stats(a["day"] as Day);
        case "workload":
          return await fake.workload();
        case "set_setting":
          return await fake.setSetting(text("name"), text("value"));
        case "set_deck_course": {
          const change: { assessments?: string[]; nice?: boolean } = {};
          if (a["assessments"] !== null) change.assessments = a["assessments"] as string[];
          if (a["nice"] !== null) change.nice = a["nice"] as boolean;
          return await fake.setDeckCourse(text("deck"), change);
        }
        case "study_card":
          return await fake.studyCard(text("id"), a["mode"] as StudyMode);
        case "preview_card":
          return await fake.previewCard(a["card"] as CardInput);
        case "clang_format":
          return await fake.clangFormat();
        case "keep_clang_format":
          return await fake.keepClangFormat(args as Uint8Array);
        case "rewind_points":
          return await fake.rewindPoints();
        case "rewind_preview":
          return await fake.rewindPreview(text("point"));
        case "rewind":
          return await fake.rewind(text("point"));
        case "rewind_progress":
          return await fake.rewindProgress();
        case "rewinds":
          return await fake.rewinds();
        case "unused_media":
          return await fake.unusedMedia();
        case "remove_unused":
          return await fake.removeUnused();
        case "export_library":
          return await fake.exportLibrary();
        case "backups":
          return await fake.backups();
        case "restore_backup":
          return await fake.restoreBackup(text("id"));
        case "libraries":
          return await fake.libraries();
        case "open_library":
          return await fake.openLibrary(text("id"));
        case "rustfmt":
          return await fake.rustfmt();
        case "connections_get":
          return await fake.connections();
        case "connections_set":
          return await fake.setConnections(a["on"] as boolean, a["port"] as number, a["allowed"] as string[]);
        case "connections_new_key":
          return await fake.newConnectionsKey();
        case "install_cli":
          return await fake.installCli();
        case "draft_counts":
          return await fake.draftCounts();
        case "draft_ids":
          return await fake.draftIds();
        case "draft_cards":
          return await fake.draftCards(a["ids"] as string[]);
        case "keep_cards":
          return await fake.keepCards(a["ids"] as string[], a["shown"] as Record<string, string>);
        case "discard_cards":
          return await fake.discardCards(a["ids"] as string[], a["shown"] as Record<string, string>);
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

const ALL: BrowseQuery = { text: "", deck: null };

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
    const { decks } = await make().decks(today());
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
    for (const deck of (await core.decks(today())).decks) {
      expect(deck.collection === null || ids.has(deck.collection)).toBe(true);
    }
  });

  test("a day more than 36 hours from now is refused, and a time zone the database doesn't hold", async () => {
    const core = make();
    for (const now of [Date.now() - 37 * HOUR_MS, Date.now() + 37 * HOUR_MS]) {
      expect((await failure(core.decks({ zone: "UTC", now }))).kind).toBe("badInput");
    }
    expect(await failure(core.decks({ zone: "Etc/Unknown", now: Date.now() }))).toEqual({ kind: "unknownZone", zone: "Etc/Unknown" });
  });

  test("pages list every card once, in deck order, and agree with the decks", async () => {
    const core = make();
    const decks = (await core.decks(today())).decks;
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
    for (const query of [ALL, { ...ALL, states: ["due" as const] }, { ...ALL, sort: { key: "due" as const, reversed: false } }, { ...ALL, text: "the" }]) {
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
      const rows = await everyRow(core, { ...ALL, states: [state] }, MAX_PAGE);
      expect(rows.length).toBeGreaterThan(0);
      expect(rows.every((r) => r.state === state)).toBe(true);
    }
  });

  test("each filter keeps only the cards it names, and an empty choice none", async () => {
    const core = make();
    const all = await everyRow(core, ALL, MAX_PAGE);
    const deck = all[0]?.deck ?? "";
    const ids = (rows: BrowseRow[]) => rows.map((r) => r.id);
    const kept = async (filter: Partial<BrowseQuery>) => ids(await everyRow(core, { ...ALL, ...filter }, MAX_PAGE));
    const those = (keep: (row: BrowseRow) => boolean) => ids(all.filter(keep));
    expect(await kept({ states: ["due", "learning", "new"] })).toEqual(those((r) => r.state !== "mastered"));
    expect(await kept({ decks: [deck] })).toEqual(those((r) => r.deck === deck));
    expect(await kept({ kinds: ["cloze", "typed"] })).toEqual(those((r) => r.kind === "cloze" || r.kind === "typed"));
    expect(await kept({ suspended: false })).toEqual(ids(all));
    expect(await kept({ suspended: true })).toEqual([]);
    const forgotten = await kept({ forgotten: true });
    expect(forgotten.length).toBeGreaterThan(0);
    expect(forgotten.length).toBeLessThan(all.length);
    for (const none of [{ states: [] }, { decks: [] }, { kinds: [] }, { tags: [] }]) {
      expect(await kept(none)).toEqual([]);
    }
  });

  test("the tags in use are listed, and each finds its cards and those under it", async () => {
    const core = make();
    expect(await core.tagsUsed(null)).toEqual(["chapter::1", "chapter::2", "exam", "tricky"]);
    const tagged = async (tags: string[]) => (await everyRow(core, { ...ALL, tags }, MAX_PAGE)).length;
    const under = (await tagged(["chapter::1"])) + (await tagged(["chapter::2"]));
    expect(under).toBeGreaterThan(0);
    expect(await tagged(["CHAPTER"])).toBe(under);
    expect(await tagged(["chap"])).toBe(0);
    expect((await failure(core.tagsUsed("x"))).kind).toBe("badId");
  });

  test("a sorted list goes by its key, those with nothing to sort by last either way", async () => {
    const core = make();
    const count = (await core.browse(ALL, null, 1)).total ?? 0;
    for (const key of ["added", "due", "studied", "known", "question"] as const) {
      for (const reversed of [false, true]) {
        const rows = await everyRow(core, { ...ALL, sort: { key, reversed } }, 97);
        expect(rows).toHaveLength(count);
        expect(new Set(rows.map((r) => r.id)).size).toBe(count);
        if (key === "question") continue;
        const values = rows.map((r) => r[key]);
        const some = values.filter((v) => v !== null);
        expect(values.slice(0, some.length), `${key} ${String(reversed)}`).toEqual(some);
        expect(some).toEqual([...some].sort((a, b) => (reversed ? b - a : a - b)));
      }
    }
  });

  test("questions sort from their first letter or digit, case and accents aside", async () => {
    const core = make();
    const deck = await core.createDeck("Sorted", null);
    const fronts = ["**beta**", "\u00C9clair", "delta", "- alpha"];
    await core.addCards(
      deck,
      fronts.map((front) => ({ kind: "basic", front, back: "", extra: "", choices: [] })),
    );
    const sorted = async (reversed: boolean) => (await everyRow(core, { ...ALL, deck, sort: { key: "question", reversed } }, 3)).map((r) => fronts.indexOf(r.front));
    expect(await sorted(false)).toEqual([3, 0, 2, 1]);
    expect(await sorted(true)).toEqual([1, 2, 0, 3]);
  });

  test("a card in an archived deck has no day it is asked", async () => {
    const core = make();
    const row = (await everyRow(core, { ...ALL, states: ["due"] }, MAX_PAGE))[0];
    if (!row) throw new Error("no due card");
    expect(row.due).not.toBeNull();
    await core.setArchived("deck", row.deck, true);
    const after = (await everyRow(core, { ...ALL, deck: row.deck }, MAX_PAGE)).find((r) => r.id === row.id);
    expect(after).toMatchObject({ due: null, studied: row.studied });
    expect(after?.state).not.toBe("due");
    expect((await core.card(row.id))?.state).toBe(after?.state);
  });

  test("a sorted list's position is no other list's", async () => {
    const core = make();
    const sort = { key: "due", reversed: false } as const;
    const plain = (await core.browse(ALL, null, 10)).next;
    const ordered = (await core.browse({ ...ALL, sort }, null, 10)).next;
    expect((await failure(core.browse({ ...ALL, sort }, plain, 10))).kind).toBe("badInput");
    expect((await failure(core.browse(ALL, ordered, 10))).kind).toBe("badInput");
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
    // A row blanks a cloze card's answers.
    for (const part of row.front.slice(0, 20).split("[…]")) {
      expect(view?.frontHtml).toContain(part.replace(/&/g, "&amp;").replace(/</g, "&lt;"));
    }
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
    expect((await failure(core.moveDecks(["x"], null, null))).kind).toBe("badId");
  });

  test("decks and collections are made, named and moved", async () => {
    const core = make();
    const collection = await core.createCollection("  Japanese ");
    expect(collection).toMatch(ID);
    expect((await core.collections()).find((c) => c.id === collection)?.name).toBe("Japanese");
    const deck = await core.createDeck(" Kanji ", collection);
    let found = (await core.decks(today())).decks.find((d) => d.id === deck);
    expect(found).toMatchObject({ name: "Kanji", collection, total: 0, due: 0 });
    await core.renameDeck(deck, "Kana");
    await core.moveDecks([deck], null, null);
    found = (await core.decks(today())).decks.find((d) => d.id === deck);
    expect(found).toMatchObject({ name: "Kana", collection: null });
    const names = (await core.decks(today())).decks.map((d) => d.name);
    expect(names).toEqual([...names].sort((a, b) => a.localeCompare(b)));
    const twin = await core.createDeck("Kana", null);
    expect(twin).not.toBe(deck);
  });

  test("a refused change to several decks changes none, and says why", async () => {
    const core = make();
    const [one, two] = [await core.createDeck("One", null), await core.createDeck("Two", null)];
    const uni = await core.createCollection("Uni");
    await core.deleteDecks([two]);
    const both = [one, two];
    for (const refused of [core.moveDecks(both, null, uni), core.moveDecksToNew(both, "Made"), core.archiveDecks(both), core.deleteDecks(both), core.deleteCounts(both)]) {
      expect((await failure(refused)).kind).toBe("gone");
    }
    expect((await failure(core.moveDecksToNew([one], " "))).kind).toBe("badName");
    expect((await failure(core.archiveDecks(["x"]))).kind).toBe("badId");
    expect((await failure(core.renameCollection("x", "Name"))).kind).toBe("badId");
    expect((await core.collections()).map((c) => c.name)).not.toContain("Made");
    expect((await core.decks(today())).decks.find((d) => d.id === one)).toMatchObject({ collection: null });
    await core.renameCollection(uni, " University ");
    expect((await core.collections()).find((c) => c.id === uni)?.name).toBe("University");
    await core.setArchived("collection", uni, true);
    await core.moveDecks([one], null, uni);
    expect(await core.collectionCounts(uni)).toEqual({ decks: 1, cards: 0 });
    expect(await core.deleteCollection(uni, false)).toEqual({ decks: 1, cards: 0 });
    for (const missing of [core.renameCollection(uni, "Name"), core.collectionCounts(uni), core.deleteCollection(uni, true)]) {
      expect((await failure(missing)).kind).toBe("gone");
    }
    await core.restoreDeleted({ kind: "collection", id: uni });
    expect((await core.archived()).map((a) => a.name)).toContain("University");
  });

  test("bad names are refused with the reason", async () => {
    const core = make();
    const deck = (await core.decks(today())).decks[0]?.id ?? "";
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
    expect((await core.decks(today())).decks.find((d) => d.id === made)?.name).toBe(long);
  });

  test("cards added read back for editing, and an edit from an older read is not saved", async () => {
    const core = make();
    const deck = await core.createDeck("Capitals", null);
    const [plain, choice] = await core.addCards(deck, [
      { kind: "basic", front: "France", back: "Paris", extra: "", choices: [] },
      { kind: "multiple_choice", front: "Capital of Peru?", back: "Lima", extra: "Andes", choices: ["Quito", "La Paz"] },
    ]);
    expect(plain).toMatch(ID);
    expect(choice).toMatch(ID);
    const read = await core.cardForEdit(choice ?? "");
    expect(read).toMatchObject({ id: choice, deck, kind: "multiple_choice", front: "Capital of Peru?", back: "Lima", extra: "Andes", choices: ["Quito", "La Paz"] });
    expect((await core.decks(today())).decks.find((d) => d.id === deck)?.total).toBe(2);
    const saved = await core.editCard(choice ?? "", read?.seen ?? "", { back: "Lima, by the sea" });
    expect(saved.kind).toBe("saved");
    const seen = saved.kind === "saved" ? saved.seen : "";
    expect(seen).not.toBe(read?.seen);
    // Another change since that read: an edit from it is not saved.
    expect((await core.editCard(choice ?? "", seen, { kind: "basic" })).kind).toBe("saved");
    const stale = await core.editCard(choice ?? "", seen, { front: "Mine" });
    expect(stale).toMatchObject({ kind: "changedElsewhere", card: { kind: "basic", front: "Capital of Peru?", back: "Lima, by the sea" } });
    // Nothing to change is still saved, from the same read.
    const now = await core.cardForEdit(choice ?? "");
    expect(await core.editCard(choice ?? "", now?.seen ?? "", { back: "Lima, by the sea" })).toEqual({ kind: "saved", seen: now?.seen });
    expect(await core.cardForEdit("00000000-0000-7000-8000-000000000000")).toBeNull();
    expect(await core.editCard("00000000-0000-7000-8000-000000000000", now?.seen ?? "", {})).toEqual({ kind: "gone" });
    expect((await failure(core.cardForEdit("x"))).kind).toBe("badId");
    expect((await failure(core.editCard(choice ?? "", "not a stamp", {}))).kind).toBe("badInput");
    expect((await failure(core.addCards("x", []))).kind).toBe("badId");
  });

  test("a card being written previews as it will be studied, and is checked as on saving", async () => {
    const core = make();
    const card = { kind: "cloze" as const, front: "{{c1::Canberra::city}} is a capital", back: "ACT", extra: "", choices: ["Sydney"] };
    const preview = await core.previewCard(card);
    expect(preview.frontHtml).toContain('class="kata-cloze"');
    expect(preview.frontHtml).toContain('data-hint="city"');
    expect(preview.backHtml).toContain("ACT");
    expect(preview.extraHtml).toBe("");
    expect(preview.choicesHtml).toHaveLength(1);
    expect(preview.choicesHtml[0]).toContain("Sydney");
    expect(await failure(core.previewCard({ ...card, back: "x".repeat(MAX_FIELD_BYTES + 1) }))).toEqual({ kind: "tooLarge", field: "back" });
  });

  test("a field past 256 KB is too large, by name", async () => {
    const core = make();
    const deck = await core.createDeck("Big", null);
    const full = "x".repeat(MAX_FIELD_BYTES);
    const card = { kind: "basic" as const, front: full, back: "b", extra: "", choices: [] };
    expect(await core.addCards(deck, [card])).toHaveLength(1);
    expect(await failure(core.addCards(deck, [{ ...card, extra: `${full}y` }]))).toEqual({ kind: "tooLarge", field: "extra" });
    // Options count whole.
    expect(await failure(core.addCards(deck, [{ ...card, choices: [full, "y"] }]))).toEqual({ kind: "tooLarge", field: "choices" });
    // Bytes, not characters: 2 bytes each.
    expect(await failure(core.addCards(deck, [{ ...card, front: "é".repeat(MAX_FIELD_BYTES / 2 + 1) }]))).toEqual({ kind: "tooLarge", field: "front" });
    const [id] = await core.addCards(deck, [{ ...card, front: "q" }]);
    const seen = (await core.cardForEdit(id ?? ""))?.seen ?? "";
    expect(await failure(core.editCard(id ?? "", seen, { back: `${full}y` }))).toEqual({ kind: "tooLarge", field: "back" });
    expect(await failure(core.editCard(id ?? "", seen, { choices: [full, "y"] }))).toEqual({ kind: "tooLarge", field: "choices" });
  });

  test("a multiple-choice card asks its own options before the deck's", async () => {
    const core = make();
    const deck = await core.createDeck("Capitals", null);
    const others = ["Paris", "Rome", "Oslo", "Bern"].map((back, i) => ({ kind: "basic" as const, front: `Country ${String(i)}`, back, extra: "", choices: [] }));
    const [choice] = await core.addCards(deck, [
      { kind: "multiple_choice", front: "Capital of Peru?", back: "Lima", extra: "", choices: ["Quito", "La Paz", "Bogotá"] },
      ...others,
    ]);
    const [prompt] = await core.studyCard(choice ?? "", "multiple_choice");
    expect(prompt?.view.choices).toEqual(["Quito", "La Paz", "Bogotá"]);
    expect([...(prompt?.options ?? [])].sort()).toEqual(["Bogotá", "La Paz", "Lima", "Quito"]);
  });

  test("an image is named by its content, and nothing else is kept", async () => {
    const core = make();
    const png = new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 1, 2, 3]);
    const stored = await core.addMedia(png);
    expect(stored).toMatch(/^media\/[0-9a-f]{64}\.png$/);
    expect(await core.addMedia(png)).toBe(stored);
    expect(await failure(core.addMedia(new TextEncoder().encode("<p>words</p>")))).toEqual({ kind: "notAnImage" });
    const big = new Uint8Array(MAX_MEDIA_BYTES + 1);
    big.set(png);
    expect(await failure(core.addMedia(big))).toEqual({ kind: "tooLarge", field: "image" });
  });

  test("a drawing is told by its first element", async () => {
    const core = make();
    for (const [given, kept] of svgCases as [string, boolean][]) {
      const stored = core.addMedia(new TextEncoder().encode(given));
      if (kept) {
        expect(await stored, given).toMatch(/^media\/[0-9a-f]{64}\.svg$/);
      } else {
        expect(await failure(stored), given).toEqual({ kind: "notAnImage" });
      }
    }
  });

  test("the deck's code language is set and listed", async () => {
    const core = make();
    const deck = await core.createDeck("Code", null);
    expect((await core.decks(today())).decks.find((d) => d.id === deck)?.codeLanguage).toBe("");
    await core.setDeckLanguage(deck, "rust");
    expect((await core.decks(today())).decks.find((d) => d.id === deck)?.codeLanguage).toBe("rust");
    for (const bad of ["Rust", "c++ ", "x".repeat(33), "a/b"]) {
      expect((await failure(core.setDeckLanguage(deck, bad))).kind, bad).toBe("badInput");
    }
    expect((await failure(core.setDeckLanguage("x", "rust"))).kind).toBe("badId");
  });

  test("app info names the versions", async () => {
    const info = await make().appInfo();
    expect(info.version).toMatch(/^\d+\.\d+\.\d+/);
    expect(info.renderVersion).toBeGreaterThan(0);
    expect(info.schemaVersion).toBeGreaterThan(0);
  });
});

test("both give the same answers", async () => {
  // The same library made at the same moment: each card's times match too.
  vi.useFakeTimers({ toFake: ["Date"] });
  try {
    const fake = new FakeCore(SCREENSHOT);
    const tauri = tauriOver(new FakeCore(SCREENSHOT));
    expect(await tauri.decks(today())).toEqual(await fake.decks(today()));
    expect(await tauri.browse(ALL, null, 50)).toEqual(await fake.browse(ALL, null, 50));
    expect(await tauri.collections()).toEqual(await fake.collections());
    expect(await tauri.appInfo()).toEqual(await fake.appInfo());
  } finally {
    vi.useRealTimers();
  }
});

test("the large library holds 35,000 cards", async () => {
  const { decks } = await new FakeCore(LARGE).decks(today());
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

test("every error kind the core can send reaches the screens as itself", async () => {
  for (const kind of errorKinds) {
    mockIPC(() => {
      throw { kind };
    });
    const error: unknown = await new TauriCore().decks(today()).catch((e: unknown) => e);
    expect((error as CoreError).detail.kind, kind).toBe(kind);
  }
});

test("a read refused while answers wait reaches the screens with how many", async () => {
  mockIPC(() => {
    throw { kind: "answersWaiting", answers: 2, elsewhere: true, unlocked: 0 };
  });
  const error: unknown = await new TauriCore().cardForEdit("x").catch((e: unknown) => e);
  expect(error).toEqual(new CoreError({ kind: "answersWaiting", answers: 2, elsewhere: true, unlocked: 0 }));
  expect(answersWaiting(error)).toEqual({ answers: 2, elsewhere: true, unlocked: 0 });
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
  const day: Day = { zone: "Australia/Lord_Howe", now: 5 };
  await core.decks(day);
  await core.browse(ALL, "c", 9);
  await core.tagsUsed("d");
  await core.card("i");
  await core.createDeck("n", "c");
  await core.createCollection("n");
  await core.renameDeck("i", "n");
  await core.renameCollection("i", "n");
  await core.moveDecks(["i", "j"], "p", null);
  await core.moveDecksToNew(["i"], "n");
  await core.archiveDecks(["i"]);
  await core.setArchived("collection", "i", true);
  await core.deleteCounts(["i"]);
  await core.deleteDecks(["i"]);
  await core.collectionCounts("i");
  await core.deleteCollection("i", true);
  await core.archived();
  await core.recentlyDeleted();
  await core.restoreDeleted({ kind: "card", id: "i" });
  const query: StudyQuery = { scope: { kind: "all" }, mode: "flip", day, cards: null };
  const prompt: PromptRef = { card: "i", key: "front" };
  await core.study(query, "c", 9);
  await core.today(query.day);
  await core.workload();
  await core.stats(day);
  await core.setSetting("daily_minutes", "20");
  await core.setDeckCourse("d", { nice: true });
  await core.review(prompt, "good", "typed", 1_200);
  await core.retract("r");
  await core.settleWrites();
  await core.retryWrites();
  await core.quitHeld();
  await core.retryQuit();
  await core.quitAnyway();
  await core.openingNotices();
  await core.keptWritten();
  await core.checkTyped(prompt, "g", "ignore");
  await core.nextDue({ kind: "deck", deck: "d" }, day);
  const card: CardInput = { kind: "basic", front: "f", back: "b", extra: "", choices: [] };
  await core.addCards("d", [card]);
  await core.cardForEdit("i");
  await core.editCard("i", "s", { back: "b" });
  await core.suspendCard("i", true);
  await core.editCardLater("i", "e", "s", { back: "b" });
  await core.settleEdit("i", "e");
  await core.flushEdit("i", "e");
  await core.discardEdit("i", "e");
  const bytes = new Uint8Array([1, 2, 3]);
  await core.addMedia(bytes);
  await core.setDeckLanguage("d", "rust");
  await core.studyCard("i", "typed");
  await core.previewCard(card);
  await core.rustfmt("fn main(){}", 60);
  await core.clangFormat();
  await core.keepClangFormat(bytes);
  await core.rewindPoints();
  await core.rewindPreview("p");
  await core.rewind("p");
  await core.rewindProgress();
  await core.rewinds();
  await core.unusedMedia();
  await core.removeUnused();
  await core.exportLibrary();
  await core.backups();
  await core.restoreBackup("b");
  await core.libraries();
  await core.openLibrary("l");
  expect(calls).toEqual([
    ["decks", { day }],
    ["browse", { query: ALL, after: "c", limit: 9 }],
    ["tags_used", { deck: "d" }],
    ["card", { id: "i" }],
    ["create_deck", { name: "n", collection: "c" }],
    ["create_collection", { name: "n" }],
    ["rename_deck", { id: "i", name: "n" }],
    ["rename_collection", { id: "i", name: "n" }],
    ["move_decks", { ids: ["i", "j"], parent: "p", collection: null }],
    ["move_decks_to_new", { ids: ["i"], name: "n" }],
    ["archive_decks", { ids: ["i"] }],
    ["set_archived", { kind: "collection", id: "i", archived: true }],
    ["delete_counts", { ids: ["i"] }],
    ["delete_decks", { ids: ["i"] }],
    ["collection_counts", { id: "i" }],
    ["delete_collection", { id: "i", keepDecks: true }],
    ["archived", {}],
    ["recently_deleted", {}],
    ["restore_deleted", { kind: "card", id: "i" }],
    ["study", { query, after: "c", limit: 9 }],
    ["today", { day: query.day }],
    ["workload", {}],
    ["stats", { day }],
    ["set_setting", { name: "daily_minutes", value: "20" }],
    ["set_deck_course", { deck: "d", assessments: null, nice: true }],
    ["review", { prompt, grade: "good", mode: "typed", durationMs: 1_200 }],
    ["retract", { ticket: "r" }],
    ["settle_writes", {}],
    ["retry_writes", {}],
    ["quit_held", {}],
    ["retry_quit", {}],
    ["quit_anyway", {}],
    ["opening_notices", {}],
    ["kept_written", {}],
    ["check_typed", { prompt, given: "g", accents: "ignore" }],
    ["next_due", { scope: { kind: "deck", deck: "d" }, day }],
    ["add_cards", { deck: "d", cards: [card] }],
    ["card_for_edit", { id: "i" }],
    ["edit_card", { id: "i", seen: "s", edit: { back: "b" } }],
    ["suspend_card", { id: "i", on: true }],
    ["edit_card_later", { id: "i", editor: "e", seen: "s", edit: { back: "b" } }],
    ["settle_edit", { id: "i", editor: "e" }],
    ["flush_edit", { id: "i", editor: "e" }],
    ["discard_edit", { id: "i", editor: "e" }],
    // Raw, as the bridge sends bytes, never a list of numbers.
    ["add_media", bytes],
    ["set_deck_language", { deck: "d", language: "rust" }],
    ["study_card", { id: "i", mode: "typed" }],
    ["preview_card", { card }],
    ["rustfmt", { code: "fn main(){}", width: 60 }],
    ["clang_format", {}],
    ["keep_clang_format", bytes],
    ["rewind_points", {}],
    ["rewind_preview", { point: "p" }],
    ["rewind", { point: "p" }],
    ["rewind_progress", {}],
    ["rewinds", {}],
    ["unused_media", {}],
    ["remove_unused", {}],
    ["export_library", {}],
    ["backups", {}],
    ["restore_backup", { id: "b" }],
    ["libraries", {}],
    ["open_library", { id: "l" }],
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

// ---------- study ----------

/** One deck of 24 cards: 6 due, 6 mastered, 12 never reviewed. */
const STUDY: DeckSpec[] = [{ name: "Study", collection: null, cards: 24, due: 6, mastered: 6, reviewedToday: 0 }];

/** Both cores over one fake, so a test can change the fake under either. */
const studyCores: [string, (fake: FakeCore) => CoreApi][] = [
  ["FakeCore", (fake) => fake],
  ["TauriCore", (fake) => tauriOver(fake)],
];

function flip(scope: Scope = { kind: "all" }): StudyQuery {
  return { scope, mode: "flip", day: todayHere(), cards: null };
}

/** Every prompt a session asks, page by page. */
async function session(core: CoreApi, query: StudyQuery, limit: number): Promise<{ prompts: StudyPrompt[]; total: number | null }> {
  const first = await core.study(query, null, limit);
  const prompts = [...first.prompts];
  let next = first.next;
  const later: { at: number; total: number | null }[] = [];
  for (let pages = 0; next !== null && pages < 1_000; pages += 1) {
    // Nothing is answered, so the session holds every prompt read.
    const page = await core.study({ ...query, holding: prompts.map((p) => p.view.prompt) }, next, limit);
    later.push({ at: prompts.length, total: page.total });
    expect(page.prompts.length).toBeLessThanOrEqual(limit);
    prompts.push(...page.prompts);
    next = page.next;
  }
  expect(next).toBeNull();
  // A later page counts what it and the pages after it ask, where it's cheap to:
  // Flip and Cram, and practice with a card limit. Practice without one isn't counted again.
  const counted = query.mode === "flip" || query.mode === "cram" || query.cards !== null;
  for (const page of later) {
    expect(page.total).toBe(counted ? prompts.length - page.at : null);
  }
  return { prompts, total: first.total };
}

const promptId = (p: StudyPrompt) => `${p.view.prompt.card}/${p.view.prompt.key}`;

describe.each(studyCores)("%s study", (_, over) => {
  test("the workload reads each setting and sets one", async () => {
    const core = over(new FakeCore({ specs: STUDY }));
    expect(await core.workload()).toEqual({
      dailyMinutes: null,
      easyDays: [],
      holidays: [],
      newPerDay: 20,
      earlyDays: 2,
      currentShare: 50,
      currentDays: 14,
      nearDays: 5,
      finalDays: 2,
      finalCards: "likely_forget",
      assistantCards: "drafts",
      toolCards: "straight",
    });
    await core.setSetting("daily_minutes", "20");
    await core.setSetting("easy_days", "[7,6,6]");
    await core.setSetting("holidays", JSON.stringify([{ from: "2027-01-04", to: "2027-01-08" }]));
    const set = await core.workload();
    expect([set.dailyMinutes, set.easyDays, set.holidays]).toEqual([20, [6, 7], [{ from: "2027-01-04", to: "2027-01-08" }]]);
    await core.setSetting("final_days", "3");
    await core.setSetting("final_cards", '"every_card"');
    await core.setSetting("assistant_cards", '"straight"');
    await core.setSetting("tool_cards", '"drafts"');
    const last = await core.workload();
    expect([last.finalDays, last.finalCards, last.assistantCards, last.toolCards]).toEqual([3, "every_card", "straight", "drafts"]);
    const bad = [
      ["daily_minutes", "-5"],
      ["daily_minutes", "7"],
      ["daily_minutes", "x"],
      ["easy_days", "[8]"],
      ["holidays", '[{"from":"2027-01-09","to":"2027-01-08"}]'],
      ["new_per_day", "1001"],
      ["new_per_day", "-1"],
      ["holidays", "[null]"],
      ["final_days", "15"],
      ["final_cards", '"all"'],
      ["final_cards", "1"],
      ["assistant_cards", '"later"'],
      ["tool_cards", "true"],
      ["no_such", "1"],
    ] as const;
    for (const [name, value] of bad) {
      expect((await failure(core.setSetting(name, value))).kind, `${name} = ${value}`).toBe("badInput");
    }
    expect((await core.workload()).dailyMinutes).toBe(20);
  });

  test("a deck's assessments and nice mark are set", async () => {
    const core = over(new FakeCore({ specs: STUDY }));
    const [deck] = (await core.decks(today())).decks;
    if (!deck) throw new Error("no deck");
    await core.setDeckCourse(deck.id, { assessments: ["2027-03-01", "2027-02-01"], nice: true });
    const row = (await core.decks(today())).decks.find((d) => d.id === deck.id);
    expect([row?.assessments, row?.nice]).toEqual([["2027-02-01", "2027-03-01"], true]);
    await core.setDeckCourse(deck.id, { nice: false });
    const kept = (await core.decks(today())).decks.find((d) => d.id === deck.id);
    expect([kept?.assessments.length, kept?.nice]).toEqual([2, false]);
    expect((await failure(core.setDeckCourse(deck.id, { assessments: ["2027-02-30"] }))).kind).toBe("badInput");
    expect((await failure(core.setDeckCourse("x", {}))).kind).toBe("badId");
  });

  test("a card's nice mark is an edit", async () => {
    const core = over(new FakeCore({ specs: STUDY }));
    const [deck] = (await core.decks(today())).decks;
    const [id] = await core.addCards(deck?.id ?? "", [{ kind: "basic", front: "f", back: "b", extra: "", choices: [] }]);
    const card = await core.cardForEdit(id ?? "");
    await core.editCard(id ?? "", card?.seen ?? "", { nice: true });
    expect((await core.cardForEdit(id ?? ""))?.nice).toBe(true);
  });

  test("all due asks everything due, with a daily time set", async () => {
    const core = over(new FakeCore({ specs: STUDY }));
    await core.setSetting("daily_minutes", "5");
    const share = await session(core, flip(), 50);
    const all = await session(core, { ...flip(), ask: "allDue" }, 50);
    const [deck] = (await core.decks(today())).decks;
    expect(all.total).toBe((deck?.due ?? 0) + (deck?.new ?? 0));
    expect(share.total).toBeLessThan(all.total ?? 0);
  });

  test("study pages ask due then new", async () => {
    const core = over(new FakeCore({ specs: STUDY }));
    const [deck] = (await core.decks(today())).decks;
    if (!deck) throw new Error("no deck");
    const { prompts, total } = await session(core, flip({ kind: "deck", deck: deck.id }), 4);
    expect(total).toBe(deck.due + deck.new);
    expect(prompts).toHaveLength(total ?? -1);
    expect(new Set(prompts.map(promptId)).size).toBe(prompts.length);
    const states = prompts.map((p) => p.state);
    expect(states.slice(0, deck.due).every((s) => s === "due")).toBe(true);
    expect(states.slice(deck.due).every((s) => s === "new")).toBe(true);
    for (const p of prompts) {
      expect(p.view.deck).toBe(deck.id);
      expect(p.view.frontHtml).not.toBe("");
      expect(p.options).toEqual([]);
    }
    // A session of at most 5 cards asks the first 5.
    const five = await session(core, { ...flip(), cards: 5 }, 2);
    expect(five.total).toBe(5);
    expect(five.prompts.map(promptId)).toEqual(prompts.slice(0, 5).map(promptId));
  });

  test("practice modes ask only what they can", async () => {
    const core = over(new FakeCore({ specs: STUDY }));
    const all = await session(core, { ...flip(), mode: "cram" }, 50);
    for (const mode of ["typed", "match", "multiple_choice"] as const) {
      const { prompts, total } = await session(core, { ...flip(), mode }, 7);
      expect(prompts).toHaveLength(total ?? -1);
      expect(prompts.length).toBeGreaterThan(0);
      expect(prompts.length).toBeLessThan(all.prompts.length);
      for (const p of prompts) {
        expect(p.answer).not.toBeNull();
        expect([...(p.answer ?? "")].length).toBeLessThanOrEqual(60);
        if (mode === "multiple_choice") {
          expect(p.options).toHaveLength(4);
          expect(p.options).toContain(p.answer);
          expect(new Set(p.options).size).toBe(4);
        }
      }
    }
  });

  test("a review moves the card out of due", async () => {
    const core = over(new FakeCore({ specs: STUDY }));
    const before = (await core.decks(today())).decks[0];
    const first = (await core.study(flip(), null, 1)).prompts[0];
    if (!before || !first) throw new Error("nothing to study");
    expect(first.state).toBe("due");
    const queued = await core.review(first.view.prompt, "good", "flip", 3_000);
    expect(queued.ticket).toMatch(/^[0-9]+$/);
    const after = (await core.decks(today())).decks[0];
    expect(after?.due).toBe(before.due - 1);
    expect(after?.reviewedToday).toBe(before.reviewedToday + 1);
    const again = await session(core, flip(), 50);
    expect(again.prompts.map(promptId)).not.toContain(promptId(first));
    expect(await core.nextDue({ kind: "all" }, today())).not.toBeNull();
  });

  test("a new card begun counts against the cards left today", async () => {
    // More new cards than may be begun in a day.
    const core = over(new FakeCore({ specs: [{ name: "Many", collection: null, cards: 40, due: 2, mastered: 2, reviewedToday: 0 }] }));
    const before = (await core.decks(today())).decks[0];
    const page = await core.study(flip(), null, 50);
    const fresh = page.prompts.find((p) => p.state === "new");
    if (!before || !fresh) throw new Error("no new card");
    expect(before.newLeft).toBe(20);
    // New cards are counted up to the daily limit.
    expect(before.unreviewed).toBeGreaterThan(20);
    expect(before.newCards).toBe(20);
    await core.review(fresh.view.prompt, "good", "flip", 3_000);
    const after = (await core.decks(today())).decks[0];
    expect(after?.newLeft).toBe(19);
    // Counted up to the slots left: Review due begins no more.
    expect(after?.newCards).toBe(19);
  });

  test.each(["again", "good"] as const)("a reversed card begun today (%s) takes one slot, and the deck list agrees", async (grade) => {
    // Noon, so an hour later is the same day.
    vi.useFakeTimers({ toFake: ["Date"] });
    vi.setSystemTime(new Date(2026, 5, 10, 12).getTime());
    try {
      // More new cards than may be begun in a day, across two decks.
      const core = over(
        new FakeCore({
          specs: [
            { name: "One", collection: null, cards: 12, due: 0, mastered: 0, reviewedToday: 0 },
            { name: "Two", collection: null, cards: 30, due: 0, mastered: 0, reviewedToday: 0 },
          ],
        }),
      );
      const asked = await session(core, flip(), 50);
      const counts = new Map<string, number>();
      for (const p of asked.prompts) {
        counts.set(p.view.prompt.card, (counts.get(p.view.prompt.card) ?? 0) + 1);
      }
      const both = asked.prompts.find((p) => counts.get(p.view.prompt.card) === 2);
      if (!both) throw new Error("no reversed card");
      // One side answered: missed, it's due again within the hour; passed, it rests.
      await core.review(both.view.prompt, grade, "flip", 3_000);
      vi.setSystemTime(Date.now() + HOUR_MS);
      const cardsOf = (prompts: StudyPrompt[]) => new Set(prompts.map((p) => p.view.prompt.card));
      const all = cardsOf((await session(core, flip(), 7)).prompts);
      expect(all.size).toBe(20);
      expect(all.has(both.view.prompt.card)).toBe(true);
      const decks = (await core.decks(today())).decks;
      expect(readyAll(decks).cards).toBe(all.size);
      for (const d of decks) {
        const mine = cardsOf((await session(core, flip({ kind: "deck", deck: d.id }), 7)).prompts);
        expect(readyIn(d)).toBe(mine.size);
      }
      // Review all takes the oldest new cards: twenty fit in the first deck and part of the second.
      expect(readyAll(decks).from).toBe(2);
    } finally {
      vi.useRealTimers();
    }
  });

  test("a due card begun on another day takes a slot for its new side, and counts once", async () => {
    vi.useFakeTimers({ toFake: ["Date"] });
    vi.setSystemTime(new Date(2026, 5, 10, 12).getTime());
    try {
      const core = over(
        new FakeCore({
          specs: [
            { name: "One", collection: null, cards: 12, due: 0, mastered: 0, reviewedToday: 0 },
            { name: "Two", collection: null, cards: 30, due: 0, mastered: 0, reviewedToday: 0 },
          ],
        }),
      );
      const asked = await session(core, flip(), 50);
      const counts = new Map<string, number>();
      for (const p of asked.prompts) {
        counts.set(p.view.prompt.card, (counts.get(p.view.prompt.card) ?? 0) + 1);
      }
      const both = asked.prompts.find((p) => counts.get(p.view.prompt.card) === 2);
      if (!both) throw new Error("no reversed card");
      // Missed one side, then a day later: due, its other side still new.
      await core.review(both.view.prompt, "again", "flip", 3_000);
      vi.setSystemTime(new Date(2026, 5, 11, 12).getTime());
      const cardsOf = (prompts: StudyPrompt[]) => new Set(prompts.map((p) => p.view.prompt.card));
      const again = (await session(core, flip(), 7)).prompts;
      expect(again.filter((p) => p.view.prompt.card === both.view.prompt.card)).toHaveLength(2);
      expect(cardsOf(again).size).toBe(20);
      const decks = (await core.decks(today())).decks;
      expect(readyAll(decks).cards).toBe(20);
      for (const d of decks) {
        expect(readyIn(d)).toBe(cardsOf((await session(core, flip({ kind: "deck", deck: d.id }), 7)).prompts).size);
      }
    } finally {
      vi.useRealTimers();
    }
  });

  test("the day's slots come from the oldest cards, so a later deck can get none", async () => {
    const core = over(
      new FakeCore({
        specs: [
          { name: "One", collection: null, cards: 25, due: 0, mastered: 0, reviewedToday: 0 },
          { name: "Two", collection: null, cards: 5, due: 0, mastered: 0, reviewedToday: 0 },
        ],
      }),
    );
    const asked = await session(core, flip(), 50);
    const decks = (await core.decks(today())).decks;
    const fromDecks = new Set(asked.prompts.map((p) => decks.find((d) => d.id === p.view.deck || d.name === p.view.deck)?.id));
    expect(fromDecks.size).toBe(1);
    expect(readyAll(decks)).toMatchObject({ cards: 20, from: 1 });
  });

  test.each(["flip", "cram"] as const)("a %s session never asks a card answered since it began", async (mode) => {
    // Answers come after the page was read, as a person's do: one in the
    // session's first millisecond counts as seen before it.
    vi.useFakeTimers({ toFake: ["Date"] });
    try {
      const core = over(new FakeCore({ specs: STUDY }));
      const query = { ...flip(), mode };
      const page = await core.study(query, null, 3);
      for (const p of page.prompts) {
        vi.setSystemTime(Date.now() + 1_000);
        await core.review(p.view.prompt, "again", mode, 1_000);
      }
      const rest = await core.study(query, page.next, MAX_PAGE);
      expect(rest.prompts.length).toBeGreaterThan(0);
      const answered = new Set(page.prompts.map(promptId));
      expect(rest.prompts.some((p) => answered.has(promptId(p)))).toBe(false);
    } finally {
      vi.useRealTimers();
    }
  });

  test("retract puts it back", async () => {
    const core = over(new FakeCore({ specs: STUDY }));
    const before = (await core.decks(today())).decks[0];
    const fresh = (await session(core, flip(), 50)).prompts.find((p) => p.state === "new");
    if (!before || !fresh) throw new Error("no new card");
    const { ticket } = await core.review(fresh.view.prompt, "easy", "flip", 1_000);
    expect((await core.decks(today())).decks[0]?.new).toBe(before.new - 1);
    await core.retract(ticket);
    expect((await core.decks(today())).decks[0]).toEqual(before);
    expect((await session(core, flip(), 50)).prompts.map(promptId)).toContain(promptId(fresh));
    // Undoing twice does nothing more, nor does undoing an answer never given; a bad ticket is refused.
    await core.retract(ticket);
    await core.retract("999");
    expect((await core.decks(today())).decks[0]).toEqual(before);
    expect((await failure(core.retract("x"))).kind).toBe("badInput");
  });

  test("typed checks agree", async () => {
    const fake = new FakeCore({ specs: [] });
    const core = over(fake);
    const deck = await core.createDeck("Answers", null);
    expect(typedCases.length).toBeGreaterThan(20);
    for (const c of typedCases) {
      const card = fake.addCard(deck, "typed", "Q", c.answer);
      for (const accents of ["count", "ignore"] as const) {
        const verdict = await core.checkTyped({ card, key: "front" }, c.given, accents);
        expect(verdict, `${c.given} for ${c.answer}, accents ${accents}`).toEqual({ right: c[accents], expected: c.answer.replace(/^`|`$/g, "") });
      }
    }
    const card = fake.addCard(deck, "typed", "Q", "A");
    expect((await core.checkTyped({ card, key: "front" }, "a".repeat(1_000), "count")).right).toBe(false);
    expect((await failure(core.checkTyped({ card, key: "front" }, "é".repeat(1_001), "count"))).kind).toBe("badInput");
    const long = fake.addCard(deck, "basic", "Q", "one line\n\nand another");
    expect((await failure(core.checkTyped({ card: long, key: "front" }, "x", "count"))).kind).toBe("badInput");
    expect((await failure(core.checkTyped({ card, key: "side" }, "x", "count"))).kind).toBe("badInput");
    expect((await failure(core.checkTyped({ card: "x", key: "front" }, "x", "count"))).kind).toBe("badId");
  });

  test("a deleted card's review is gone", async () => {
    const fake = new FakeCore({ specs: STUDY });
    const core = over(fake);
    const [first, second] = (await core.study(flip(), null, 2)).prompts;
    if (!first || !second) throw new Error("nothing to study");
    fake.deleteCard(first.view.prompt.card);
    // An answer is queued at once, then dropped and named once written.
    const gone = await core.review(first.view.prompt, "good", "flip", 1_000);
    expect(await failure(core.checkTyped(first.view.prompt, "x", "count"))).toEqual({ kind: "gone" });
    // A prompt the card doesn't ask is gone too.
    const other = { card: second.view.prompt.card, key: "c9" };
    const alsoGone = await core.review(other, "good", "flip", 1_000);
    expect(await core.settleWrites()).toEqual({ saving: false, failed: null, gone: [gone.ticket, alsoGone.ticket] });
  });

  test("a later page counts what is left once unread cards are deleted", async () => {
    for (const [mode, cards] of [["flip", null], ["cram", null], ["typed", 25], ["match", 25], ["multiple_choice", 25]] as const) {
      const fake = new FakeCore({ specs: STUDY });
      const core = over(fake);
      const query = { ...flip(), mode, cards };
      const first = await core.study(query, null, 3);
      const whole = await session(core, query, 3);
      // Two cards not read yet, deleted elsewhere.
      const unread = whole.prompts.slice(3).map((p) => p.view.prompt.card);
      const gone = [...new Set(unread)].slice(-2);
      for (const card of gone) {
        fake.deleteCard(card);
      }
      const second = await core.study(query, first.next, 3);
      const asked = whole.prompts.slice(3).filter((p) => !gone.includes(p.view.prompt.card)).length;
      expect(second.total, mode).toBe(asked);
    }
  });

  test("a suspended card is counted in the total only, and never asked", async () => {
    const fake = new FakeCore({ specs: STUDY });
    const core = over(fake);
    const [before] = (await core.decks(today())).decks;
    if (!before) throw new Error("no deck");
    const asked = await session(core, { ...flip(), mode: "cram" }, 50);
    const card = asked.prompts[0]?.view.prompt.card ?? "";
    fake.suspendElsewhere(card);
    const [after] = (await core.decks(today())).decks;
    expect(after?.total).toBe(before.total);
    expect((after?.mastered ?? 0) + (after?.learning ?? 0) + (after?.unreviewed ?? 0)).toBe(before.mastered + before.learning + before.unreviewed - 1);
    const again = await session(core, { ...flip(), mode: "cram" }, 50);
    expect(again.prompts.some((p) => p.view.prompt.card === card)).toBe(false);
  });

  test("a card is suspended and brought back", async () => {
    const core = over(new FakeCore({ specs: STUDY }));
    const [first] = (await core.study(flip(), null, 1)).prompts;
    const id = first?.view.prompt.card ?? "";
    const read = await core.cardForEdit(id);
    await core.suspendCard(id, true);
    expect((await core.card(id))?.suspended).toBe(true);
    expect(await core.studyCard(id, "flip")).toEqual([]);
    // An edit under way isn't met by it.
    expect((await core.editCard(id, read?.seen ?? "", { back: "new" })).kind).toBe("saved");
    await core.suspendCard(id, false);
    expect((await core.card(id))?.suspended).toBe(false);
    expect((await core.studyCard(id, "flip")).length).toBeGreaterThan(0);
    expect((await failure(core.suspendCard("x", true))).kind).toBe("badId");
    expect((await failure(core.suspendCard("00000000-0000-7000-8000-000000000000", true))).kind).toBe("gone");
  });

  test("tags are added, edited, and met when changed elsewhere", async () => {
    const core = over(new FakeCore({ specs: STUDY }));
    const [deck] = (await core.decks(today())).decks;
    const card: CardInput = { kind: "basic", front: "f", back: "b", extra: "", choices: [], tags: ["europe"] };
    const [id] = await core.addCards(deck?.id ?? "", [card]);
    const read = await core.cardForEdit(id ?? "");
    expect(read?.tags).toEqual(["europe"]);
    expect((await core.editCard(id ?? "", read?.seen ?? "", { tags: ["europe", "west"] })).kind).toBe("saved");
    expect((await core.card(id ?? ""))?.tags).toEqual(["europe", "west"]);
    const met = await core.editCard(id ?? "", read?.seen ?? "", { tags: ["mine"] });
    expect(met.kind === "changedElsewhere" && met.card.tags).toEqual(["europe", "west"]);
    expect((await core.editCard(id ?? "", read?.seen ?? "", { back: "c" })).kind).toBe("saved");
    // An imported card's tag may be two words, and the card is still added again whole.
    const [again] = await core.addCards(deck?.id ?? "", [{ ...card, tags: ["west europe"] }]);
    expect((await core.cardForEdit(again ?? ""))?.tags).toEqual(["west europe"]);
  });

  test("a suspended card is never called due", async () => {
    const fake = new FakeCore({ specs: STUDY });
    const core = over(fake);
    const [due] = (await core.study(flip(), null, 1)).prompts;
    if (!due) throw new Error("nothing due");
    expect(due.state).toBe("due");
    fake.suspendElsewhere(due.view.prompt.card);
    const shown = await core.card(due.view.prompt.card);
    expect(shown?.state).not.toBe("due");
  });

  test.each(["flip", "typed", "multiple_choice", "match", "cram"] as const)("one card reads as a %s session shows it", async (mode) => {
    const fake = new FakeCore({ specs: STUDY });
    const core = over(fake);
    const [deck] = (await core.decks(today())).decks;
    const query: StudyQuery = { scope: { kind: "deck", deck: deck?.id ?? "" }, mode, day: todayHere(), cards: null };
    const { prompts } = await session(core, query, MAX_PAGE);
    const cards = [...new Set(prompts.map((p) => p.view.prompt.card))];
    expect(cards.length).toBeGreaterThan(0);
    for (const card of cards) {
      expect(await core.studyCard(card, mode)).toEqual(prompts.filter((p) => p.view.prompt.card === card));
    }
    fake.suspendElsewhere(cards[0] ?? "");
    expect(await core.studyCard(cards[0] ?? "", mode)).toEqual([]);
    expect(await core.studyCard("00000000-0000-7000-8000-000000000000", mode)).toEqual([]);
    expect((await failure(core.studyCard("x", mode))).kind).toBe("badId");
  });

  test("a bad study query is refused", async () => {
    const core = over(new FakeCore({ specs: STUDY }));
    expect((await failure(core.study({ ...flip(), day: { zone: "UTC", now: Date.now() - 37 * HOUR_MS } }, null, 10))).kind).toBe("badInput");
    expect((await failure(core.study({ ...flip(), cards: 0 }, null, 10))).kind).toBe("badInput");
    expect((await failure(core.study(flip(), "garbage", 10))).kind).toBe("badInput");
    expect((await failure(core.study(flip(), null, 0))).kind).toBe("badInput");
    expect((await failure(core.study(flip(), null, MAX_PAGE + 1))).kind).toBe("badInput");
    expect((await failure(core.study(flip({ kind: "deck", deck: "x" }), null, 10))).kind).toBe("badId");
    expect((await failure(core.nextDue({ kind: "deck", deck: "x" }, today()))).kind).toBe("badId");
  });
});

test("the large library's first study page comes quickly", async () => {
  const core = new FakeCore(LARGE);
  const started = performance.now();
  const page = await core.study({ scope: { kind: "all" }, mode: "multiple_choice", day: todayHere(), cards: 20 }, null, 20);
  expect(page.prompts).toHaveLength(20);
  expect(performance.now() - started).toBeLessThan(2_000);
});

describe.each(studyCores)("%s drafts and connections", (_, over) => {
  const note = { by: "Claude Desktop", source: "Notes", passage: null };

  test("drafts and suggestions are listed, shown, kept and discarded", async () => {
    const fake = new FakeCore({ decks: 0, cards: 0 });
    const core = over(fake);
    const deck = await core.createDeck("Cells", null);
    const card = fake.addCard(deck, "basic", "Mitochondria", "Powerhouse");
    const [one, two] = [fake.addDraftCard(deck, "basic", "Ribosome", "Protein", note), fake.addDraftCard(deck, "basic", "Golgi", "Packs", note)];
    fake.suggestChange(card, { front: null, back: "Power plant", extra: null, tags: null, note: { ...note, by: "Claude Code" } });
    expect(await core.draftCounts()).toEqual({ drafts: 2, suggestions: 1 });
    const ids = await core.draftIds();
    expect(new Set(ids)).toEqual(new Set([one, two, card]));
    const shown = await core.draftCards(ids);
    const change = shown.find((c) => c.id === card)?.suggestion;
    expect([change?.frontHtml, change?.backHtml?.includes("Power plant"), change?.note.by]).toEqual([null, true, "Claude Code"]);
    expect(shown.find((c) => c.id === one)?.draft?.by).toBe("Claude Desktop");
    expect(await core.keepCards([one ?? "", card], {})).toEqual({ drafts: 1, suggestions: 1, gone: 0 });
    expect(await core.discardCards([two ?? ""], {})).toEqual({ drafts: 1, suggestions: 0, gone: 0 });
    expect(await core.draftIds()).toEqual([]);
    // A discarded draft comes back from Recently deleted as a draft, as in the core.
    const [binned] = await core.recentlyDeleted();
    if (!binned) throw new Error("nothing in Recently deleted");
    await core.restoreDeleted(binned.what);
    expect(await core.draftIds()).toEqual([two]);
    expect(await core.draftCounts()).toEqual({ drafts: 1, suggestions: 0 });
    await core.discardCards([two ?? ""], {});
    expect((await failure(core.draftCards(["x"]))).kind).toBe("badId");
  });

  test("Keep and Discard leave a card that changed since it showed, and keep suggested tags", async () => {
    const fake = new FakeCore({ decks: 0, cards: 0 });
    const core = over(fake);
    const deck = await core.createDeck("Cells", null);
    const card = fake.addCard(deck, "basic", "Mitochondria", "Powerhouse");
    const draft = fake.addDraftCard(deck, "basic", "Ribosome", "Protein", note);
    fake.suggestChange(card, { front: null, back: null, extra: null, tags: ["organelle"], note });
    const shown = Object.fromEntries((await core.draftCards([card, draft])).map((c) => [c.id, c.version]));
    fake.suggestChange(draft, { front: "Ribosomes", back: null, extra: null, tags: null, note });
    expect(await core.keepCards([card, card, draft], shown)).toEqual({ drafts: 0, suggestions: 1, gone: 0, changed: 1 });
    expect(await core.discardCards([draft], shown)).toEqual({ drafts: 0, suggestions: 0, gone: 0, changed: 1 });
    expect((await core.draftCards([draft]))[0]?.draft?.by).toBe("Claude Desktop");
    // The kept tags show once something waits on the card again.
    fake.suggestChange(card, { front: "Mitochondrion", back: null, extra: null, tags: null, note });
    expect((await core.draftCards([card]))[0]?.tags).toEqual(["organelle"]);
  });

  test("Keep and Discard pass over a card that no longer waits, rather than call it changed", async () => {
    const fake = new FakeCore({ decks: 0, cards: 0 });
    const core = over(fake);
    const deck = await core.createDeck("Cells", null);
    const card = fake.addCard(deck, "basic", "Mitochondria", "Powerhouse");
    fake.suggestChange(card, { front: null, back: null, extra: null, tags: ["organelle"], note });
    const shown = Object.fromEntries((await core.draftCards([card])).map((c) => [c.id, c.version]));
    // Another window keeps it first.
    expect(await core.keepCards([card], shown)).toEqual({ drafts: 0, suggestions: 1, gone: 0 });
    expect(await core.keepCards([card], shown)).toEqual({ drafts: 0, suggestions: 0, gone: 0 });
    expect(await core.discardCards([card], shown)).toEqual({ drafts: 0, suggestions: 0, gone: 0 });
  });

  test("an archived deck and what deleting it would take count its drafts, as deleting it does", async () => {
    const fake = new FakeCore({ decks: 0, cards: 0 });
    const core = over(fake);
    const deck = await core.createDeck("Cells", null);
    fake.addDraftCard(deck, "basic", "Ribosome", "Protein", note);
    await core.setArchived("deck", deck, true);
    expect((await core.archived())[0]?.cards).toBe(1);
    expect(await core.deleteCounts([deck])).toEqual({ decks: 1, cards: 1 });
    expect(await core.deleteDecks([deck])).toEqual({ decks: 1, cards: 1 });
  });

  test("a draft goes with its deck, and comes back with it", async () => {
    const fake = new FakeCore({ decks: 0, cards: 0 });
    const core = over(fake);
    const deck = await core.createDeck("Cells", null);
    const draft = fake.addDraftCard(deck, "basic", "Ribosome", "Protein", note);
    await core.deleteDecks([deck]);
    expect(await core.draftIds()).toEqual([]);
    expect(await core.keepCards([draft], {})).toEqual({ drafts: 0, suggestions: 0, gone: 1 });
    const [binned] = await core.recentlyDeleted();
    if (!binned) throw new Error("nothing in Recently deleted");
    await core.restoreDeleted(binned.what);
    expect(await core.draftIds()).toEqual([draft]);
  });

  test("a draft kept joins its deck in card order, so paging finds it", async () => {
    const fake = new FakeCore({ decks: 0, cards: 0 });
    const core = over(fake);
    const deck = await core.createDeck("Cells", null);
    const draft = fake.addDraftCard(deck, "basic", "Ribosome", "Protein", note);
    const card = fake.addCard(deck, "basic", "Mitochondria", "Powerhouse");
    await core.keepCards([draft], {});
    const query = { text: "", deck };
    const first = await core.browse(query, null, 1);
    const second = await core.browse(query, first.next, 1);
    expect([...first.rows, ...second.rows].map((r) => r.id)).toEqual([draft, card]);
  });

  test("a suggestion kept is an edit: an older read can't save over it, and its extra is searched", async () => {
    const fake = new FakeCore({ decks: 0, cards: 0 });
    const core = over(fake);
    const deck = await core.createDeck("Cells", null);
    const card = fake.addCard(deck, "basic", "Mitochondria", "Powerhouse");
    const read = await core.cardForEdit(card);
    fake.suggestChange(card, { front: null, back: "Power plant", extra: "Has its own genome", tags: null, note });
    await core.keepCards([card], {});
    const stale = await core.editCard(card, read?.seen ?? "", { back: "Energy" });
    expect(stale).toMatchObject({ kind: "changedElsewhere", card: { back: "Power plant" } });
    const found = await core.browse({ text: "genome", deck: null }, null, 10);
    expect(found.rows.map((r) => r.id)).toEqual([card]);
  });

  test("connections turn on, keep addresses and renew the key", async () => {
    const core = over(new FakeCore({ decks: 0, cards: 0 }));
    const before = await core.connections();
    expect([before?.on, before?.state, before?.port]).toEqual([false, "off", 8765]);
    const on = await core.setConnections(true, 8765, [" https://example.com", "https://example.com"]);
    expect([on.on, on.state, on.allowed]).toEqual([true, "listening", ["https://example.com"]]);
    expect((await core.newConnectionsKey()).key).not.toBe(on.key);
    expect((await failure(core.setConnections(true, 80, []))).kind).toBe("badInput");
    expect((await failure(core.setConnections(true, 8765, ["example"]))).kind).toBe("badInput");
    expect(await core.installCli()).toEqual({ kind: "installed", path: "/Users/someone/.local/bin/kata" });
  });
});
