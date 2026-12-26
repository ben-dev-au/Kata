// SPDX-License-Identifier: AGPL-3.0-or-later
// The stand-in core's imports, from made-up data. A package's plan is made
// up by its file's name ("large" in it: 1,200 cards; "damaged": can't be
// read); text and CSV are read for real, simply. An import writes one
// batch each time its progress is asked, so tests step through it.
import { CoreError, type AgainChoice, type CardInput, type CardKind, type CollectionSummary, type ColumnRole, type ImportId, type ImportPlan, type ImportRun, type ImportSummary, type NotKept, type PlanOptions, type SkipWhy } from "./api";

/** Cards written in one batch, as the core writes them. */
export const IMPORT_BATCH = 500;

/** The core's words for a kind of file it doesn't read. */
export const NOT_A_FORMAT =
  "Kata can't read this kind of file. Choose an Anki package (.apkg or .colpkg), a Mochi file (.mochi), CSV, TSV or text, an Excel sheet (.xlsx) or Markdown notes (.md).";

/** What an import writes into the stand-in library. */
export interface ImportTarget {
  collections(): Promise<CollectionSummary[]>;
  createCollection(name: string): Promise<string>;
  createDeck(name: string, collection: string | null): Promise<string>;
  moveDeck(id: string, parent: string | null, collection: string | null): Promise<void>;
  addCards(deck: string, cards: CardInput[]): Promise<string[]>;
}

interface Row {
  card: CardInput;
  deck: string[];
}

interface FakeImport {
  name: string;
  /** Text read, or `null` for a made-up package. */
  text: string | null;
  plan: ImportPlan | null;
  /** The last plan version handed out. */
  versions: number;
  rows: Row[];
  run: ImportRun;
  written: number;
  stop: boolean;
  collection: string | null;
  decks: Map<string, string>;
  summary: ImportSummary | null;
}

const LONG_OPENING = "The heart has four chambers. Blood returns to the right atrium.";

/** A long field's made-up text, past what a field holds, kept as a file when it comes in. */
function longText(): string {
  return [LONG_OPENING, ...Array.from({ length: 40 }, (_, i) => `Made-up paragraph ${String(i + 1)} about the heart's chambers and valves.`)].join("\n\n");
}

function unreadable(message: string): CoreError {
  return new CoreError({ kind: "unreadable", message });
}

function extension(name: string): string {
  const dot = name.lastIndexOf(".");
  return dot < 0 ? "" : name.slice(dot + 1).toLowerCase();
}

function stem(name: string): string {
  const dot = name.lastIndexOf(".");
  return dot <= 0 ? name : name.slice(0, dot);
}

const HEADINGS = new Set(["term", "definition", "front", "back", "question", "answer", "word", "meaning", "tags", "extra"]);

/** Rows of text split by tab, or else comma; blank lines skipped, cells trimmed. */
function rowsOf(text: string): string[][] {
  const lines = text.split(/\r?\n/).filter((l) => l.trim() !== "");
  const sep = lines.some((l) => l.includes("\t")) ? "\t" : ",";
  return lines.map((l) => l.split(sep).map((c) => c.trim()));
}

function hasHeader(rows: string[][]): boolean {
  return (rows[0] ?? []).some((c) => HEADINGS.has(c.toLowerCase()));
}

function guessRoles(width: number): ColumnRole[] {
  return Array.from({ length: width }, (_, i) => (i === 0 ? "front" : i === 1 ? "back" : "extra"));
}

/** A made-up Anki deck's cards: `count` of them, one with a back too long for a field. */
function madeUpRows(count: number): Row[] {
  const rows: Row[] = [];
  for (let i = 0; i < count; i++) {
    const deck = i % 3 === 0 ? ["Made-up anatomy"] : i % 3 === 1 ? ["Made-up anatomy", "Bones"] : ["Made-up anatomy", "Muscles"];
    const back = i === 0 ? longText() : `Made-up answer ${String(i + 1)}`;
    const front = i === 0 ? "What are the heart's chambers?" : `Made-up question ${String(i + 1)}`;
    rows.push({ card: { kind: "basic", front, back, extra: "", choices: [] }, deck });
  }
  return rows;
}

