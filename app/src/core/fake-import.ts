// SPDX-License-Identifier: AGPL-3.0-or-later
// The stand-in core's imports, from made-up data. A package's plan is made
// up by its file's name ("large" in it: 1,200 cards; "damaged": can't be
// read; "deleted": one of its cards was deleted here since; "deep": decks many
// levels in; "gaps": cards that lack a back, a front or their hidden parts); text and CSV are read for real, simply. An import writes one
// batch each time its progress is asked, so tests step through it.
import {
  CoreError,
  MAX_IMPORT_CARDS,
  type AgainChoice,
  type CardAs,
  type CardInput,
  type CardRow,
  type CollectionSummary,
  type ColumnRole,
  type FieldSide,
  type ImportId,
  type ImportNotes,
  type ImportPlan,
  type ImportRun,
  type ImportSummary,
  type IntoCollection,
  type WentInto,
  type NotesOf,
  type NotKept,
  type PlanOptions,
  type RowTag,
  type SkipWhy,
  type SourceType,
} from "./api";
import { cardAs, cardRow, cardsIn, checksOf, Chosen, fieldsOf, freeName, intoAt, make, noteOf, placed, placeOf, rowsOf, tagsOf, type MadeCard, type Places, type SourceCard, type Spot, type CardHere, type Takes } from "./fake-import-table";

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
  moveDecks(ids: string[], parent: string | null, collection: string | null): Promise<void>;
  addCards(deck: string, cards: CardInput[]): Promise<string[]>;
  /** The collections now holding `decks`, each once, leaving out those deleted. */
  homesOf(decks: Iterable<string>): IntoCollection[];
}

/** A plan with what it was built from, for the table's pages and the import. */
interface Planned {
  plan: ImportPlan;
  chosen: Chosen;
  cards: MadeCard[];
  places: Places;
  /** Where each type's fields go, by its id; text's by "". */
  sides: ReadonlyMap<string, readonly FieldSide[]>;
}

