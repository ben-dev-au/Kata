// SPDX-License-Identifier: AGPL-3.0-or-later
// The Import screens' words: counts, the Import button, and why something
// is left out, each said once here.
import type { AgainChoice, CardKind, CardRow, ColumnRole, FieldSide, ImportPlan, NotKept, SkipWhy, TextAs } from "../core/api";

export const n = (count: number): string => count.toLocaleString("en-AU");

/** "1 card", "1,200 cards". */
export function plural(count: number, one: string, many = `${one}s`): string {
  return `${n(count)} ${count === 1 ? one : many}`;
}

/** The kinds of file Kata reads, in words. */
export const FORMATS = "Anki, Mochi, Quizlet, CSV, Excel or Markdown notes";

/** What the file picker offers. */
export const ACCEPT = ".apkg,.colpkg,.mochi,.csv,.tsv,.txt,.xlsx,.md";

/** The cards each way in adds, updates and reads again, as the plan counts them: one edited here only where it is written over. */
export function againCounts(plan: ImportPlan, choice: AgainChoice): { add: number; update: number; read: number } {
  const again = plan.again;
  if (again === null) return { add: plan.cards, update: 0, read: 0 };
  const updates: Readonly<Record<AgainChoice, number>> = { update: again.toUpdate, replace: again.toReplace, readAgain: 0, addNewOnly: again.toAddTo };
  return { add: again.added, update: updates[choice], read: choice === "readAgain" ? again.toRead : 0 };
}

/** The Import button's words; `null` when there is nothing to import. */
export function importLabel(plan: ImportPlan): string | null {
  if (plan.again === null) {
    return plan.cards > 0 ? `Import ${plural(plan.cards, "card")}` : null;
  }
  const { add, update, read } = againCounts(plan, plan.chosen);
  if (add > 0 && read > 0) return `Add ${n(add)}, read ${n(read)} again`;
  if (read > 0) return `Read ${plural(read, "card")} again`;
  if (add > 0 && update > 0) return `Add ${n(add)}, update ${n(update)}`;
  if (add > 0) return `Add ${plural(add, "card")}`;
  if (update > 0) return `Update ${plural(update, "card")}`;
  // Cards already here that bring only the reviews done in the file since.
  if (plan.again.newAnswers > 0) return `Bring in ${plural(plan.again.newAnswers, "review")}`;
  return null;
}

/** What becomes of the cards edited here, by the way in; empty when there are none, or none are touched. */
export function editedWords(plan: ImportPlan): string {
  const edited = plan.again?.editedInKata ?? 0;
  if (edited === 0 || plan.chosen === "addNewOnly") return "";
  const cards = `${plural(edited, "card")} you've edited here`;
  if (plan.chosen === "replace") return `${cards} ${edited === 1 ? "takes" : "take"} ${plan.source}'s version.`;
  return `${cards} ${edited === 1 ? "keeps" : "keep"} your edit.`;
}

/** Each way in again (decision 85): its name, and what it does. */
export const AGAIN_WAYS: readonly { choice: AgainChoice; label: string; says: (plan: ImportPlan) => string }[] = [
  {
    choice: "update",
    label: "Update them",
    says: (plan) => `Changed cards take ${plan.source}'s version. A card you've edited here keeps your edit.`,
  },
  {
    choice: "replace",
    label: "Replace them",
    says: (plan) => `Changed cards take ${plan.source}'s version, edits made here included.`,
  },
  {
    choice: "readAgain",
    label: "Read every card again",
    says: () => "Mends cards an older Kata read badly. A card you've edited here keeps your edit, and your progress stays.",
  },
  {
    choice: "addNewOnly",
    label: "Add new only",
    says: (plan) =>
      (plan.again?.toAddTo ?? 0) > 0
        ? "Only new cards come in, and new parts of a picture join its card. Everything else already here stays as it is."
        : "Only new cards come in. Cards already here stay as they are.",
  },
];

/** Why cards of a file don't come in, beside how many of them. */
export const SKIP_WORDS: Readonly<Record<SkipWhy, string>> = {
  imageOcclusion: "Picture or its hidden parts missing",
  tooLarge: "Too large, even cut short",
  noCards: "Makes no card",
  badId: "No id to know it by",
  emptyFront: "No front",
  emptyBack: "No back",
  noCloze: "Nothing hidden",
  repeat: "Same as one above",
  alreadyHere: "Already here",
  deletedHere: "Deleted here",
  pictures: "Left as it was: its pictures are missing",
};

/** Why a file a card uses doesn't come in, before its name. */
export const FILE_WORDS: Readonly<Record<NotKept["why"], string>> = {
  sound: "Sound",
  notAnImage: "Not an image Kata can show",
  tooLarge: "Larger than 20 MB",
  missing: "Missing picture",
};

