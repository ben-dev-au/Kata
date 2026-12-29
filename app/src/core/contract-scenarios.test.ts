// SPDX-License-Identifier: AGPL-3.0-or-later
// The contract scenarios in `contract/`, told to the made-up library. The
// core's tests tell the same stories to the Rust core, so the two count alike.
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { Ask, CardEdit, CardKind, CoreError, Day, Grade, Scope, StudyMode, StudyQuery } from "./api";
import { FakeCore } from "./fake";

/** When a story starts unless it says, as the core's runner starts it: an hour into a UTC day. */
const START = "2025-12-03T01:00:00Z";
/** A page holds this many prompts, so every story reads several. */
const PAGE = 4;

type Step = Record<string, unknown>;
interface Scenario {
  about: string;
  /** The time zone the story's days are in; UTC unless given. */
  zone?: string;
  /** When the story starts, as an RFC 3339 instant. */
  start?: string;
  steps: Step[];
}

const files = import.meta.glob<Scenario>("../../../contract/*.json", { eager: true, import: "default" });
const scenarios: [string, Scenario][] = Object.entries(files)
  .map(([path, scenario]): [string, Scenario] => [path.slice(path.lastIndexOf("/") + 1), scenario])
  .sort((a, b) => a[0].localeCompare(b[0]));

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"] });
});

afterEach(() => {
  vi.useRealTimers();
});

test("the scenarios are found", () => {
  expect(scenarios.length).toBeGreaterThanOrEqual(5);
});

/** The fields a step sets, as an edit: any of `kind`, `front` and `back`. */
function editOf(arg: Record<string, unknown>): CardEdit {
  const edit: CardEdit = {};
  for (const field of ["kind", "front", "back"] as const) {
    if (field in arg) Object.assign(edit, { [field]: arg[field] });
  }
  return edit;
}