interface FakeImport {
  name: string;
  /** Text read, or `null` for a made-up package. */
  text: string | null;
  planned: Planned | null;
  /** The last plan version handed out. */
  versions: number;
  run: ImportRun;
  written: number;
  stop: boolean;
  /** The library's ids for the plan's collections and decks, as they are made. */
  collections: Map<number, WentInto>;
  decks: Map<string, string>;
  /** The decks that took a card. */
  took: Set<string>;
  /** The cards written, by their keys, as the library has them. */
  made: Map<string, CardInput>;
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

const HAS_CLOZE = /\{\{c\d+::/;

const HEADINGS = new Set(["term", "definition", "front", "back", "question", "answer", "word", "meaning", "tags", "extra"]);

/** Rows of text split by tab, or else comma; blank lines skipped, cells trimmed. */
function rowsOfText(text: string): string[][] {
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

/** A type of the made-up package, its fields each with where it goes unless chosen. */
const typeOf = (id: string, name: string, kind: SourceType["kind"], isStock: boolean, fields: [name: string, usual: FieldSide][]) => ({ id, name, kind, stock: isStock, styled: !isStock, notes: 0, fields: fields.map(([name, usual]) => ({ name, side: usual, usual })), out: false, shapes: kind === "picture" ? 0 : null, lacks: null });

/** The made-up package's note types. */
const TYPES: readonly SourceType[] = [
  typeOf("1", "Basic", "basic", true, [["Front", "front"], ["Back", "back"]]),
  typeOf("2", "Anatomy diagram", "basic", false, [["Front", "front"], ["Back", "back"], ["Source", "out"]]),
  typeOf("3", "Cloze", "cloze", true, [["Text", "front"], ["Extra", "extra"]]),
  typeOf("4", "Image Occlusion", "picture", true, [["Occlusion", "picture"], ["Image", "picture"], ["Header", "front"], ["Back Extra", "extra"], ["Comments", "out"]]),
];

/** A type whose cards lack a back until one is chosen, in a package of gaps. */
const WORD_LIST = typeOf("5", "Word list", "basic", false, [["Word", "front"], ["Reading", "out"], ["Meaning", "out"], ["Level", "tags"]]);

/** The cards of a package of gaps that lack something: two Basic ones, two pictures whose hidden parts are lost, and a list of words, the last with no meaning; `split`, every other word is in Muscles. */
function gappedCards(words: number, both: number, split: boolean): SourceCard[] {
  const card = (at: string, type: string, kind: SourceCard["kind"], fields: string[], deck = "Bones"): SourceCard => ({ key: `anki:gap-${at}`, path: ["Made-up anatomy", deck], type, kind, fields, tags: [], text: "plain", state: "new" });
  const pictures = ["Which bone?", "Which joint?"].map((ask, i) => ({ ...card(`picture-${String(i)}`, "4", "picture", ["{{c1::image-occlusion:lost}}", "![](made-up.png)", ask, "Made-up remarks", ""]), lost: true }));
  const list = Array.from({ length: words }, (_, i) => card(`word-${String(i)}`, "5", "basic", [`word ${String(i + 1)}`, `wurd ${String(i + 1)}`, i === words - 1 ? "" : `meaning ${String(i + 1)}`, i % 2 === 0 ? "easy" : "hard"], split && i % 2 === 1 ? "Muscles" : "Bones"));
  return [card("back", "1", "basic", ["A question with no answer", ""]), card("front", "1", "basic", ["", "An answer with no question"]), ...pictures, ...list, ...Array.from({ length: both }, (_, i) => card(i === 0 ? "both" : `both-${String(i)}`, "5", "basic", ["", "made-up reading", "made-up meaning", ""]))];
}

/** Cards of the made-up package with a type of their own, by place; the rest are Basic. */
const DIAGRAMS = new Set([5, 8, 11]);
const CLOZE_AT = 4;
const PICTURE_AT = 6;
const PICTURE_BOXES = "{{c1::image-occlusion:rect:left=.1:top=.1:width=.3:height=.1:oi=1}}\n{{c2::image-occlusion:rect:left=.6:top=.1:width=.3:height=.1:oi=1}}";

/** A made-up Anki deck's cards: `count` of them, one with a back too long for a field, and an image occlusion note whose shapes can't be read. */
function madeUpCards(count: number, deep: boolean): SourceCard[] {
  const cards = Array.from({ length: count }, (_, i): SourceCard => {
    // The third of them in Muscles, or, for a deep file, ten levels further in.
    const muscles = ["Muscles", ...(deep ? Array.from({ length: 10 }, (_, level) => `Made-up level ${String(level + 3)}`) : [])];
    const inside = i % 3 === 0 ? [] : i % 3 === 1 ? ["Bones"] : muscles;
    const at = String(i + 1);
    const back = i === 0 ? longText() : i === 2 ? `**Made-up** answer ${at} ![](made-up.png)` : `Made-up answer ${at}`;
    const front = i === 0 ? "What are the heart's chambers?" : `Made-up question ${at}`;
    const card = { key: `anki:${at}`, path: ["Made-up anatomy", ...inside], tags: [...(i % 3 === 2 ? ["muscle"] : []), ...(i % 4 === 1 ? ["hard"] : [])], state: "new" as const };
    if (i === CLOZE_AT) return { ...card, type: "3", kind: "cloze", text: "plain", fields: ["The {{c1::femur}} is the longest bone.", ""] };
    if (i === PICTURE_AT) return { ...card, type: "4", kind: "picture", text: "plain", fields: [PICTURE_BOXES, "![](made-up.png)", front, "", ""] };
    if (DIAGRAMS.has(i)) return { ...card, type: "2", kind: "basic", text: "markdown", fields: [front, back, `Made-up atlas, page ${at}`] };
    return { ...card, type: "1", kind: "basic", text: "plain", fields: [front, back] };
  });
  return [...cards, { key: "anki:occlusion", path: ["Made-up anatomy"], type: "4", kind: "picture", fields: [], tags: [], text: "plain", state: "new", why: "imageOcclusion" }];
}

const PACKAGE_NOT_KEPT: NotKept[] = [
  { name: "heartbeat.mp3", why: "sound" },
  { name: "missing-diagram.png", why: "missing" },
];

/** How the made-up package's cards stand once it has been imported: so many new and changed, then the same. */
const AGAIN_NEW = 2;
const AGAIN_CHANGED = 3;
const AGAIN_ANSWERS = 5;
/** The changed card that was edited here too. */
const AGAIN_EDITED = AGAIN_NEW + AGAIN_CHANGED - 1;

/** The cards already here that take the file's version, by the way in. */
const TAKES: Readonly<Record<AgainChoice, Takes>> = {
  update: (state, edited) => state === "changed" && !edited,
  replace: (state, edited) => state === "changed" || (state === "same" && edited),
  readAgain: (state, edited) => (state === "changed" || state === "same") && !edited,
  addNewOnly: () => false,
};

/** What a plan needs of the library, as `plan` says. */
interface Library {
  here: readonly CollectionSummary[];
  loose: ReadonlySet<string>;
}

/** How many imports may be open at once, as the core allows. */
const MAX_OPEN = 8;

export class FakeImports {
  #next = 1;
  readonly #imports = new Map<ImportId, FakeImport>();
  /** Packages imported before, by file name, with where each of their decks went. */
  readonly #imported = new Map<string, ReadonlyMap<string, Spot>>();
  /** The cards those files wrote, by file name and key, as they came in. */
  readonly #cameIn = new Map<string, ReadonlyMap<string, CardHere>>();
  readonly #texts = new Map<string, string>();
  #dropped: ImportId | null = null;
  /** Batches an import writes before it waits, for tests; `null` for no wait. */
  #pauseAfter: number | null = null;
  /** The fields written since, in the files packages were made from, by their cards' keys. */
  readonly #mended = new Map<string, ReadonlyMap<number, string>>();

  #add(name: string, text: string | null): ImportId {
    // As the core: at most MAX_OPEN, letting go of the oldest not running.
    while (this.#imports.size >= MAX_OPEN) {
      const oldest = [...this.#imports].find(([, i]) => i.run.state !== "running")?.[0];
      if (oldest === undefined) throw new CoreError({ kind: "badInput", message: "Too many imports are running. Wait for one to finish, then try again." });
      this.forget(oldest);
    }
    const id = this.#next++;
    this.#imports.set(id, { name, text, planned: null, versions: 0, run: { state: "waiting" }, written: 0, stop: false, collections: new Map(), decks: new Map(), took: new Set(), made: new Map(), summary: null });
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

  /** `here`: every collection in the library, archived ones too; `loose`: the names of the top decks in none that hold cards. */
  plan(id: ImportId, options: PlanOptions, here: readonly CollectionSummary[], loose: ReadonlySet<string>): ImportPlan {
    const found = this.#get(id);
    const version = ++found.versions;
    // A collection gone since it was chosen is no choice, and a new one takes a name none here has.
    const free = (name: string) => freeName(name, (n) => here.some((c) => c.name === n));
    const decks = (options.decks ?? []).map(({ path, row }) => {
      const { collection, ...rest } = row;
      const gone = collection !== undefined && collection !== "nowhere" && "id" in collection && !here.some((c) => c.id === collection.id);
      const into = collection !== undefined && collection !== "nowhere" && "name" in collection ? { name: free(collection.name) } : collection;
      return { path, row: into === undefined || gone ? rest : { ...rest, collection: into } };
    });
    const chosen = new Chosen({ ...options, decks });
    found.planned = found.text === null ? this.#package(found, chosen, version, { here, loose }) : this.#text(found, found.text, chosen, version, { here, loose });
    return found.planned.plan;
  }

  #package(found: FakeImport, chosen: Chosen, version: number, library: Library): Planned {
    const name = found.name.toLowerCase();
    if (name.includes("damaged")) {
      throw unreadable("This file is damaged and can't be read (the package's list of cards is cut short).");
    }
    const matched = this.#imported.has(found.name);
    const again: AgainChoice = chosen.options.again ?? "update";
    const count = name.includes("large") ? 1_200 : 24;
    const stands = (i: number): CardRow["state"] => (i < AGAIN_NEW ? "new" : i < AGAIN_NEW + AGAIN_CHANGED ? "changed" : name.includes("deleted") && i === count - 1 ? "deleted" : "same");
    const known = this.#cameIn.get(found.name);
    const gapped = name.includes("gaps");
    const all = [...madeUpCards(count, name.includes("deep")), ...(gapped ? gappedCards(name.includes("huge") ? 300 : name.includes("large") ? 60 : 12, !name.includes("both") ? 0 : name.includes("two") ? 2 : 1, name.includes("split")) : [])].map((made, i): SourceCard => {
      const mended = this.#mended.get(made.key);
      const card = mended === undefined ? made : { ...made, fields: made.fields.map((field, at) => mended.get(at) ?? field) };
      if (!matched || card.why !== undefined) return card;
      const here = known?.get(card.key);
      return here === undefined ? card : { ...card, state: mended === undefined ? stands(i) : "changed", edited: i === AGAIN_EDITED, here };
    });
    const types = [...TYPES, ...(gapped ? [WORD_LIST] : [])].map((type): SourceType => {
      const fields = type.fields.map((f, i) => ({ ...f, side: chosen.options.fields?.[type.id]?.[i] ?? f.side }));
      const { kind = type.kind, out = false } = chosen.options.types?.[type.id] ?? {};
      const fills = (...sides: FieldSide[]) => fields.some((f) => sides.includes(f.side));
      const lacks = out ? null : !fills("front", "picture") ? "front" : type.kind !== "cloze" && type.kind !== "picture" && !fills("back", "extra") ? "back" : null;
      return { ...type, kind, out, lacks, notes: all.filter((c) => c.type === type.id).length, fields };
    });
    const sides = new Map(types.map((t) => [t.id, t.fields.map((f) => f.side)]));
    const usual = new Map(types.map((t) => [t.id, t.fields.map((f) => f.usual)]));
    const cards = all.map((card) => make(card, sides.get(card.type ?? "") ?? [], chosen, TAKES[again], usual.get(card.type ?? "")));
    // One still lacking something stays out, whatever is ticked.
    const included = cards.filter((c) => c.included && c.why === null);
    const of = (state: CardRow["state"]) => included.filter((c) => c.state === state).length;
    const taking = (way: AgainChoice) => included.filter((c) => (c.state === "changed" || c.state === "same") && TAKES[way](c.state, c.source.edited === true)).length;
    const written = cards.filter((c) => c.written).length;
    const answers = matched ? 0 : Math.min(60, 3 * written);
    return this.#planned(found, chosen, cards, sides, library, {
      version,
      source: "Anki",
      types,
      inFile: { reviews: 3 * count, images: 1 },
      content: { removed: 0, readAsText: 0 },
      progress: { new: Math.max(0, written - 10), review: 8, learning: 2, suspended: 1, partlySuspended: 0, answers },
      media: { images: 1, sounds: 1, keptBytes: 48_000, notKept: PACKAGE_NOT_KEPT },
      again: matched ? { same: of("same"), changed: of("changed"), toRead: taking("readAgain"), toUpdate: taking("update"), toReplace: taking("replace"), toAddTo: taking("addNewOnly"), added: of("new"), newAnswers: AGAIN_ANSWERS, editedInKata: 1, deletedInKata: all.filter((c) => c.state === "deleted").length } : null,
      chosen: again,
      columns: null,
    });
  }

  #text(found: FakeImport, text: string, chosen: Chosen, version: number, library: Library): Planned {
    const notes = extension(found.name) === "md";
    const all = notes ? text.split(/\r?\n/).filter((l) => l.includes("::")).map((l) => l.split("::").map((c) => c.trim())) : rowsOfText(text);
    const header = !notes && hasHeader(all);
    const body = header ? all.slice(1) : all;
    const width = Math.max(0, ...all.map((r) => r.length));
    const roles = chosen.options.roles ?? guessRoles(width);
    const sides = roles.map((role): FieldSide => (role === "skip" ? "out" : role));
    const name = found.name === "" ? "Text" : stem(found.name);
    const seen = new Set<string>();
    const keys = new Map<string, number>();
    const known = this.#cameIn.get(found.name);
    // What a row says of itself, not what it asks: changed, it's the same row.
    const said = new Set((header ? (all[0] ?? []) : []).flatMap((heading, i) => (["tags", "deck", "type", "id"].includes(heading.toLowerCase()) ? [i] : [])));
    // A row told something of its own is the same as another by what its deck makes of it.
    const asDeck = new Chosen({ ...chosen.options, cards: {}, settled: {} });
    let repeats = 0;
    let stay = 0;
    const cards = body.flatMap((fields, i) => {
      // A row goes by what it holds, so it's known in a later file; a pasted one by its place.
      const row = found.name === "" ? `at:${String(i)}` : `row:${fields.filter((_, at) => !said.has(at)).join("\u0000")}`;
      const nth = (keys.get(row) ?? 0) + 1;
      keys.set(row, nth);
      const key = nth === 1 ? row : `${row}:${String(nth)}`;
      const card = known?.get(key);
      const front = fields.filter((_, at) => sides[at] === "front").join("\n\n");
      const source: SourceCard = { key, path: [name], type: null, kind: HAS_CLOZE.test(front) ? "cloze" : "basic", fields, tags: [], text: notes ? null : "plain", state: card === undefined ? "new" : "same", ...(card === undefined ? {} : { here: card }) };
      const made = make(source, sides, chosen, () => false);
      // Where its deck makes nothing of it, by what it was given.
      const read = [asDeck, chosen].map((by) => make({ ...source, state: "new" }, sides, by, () => false)).find(({ why }) => why === null);
      const sameAs = read === undefined ? null : `${read.input.front.toLowerCase()}\u0000${read.input.back.toLowerCase()}`;
      if (sameAs === null ? nth > 1 : seen.has(sameAs)) {
        repeats += 1;
        return [];
      }
      if (sameAs !== null) seen.add(sameAs);
      if (card !== undefined && made.included && made.why === null) stay += 1;
      return [made];
    });
    const written = cards.filter((c) => c.written).length;
    const names = header ? (all[0] ?? []) : Array.from({ length: width }, (_, i) => `Column ${String(i + 1)}`);
    return this.#planned(found, chosen, cards, new Map([["", sides]]), library, {
      version,
      inFile: { reviews: 0, images: 0 },
      source: notes ? "Markdown notes" : found.name === "" ? "Text" : extension(found.name) === "csv" ? "Spreadsheet" : "Text",
      types: [],
      content: { removed: 0, readAsText: 0 },
      progress: { new: written, review: 0, learning: 0, suspended: 0, partlySuspended: 0, answers: 0 },
      media: { images: 0, sounds: 0, keptBytes: 0, notKept: [] },
      again: null,
      chosen: chosen.options.again ?? "update",
      columns: notes ? null : { names, roles, sample: body.slice(0, 3) },
    }, [["repeat", repeats], ["alreadyHere", stay]]);
  }

  /** The plan and its table, from its cards. */
  #planned(found: FakeImport, chosen: Chosen, cards: MadeCard[], sides: Planned["sides"], { here, loose }: Library, rest: Omit<ImportPlan, "checks" | "file" | "collections" | "cards" | "rows" | "cardsAt" | "skipped" | "comesBack">, skipped: readonly [SkipWhy, number][] = []): Planned {
    // A deck whose collection is gone is in none.
    const spots = new Map([...(this.#imported.get(found.name) ?? [])].map(([deck, spot]): [string, Spot] => [deck, here.some((c) => c.id === spot.id) ? spot : { ...spot, id: null }]));
    const usual = intoAt([...spots.values()][0]?.id ?? null);
    const places = placed(cards.map((c) => c.source.path), chosen, usual, spots, loose);
    const rows = rowsOf(cards, places, chosen, spots);
    const skips = new Map<SkipWhy, number>(skipped.filter(([, count]) => count > 0));
    // One that waits to be settled is in the plan's checks instead.
    for (const { why, included, check } of cards) if (why !== null && included && check === null) skips.set(why, (skips.get(why) ?? 0) + 1);
    const plan: ImportPlan = {
      ...rest,
      checks: checksOf(cards, chosen.options.settled),
      file: found.name,
      collections: places.collections.map((c) => (c === "nowhere" ? { id: null, name: null } : "id" in c ? { id: c.id, name: here.find((h) => h.id === c.id)?.name ?? "" } : { id: null, name: c.name })),
      cards: cards.filter((c) => c.written).length,
      rows,
      cardsAt: cards.filter((c) => chosen.card(c.source.key) !== undefined || chosen.options.settled?.[c.source.key] !== undefined).map((c) => ({ key: c.source.key, path: c.source.path})),
      skipped: [...skips].map(([why, count]) => ({ why, count })),
      comesBack: [],
    };
    return { plan, chosen, cards, places, sides };
  }

  /** The library's collections the last plan writes cards to. */
  joins(id: ImportId): ReadonlySet<string> {
    const { cards, places } = this.#asPlanned(id);
    const spots = this.#imported.get(this.#get(id).name);
    const ids = cards.filter((c) => c.written).map((c) => {
      const into = places.collections[placeOf(places, c.source.path).into];
      return c.state === "new" ? (into !== undefined && into !== "nowhere" && "id" in into ? into.id : null) : (spots?.get(c.source.path.join("\u0000"))?.id ?? null);
    });
    return new Set(ids.filter((at) => at !== null));
  }

  #asPlanned(id: ImportId): Planned {
    const { planned } = this.#get(id);
    if (planned === null) throw new CoreError({ kind: "badInput", message: "no plan yet" });
    return planned;
  }

  cards(id: ImportId, path: string[], from: number, count: number): CardRow[] {
    const { cards, chosen } = this.#asPlanned(id);
    return cardsIn(cards, path)
      .slice(from, from + Math.min(count, MAX_IMPORT_CARDS))
      .map((card) => cardRow(card, chosen));
  }

  card(id: ImportId, path: string[], key: string): CardAs | null {
    const found = cardsIn(this.#asPlanned(id).cards, path).find((c) => c.source.key === key);
    return found === undefined ? null : cardAs(found);
  }

  notes(id: ImportId, { type, within, seek }: NotesOf, place: number, count: number): ImportNotes {
    const { cards, chosen, sides } = this.#asPlanned(id);
    const all = ("deck" in within ? cardsIn(cards, within.deck) : cards.filter((c) => c.check?.why === within.lacking)).filter((c) => (c.source.type ?? "") === type);
    const asks = all.filter((c) => c.check?.stands === "asks").map(fieldsOf);
    const found = seek === undefined ? place : seek === "asks" ? all.findIndex((c, i) => i >= place && c.check?.stands === "asks") : all.findIndex((c) => c.source.key === seek.card);
    const from = found < 0 ? all.length : found;
    return {
      notes: all.slice(from, from + Math.min(count, MAX_IMPORT_CARDS)).map((card) => noteOf(card, sides.get(type) ?? [], chosen)),
      from,
      holding: "deck" in within || from > 0 || seek !== undefined ? [] : (asks[0] ?? []).map((_, i) => asks.filter((fields) => (fields[i]?.held ?? "nothing") !== "nothing").length),
    };
  }

  tags(id: ImportId, path: string[], card: string | null): RowTag[] {
    const { cards, chosen } = this.#asPlanned(id);
    const inside = card === null ? cards.filter((c) => path.every((name, i) => c.source.path[i] === name)) : cardsIn(cards, path).filter((c) => c.source.key === card);
    return tagsOf(inside, chosen, path, card);
  }

  start(id: ImportId, version: number): void {
    const found = this.#get(id);
    const { plan } = this.#asPlanned(id);
    if (plan.version !== version) throw new CoreError({ kind: "badInput", message: "The plan has changed since. Check it again, then import." });
    if (found.run.state !== "waiting") throw new CoreError({ kind: "badInput", message: "already started" });
    found.run = { state: "running", done: 0, total: plan.cards, stage: "cards" };
  }

  /** How the import is going; a running one writes its next batch first, unless held. */
  async progress(id: ImportId, target: ImportTarget): Promise<ImportRun> {
    const found = this.#get(id);
    if (found.run.state !== "running") return found.run;
    const total = this.#asPlanned(id).plan.cards;
    const batches = found.written / IMPORT_BATCH;
    if (found.stop || found.written >= total) {
      this.#finish(found, found.written < total ? found.written : null, target);
    } else if (this.#pauseAfter === null || batches < this.#pauseAfter) {
      await this.#writeBatch(found, target);
      found.run = { state: "running", done: found.written, total, stage: "cards" };
    }
    return found.run;
  }

  async #writeBatch(found: FakeImport, target: ImportTarget): Promise<void> {
    if (found.planned === null) return;
    const { cards, places } = found.planned;
    const batch = cards.filter((c) => c.written).slice(found.written, found.written + IMPORT_BATCH);
    const byDeck = new Map<string, CardInput[]>();
    for (const { input, source, state } of batch) {
      // A card already here only changes, which the stand-in library doesn't show.
      if (state !== "new") continue;
      const { into, there } = placeOf(places, source.path);
      const deck = await this.#deck(found, into, there, target);
      const card = input.back.length > 2_000 ? { ...input, back: this.#keep(input.back) } : input;
      found.made.set(source.key, card);
      byDeck.set(deck, [...(byDeck.get(deck) ?? []), card]);
    }
    for (const [deck, cards] of byDeck) {
      await target.addCards(deck, cards);
      found.took.add(deck);
    }
    found.written += batch.length;
  }

  /** The library's id for the plan's collection at `into`, made the first time it's needed; `null` for no collection. */
  async #collection(found: FakeImport, into: number, target: ImportTarget): Promise<string | null> {
    const known = found.collections.get(into);
    if (known !== undefined) return known.id;
    const planned = found.planned?.plan.collections[into];
    const name = planned?.name ?? null;
    const id = planned?.id ?? (name === null ? null : await target.createCollection(name));
    found.collections.set(into, { id, name, at: into });
    return id;
  }

  /** A long field kept as a text file: its opening, then a link to the rest. */
  #keep(text: string): string {
    const name = `media/${Array.from({ length: 64 }, (_, i) => "0123456789abcdef"[(text.length + i * 7) % 16]).join("")}.txt`;
    this.#texts.set(name, text);
    const opening = text.split("\n\n")[0] ?? "";
    return `${opening}\n\n[Show all](${name})`;
  }

  async #deck(found: FakeImport, into: number, path: string[], target: ImportTarget): Promise<string> {
    const collection = await this.#collection(found, into, target);
    let parent: string | null = null;
    for (let depth = 1; depth <= path.length; depth++) {
      const key = [String(into), ...path.slice(0, depth)].join("\u0000");
      let id = found.decks.get(key);
      if (id === undefined) {
        id = await target.createDeck(path[depth - 1] ?? "", collection);
        if (parent !== null) await target.moveDecks([id], parent, null);
        found.decks.set(key, id);
      }
      parent = id;
    }
    return parent ?? "";
  }

  #finish(found: FakeImport, stoppedAt: number | null, target: ImportTarget): void {
    if (found.planned === null) return;
    const { plan, cards } = found.planned;
    const added = cards.filter((c) => c.written).slice(0, found.written).filter((c) => c.state === "new").length;
    if (found.name !== "" && found.written > 0) {
      const written = cards.filter((c) => c.written).slice(0, found.written).map((c): [string, CardHere] => [c.source.key, found.made.get(c.source.key) ?? c.input]);
      this.#cameIn.set(found.name, new Map([...(this.#cameIn.get(found.name) ?? []), ...written]));
      const paths = cards.filter((c) => found.made.has(c.source.key)).map((c) => c.source.path);
      const went = [...found.planned.places.decks.entries()].flatMap(([deck, { path, into, there }]): [string, Spot][] => {
        const made = found.collections.get(into)?.id;
        const holds = paths.some((of) => path.every((name, i) => of[i] === name));
        return made === undefined || !holds ? [] : [[deck, { id: made, there }]];
      });
      this.#imported.set(found.name, new Map([...went, ...(this.#imported.get(found.name) ?? [])]));
    }
    const summary: ImportSummary = {
      added,
      updated: found.written - added,
      answers: found.text === null && stoppedAt === null ? plan.progress.answers : 0,
      collections: [...found.collections.values()],
      nowIn: target.homesOf(found.took),
      movedFromFuture: 0,
      notKept: plan.media.notKept,
      // Those never settled are still not kept.
      skipped: [...plan.checks.filter((g) => g.asks > 0).map((g) => ({ why: g.why, count: g.asks })), ...plan.skipped],
      stoppedAt,
      total: plan.cards,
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

  /** Tests: the package's card kept by `key` has `text` in its field `at` from now on. */
  mend(key: string, at: number, text: string): void {
    this.#mended.set(key, new Map(this.#mended.get(key)).set(at, text));
  }
}
