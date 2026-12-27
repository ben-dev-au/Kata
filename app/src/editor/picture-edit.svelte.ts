// SPDX-License-Identifier: AGPL-3.0-or-later
// A picture card while it's written: its question, its picture and the boxes
// over it. A box keeps its number whatever is done to it, as its progress
// goes by that; a number once used is never given to another.
/* eslint-disable svelte/prefer-svelte-reactivity -- each set here is made and read in one go, never kept to be watched */
import { closeGaps, liftPicture, MAX_NUMBER, namesOf, readPicture, writePicture, type BoxForm, type PictureBox, type PictureCard } from "../card/picture";
import type { CardKind } from "../core/api";

export interface EditBox {
  /** Its own while the card is open, so a selection outlives a change. */
  readonly id: number;
  readonly box: PictureBox;
}

/** One question: the boxes asked together under a number. */
export interface Question {
  readonly number: number;
  readonly name: string;
  readonly boxes: readonly EditBox[];
}

/** A place on the picture, in parts of its width and height. */
export type Area = Pick<PictureBox, "left" | "top" | "width" | "height">;

/** What was on the picture at one time. */
interface Drawn {
  readonly boxes: readonly EditBox[];
  readonly image: PictureCard["image"];
}

interface Moment extends Drawn {
  readonly coverNew: boolean;
}

interface Options {
  /** Not added yet: nothing goes by its numbers, so they run from one with no gaps. */
  fresh?: boolean;
  /** Something the card keeps has changed: once for a whole press, at its end. */
  onchange?: () => void;
}

const MOST_UNDONE = 100;

