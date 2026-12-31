// SPDX-License-Identifier: AGPL-3.0-or-later
// The stand-in core's import table: what each of a file's cards becomes as
// things are chosen, and the row each deck shows for it. The rules are the
// importer's (`crates/kata-import/src/plan`), kept simple.
import type { AloneChoice, CardAs, CardCheck, CardInput, CardKind, CardRow, CheckGroup, DeckRow, FieldHeld, FieldSide, FieldText, ImportNote, IntoChoice, PlanOptions, RowAsks, RowChoice, RowTag, SettleChoice, SidesGiven, SkipWhy, TableCell, TextAs, Tick, WithChoice } from "./api";

/** Tags a deck's row names itself. */
const ROW_TAGS = 8;

/** A card already here, as it came in. */
export type CardHere = CardInput;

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
  /** A picture card whose hidden parts can't be read, so only its whole picture can be asked with. */
  lost?: boolean;
  /** Edited here since it came in. */
  edited?: boolean;
  here?: CardHere;
}

/** Whether a card standing so takes the file's version, for one way in. */
export type Takes = (state: CardRow["state"], edited: boolean) => boolean;

/** A card as it comes in. */
export interface MadeCard {
  source: SourceCard;
  input: CardInput;
  included: boolean;
  text: TextAs | null;
  state: CardRow["state"];
  why: SkipWhy | null;
  check: CardCheck | null;
  /** What it was given for one side, while it waits for the other. */
  given: SidesGiven | null;
  /** What it lacks as it shows. */
  lacks: SkipWhy | null;
  /** Its tags, those left out included. */
  tags: { name: string; kept: boolean }[];
  /** Whether it takes what is chosen; one that doesn't stays as it is here. */
  takes: boolean;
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

/** Numbered from one: nought asks nothing. */
const CLOZE = /\{\{c0*[1-9]\d*::(.*?)(?:::(.*?))?\}\}/g;
const blanked = (text: string): string => text.replace(CLOZE, "[…]");

/** What `text`'s clozes hide, by their numbers. */
function hidden(text: string): string {
  const number = (cloze: string) => Number(/\d+/.exec(cloze)?.[0]);
  return [...text.matchAll(CLOZE)].sort(([a], [b]) => number(a) - number(b)).map(([, answer]) => answer).join(", ");
}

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