test.each(scenarios)("the made-up library keeps %s", async (name, scenario) => {
  vi.setSystemTime(Date.parse(scenario.start ?? START));
  const core = new FakeCore({ specs: [] });
  const decks = new Map<string, string>();
  const collections = new Map<string, string>();
  const cards: string[] = [];
  const answers: string[] = [];
  /** The editor's reads kept by name, each a stamp to save from. */
  const reads = new Map<string, string>();
  /** Rewind points kept by name: the newest when marked. */
  const marks = new Map<string, string>();
  let zone = scenario.zone ?? "UTC";
  const day = (): Day => ({ zone, now: Date.now() });
  const deckId = (deck: unknown) => {
    const found = decks.get(String(deck));
    if (found === undefined) throw new Error(`${name}: no deck ${String(deck)}`);
    return found;
  };
  const collectionId = (collection: unknown) => {
    const found = collections.get(String(collection));
    if (found === undefined) throw new Error(`${name}: no collection ${String(collection)}`);
    return found;
  };
  const deckIds = (names: unknown) => (names as string[]).map(deckId);
  const cardId = (n: unknown) => {
    const found = cards[Number(n)];
    if (found === undefined) throw new Error(`${name}: no card ${String(n)}`);
    return found;
  };

  for (const [i, step] of scenario.steps.entries()) {
    const at = `${name} step ${String(i)}`;
    const [[verb, arg]] = Object.entries(step) as [[string, Record<string, unknown>]];
    switch (verb) {
      case "deck": {
        decks.set(String(arg), await core.createDeck(String(arg), null));
        break;
      }
      case "add": {
        for (let n = 0; n < Number(arg["count"]); n += 1) {
          const number = cards.length;
          const back = typeof arg["back"] === "string" ? arg["back"] : `a${String(number)}`;
          cards.push(core.addCard(deckId(arg["deck"]), arg["kind"] as CardKind, `Q${String(number)}`, back));
        }
        break;
      }
      case "answer": {
        const ms = typeof arg["durationMs"] === "number" ? arg["durationMs"] : 10_000;
        const done = await core.review({ card: cardId(arg["card"]), key: String(arg["key"]) }, arg["grade"] as Grade, "flip", ms);
        answers.push(done.ticket);
        break;
      }
      case "answerElsewhere": {
        const ms = typeof arg["durationMs"] === "number" ? arg["durationMs"] : 10_000;
        const when = Date.now() + (typeof arg["at"] === "number" ? arg["at"] : 0);
        core.answerElsewhere({ card: cardId(arg["card"]), key: String(arg["key"] ?? "front") }, arg["grade"] as Grade, ms, when);
        break;
      }
      case "import": {
        const name = String(arg["deck"]);
        const deck = decks.get(name) ?? (await core.createDeck(name, null));
        decks.set(name, deck);
        const now = Date.now();
        const files = (arg["cards"] as { answers?: { key?: string; grade: Grade; at: number }[] }[]).map((c) => ({
          answers: (c.answers ?? []).map((a) => ({ key: a.key ?? "front", grade: a.grade, at: now + a.at })),
        }));
        cards.push(...core.importCards(deck, files, now));
        break;
      }
      case "today": {
        const today = await core.today(day());
        if ("offered" in arg) {
          const offered = today.offered.map((p) => cards.indexOf(p.card));
          expect(offered, `${at}: offered`).toEqual(arg["offered"]);
        }
        if ("budgetMs" in arg) expect(today.budgetMs, `${at}: budget`).toBe(arg["budgetMs"]);
        if ("catchingUpDays" in arg) {
          // Read on its own after the counts (decision 107); the counts say whether it has days to say.
          const days = await core.catchingUp(day());
          expect(days, `${at}: catching up`).toBe(arg["catchingUpDays"]);
          expect(today.dueLeftOut, `${at}: due left out`).toBe(days !== null);
        }
        if ("niceWaiting" in arg) expect(today.niceWaiting, `${at}: nice waiting`).toBe(arg["niceWaiting"]);
        if ("holidayUntil" in arg) expect(today.holidayUntil, `${at}: holiday until`).toBe(arg["holidayUntil"]);
        if ("early" in arg) expect(today.early.map((p) => cards.indexOf(p.card)), `${at}: early`).toEqual(arg["early"]);
        if ("plans" in arg) {
          // Each plan's deck by name.
          const expected = (arg["plans"] as Record<string, unknown>[]).map((p) => ({ ...p, deck: deckId(p["deck"]) }));
          expect(today.plans, `${at}: plans`).toEqual(expected);
        }
        const known = new Set(["offered", "early", "budgetMs", "catchingUpDays", "niceWaiting", "holidayUntil", "plans"]);
        for (const key of Object.keys(arg)) {
          if (!known.has(key)) throw new Error(`${at}: no today key ${key}`);
        }
        break;
      }
      case "undo": {
        const review = answers[Number(arg)];
        if (review === undefined) throw new Error(`${at}: no answer ${String(arg)}`);
        await core.retract(review);
        break;
      }
      case "edit": {
        const id = cardId(arg["card"]);
        const seen = (await core.cardForEdit(id))?.seen ?? "";
        const saved = await core.editCard(id, seen, editOf(arg));
        if (saved.kind !== "saved") throw new Error(`${at}: not saved`);
        break;
      }
      case "read": {
        reads.set(String(arg["as"]), (await core.cardForEdit(cardId(arg["card"])))?.seen ?? "");
        break;
      }
      case "editFrom": {
        const seen = reads.get(String(arg["read"]));
        if (seen === undefined) throw new Error(`${at}: no read ${String(arg["read"])}`);
        const outcome = await core.editCard(cardId(arg["card"]), seen, editOf(arg));
        expect(outcome.kind, at).toBe(arg["outcome"]);
        if (outcome.kind === "saved" && "as" in arg) reads.set(String(arg["as"]), outcome.seen);
        break;
      }
      case "addDraft": {
        for (let n = 0; n < Number(arg["count"]); n += 1) {
          const number = cards.length;
          const note = { by: "an assistant", source: null, passage: null };
          cards.push(core.addDraftCard(deckId(arg["deck"]), arg["kind"] as CardKind, `Q${String(number)}`, `a${String(number)}`, note));
        }
        break;
      }
      case "suggest": {
        const text = (key: string): string | null => (typeof arg[key] === "string" ? arg[key] : null);
        const note = { by: "an assistant", source: null, passage: null };
        core.suggestChange(cardId(arg["card"]), { front: text("front"), back: text("back"), extra: null, tags: null, note });
        break;
      }
      case "keep":
      case "discard": {
        const ids = (arg as unknown as number[]).map((n) => cardId(n));
        if (verb === "keep") core.keepDrafts(ids);
        else core.discardDrafts(ids);
        break;
      }
      case "suspend": {
        core.suspendElsewhere(cardId(arg));
        break;
      }
      case "deckField": {
        const change: { assessments?: string[]; nice?: boolean } = {};
        if ("assessments" in arg) change.assessments = arg["assessments"] as string[];
        if ("nice" in arg) change.nice = Boolean(arg["nice"]);
        if (Object.keys(change).length > 0) await core.setDeckCourse(deckId(arg["deck"]), change);
        if ("parent" in arg) await core.moveDecks([deckId(arg["deck"])], arg["parent"] === null ? null : deckId(arg["parent"]), null);
        if ("archived" in arg) await core.setArchived("deck", deckId(arg["deck"]), Boolean(arg["archived"]));
        break;
      }
      case "setting": {
        await core.setSetting(String(arg["name"]), JSON.stringify(arg["value"]));
        break;
      }
      case "nice": {
        core.markNice(cardId(arg["card"]), Boolean(arg["value"]));
        break;
      }
      case "delete": {
        core.deleteCard(cardId(arg));
        break;
      }
      case "restoreCard": {
        await core.restoreDeleted({ kind: "card", id: cardId(arg) });
        break;
      }
      case "move": {
        const moved = core.moveDecks([deckId(arg["deck"])], typeof arg["parent"] === "string" ? deckId(arg["parent"]) : null, null);
        if (arg["refused"] === true) {
          const error: unknown = await moved.then(() => null, (e: unknown) => e);
          expect((error as CoreError | null)?.detail.kind, `${at}: refused`).toBe("badInput");
        } else {
          await moved;
        }
        break;
      }
      case "archive": {
        await core.setArchived("deck", deckId(arg["deck"]), Boolean(arg["archived"]));
        break;
      }
      case "deleteTree": {
        const counts = await core.deleteDecks([deckId(arg["deck"])]);
        expect(counts, `${at}: what it took`).toEqual({ decks: arg["decks"], cards: arg["cards"] });
        break;
      }
      case "collection": {
        collections.set(String(arg), await core.createCollection(String(arg)));
        break;
      }
      case "moveDecks": {
        const moving = deckIds(arg["decks"]);
        if (typeof arg["newCollection"] === "string") {
          collections.set(arg["newCollection"], await core.moveDecksToNew(moving, arg["newCollection"]));
          break;
        }
        const parent = "parent" in arg ? deckId(arg["parent"]) : null;
        const moved = core.moveDecks(moving, parent, "collection" in arg ? collectionId(arg["collection"]) : null);
        const error: unknown = await moved.then(() => null, (e: unknown) => e);
        expect((error as CoreError | null)?.detail.kind, `${at}: refused`).toBe(arg["refused"] === true ? "badInput" : undefined);
        break;
      }
      case "renameCollection": {
        const id = collectionId(arg["collection"]);
        await core.renameCollection(id, String(arg["to"]));
        collections.delete(String(arg["collection"]));
        collections.set(String(arg["to"]), id);
        break;
      }
      case "archiveDecks": {
        await core.archiveDecks(deckIds(arg));
        break;
      }
      case "deleteDecks": {
        const counts = await core.deleteDecks(deckIds(arg["names"]));
        expect(counts, `${at}: what it took`).toEqual({ decks: arg["decks"], cards: arg["cards"] });
        break;
      }
      case "deleteCollection": {
        const counts = await core.deleteCollection(collectionId(arg["collection"]), arg["keepDecks"] === true);
        expect(counts, `${at}: what it took`).toEqual({ decks: arg["decks"], cards: arg["cards"] });
        break;
      }
      case "restoreCollection": {
        await core.restoreDeleted({ kind: "collection", id: collectionId(arg) });
        break;
      }
      case "deleted": {
        const listed = (await core.recentlyDeleted()).map((d) => ({ name: d.name, decks: d.decks, cards: d.cards }));
        expect(listed, `${at}: Recently deleted`).toEqual(arg);
        break;
      }
      case "restore": {
        await core.restoreDeleted({ kind: "deck", id: deckId(arg) });
        break;
      }
      case "wait": {
        vi.setSystemTime(Date.now() + Number(arg));
        break;
      }
      case "zone": {
        zone = String(arg);
        break;
      }
      case "mark": {
        const [newest] = await core.rewindPoints();
        if (newest === undefined) throw new Error(`${at}: nothing to mark`);
        marks.set(String(arg), newest.key);
        break;
      }
      case "rewindTo": {
        const point = marks.get(String(arg));
        if (point === undefined) throw new Error(`${at}: no mark ${String(arg)}`);
        await core.rewind(point);
        break;
      }
      case "preview": {
        const point = marks.get(String(arg["at"]));
        if (point === undefined) throw new Error(`${at}: no mark ${String(arg["at"])}`);
        const preview = await core.rewindPreview(point);
        for (const [field, expected] of Object.entries(arg).filter(([f]) => f !== "at")) {
          expect((preview as unknown as Record<string, unknown>)[field], `${at}: preview ${field}`).toEqual(expected);
        }
        break;
      }
      case "deckOrder": {
        const names = (await core.decks(day())).decks.map((d) => d.name);
        expect(names, `${at}: the deck list's order`).toEqual(arg);
        break;
      }
      case "stats": {
        // Cards studied today and yesterday, right first time, and the prompts due on each of the next 7 days.
        const stats = await core.stats(day());
        const got: Record<string, unknown> = {
          studiedToday: stats.studied.at(-1),
          studiedYesterday: stats.studied.at(-2),
          rightFirstTime: stats.rightFirstTime,
          nextWeekPrompts: stats.nextWeek.map((d) => d.prompts),
        };
        for (const [field, expected] of Object.entries(arg)) {
          expect(Object.keys(got), `${at}: no stats field ${field}`).toContain(field);
          expect(got[field], `${at}: ${field}`).toEqual(expected);
        }
        break;
      }
      case "decks":
      case "hiddenDecks": {
        const rows = verb === "decks" ? (await core.decks(day())).decks : await core.hiddenDecks(day());
        for (const [deck, expected] of Object.entries(arg)) {
          const row = rows.find((r) => r.name === deck);
          // `null`: the deck is left off the list (hidden).
          if (expected === null) {
            expect(row, `${at}: ${deck} is listed`).toBeUndefined();
            continue;
          }
          // A parent and a collection are given by name.
          const parent = row?.parent === null || row?.parent === undefined ? null : (rows.find((r) => r.id === row.parent)?.name ?? "?");
          const collection = row?.collection === null || row?.collection === undefined ? null : ([...collections].find(([, id]) => id === row.collection)?.[0] ?? "?");
          expect(row === undefined ? undefined : { ...row, parent, collection }, `${at}: ${deck}`).toMatchObject(expected as object);
        }
        break;
      }
      case "study": {
        const deck = arg["deck"];
        const scope: Scope = typeof deck === "string" ? { kind: "deck", deck: deckId(deck) } : { kind: "all" };
        const mode = arg["mode"] as StudyMode;
        const limit = typeof arg["cards"] === "number" ? arg["cards"] : null;
        const query: StudyQuery = { scope, mode, day: day(), cards: limit, ask: (arg["ask"] as Ask | undefined) ?? "today" };
        const asks = Number(arg["asks"]);
        // Prompts the session already holds (front sides, by card number): no page asks them.
        const held = Array.isArray(arg["holding"]) ? (arg["holding"] as unknown[]).map((n) => ({ card: cardId(n), key: "front" })) : [];
        let page = await core.study(held.length > 0 ? { ...query, holding: held } : query, null, PAGE);
        expect(page.total, `${at}: the first page's count`).toBe(asks);
        let seen = page.prompts.length;
        const asked = page.prompts.map((p) => p.view.prompt.card);
        const counted = mode === "flip" || mode === "cram" || limit !== null;
        // Nothing is answered, so the session holds every prompt read.
        const holding = [...held, ...page.prompts.map((p) => p.view.prompt)];
        for (let pages = 0; page.next !== null && pages < 1_000; pages += 1) {
          page = await core.study({ ...query, holding }, page.next, PAGE);
          holding.push(...page.prompts.map((p) => p.view.prompt));
          expect(page.total, `${at}: a later page's count, ${String(seen)} in`).toBe(counted ? asks - seen : null);
          seen += page.prompts.length;
          asked.push(...page.prompts.map((p) => p.view.prompt.card));
        }
        expect(page.next, `${at}: the pages end`).toBeNull();
        expect(seen, `${at}: prompts asked`).toBe(asks);
        const known = new Set(["deck", "mode", "cards", "ask", "asks", "cardsAsked", "holding"]);
        for (const key of Object.keys(arg)) {
          if (!known.has(key)) throw new Error(`${at}: no study key ${key}`);
        }
        if ("cardsAsked" in arg) {
          if (!Array.isArray(arg["cardsAsked"])) throw new Error(`${at}: cardsAsked is a list`);
          const numbers = [...new Set(asked.map((card) => cards.indexOf(card)))].sort((a, b) => a - b);
          expect(numbers, `${at}: cards asked`).toEqual(arg["cardsAsked"]);
        }
        break;
      }
      default:
        throw new Error(`${at}: no step ${verb}`);
    }
  }
});