/** The kinds a card can come in as: a file has no wrong options to choose among. */
export const IMPORT_KINDS: readonly CardKind[] = ["basic", "reversed", "typed", "cloze"];

export const TEXT_WORDS: Readonly<Record<TextAs, string>> = { markdown: "Markdown", plain: "Plain text" };

export const SIDE_WORDS: Readonly<Record<FieldSide, string>> = {
  front: "Front",
  back: "Back",
  extra: "Extra",
  picture: "The picture",
  tags: "Tags",
  out: "Leave out",
};

/** What a card to check lacks, over those that lack it. */
const CHECK_TITLES: Readonly<Partial<Record<SkipWhy, string>>> = {
  emptyFront: "No front",
  emptyBack: "No back",
  noCloze: "Nothing hidden",
  imageOcclusion: "Hidden parts missing",
};

export const checkTitle = (why: SkipWhy): string => CHECK_TITLES[why] ?? SHORT_SKIP[why];

/** How many cards of a deck are still to settle, beside its name. */
export const toCheckWords = (count: number): string => `${n(count)} to check`;

/** Where a field goes, under its name. */
export const WHERE_WORDS: Readonly<Record<FieldSide, string>> = { front: "Front", back: "Back", extra: "Extra", picture: "Picture", tags: "Tags", out: "Left out" };

/** What became of cards settled together: `given` the `side` they lacked, or let in as they are, `kept` of them now come in. */
export function keptWords(given: number, kept: number, side: "front" | "back" | null): string {
  if (side === null || kept >= given) return `${plural(given, "card")} kept`;
  // The others wait for their other side, or stay out for want of it.
  return kept <= 0 ? `${plural(given, "card")} given a ${side}` : `${plural(kept, "card")} kept, ${n(given - kept)} given a ${side}`;
}

/** The cards of the file the Import button doesn't count: those staying out, and those here already, which may bring only reviews. */
export function staying(plan: ImportPlan): { out: number; here: number } {
  const all = plan.rows[0];
  if (all === undefined) return { out: 0, here: 0 };
  const { add, update, read } = againCounts(plan, plan.chosen);
  return { out: all.total - plan.cards - all.stays, here: Math.max(0, all.stays + plan.cards - add - update - read) };
}

/** Why a card can't come in, short enough for its row. */
const SHORT_SKIP: Readonly<Record<SkipWhy, string>> = {
  imageOcclusion: "Its shapes can't be read",
  tooLarge: "Too large",
  noCards: "Makes no card",
  badId: "No id to know it by",
  emptyFront: "Nothing on the front",
  emptyBack: "Nothing on the back",
  noCloze: "No cloze in it",
  repeat: "Same as one above",
  alreadyHere: "Already here",
  deletedHere: "Deleted here",
  pictures: "Left as it is",
};

/** How a card stands to the library, for its row: empty for a new card in a first import. */
export function stateWords(card: Pick<CardRow, "state" | "why">, plan: Pick<ImportPlan, "again" | "source">): string {
  switch (card.state) {
    case "new":
      return plan.again === null ? "" : "New";
    case "changed":
      return `Changed in ${plan.source}`;
    case "same":
      return "Already here";
    case "deleted":
      return "Deleted here";
    case "skipped":
      return card.why === null ? "Can't come in" : SHORT_SKIP[card.why];
  }
}

export const ROLE_WORDS: Readonly<Record<ColumnRole, string>> = {
  front: "Front",
  back: "Back",
  extra: "Extra",
  tags: "Tags",
  skip: "Leave out",
};

/** A size in words: "48 KB", "1.2 GB". */
export function size(bytes: number): string {
  if (bytes < 1_000_000) return `${n(Math.max(1, Math.round(bytes / 1_000)))} KB`;
  if (bytes < 1_000_000_000) return `${(bytes / 1_000_000).toLocaleString("en-AU", { maximumFractionDigits: 1 })} MB`;
  return `${(bytes / 1_000_000_000).toLocaleString("en-AU", { maximumFractionDigits: 1 })} GB`;
}

const AND = new Intl.ListFormat("en-AU", { type: "conjunction" });

/** What importing puts back from Archived, top first; empty when nothing is archived. */
export function restoresWords(names: readonly string[]): string {
  return names.length === 0 ? "" : `Importing restores ${AND.format(names)} from Archived.`;
}

/** What to do after stopping part way: the same way in finishes it. */
export function finishWords(chosen: AgainChoice): string {
  const way = AGAIN_WAYS.find((w) => w.choice === chosen);
  const how = way === undefined || chosen === "update" ? "" : ` and choose ${way.label}`;
  return `To bring in the rest, import the same file again${how}.`;
}