  /** `type`: the source type of the card, whose own choice any row's holds over. */
  said(path: readonly string[], card: string | null, type: string | null = null): Said {
    const own = card === null ? undefined : this.card(card);
    const { kind, out } = (type === null ? undefined : this.options.types?.[type]) ?? {};
    const said: Said = { include: out !== true, kind, text: undefined, add: new Set(), out: new Set() };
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

const NOTHING = new Chosen({});

/** Why a card may be settled: anything else keeps it out for good. */
const SETTLED: ReadonlySet<SkipWhy> = new Set<SkipWhy>(["emptyFront", "emptyBack", "noCloze", "imageOcclusion"]);

/** What a card is made with, over its type's choices. */
interface How {
  fill: Exclude<SettleChoice, string>["keep"];
  /** Its whole picture asks, its hidden parts lost. */
  whole: boolean;
}

const AS_IS: How = { fill: {}, whole: false };

type Made = { why: SkipWhy | null; input: CardInput; tags: MadeCard["tags"] };

/** Makes `input` the kind `asked` where it can be; whether it is a cloze that hides nothing. */
function shape(source: SourceCard, input: CardInput, asked: CardKind | undefined, isAnswered: boolean): boolean {
  const hasCloze = input.front.search(CLOZE) >= 0;
  const own = source.type !== null ? source.kind : hasCloze ? "cloze" : "basic";
  const isCloze = own === "cloze" && (hasCloze || !isAnswered);
  input.kind = isCloze ? "cloze" : own === "cloze" ? "basic" : own;
  const all = () => [input.back, input.extra].filter((text) => text !== "").join("\n\n");
  if (asked === undefined || asked === "cloze") {
    if (isCloze && !hasCloze) return true;
    if (asked === "cloze" && hasCloze) input.kind = "cloze";
  } else if (isCloze && hasCloze) {
    Object.assign(input, { kind: asked, extra: all(), back: asked === "typed" ? hidden(input.front) : input.front.replace(CLOZE, "$1"), front: blanked(input.front) });
  } else {
    // One with no back can't be asked the other way, nor typed.
    input.kind = asked !== "basic" && input.back === "" ? "basic" : asked;
  }
  if (input.kind === "cloze" && source.type !== null) Object.assign(input, { extra: all(), back: "" });
  return false;
}

/** The card's fields as `sides` and `how` have them, or why they don't make a card. */
function written(source: SourceCard, given: readonly FieldSide[], said: Said, how: How): Made {
  const sides = [...given];
  const at = (withThis: WithChoice | undefined) => (withThis !== undefined && "field" in withThis ? withThis.field : -1);
  // One field asked for both: in text it is the front, in a package the back.
  for (const to of source.type === null ? (["back", "front"] as const) : (["front", "back"] as const)) {
    if (how.fill[to] === undefined) continue;
    // What filled the side before gives way.
    sides.forEach((now, i) => (sides[i] = i === at(how.fill[to]) && now !== "picture" ? to : now === to ? "out" : now));
  }
  const side = (wanted: FieldSide) => source.fields.filter((text, i) => sides[i] === wanted && text !== "").join("\n\n");
  const words = (withThis: WithChoice | undefined, else_: string) => (withThis !== undefined && "words" in withThis ? withThis.words : else_);
  const input: CardInput = { kind: source.kind, front: words(how.fill.front, side("front")), back: words(how.fill.back, side("back")), extra: side("extra"), choices: [] };
  let isBare = false;
  if (source.kind === "picture") {
    // The picture under its question, then the boxes over it; it stays a picture card whatever is asked.
    const [boxes = "", picture = ""] = source.fields.filter((_, i) => sides[i] === "picture");
    input.front = [input.front, picture, how.whole ? "" : boxes].filter((text) => text !== "").join("\n\n");
    if (how.whole) Object.assign(input, { kind: "basic", back: input.back === "" ? input.extra : input.back, extra: input.back === "" ? "" : input.extra });
  } else {
    isBare = shape(source, input, said.kind, how.fill.back !== undefined && input.back !== "");
  }
  const offered = new Set([...source.tags, ...side("tags").split(/[\s,]+/).filter((t) => t !== ""), ...said.add]);
  const tags = [...offered].map((name) => ({ name, kept: !said.out.has(name) }));
  input.tags = tags.filter((t) => t.kept).map((t) => t.name);
  const lacksBack = input.back === "" && (source.type === null || input.extra === "") && input.kind !== "cloze" && input.kind !== "picture" && !how.whole;
  const why = source.lost === true && !how.whole ? "imageOcclusion" : input.front === "" ? "emptyFront" : isBare ? "noCloze" : lacksBack ? "emptyBack" : null;
  return { why, input, tags };
}

type Settling = Pick<MadeCard, "why" | "check" | "given"> & { made: Made };
type Maker = (how: How, sides?: readonly FieldSide[]) => Made;

/** What a field can hold, each giving a card more than the one before. */
const HELD: readonly FieldHeld[] = ["nothing", "words", "cloze"];

/** Whether a field holds more than when the card was settled: one its type has gained since held nothing then. */
function isMended(source: SourceCard, { held }: AloneChoice): boolean {
  if (held === undefined || source.type === null) return false;
  return fieldsOf({ source }).some((field, i) => HELD.indexOf(field.held) > HELD.indexOf(held[i] ?? "nothing"));
}

/** `given`, with what `own` has for the sides a card still lacks, and those sides, as `lacks` says of it given so much. */
function forLacks(own: SidesGiven, given: SidesGiven, lacks: (fill: SidesGiven) => SkipWhy | null): { fill: SidesGiven; lacking: (keyof SidesGiven)[] } {
  const [fill, tried, lacking]: [SidesGiven, SidesGiven, (keyof SidesGiven)[]] = [{ ...given }, { ...given }, []];
  for (let why = lacks(tried); why !== null && why !== "imageOcclusion"; why = lacks(tried)) {
    const side = why === "emptyFront" ? "front" : "back";
    if (tried[side] !== undefined) break;
    lacking.push(side);
    const mine = own[side];
    if (mine !== undefined) fill[side] = mine;
    // With nothing for this side, any words tell whether it lacks its other.
    tried[side] = mine ?? { words: "?" };
  }
  return { fill, lacking };
}

/** A card as it is settled, alone or with its type's others, and how it stands if it lacks something. */
function settled(source: SourceCard, chosen: Chosen, usual: readonly FieldSide[], make: Maker): Settling {
  const isUnticked = chosen.card(source.key)?.include === false;
  const alone = isUnticked ? undefined : chosen.options.settled?.[source.key];
  // One settled by itself keeps to that though it lacks nothing now.
  const lacked = alone === undefined || alone.settle === "asked" || alone.why === "imageOcclusion" ? null : alone.why;
  const said = (own: SettleChoice | undefined, was: SkipWhy | null) => settledAs(source, chosen, usual, make, own, was);
  if (alone === undefined || lacked === null || !isMended(source, alone)) return said(isUnticked ? "out" : alone?.settle, lacked);
  // Mended since: what was said of it holds only for what it still lacks.
  const without = said(undefined, null);
  // Words written for the others are no part of the card.
  const fields = Object.fromEntries(Object.entries(without.fill).filter(([, given]) => "field" in given)) as SidesGiven;
  const { fill, lacking } = forLacks(typeof alone.settle === "object" ? alone.settle.keep : {}, fields, (fill) => make({ fill, whole: false }).why);
  if (typeof alone.settle !== "object") return lacking.includes(lacked === "emptyFront" ? "front" : "back") ? said(alone.settle, null) : without;
  return Object.keys(fill).length === Object.keys(fields).length ? without : said({ keep: fill }, null);
}

/** The card with `own` said of it alone, when it lacked `lacked`; `fill`, what it was given. */
function settledAs(source: SourceCard, chosen: Chosen, usual: readonly FieldSide[], make: Maker, own: SettleChoice | undefined, lacked: SkipWhy | null): Settling & { fill: SidesGiven } {
  const first = make(AS_IS);
  const isChanged = chosen.options.fields?.[source.type ?? ""] !== undefined;
  const why = first.why ?? (isChanged ? make(AS_IS, usual).why : null) ?? lacked;
  if (why === null || !SETTLED.has(why)) return { made: first, why: first.why, check: null, given: null, fill: {} };
  const stands = (made: Made, how: CardCheck["stands"], together: boolean, lacking = why, fill: SidesGiven = {}) => ({ made, why: how === "kept" ? made.why : lacking, check: { why: lacking, stands: how, together }, given: null, fill });
  if (own === "out") return stands(first, "left", false);
  if (own === "asked") {
    const was = make(AS_IS, usual);
    // As the file has it, if that lacks something.
    return stands(was.why === null ? first : was, "asks", false, was.why ?? why);
  }
  if (own === undefined && first.why === null) return stands(first, "kept", true);
  const keep = (fill: How["fill"]) => make({ fill, whole: why === "imageOcclusion" });
  let [made, lacking, fill] = [first, why, own?.keep ?? {}];
  if (own !== undefined) {
    made = keep(fill);
    if (made.why === null) return stands(made, "kept", false);
    lacking = made.why;
  }
  // One side may be lacking, then the other once the first is given.
  let since = -1;
  for (let again = true; again; ) {
    again = false;
    for (const [at, { type, why: lacks, settle, except = [] }] of (chosen.options.groups ?? []).entries()) {
      if (type !== (source.type ?? "") || lacks !== lacking || settle === "asked") continue;
      // A deck ticked since is no longer spoken of, nor those inside it.
      if (except.some((deck) => deck.every((name, i) => source.path[i] === name))) continue;
      // Those left out were the ones waiting then: none settled by itself, nor given its other side only later.
      if (settle === "out" && (own !== undefined || at < since)) continue;
      if (settle === "out") return stands(made, "left", true, lacking, fill);
      const given = { ...settle.keep, ...fill };
      // The field that fills its other side can't fill this one too.
      if (given.front !== undefined && given.back !== undefined && "field" in given.front && "field" in given.back && given.front.field === given.back.field) continue;
      const next = keep(given);
      if (next.why === null) return stands(next, "kept", own === undefined, why, given);
      if (next.why === lacking) continue;
      [made, lacking, fill, again, since] = [next, next.why, given, true, at];
      break;
    }
  }
  return { ...stands(made, "asks", false, lacking, fill), given: Object.keys(fill).length === 0 ? null : fill };
}

/** `source` as `chosen` makes it, its fields going to `sides`, or to `usual` unless chosen. One that takes none of it stays as it is here. */
export function make(source: SourceCard, sides: readonly FieldSide[], chosen: Chosen, takesFile: Takes, usual: readonly FieldSide[] = sides): MadeCard {
  const back = source.state === "deleted" && chosen.options.restore === true;
  const takes = source.state === "new" || back || takesFile(source.state, source.edited === true);
  const own = chosen.options.settled?.[source.key]?.settle;
  // One kept by itself comes in though its type is left out.
  const type = typeof own === "object" ? null : source.type;
  const include = chosen.said(source.path, source.key, type).include;
  const said = (takes ? chosen : NOTHING).said(source.path, source.key, source.type);
  const stays = !takes && source.here !== undefined;
  const isText = source.type === null;
  // Only a card alone left out is still listed; one of a deck or a type left out isn't.
  const isAsked = source.why === undefined && takes && (include || (chosen.card(source.key)?.include === false && chosen.said(source.path, null, type).include));
  const found = isAsked ? settled(source, chosen, usual, (how, by = sides) => written(source, by, said, how)) : null;
  const { input, tags, why: unmade } = found?.made ?? written(source, sides, said, AS_IS);
  // A package's card that stays isn't read; a row of text always is.
  const why = source.why ?? (found === null ? (stays && !isText ? null : unmade) : found.why);
  if (stays) {
    Object.assign(input, source.here);
    tags.splice(0, tags.length, ...(source.here?.tags ?? []).map((name) => ({ name, kept: true })));
  }
  const check = found?.check ?? null;
  const included = include && check?.stands !== "left";
  const state = why === null || check !== null ? (back ? "new" : source.state) : "skipped";
  return { source, input, included, text: source.text === null || (!takes && source.state !== "deleted") ? null : (said.text ?? source.text), state, why, check, given: found?.given ?? null, lacks: check === null ? why : unmade, tags, takes, written: included && takes && why === null };
}

/** The cards of each type that lack the same, the smallest group first. */
export function checksOf(cards: readonly MadeCard[], settled: PlanOptions["settled"] = {}): CheckGroup[] {
  const groups = new Map<string, CheckGroup>();
  for (const { source, check, given } of cards) {
    if (check === null) continue;
    const id = `${check.why} ${source.type ?? ""}`;
    const group = groups.get(id) ?? { type: source.type ?? "", why: check.why, cards: 0, asks: 0, alone: [], kept: 0, together: 0 };
    groups.set(id, { ...group, cards: group.cards + 1, asks: group.asks + (check.stands === "asks" ? 1 : 0), alone: check.stands === "asks" && (given !== null || settled[source.key] !== undefined) ? [...group.alone, { key: source.key, path: source.path, held: fieldsOf({ source }).map((field) => field.held), given }] : group.alone, kept: group.kept + (check.stands === "kept" ? 1 : 0), together: group.together + (check.together ? 1 : 0) });
  }
  return [...groups.values()].sort((a, b) => a.cards - b.cards);
}

const PICTURE = /!\[[^\]]*\]\(([^)]+)\)/;