function deckCounts(rows: Row[]): ImportPlan["decks"] {
  const counts = new Map<string, { path: string[]; cards: number }>();
  for (const r of rows) {
    const key = r.deck.join("\u0000");
    const found = counts.get(key) ?? { path: r.deck, cards: 0 };
    found.cards++;
    counts.set(key, found);
  }
  return [...counts.values()].map(({ path, cards }) => ({ path, name: path.join(" › "), cards, due: 0 }));
}

const NO_CONTENT: ImportPlan["content"] = { codeBlocks: 0, codeStated: 0, codeFromDeck: 0, codeGuessed: 0, maths: 0, colour: 0, keptHtml: 0, sounds: 0, removed: 0, images: 0, links: 0, readAsText: 0, missing: [] };

const PACKAGE_NOT_KEPT: NotKept[] = [
  { name: "heartbeat.mp3", why: "sound" },
  { name: "missing-diagram.png", why: "missing" },
];

/** The cards each way in brings, of a file imported before: same, changed and added. */
const AGAIN = { same: 19, changed: 3, toRead: 21, added: 2, newAnswers: 5, editedInKata: 1, deletedInKata: 0 };

/** How many imports may be open at once, as the core allows. */
const MAX_OPEN = 8;

export class FakeImports {
  #next = 1;
  readonly #imports = new Map<ImportId, FakeImport>();
  /** Packages imported before, by file name, for the ways in again. */
  readonly #imported = new Set<string>();
  readonly #texts = new Map<string, string>();
  #dropped: ImportId | null = null;
  /** Batches an import writes before it waits, for tests; `null` for no wait. */
  #pauseAfter: number | null = null;

  #add(name: string, text: string | null): ImportId {
    // As the core: at most MAX_OPEN, letting go of the oldest not running.
    while (this.#imports.size >= MAX_OPEN) {
      const oldest = [...this.#imports].find(([, i]) => i.run.state !== "running")?.[0];
      if (oldest === undefined) throw new CoreError({ kind: "badInput", message: "Too many imports are running. Wait for one to finish, then try again." });
      this.forget(oldest);
    }
    const id = this.#next++;
    this.#imports.set(id, { name, text, plan: null, versions: 0, rows: [], run: { state: "waiting" }, written: 0, stop: false, collection: null, decks: new Map(), summary: null });
    return id;
  }

