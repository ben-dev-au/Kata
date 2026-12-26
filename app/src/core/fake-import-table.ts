// SPDX-License-Identifier: AGPL-3.0-or-later
// The stand-in core's import table: what each of a file's cards becomes as
// things are chosen, and the row each deck shows for it. The rules are the
// importer's (`crates/kata-import/src/plan`), kept simple.
import type { CardAs, CardInput, CardKind, CardRow, DeckRow, FieldSide, IntoChoice, PlanOptions, RowChoice, RowTag, SkipWhy, TableCell, TextAs, Tick } from "./api";

/** Tags a deck's row names itself. */
const ROW_TAGS = 8;

/** A card as the file has it. */
export interface SourceCard {
  key: string;
  path: string[];
  /** Its source type's id; `null` for text. */
  type: string | null;
  kind: CardKind;
  fields: string[];
  tags: string[];
  text: TextAs | null;
  state: CardRow["state"];
  why?: SkipWhy;
}

/** A card as it comes in. */
export interface MadeCard {
  source: SourceCard;
  input: CardInput;
  included: boolean;
  text: TextAs | null;
  state: CardRow["state"];
  why: SkipWhy | null;
  /** Its tags, those left out included. */
  tags: { name: string; kept: boolean }[];
  /** Whether the import writes it. */
  written: boolean;
}

interface Said {
  include: boolean;
  kind: CardKind | undefined;
  text: TextAs | undefined;
  add: Set<string>;
  out: Set<string>;
}

const key = (path: readonly string[]): string => path.join("\u0000");

const CLOZE = /\{\{c\d+::(.*?)(?:::(.*?))?\}\}/g;
const blanked = (text: string): string => text.replace(CLOZE, "[…]");

/** The choices by row, for looking up. */
export class Chosen {
  readonly options: PlanOptions;
  readonly #decks: ReadonlyMap<string, RowChoice>;

  constructor(options: PlanOptions) {
    this.options = options;
    this.#decks = new Map((options.decks ?? []).map(({ path, row }) => [key(path), row]));
  }

  row(path: readonly string[]): RowChoice | undefined {
    return this.#decks.get(key(path));
  }

  card(id: string): RowChoice | undefined {
    return this.options.cards?.[id];
  }

  /** The rows down to `path`, everything's first. */
  #down(path: readonly string[]): RowChoice[] {
    return Array.from({ length: path.length + 1 }, (_, depth) => this.row(path.slice(0, depth))).filter((row) => row !== undefined);
  }

  collection(path: readonly string[]): IntoChoice | undefined {
    return this.#down(path).reverse().find((row) => row.collection !== undefined)?.collection;
  }

  said(path: readonly string[], card: string | null): Said {
    const own = card === null ? undefined : this.card(card);
    const said: Said = { include: true, kind: undefined, text: undefined, add: new Set(), out: new Set() };
    for (const row of own === undefined ? this.#down(path) : [...this.#down(path), own]) {
      said.include = row.include ?? said.include;
      said.kind = row.kind ?? said.kind;
      said.text = row.text ?? said.text;
      for (const [tag, choice] of Object.entries(row.tags ?? {})) {
        if (choice === "out") said.out.add(tag);
        else said.out.delete(tag);
        if (choice === "add") said.add.add(tag);
      }
    }
    return said;
  }
}

/** `source` as `chosen` makes it, its fields going to `sides`. */
export function make(source: SourceCard, sides: readonly FieldSide[], chosen: Chosen, writes: (state: CardRow["state"]) => boolean): MadeCard {
  const said = chosen.said(source.path, source.key);
  const side = (wanted: FieldSide) => source.fields.filter((text, i) => sides[i] === wanted && text !== "").join("\n\n");
  const input: CardInput = { kind: source.kind, front: side("front"), back: side("back"), extra: side("extra"), choices: [] };
  const hasCloze = input.front.search(CLOZE) >= 0;
  if (said.kind === "cloze" ? hasCloze : said.kind !== undefined) {
    if (hasCloze && said.kind !== "cloze") {
      input.back = input.front.replace(CLOZE, "$1");
      input.front = blanked(input.front);
    }
    input.kind = said.kind ?? source.kind;
  }
  const offered = new Set([...source.tags, ...side("tags").split(/[\s,]+/).filter((t) => t !== ""), ...said.add]);
  const tags = [...offered].map((name) => ({ name, kept: !said.out.has(name) }));
  input.tags = tags.filter((t) => t.kept).map((t) => t.name);
  const why = source.why ?? (input.front === "" ? "emptyFront" : input.back === "" && input.kind !== "cloze" ? "emptyBack" : null);
  const state = why === null ? (source.state === "deleted" && chosen.options.restore === true ? "new" : source.state) : "skipped";
  return { source, input, included: said.include, text: source.text === null ? null : (said.text ?? source.text), state, why, tags, written: said.include && writes(state) };
}

function same(a: IntoChoice, b: IntoChoice): boolean {
  return "id" in a ? "id" in b && a.id === b.id : "name" in b && a.name === b.name;
}

/** Where each deck goes: its collection's place in `collections`, and its path there. */
export interface Places {
  collections: IntoChoice[];
  decks: Map<string, { path: string[]; into: number; there: string[] }>;
}

/** Each deck where it was told to go, else where its parent goes, else to `usual`. One going elsewhere than its parent comes out of it. */
export function placed(paths: readonly string[][], chosen: Chosen, usual: IntoChoice): Places {
  const places: Places = { collections: [], decks: new Map() };
  const all = new Map(paths.flatMap((path) => path.map((_, i) => path.slice(0, i + 1))).map((path) => [key(path), path]));
  for (const path of [...all.values()].sort((a, b) => a.length - b.length)) {
    const wanted = chosen.collection(path) ?? usual;
    let into = places.collections.findIndex((c) => same(c, wanted));
    if (into < 0) into = places.collections.push(wanted) - 1;
    const above = places.decks.get(key(path.slice(0, -1)));
    const name = path.at(-1) ?? "";
    places.decks.set(key(path), { path, into, there: above?.into === into ? [...above.there, name] : [name] });
  }
  return places;
}