/** Each of the card's fields, as it reads. */
export function fieldsOf({ source: { fields } }: Pick<MadeCard, "source">): FieldText[] {
  return fields.map((field) => {
    const isShapes = field.includes("image-occlusion:");
    return { text: isShapes ? "" : blanked(field).replace(PICTURE, "").trim(), picture: PICTURE.exec(field)?.[1] ?? null, held: isShapes || field === "" ? "nothing" : field.search(CLOZE) >= 0 ? "cloze" : "words" };
  });
}

/** What the card's row is told by: its front, or else what it has. */
function lineOf(card: MadeCard): string {
  const line = blanked(card.input.front).replace(PICTURE, "").trim().split("\n")[0] ?? "";
  return line !== "" || card.why === null ? line : (fieldsOf(card).find((f) => f.text !== "")?.text.split("\n")[0] ?? "");
}

export function noteOf(card: MadeCard, sides: readonly FieldSide[], chosen: Chosen): ImportNote {
  const { source, check, given } = card;
  const { tags } = cardRow(card, chosen);
  return { key: source.key, path: source.path, front: lineOf(card), fields: fieldsOf(card), sides: [...sides], check, given, tags };
}

function same(a: IntoChoice, b: IntoChoice): boolean {
  if (a === "nowhere" || b === "nowhere") return a === b;
  return "id" in a ? "id" in b && a.id === b.id : "name" in b && a.name === b.name;
}