  #get(id: ImportId): FakeImport {
    const found = this.#imports.get(id);
    if (!found) throw new CoreError({ kind: "badId", id: String(id) });
    return found;
  }

  async file(file: File, sent?: (bytes: number) => void): Promise<ImportId> {
    const ext = extension(file.name);
    if (!["apkg", "colpkg", "mochi", "csv", "tsv", "txt", "xlsx", "md"].includes(ext)) {
      throw unreadable(NOT_A_FORMAT);
    }
    const text = ["csv", "tsv", "txt", "md"].includes(ext) ? await file.text() : null;
    sent?.(file.size);
    return this.#add(file.name, text);
  }

  /** As a file dropped on the window: the screen hears of it when it next asks. */
  drop(name: string, text: string | null = null): ImportId {
    const id = this.#add(name, text);
    // One the screen never took is let go, as the core does.
    if (this.#dropped !== null) this.forget(this.#dropped);
    this.#dropped = id;
    return id;
  }

  dropped(): ImportId | null {
    const id = this.#dropped;
    this.#dropped = null;
    return id;
  }

  text(text: string): ImportId {
    return this.#add("", text);
  }

  plan(id: ImportId, options: PlanOptions): ImportPlan {
    const found = this.#get(id);
    const again: AgainChoice = options.again ?? "update";
    const version = ++found.versions;
    if (found.text === null) {
      if (found.name.toLowerCase().includes("damaged")) {
        throw unreadable("This file is damaged and can't be read (the package's list of cards is cut short).");
      }
      found.plan = { ...this.#packagePlan(found, again), version };
    } else {
      found.plan = { ...this.#textPlan(found, options), version };
    }
    return found.plan;
  }

  #packagePlan(found: FakeImport, again: AgainChoice): Omit<ImportPlan, "version"> {
    const large = found.name.toLowerCase().includes("large");
    const matched = this.#imported.has(found.name);
    const count = large ? 1_200 : 24;
    const all = madeUpRows(count);
    const written = matched ? AGAIN.added + { update: AGAIN.changed, replace: AGAIN.changed + AGAIN.editedInKata, readAgain: AGAIN.toRead, addNewOnly: 0 }[again] : count;
    found.rows = matched ? all.slice(0, written) : all;
    const example = all[1];
    return {
      file: found.name,
      source: "Anki",
      collection: stem(found.name),
      joins: matched,
      cards: found.rows.length,
      decks: deckCounts(found.rows),
      types: [
        { name: "Basic", kind: "basic", stock: true, styled: false, notes: count - 4, fields: [{ name: "Front", side: "front" }, { name: "Back", side: "back" }] },
        { name: "Anatomy diagram", kind: "basic", stock: false, styled: true, notes: 3, fields: [{ name: "Front", side: "front" }, { name: "Back", side: "back" }, { name: "Source", side: "out" }] },
        { name: "Image Occlusion", kind: "imageOcclusion", stock: true, styled: false, notes: 1, fields: [] },
      ],
      content: { ...NO_CONTENT, maths: 2, colour: 1, sounds: 1, images: 1, missing: ["missing-diagram.png"] },
      examples: example
        ? [
            {
              what: "maths",
              cards: [
                {
                  before: [
                    { name: "Front", text: "What is \\(a^2 + b^2\\)?" },
                    { name: "Back", text: "<b>c</b><sup>2</sup>" },
                  ],
                  after: { kind: "basic", front: "What is $a^2 + b^2$?", back: "**c**^2^", extra: "", deck: example.deck },
                },
              ],
            },
          ]
        : [],
      progress: { new: count - 10, review: 8, learning: 2, suspended: 1, partlySuspended: 0, overdue: 3, answers: 60 },
      media: { images: 1, sounds: 1, keptBytes: 48_000, notKept: PACKAGE_NOT_KEPT },
      again: matched ? AGAIN : null,
      chosen: again,
      skipped: [{ why: "imageOcclusion", count: 1 }],
      columns: null,
      comesBack: [],
    };
  }

  #textPlan(found: FakeImport, options: PlanOptions): Omit<ImportPlan, "version"> {
    const notes = extension(found.name) === "md";
    const all = notes ? (found.text ?? "").split(/\r?\n/).filter((l) => l.includes("::")).map((l) => l.split("::").map((c) => c.trim())) : rowsOf(found.text ?? "");
    const header = !notes && hasHeader(all);
    const body = header ? all.slice(1) : all;
    const width = Math.max(0, ...all.map((r) => r.length));
    const roles = options.roles ?? guessRoles(width);
    const kind: CardKind = options.kind ?? "basic";
    const name = found.name === "" ? "Text" : stem(found.name);
    const skips = new Map<SkipWhy, number>();
    const skip = (why: SkipWhy) => skips.set(why, (skips.get(why) ?? 0) + 1);
    const seen = new Set<string>();
    found.rows = [];
    for (const cells of body) {
      const pick = (role: ColumnRole) => cells.filter((_, i) => roles[i] === role).join("\n\n");
      const front = pick("front");
      const back = pick("back");
      const cloze = /\{\{c\d+::/.test(front);
      const key = `${front.toLowerCase()}\u0000${back.toLowerCase()}`;
      if (front === "") skip("emptyFront");
      else if (back === "" && !cloze) skip("emptyBack");
      else if (seen.has(key)) skip("repeat");
      else {
        seen.add(key);
        found.rows.push({ card: { kind: cloze ? "cloze" : kind, front, back, extra: pick("extra"), choices: [] }, deck: [name] });
      }
    }
    const names = header ? (all[0] ?? []) : Array.from({ length: width }, (_, i) => `Column ${String(i + 1)}`);
    return {
      file: found.name,
      source: notes ? "Markdown notes" : found.name === "" ? "Text" : extension(found.name) === "csv" ? "Spreadsheet" : "Text",
      collection: name,
      joins: false,
      cards: found.rows.length,
      decks: found.rows.length === 0 ? [] : [{ path: [name], name, cards: found.rows.length, due: 0 }],
      types: [],
      content: NO_CONTENT,
      examples: [],
      progress: { new: found.rows.length, review: 0, learning: 0, suspended: 0, partlySuspended: 0, overdue: 0, answers: 0 },
      media: { images: 0, sounds: 0, keptBytes: 0, notKept: [] },
      again: null,
      chosen: options.again ?? "update",
      skipped: [...skips].map(([why, count]) => ({ why, count })),
      columns: notes ? null : { names, roles, sample: body.slice(0, 3), kind },
      comesBack: [],
    };
  }

  start(id: ImportId, version: number): void {
    const found = this.#get(id);
    if (found.plan === null) throw new CoreError({ kind: "badInput", message: "no plan yet" });
    if (found.plan.version !== version) throw new CoreError({ kind: "badInput", message: "The plan has changed since. Check it again, then import." });
    if (found.run.state !== "waiting") throw new CoreError({ kind: "badInput", message: "already started" });
    found.run = { state: "running", done: 0, total: found.rows.length, stage: "cards" };
  }

  /** How the import is going; a running one writes its next batch first, unless held. */
  async progress(id: ImportId, target: ImportTarget): Promise<ImportRun> {
    const found = this.#get(id);
    if (found.run.state !== "running") return found.run;
    const total = found.rows.length;
    const batches = found.written / IMPORT_BATCH;
    if (found.stop || found.written >= total) {
      this.#finish(found, found.written < total ? found.written : null);
    } else if (this.#pauseAfter === null || batches < this.#pauseAfter) {
      await this.#writeBatch(found, target);
      found.run = { state: "running", done: found.written, total, stage: "cards" };
    }
    return found.run;
  }

  async #writeBatch(found: FakeImport, target: ImportTarget): Promise<void> {
    const plan = found.plan;
    if (plan === null) return;
    if (found.collection === null) {
      const here = plan.joins ? (await target.collections()).find((c) => c.name === plan.collection) : undefined;
      found.collection = here?.id ?? (await target.createCollection(plan.collection));
    }
    const batch = found.rows.slice(found.written, found.written + IMPORT_BATCH);
    const byDeck = new Map<string, CardInput[]>();
    for (const row of batch) {
      const deck = await this.#deck(found, row.deck, target);
      const card = row.card.back.length > 2_000 ? { ...row.card, back: this.#keep(row.card.back) } : row.card;
      byDeck.set(deck, [...(byDeck.get(deck) ?? []), card]);
    }
    for (const [deck, cards] of byDeck) await target.addCards(deck, cards);
    found.written += batch.length;
  }

  /** A long field kept as a text file: its opening, then a link to the rest. */
  #keep(text: string): string {
    const name = `media/${Array.from({ length: 64 }, (_, i) => "0123456789abcdef"[(text.length + i * 7) % 16]).join("")}.txt`;
    this.#texts.set(name, text);
    const opening = text.split("\n\n")[0] ?? "";
    return `${opening}\n\n[Show all](${name})`;
  }

  async #deck(found: FakeImport, path: string[], target: ImportTarget): Promise<string> {
    let parent: string | null = null;
    for (let depth = 1; depth <= path.length; depth++) {
      const key = path.slice(0, depth).join("\u0000");
      let id = found.decks.get(key);
      if (id === undefined) {
        id = await target.createDeck(path[depth - 1] ?? "", found.collection);
        if (parent !== null) await target.moveDeck(id, parent, null);
        found.decks.set(key, id);
      }
      parent = id;
    }
    return parent ?? "";
  }

  #finish(found: FakeImport, stoppedAt: number | null): void {
    const plan = found.plan;
    if (plan === null) return;
    if (found.text === null && found.written > 0) this.#imported.add(found.name);
    const summary: ImportSummary = {
      added: plan.again ? Math.min(found.written, plan.again.added) : found.written,
      updated: plan.again ? Math.max(0, found.written - plan.again.added) : 0,
      answers: found.text === null && stoppedAt === null ? plan.progress.answers : 0,
      movedFromFuture: 0,
      notKept: plan.media.notKept,
      skipped: plan.skipped,
      stoppedAt,
      total: found.rows.length,
    };
    found.summary = summary;
    found.run = { state: "done", summary };
  }

  stop(id: ImportId): void {
    this.#get(id).stop = true;
  }

  forget(id: ImportId): void {
    this.#imports.delete(id);
    if (this.#dropped === id) this.#dropped = null;
  }

  mediaText(name: string): string {
    const text = this.#texts.get(name);
    if (text === undefined) throw new CoreError({ kind: "gone" });
    return text;
  }

  /** Tests: imports write `batches` and then wait, until `resume`. */
  pauseAfter(batches: number): void {
    this.#pauseAfter = batches;
  }

  resume(): void {
    this.#pauseAfter = null;
  }
}
