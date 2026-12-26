// SPDX-License-Identifier: AGPL-3.0-or-later
// What a study session asks, by the core's rules (`store/study.rs`), over
// `FakeCore`'s made-up cards. A session is fixed by when its first page was
// read: a prompt due by then, or reviewed before then, or never reviewed.
// A card answered since sits in none of those, so it never comes round.
import { CoreError, MAX_PAGE, type CardKind, type CardState, type StudyMode, type StudyPage, type StudyPrompt, type StudyQuery } from "./api";
import { answerKey, answerOf, pictureAnswers, shortAnswer, type Answer } from "./fake-answers";

/** Where one prompt stands. */
export interface Schedule {
  /** When it is next due (ms); `null` until first reviewed. */
  due: number | null;
  last: number | null;
}

/** A card as a session reads it: its prompts in card order. */
export interface StudyCard {
  id: string;
  deck: string;
  kind: CardKind;
  front: string;
  back: string;
  extra: string;
  /** A multiple-choice card's own wrong options. */
  choices: readonly string[];
  prompts: ReadonlyMap<string, Schedule>;
}

/** What the session needs from the library. */
export interface StudySource {
  /** Live cards in the query's scope, by id. */
  cards: readonly StudyCard[];
  /** Cards first reviewed since the day began. */
  begun: ReadonlySet<string>;
  /** New cards Flip begins a day. */
  newPerDay: number;
  now: number;
  state(card: StudyCard): CardState;
  /** The prompt's fields as safe HTML. */
  html(card: StudyCard, key: string): { frontHtml: string; backHtml: string; extraHtml: string; choicesHtml: string[] };
}

/** Due, then reviewed before the session, then never reviewed. */
type Part = 0 | 1 | 2;

const PARTS: Readonly<Record<StudyMode, readonly Part[]>> = {
  flip: [0, 2],
  typed: [0, 1, 2],
  multiple_choice: [0, 1, 2],
  match: [0, 1, 2],
  cram: [0, 1, 2],
};

/** A prompt's place in the session's order. */
interface Place {
  part: Part;
  sort: number;
  card: string;
  ord: number;
}

interface Item {
  at: Place;
  card: StudyCard;
  key: string;
}

const WRONG_OPTIONS = 3;
const CURSOR = /^(-?\d+)\.(\d+)\.([012])\.(-?\d+)\.([0-9a-f-]{36})\.(\d+)$/;

function badInput(message: string): CoreError {
  return new CoreError({ kind: "badInput", message });
}

function compare(a: Place, b: Place): number {
  return a.part - b.part || a.sort - b.sort || (a.card < b.card ? -1 : a.card > b.card ? 1 : 0) || a.ord - b.ord;
}

function partOf(schedule: Schedule, start: number): Part | null {
  if (schedule.due === null) {
    return 2;
  }
  if (schedule.due <= start) {
    return 0;
  }
  return schedule.last !== null && schedule.last <= start ? 1 : null;
}

/** Every prompt the session's parts hold, in order. */
function ordered(source: StudySource, mode: StudyMode, start: number): Item[] {
  const parts = PARTS[mode];
  const items: Item[] = [];
  for (const card of source.cards) {
    let ord = 0;
    for (const [key, schedule] of card.prompts) {
      const part = partOf(schedule, start);
      if (part !== null && parts.includes(part)) {
        const sort = part === 0 ? (schedule.due ?? 0) : part === 1 ? (schedule.last ?? 0) : 0;
        items.push({ at: { part, sort, card: card.id, ord }, card, key });
      }
      ord += 1;
    }
  }
  items.sort((a, b) => compare(a.at, b.at));
  if (mode !== "flip") {
    return items;
  }
  // Flip's new prompts: a card begun today already took its slot, so its
  // others come too; then the first other cards, up to the day's slots left.
  const left = Math.max(0, source.newPerDay - source.begun.size);
  const allowed = new Set<string>();
  return items.filter((item) => {
    if (item.at.part !== 2 || source.begun.has(item.card.id)) {
      return true;
    }
    if (allowed.size < left) {
      allowed.add(item.card.id);
    }
    return allowed.has(item.card.id);
  });
}

/** A small fixed hash of a prompt, to start its options from. */
function seedOf(card: string, key: string): number {
  let hash = 0x811c9dc5;
  for (const c of `${card}/${key}`) {
    hash = Math.imul(hash ^ (c.codePointAt(0) ?? 0), 0x01000193) >>> 0;
  }
  return hash;
}

/** The right answer and three wrong ones, the card's own options first, then the deck's; `null` when there aren't three. */
function options(item: Item, right: Answer, deckCards: readonly StudyCard[]): string[] | null {
  const seed = seedOf(item.card.id, item.key);
  const keys = new Set([answerKey(right)]);
  const wrong: string[] = [];
  const own = item.card.kind === "multiple_choice" ? item.card.choices : [];
  const first = own.length === 0 ? 0 : seed % own.length;
  // The other parts of the same picture are the likeliest mistakes.
  const parts = item.card.kind === "picture" ? [...pictureAnswers(item.card.front).values()] : [];
  for (const answer of [...[...own.slice(first), ...own.slice(0, first)].map((choice) => shortAnswer([choice])), ...parts]) {
    if (answer && wrong.length < WRONG_OPTIONS && !keys.has(answerKey(answer))) {
      keys.add(answerKey(answer));
      wrong.push(answer.text);
    }
  }
  const from = deckCards.length === 0 ? 0 : seed % deckCards.length;
  for (let i = 0; i < deckCards.length && wrong.length < WRONG_OPTIONS; i += 1) {
    const other = deckCards[(from + i) % deckCards.length];
    if (!other || other.id === item.card.id) {
      continue;
    }
    for (const key of other.prompts.keys()) {
      const answer = sameSide(key, item.key) ? answerOf(other.kind, key, other.front, other.back) : null;
      if (answer && wrong.length < WRONG_OPTIONS && !keys.has(answerKey(answer))) {
        keys.add(answerKey(answer));
        wrong.push(answer.text);
      }
    }
  }
  if (wrong.length < WRONG_OPTIONS) {
    return null;
  }
  wrong.splice(Math.floor(seed / 7) % (WRONG_OPTIONS + 1), 0, right.text);
  return wrong;
}