/** The collection with the id `id`, or none. */
export const intoAt = (id: string | null): IntoChoice => (id === null ? "nowhere" : { id });

/** A deck of the library: the collection it is in, if it's in one, and its path there. */
export interface Spot {
  id: string | null;
  there: string[];
}

/** `name`, or the first of `name 2`, `name 3`… that isn't taken. */
export function freeName(name: string, taken: (name: string) => boolean): string {
  for (let n = 1; ; n += 1) {
    const free = n === 1 ? name : `${name} ${String(n)}`;
    if (!taken(free)) return free;
  }
}

function placeIn(collections: IntoChoice[], wanted: IntoChoice): number {
  const at = collections.findIndex((c) => same(c, wanted));
  return at < 0 ? collections.push(wanted) - 1 : at;
}

/** Where each deck goes: its collection's place in `collections`, and its path there. */
export interface Places {
  collections: IntoChoice[];
  decks: Map<string, { path: string[]; into: number; there: string[] }>;
}

/** Each deck where it was told to go, else where its cards `here` are, else where its parent goes, else to `usual`. One going elsewhere than its parent comes out of it, apart from any of its name there. In no collection, one is apart from those here `loose` there, which hold other cards. */
export function placed(paths: readonly string[][], chosen: Chosen, usual: IntoChoice, here: ReadonlyMap<string, Spot>, loose: ReadonlySet<string>): Places {
  const places: Places = { collections: [], decks: new Map() };
  const all = new Map(paths.flatMap((path) => path.map((_, i) => path.slice(0, i + 1))).map((path) => [key(path), path]));
  for (const path of [...all.values()].sort((a, b) => a.length - b.length)) {
    const told = chosen.collection(path);
    const known = here.get(key(path));
    if (known !== undefined && (told === undefined || same(told, intoAt(known.id)))) {
      places.decks.set(key(path), { path, into: placeIn(places.collections, intoAt(known.id)), there: known.there });
      continue;
    }
    const above = places.decks.get(key(path.slice(0, -1)));
    const into = told === undefined && above !== undefined ? above.into : placeIn(places.collections, told ?? usual);
    const name = path.at(-1) ?? "";
    const wanted = places.collections[into];
    // One here holding the file's cards is another's unless they came from this deck, or from one inside it.
    const taken = (top: string) => {
      const from = [...here].filter(([, s]) => wanted !== undefined && same(wanted, intoAt(s.id)) && s.there[0] === top).map(([deck]) => deck);
      const others = from.length > 0 ? !from.some((deck) => deck === key(path) || deck.startsWith(key([...path, ""]))) : wanted === "nowhere" && loose.has(top);
      return others || [...places.decks.values()].some((d) => d.into === into && d.there.length === 1 && d.there[0] === top);
    };
    places.decks.set(key(path), { path, into, there: above?.into === into ? [...above.there, name] : [freeName(name, taken)] });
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

/** The cards a row speaks for: those that take what is chosen on it, or all of them when none do. */
function shown(cards: readonly MadeCard[]): readonly MadeCard[] {
  const taking = cards.filter((c) => c.takes);
  return taking.length > 0 ? taking : cards;
}

/** Whether a card comes in as one not here yet, or could. */
const isFresh = (card: MadeCard): boolean => card.takes && card.source.state !== "changed" && card.source.state !== "same";

const RANK = { here: 0, above: 1 } as const;

/** Every tag on `cards`, for the row at `path`, or the card's in it with the key `card`. */
export function tagsOf(all: readonly MadeCard[], chosen: Chosen, path: readonly string[], card: string | null): RowTag[] {
  const cards = shown(all);
  const takes = cards.some((c) => c.takes);
  const counts = new Map<string, { cards: number; kept: number }>();
  for (const { tags } of cards) {
    for (const { name, kept } of tags) {
      const count = counts.get(name) ?? { cards: 0, kept: 0 };
      counts.set(name, { cards: count.cards + 1, kept: count.kept + (kept ? 1 : 0) });
    }
  }
  const own = card === null ? chosen.row(path) : chosen.card(card);
  const adds = (row: RowChoice | undefined, tag: string) => takes && row?.tags?.[tag] === "add";
  const up = path.map((_, i) => chosen.row(path.slice(0, i)));
  if (card !== null) up.push(chosen.row(path));
  return [...counts]
    .map(([name, count]): RowTag => ({ name, cards: count.cards, tick: ticked(count.kept, count.cards), added: adds(own, name) ? "here" : up.some((row) => adds(row, name)) ? "above" : null }))
    .sort((a, b) => (a.added === null ? 2 : RANK[a.added]) - (b.added === null ? 2 : RANK[b.added]) || b.cards - a.cards || (a.name < b.name ? -1 : 1));
}

const within = (path: readonly string[], other: readonly string[]): boolean => path.every((name, i) => other[i] === name);

/** The table's rows: everything's, then each deck after the one it is in. */
export function rowsOf(cards: readonly MadeCard[], places: Places, chosen: Chosen, here: ReadonlyMap<string, Spot>): DeckRow[] {
  const paths = [[], ...[...places.decks.values()].map((d) => d.path)].sort((a, b) => (key(a) < key(b) ? -1 : 1));
  const set = [
    ...(chosen.options.decks ?? []).map(({ path, row }) => ({ path, row })),
    ...cards.filter((c) => c.takes).flatMap(({ source }) => {
      const row = chosen.card(source.key);
      return row === undefined ? [] : [{ path: source.path, row }];
    }),
  ];
  return paths.map((path) => {
    const inside = cards.filter((c) => within(path, c.source.path));
    const fresh = inside.filter(isFresh);
    const staying = inside.flatMap((c) => (c.source.state === "new" || c.source.state === "deleted" ? [] : [here.get(key(c.source.path))])).flatMap((spot) => (spot === undefined ? [] : [placeIn(places.collections, intoAt(spot.id))]));
    const speaks = shown(inside);
    const takes = inside.filter((c) => c.takes).length;
    const said = (takes > 0 ? chosen : NOTHING).said(path, null);
    const kinds = speaks.map((c) => c.input.kind);
    const cell = <T>(value: T | null, isSet: boolean, differs: (row: RowChoice) => boolean): TableCell<T> => ({
      value,
      set: isSet,
      differ: set.filter((other) => within(path, other.path) && differs(other.row)).length,
    });
    const wanted = chosen.collection(path);
    const into = wanted === undefined ? -1 : places.collections.findIndex((c) => same(c, wanted));
    const stays = only(staying);
    const collection = fresh.length === 0 ? (staying.length === 0 ? placeOf(places, path).into : stays) : into >= 0 ? into : only(fresh.map((c) => placeOf(places, c.source.path).into));
    const tags = tagsOf(inside, chosen, path, null).filter((t) => t.tick !== "off");
    return {
      path,
      total: inside.length,
      cards: inside.filter((c) => c.written).length,
      own: inside.filter((c) => c.source.path.length === path.length).length,
      fresh: fresh.length,
      stays: inside.filter((c) => !c.written && c.source.state !== "new" && c.source.state !== "deleted").length,
      takes,
      tick: ticked(inside.filter((c) => c.included).length, inside.length),
      collection: cell(collection, chosen.row(path)?.collection !== undefined, (row) => wanted !== undefined && row.collection !== undefined && !same(row.collection, wanted)),
      kind: cell(said.kind !== undefined && kinds.includes(said.kind) ? said.kind : only(kinds), chosen.row(path)?.kind !== undefined, (row) => said.kind !== undefined && row.kind !== undefined && row.kind !== said.kind),
      text: inside.every((c) => c.text === null) ? null : cell(said.text ?? only(speaks.map((c) => c.text)), chosen.row(path)?.text !== undefined, (row) => said.text !== undefined && row.text !== undefined && row.text !== said.text),
      types: [...new Set(inside.flatMap((c) => (c.source.type === null ? [] : [c.source.type])))].sort().map((id) => {
        const of = inside.filter((c) => c.source.type === id);
        return { id, cards: of.length, own: of.filter((c) => c.source.path.length === path.length).length };
      }),
      left: checksOf(inside.filter((c) => c.check?.together === true && c.check.stands === "left")).map(({ type, why }) => ({ type, why })),
      asks: asksOf(inside),
      tags: tags.slice(0, ROW_TAGS),
      tagCount: tags.length,
    };
  });
}

/** Those of `inside` still to settle: a deck's own before those inside it, whatever the file's order. */
function asksOf(inside: readonly MadeCard[]): RowAsks | null {
  const asking = inside.flatMap(({ source, check }) => (check?.stands === "asks" ? [{ key: source.key, path: source.path, type: source.type ?? "", why: check.why }] : []));
  const [first] = [...asking].sort((a, b) => (key(a.path) < key(b.path) ? -1 : key(a.path) > key(b.path) ? 1 : 0));
  return first === undefined ? null : { cards: asking.length, first };
}

/** The cards of the deck at `path` itself. */
export function cardsIn(cards: readonly MadeCard[], path: readonly string[]): MadeCard[] {
  return cards.filter((c) => c.source.path.length === path.length && within(path, c.source.path));
}

export function cardRow(card: MadeCard, chosen: Chosen): CardRow {
  const tags = tagsOf([card], chosen, card.source.path, card.source.key).filter((t) => t.tick !== "off");
  return {
    key: card.source.key,
    front: lineOf(card),
    kind: card.input.kind,
    text: card.text,
    included: card.included,
    takes: card.takes,
    state: card.state,
    why: card.why,
    type: card.source.type ?? "",
    check: card.check,
    tags: tags.slice(0, ROW_TAGS),
    tagCount: tags.length,
  };
}

export function cardAs(card: MadeCard): CardAs | null {
  const { kind, front, back, extra, choices, tags = [] } = card.input;
  const stays = card.source.here !== undefined && !card.takes;
  if (card.why !== null && card.check === null && !stays) return null;
  return { kind, front, back, extra, choices, tags, images: stays ? 0 : (`${front}${back}${extra}`.match(/!\[/g) ?? []).length, lacks: stays ? null : card.lacks };
}