/** The numbers a broken box was written with. */
function numbersIn(broken: string): number[] {
  return (/^\{\{c([\d,]*)/.exec(broken)?.[1] ?? "").split(",").map(Number).filter((n) => n > 0 && n <= MAX_NUMBER);
}

/** The numbers a card uses, a broken box's among them. */
function numbersOf(card: PictureCard): Set<number> {
  return new Set([...card.boxes.flatMap((b) => b.numbers), ...card.broken.flatMap(numbersIn)]);
}

/** A question by the boxes it asks together, whatever its number. */
function together(asked: readonly EditBox[]): string {
  return asked.map((b) => b.id).join(" ");
}

/** `boxes` with their questions numbered from one, in the same order, with no gaps. */
function closedUp(boxes: readonly EditBox[]): readonly EditBox[] {
  const before = boxes.map((b) => b.box);
  const after = closeGaps(before);
  return after === before ? boxes : boxes.map(({ id, box }, i) => ({ id, box: after[i] ?? box }));
}

/** Whether two are in one place, under one name. */
function sameThere(a: PictureBox, b: PictureBox): boolean {
  return a.left === b.left && a.top === b.top && a.width === b.width && a.height === b.height && a.name === b.name;
}

export class PictureEdit {
  boxes = $state.raw<readonly EditBox[]>([]);
  image = $state.raw<PictureCard["image"]>(null);
  broken = $state.raw<readonly string[]>([]);
  selected = $state<number | null>(null);
  #question = $state("");
  #past = $state.raw<readonly Moment[]>([]);
  /** As it was when a press began, until it ends. */
  #began: (Moment & { readonly next: number; readonly untouched: string | null }) | null = null;
  /** Those waiting for that press to end. */
  #waiting: (() => void)[] = [];
  /** Above every number a question of this card has had. */
  #next: number;
  /** The numbers known to have been used, for when there are none above them. */
  readonly #had: Set<number>;
  readonly #studied: Set<number>;
  /** The numbers it was opened with. */
  readonly #first: ReadonlySet<number>;
  readonly #fresh: boolean;
  readonly #onchange: () => void;
  #ids = 0;
  /** Boxes named as part of a question of several, by those it asked: no name of their own. */
  readonly #namedTogether = new Map<number, string>();
  /** What is to be covered, chosen while there was no box to say. */
  #coverNew = $state(true);
  /** The text it was opened from, while nothing has changed. */
  #untouched = $state.raw<string | null>(null);

  /** `studied`: numbers with progress behind them, though the card may not ask them now. */
  constructor(front: string, studied: readonly number[], { fresh = false, onchange = () => undefined }: Options = {}) {
    this.#studied = new Set(studied);
    this.#fresh = fresh;
    this.#onchange = onchange;
    const card = readPicture(front);
    this.#question = card.question;
    this.image = card.image;
    this.boxes = card.boxes.map((box) => this.#made(box));
    this.broken = card.broken;
    this.#first = numbersOf(card);
    this.#had = new Set([...studied, ...this.#first]);
    this.#next = Math.max(0, ...this.#had) + 1;
    this.#untouched = front;
  }

  readonly questions = $derived.by((): Question[] => {
    const numbers = [...new Set(this.boxes.flatMap((b) => b.box.numbers))].sort((a, b) => a - b);
    return numbers.map((number) => {
      const boxes = this.boxes.filter((b) => b.box.numbers.includes(number));
      return { number, name: namesOf(boxes.map((b) => b.box), number).join(", "), boxes };
    });
  });

  /** Boxes that ask nothing: labels, and plain covers. */
  readonly loose = $derived(this.boxes.filter((b) => b.box.numbers.length === 0));

  /** Whether every part stays covered while one is asked; `null` for a card where only some do. */
  readonly covers = $derived.by((): boolean | null => {
    const covering = this.boxes.filter((b) => b.box.form !== "text").map((b) => b.box.covers);
    if (covering.length === 0) return this.#coverNew;
    return covering.every((c) => c === covering[0]) ? (covering[0] ?? true) : null;
  });

  /** The card's front, as text. */
  readonly front = $derived(this.#untouched ?? writePicture({ question: this.#question, image: this.image, boxes: this.boxes.map((b) => b.box), broken: [...this.broken] }));

  /** The front with no boxes: what it reads as another type of card. */
  readonly plain = $derived(writePicture({ question: this.#question, image: this.image, boxes: [], broken: [] }));

  get question(): string {
    return this.#question;
  }

  /** The number the next question takes. */
  get next(): number {
    if (this.#tidies) {
      return (this.questions.at(-1)?.number ?? 0) + 1;
    }
    if (this.#next <= MAX_NUMBER) {
      return this.#next;
    }
    let free = 1;
    while (this.#had.has(free)) {
      free += 1;
    }
    return free;
  }

  /** A number for a new question, and no other's: `next`, once any gap is closed. */
  #take(): number {
    const number = this.#tidies ? this.#next : this.next;
    this.#had.add(number);
    this.#next = Math.max(this.#next, number + 1);
    return number;
  }

  /** Whether numbers may still change: a broken box's can't, so then none do. */
  get #tidies(): boolean {
    return this.#fresh && this.broken.length === 0;
  }

  get canUndo(): boolean {
    return this.#past.length > 0;
  }

  #made(box: PictureBox): EditBox {
    this.#ids += 1;
    return { id: this.#ids, box };
  }

  #change(boxes: readonly EditBox[]): void {
    this.boxes = this.#tidies ? closedUp(boxes) : boxes;
    this.#untouched = null;
    if (!boxes.some((b) => b.id === this.selected)) {
      this.selected = null;
    }
  }

  /** `id`'s box with `parts` set, to be written anew. */
  #with(id: number, parts: (box: PictureBox) => Partial<PictureBox>): readonly EditBox[] {
    return this.boxes.map((b) => (b.id === id ? { id, box: { ...b.box, ...parts(b.box), text: null } } : b));
  }

  /** Something that can be taken back is about to change. */
  begin(): void {
    this.#began ??= { boxes: this.boxes, image: this.image, coverNew: this.#coverNew, next: this.#next, untouched: this.#untouched };
  }

  /** It has: one Undo takes back all of it since `begin`. */
  settle(): void {
    const was = this.#began;
    this.#began = null;
    if (was && (was.boxes !== this.boxes || was.image !== this.image)) {
      this.#past = [...this.#past.slice(1 - MOST_UNDONE), { boxes: was.boxes, image: was.image, coverNew: was.coverNew }];
      this.#onchange();
    }
    this.#rest();
  }

  /** Once no press is changing the boxes. */
  rested(): Promise<void> {
    return this.#began === null ? Promise.resolve() : new Promise((resolve) => this.#waiting.push(resolve));
  }

  #rest(): void {
    for (const go of this.#waiting.splice(0)) {
      go();
    }
  }

  /** Put back what `begin` saw, as if the press never was. */
  abandon(): void {
    const was = this.#began;
    this.#began = null;
    if (was) {
      this.#change(was.boxes);
      this.image = was.image;
      this.#coverNew = was.coverNew;
      this.#next = was.next;
      this.#untouched = was.untouched;
    }
    this.#rest();
  }

  #once(change: () => void): void {
    const inside = this.#began !== null;
    this.begin();
    change();
    if (!inside) {
      this.settle();
    }
  }

  undo(): void {
    const was = this.#past.at(-1);
    if (!was) {
      return;
    }
    this.#past = this.#past.slice(0, -1);
    // A name isn't drawn: one typed since stays, but not one for boxes no longer asked together.
    const now = new Map(this.boxes.map((b) => [b.id, b.box.name]));
    const numbers = new Set(was.boxes.flatMap((b) => b.box.numbers));
    const still = new Set([...numbers].map((n) => together(was.boxes.filter((b) => b.box.numbers.includes(n)))));
    const boxes = was.boxes.map((b) => {
      const named = this.#namedTogether.get(b.id);
      const parted = named !== undefined && !still.has(named);
      const name = parted ? b.box.name : (now.get(b.id) ?? b.box.name);
      return name === b.box.name ? b : { id: b.id, box: { ...b.box, name, text: null } };
    });
    this.image = was.image;
    this.#coverNew = was.coverNew;
    this.#change(boxes);
    this.#onchange();
  }

  /** The studied questions Undo would leave with no box. */
  lostToUndo(): number[] {
    const was = this.#past.at(-1);
    const kept = new Set(was?.boxes.flatMap((b) => b.box.numbers));
    return was ? this.questions.map((q) => q.number).filter((n) => this.isStudied(n) && !kept.has(n)) : [];
  }

  /** The boxes and their picture, to be told from what is there later. */
  get now(): Drawn {
    return { boxes: this.boxes, image: this.image };
  }

  /** The boxes made since `then`: on another picture, every box of a question placed or named for it too. */
  since(then: Drawn): PictureBox[] {
    const had = new Map(then.boxes.map((b) => [b.id, b.box]));
    const isSame = this.image?.src === then.image?.src;
    const changed = this.boxes.filter(({ id, box }) => {
      const was = had.get(id);
      return !isSame && was !== undefined && !sameThere(was, box);
    });
    const asked = new Set(changed.flatMap((b) => b.box.numbers));
    return this.boxes.filter((b) => !had.has(b.id) || changed.includes(b) || b.box.numbers.some((n) => asked.has(n))).map((b) => b.box);
  }

  setQuestion(text: string): void {
    this.#question = text;
    this.#untouched = null;
    this.#onchange();
  }

  /** Back from another type of card: its front as it reads now, under the boxes it had. */
  retext(front: string): void {
    const { question, image } = readPicture(liftPicture(front));
    this.#question = question;
    this.image = image;
    this.#untouched = null;
  }

  /** The studied questions left with no box if those of `ids` went. */
  lostWith(ids: readonly number[]): number[] {
    const kept = new Set(this.boxes.filter((b) => !ids.includes(b.id)).flatMap((b) => b.box.numbers));
    return this.questions.map((q) => q.number).filter((n) => this.isStudied(n) && !kept.has(n));
  }

  isStudied(number: number): boolean {
    return this.#studied.has(number);
  }

  /** The number two questions keep once joined: the first's, unless only the other has progress behind it. */
  keptOf(first: number, other: number): number {
    return this.isStudied(other) && !this.isStudied(first) ? other : first;
  }

  /**
   * The card was changed elsewhere, to `theirs`, and this copy is kept over it.
   * A number that one used or studied isn't free any more, so a box made here
   * since it was last saved, as `opened`, takes another.
   */
  learn(theirs: string, studied: readonly number[], opened: { readonly kind: CardKind; readonly front: string }): void {
    for (const n of studied) {
      this.#studied.add(n);
    }
    // Saved as another type, the last copy says nothing of the numbers.
    const mine = opened.kind === "picture" ? numbersOf(readPicture(opened.front)) : this.#first;
    const used = numbersOf(readPicture(theirs));
    const taken = new Set([...used, ...studied]);
    for (const n of taken) {
      this.#had.add(n);
    }
    this.#next = Math.max(this.#next, ...[...taken].map((n) => n + 1));
    const moved = new Map<number, number>();
    // What Undo would bring back goes by the same numbers.
    const kept = [this.boxes, ...this.#past.map((was) => was.boxes)];
    const numbers = new Set(kept.flatMap((boxes) => boxes.flatMap((b) => b.box.numbers)));
    for (const number of [...numbers].sort((a, b) => a - b)) {
      // One saved without since is this card's still, unless theirs uses it.
      const isOurs = mine.has(number) || (this.#first.has(number) && !used.has(number));
      if (taken.has(number) && !isOurs) {
        moved.set(number, this.#take());
      }
    }
    if (moved.size > 0) {
      const renumbered = (boxes: readonly EditBox[]) =>
        boxes.map((b) => {
          if (!b.box.numbers.some((n) => moved.has(n))) return b;
          const numbers = b.box.numbers.map((n) => moved.get(n) ?? n).sort((x, y) => x - y);
          return { id: b.id, box: { ...b.box, numbers, text: null } };
        });
      this.#past = this.#past.map((was) => ({ ...was, boxes: renumbered(was.boxes) }));
      if (this.questions.some((q) => moved.has(q.number))) {
        this.#change(renumbered(this.boxes));
        this.#onchange();
      }
    }
  }

  /** Another picture, or its first: the boxes stay where they are. Undo brings back one it replaced. What the old one said of itself isn't true of it. */
  setImage(src: string): void {
    const change = () => {
      this.image = { alt: "", src, line: `![](${src})` };
      this.#untouched = null;
    };
    if (this.image) {
      this.#once(change);
    } else {
      change();
      this.#onchange();
    }
  }

  /** A new box, asking a question of its own; its id. */
  add(form: Extract<BoxForm, "rect" | "ellipse">, area: Area): number {
    const made = this.#made({ numbers: [this.#take()], form, ...area, turn: 0, points: [], covers: this.covers ?? true, name: "", text: null, rest: [] });
    this.selected = made.id;
    this.#once(() => this.#change([...this.boxes, made]));
    return made.id;
  }

  place(id: number, area: Area): void {
    this.#once(() => this.#change(this.#with(id, () => area)));
  }

  /** What question `number`'s part is called: said once, however many boxes it has. */
  name(number: number, name: string): void {
    const first = this.boxes.find((b) => b.box.numbers.includes(number));
    const asked = this.boxes.filter((b) => b.box.numbers.includes(number));
    for (const { id } of asked) {
      if (asked.length > 1) {
        this.#namedTogether.set(id, together(asked));
      } else {
        this.#namedTogether.delete(id);
      }
    }
    this.#rename(first?.id, name, (b) => b.box.numbers.includes(number));
  }

  /** The words of a box that asks nothing. */
  nameLoose(id: number, name: string): void {
    this.#rename(id, name, () => false);
  }

  #rename(id: number | undefined, name: string, cleared: (b: EditBox) => boolean): void {
    this.#change(
      this.boxes.map((b) => {
        const now = b.id === id ? name : cleared(b) ? "" : b.box.name;
        return now === b.box.name ? b : { id: b.id, box: { ...b.box, name: now, text: null } };
      }),
    );
    this.#onchange();
  }

  /** Ask question `number` no more: its boxes go, unless they are in another too. */
  remove(number: number): void {
    this.#once(() =>
      this.#change(
        this.boxes.flatMap((b) => {
          if (!b.box.numbers.includes(number)) return [b];
          const numbers = b.box.numbers.filter((n) => n !== number);
          return numbers.length === 0 ? [] : [{ id: b.id, box: { ...b.box, numbers, text: null } }];
        }),
      ),
    );
  }

  removeBox(id: number): void {
    this.#once(() => this.#change(this.boxes.filter((b) => b.id !== id)));
  }

  dropBroken(): void {
    this.broken = [];
    this.#change(this.boxes);
    this.#onchange();
  }

  /** Ask `other`'s boxes with `number`'s, as one question. */
  join(number: number, other: number): void {
    this.#once(() =>
      this.#change(
        this.boxes.map((b) => {
          if (!b.box.numbers.includes(other)) return b;
          const numbers = [...new Set(b.box.numbers.map((n) => (n === other ? number : n)))].sort((x, y) => x - y);
          return { id: b.id, box: { ...b.box, numbers, text: null } };
        }),
      ),
    );
  }

  /** Give each of question `number`'s boxes after the first a question of its own. */
  separate(number: number): void {
    let first = true;
    this.#once(() =>
      this.#change(
        this.boxes.map((b) => {
          if (!b.box.numbers.includes(number)) return b;
          if (first) {
            first = false;
            return b;
          }
          const taken = this.#take();
          const numbers = b.box.numbers.map((n) => (n === number ? taken : n)).sort((x, y) => x - y);
          return { id: b.id, box: { ...b.box, numbers, text: null } };
        }),
      ),
    );
  }

  /** While a part is asked, cover the others too, or only it. */
  coverAll(all: boolean): void {
    this.#once(() => {
      this.#coverNew = all;
      this.#change(this.boxes.map((b) => (b.box.form === "text" || b.box.covers === all ? b : { id: b.id, box: { ...b.box, covers: all, text: null } })));
    });
  }
}