function sameSide(a: string, b: string): boolean {
  return a === b || (a.startsWith("c") && b.startsWith("c"));
}

/** What `item` asks in `mode`, or `null` when the mode can't ask it. */
function asked(item: Item, mode: StudyMode, deckCards: readonly StudyCard[]): { answer: string | null; options: string[] } | null {
  const answer = answerOf(item.card.kind, item.key, item.card.front, item.card.back);
  if (mode === "flip" || mode === "cram") {
    return { answer: answer?.text ?? null, options: [] };
  }
  if (!answer) {
    return null;
  }
  if (mode !== "multiple_choice") {
    return { answer: answer.text, options: [] };
  }
  const picked = options(item, answer, deckCards);
  return picked ? { answer: answer.text, options: picked } : null;
}

function encode(start: number, given: number, at: Place): string {
  return [start, given, at.part, at.sort, at.card, at.ord].join(".");
}

function decode(text: string): { start: number; given: number; at: Place } {
  const m = CURSOR.exec(text);
  if (!m) {
    throw badInput("that study position is not one a page gave");
  }
  return {
    start: Number(m[1]),
    given: Number(m[2]),
    at: { part: Number(m[3]) as Part, sort: Number(m[4]), card: m[5] ?? "", ord: Number(m[6]) },
  };
}

/** A page of the session `query` asks, after `after`, `limit` prompts at most. */
export function studyPage(source: StudySource, query: StudyQuery, after: string | null, limit: number): StudyPage {
  if (!Number.isInteger(limit) || limit < 1 || limit > MAX_PAGE) {
    throw badInput(`a page holds 1 to ${String(MAX_PAGE)} prompts`);
  }
  if (query.cards !== null && (!Number.isInteger(query.cards) || query.cards < 1)) {
    throw badInput("a session asks 1 card or more");
  }
  const cursor = after === null ? null : decode(after);
  const start = cursor?.start ?? source.now;
  const given = cursor?.given ?? 0;
  const cap = query.cards ?? Number.MAX_SAFE_INTEGER;
  const room = Math.max(0, cap - given);
  const need = Math.min(limit, room);
  const byDeck = new Map<string, StudyCard[]>();
  for (const card of source.cards) {
    const list = byDeck.get(card.deck);
    if (list) {
      list.push(card);
    } else {
      byDeck.set(card.deck, [card]);
    }
  }
  const prompts: StudyPrompt[] = [];
  let eligible = 0;
  let more = false;
  let last: Place | null = null;
  // A page goes on past its end to count what it and the pages after it
  // ask, up to the card limit: every page of Flip and Cram, and of practice
  // with a card limit; only the first page of practice without one.
  const counting = cursor === null || query.cards !== null || query.mode === "flip" || query.mode === "cram";
  // What the session holds is left out, as on today's offer: a card Undo put back is asked from where it waits.
  const held = new Set((query.holding ?? []).map((p) => `${p.card}/${p.key}`));
  for (const item of ordered(source, query.mode, start)) {
    if ((cursor && compare(item.at, cursor.at) <= 0) || held.has(`${item.card.id}/${item.key}`)) {
      continue;
    }
    const ask = asked(item, query.mode, byDeck.get(item.card.deck) ?? []);
    if (!ask) {
      continue;
    }
    eligible += 1;
    if (prompts.length < need) {
      prompts.push({ view: view(source, item), state: source.state(item.card), ...ask });
      last = item.at;
    } else {
      more = true;
    }
    const pageDone = prompts.length === need && (more || need === room);
    if (pageDone && (!counting || eligible >= room)) {
      break;
    }
  }
  return {
    prompts,
    next: more && last && need < room ? encode(start, given + prompts.length, last) : null,
    total: counting ? Math.min(eligible, room) : null,
  };
}

function view(source: StudySource, item: Item): StudyPrompt["view"] {
  const { card, key } = item;
  return {
    prompt: { card: card.id, key },
    deck: card.deck,
    kind: card.kind,
    front: card.front,
    back: card.back,
    extra: card.extra,
    choices: [...card.choices],
    ...source.html(card, key),
  };
}

/** What `mode` asks of one card now, each prompt as a session shows it; `deckCards` are its deck's live cards. */
export function cardPrompts(source: StudySource, card: StudyCard, mode: StudyMode, deckCards: readonly StudyCard[]): StudyPrompt[] {
  const prompts: StudyPrompt[] = [];
  let ord = 0;
  for (const key of card.prompts.keys()) {
    const item: Item = { at: { part: 0, sort: 0, card: card.id, ord }, card, key };
    ord += 1;
    const ask = asked(item, mode, deckCards);
    if (ask) {
      prompts.push({ view: view(source, item), state: source.state(card), ...ask });
    }
  }
  return prompts;
}