export function placeOf(places: Places, path: readonly string[]): { into: number; there: string[] } {
  return places.decks.get(key(path)) ?? { into: 0, there: [...path] };
}

const ticked = (on: number, of: number): Tick => (on === 0 ? "off" : on === of ? "on" : "some");

function only<T>(values: readonly T[]): T | null {
  const [first, ...rest] = new Set(values);
  return first === undefined || rest.length > 0 ? null : first;
}

const RANK = { here: 0, above: 1 } as const;

/** Every tag on `cards`, for the row at `path`, or the card's in it with the key `card`. */
export function tagsOf(cards: readonly MadeCard[], chosen: Chosen, path: readonly string[], card: string | null): RowTag[] {
  const counts = new Map<string, { cards: number; kept: number }>();
  for (const { tags } of cards) {
    for (const { name, kept } of tags) {
      const count = counts.get(name) ?? { cards: 0, kept: 0 };
      counts.set(name, { cards: count.cards + 1, kept: count.kept + (kept ? 1 : 0) });
    }
  }
  const own = card === null ? chosen.row(path) : chosen.card(card);
  const adds = (row: RowChoice | undefined, tag: string) => row?.tags?.[tag] === "add";
  const up = path.map((_, i) => chosen.row(path.slice(0, i)));
  if (card !== null) up.push(chosen.row(path));
  return [...counts]
    .map(([name, count]): RowTag => ({ name, cards: count.cards, tick: ticked(count.kept, count.cards), added: adds(own, name) ? "here" : up.some((row) => adds(row, name)) ? "above" : null }))
    .sort((a, b) => (a.added === null ? 2 : RANK[a.added]) - (b.added === null ? 2 : RANK[b.added]) || b.cards - a.cards || (a.name < b.name ? -1 : 1));
}

const within = (path: readonly string[], other: readonly string[]): boolean => path.every((name, i) => other[i] === name);

/** The table's rows: everything's, then each deck after the one it is in. */
export function rowsOf(cards: readonly MadeCard[], places: Places, chosen: Chosen): DeckRow[] {
  const paths = [[], ...[...places.decks.values()].map((d) => d.path)].sort((a, b) => (key(a) < key(b) ? -1 : 1));
  const set = [
    ...(chosen.options.decks ?? []).map(({ path, row }) => ({ path, row })),
    ...cards.flatMap(({ source }) => {
      const row = chosen.card(source.key);
      return row === undefined ? [] : [{ path: source.path, row }];
    }),
  ];
  return paths.map((path) => {
    const inside = cards.filter((c) => within(path, c.source.path));
    const said = chosen.said(path, null);
    const cell = <T>(value: T | null, isSet: boolean, differs: (row: RowChoice) => boolean): TableCell<T> => ({
      value,
      set: isSet,
      differ: set.filter((other) => within(path, other.path) && differs(other.row)).length,
    });
    const wanted = chosen.collection(path);
    const into = wanted === undefined ? -1 : places.collections.findIndex((c) => same(c, wanted));
    const tags = tagsOf(inside, chosen, path, null).filter((t) => t.tick !== "off");
    return {
      path,
      total: inside.length,
      cards: inside.filter((c) => c.written).length,
      own: inside.filter((c) => c.source.path.length === path.length).length,
      tick: ticked(inside.filter((c) => c.included).length, inside.length),
      collection: cell(into >= 0 ? into : only(inside.map((c) => placeOf(places, c.source.path).into)), chosen.row(path)?.collection !== undefined, (row) => wanted !== undefined && row.collection !== undefined && !same(row.collection, wanted)),
      kind: cell(said.kind ?? only(inside.map((c) => c.input.kind)), chosen.row(path)?.kind !== undefined, (row) => said.kind !== undefined && row.kind !== undefined && row.kind !== said.kind),
      text: inside.every((c) => c.text === null) ? null : cell(said.text ?? only(inside.map((c) => c.text)), chosen.row(path)?.text !== undefined, (row) => said.text !== undefined && row.text !== undefined && row.text !== said.text),
      types: [...new Set(inside.flatMap((c) => (c.source.type === null ? [] : [c.source.type])))].sort(),
      tags: tags.slice(0, ROW_TAGS),
      tagCount: tags.length,
    };
  });
}

/** The cards of the deck at `path` itself. */
export function cardsIn(cards: readonly MadeCard[], path: readonly string[]): MadeCard[] {
  return cards.filter((c) => c.source.path.length === path.length && within(path, c.source.path));
}

export function cardRow(card: MadeCard, chosen: Chosen): CardRow {
  const tags = tagsOf([card], chosen, card.source.path, card.source.key).filter((t) => t.tick !== "off");
  return {
    key: card.source.key,
    front: blanked(card.input.front).split("\n")[0] ?? "",
    kind: card.input.kind,
    text: card.text,
    included: card.included,
    state: card.state,
    why: card.why,
    tags: tags.slice(0, ROW_TAGS),
    tagCount: tags.length,
  };
}

export function cardAs(card: MadeCard): CardAs | null {
  if (card.why !== null) return null;
  const { kind, front, back, extra, tags = [] } = card.input;
  return { kind, front, back, extra, tags, images: (`${front}${back}${extra}`.match(/!\[/g) ?? []).length };
}
