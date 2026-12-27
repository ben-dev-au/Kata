// SPDX-License-Identifier: AGPL-3.0-or-later
import { describe, expect, it } from "vitest";
import { readPicture } from "../card/picture";
import { PictureEdit } from "./picture-edit.svelte";

const box = (n: string, name = "", more = ":oi=1", left = 0.1) => `{{c${n}::image-occlusion:rect:left=${String(left)}:top=.2:width=.1:height=.1${name === "" ? "" : `:name=${name}`}${more}}}`;
const front = (...boxes: string[]) => `Which?\n\n![](media/a.png)\n\n${boxes.join("\n")}`;
/** The card as it was last saved. */
const saved = (text: string) => ({ kind: "picture" as const, front: text });
const area = { left: 0.5, top: 0.5, width: 0.2, height: 0.1 };
const asked = (edit: PictureEdit) => edit.questions.map((q) => [q.number, q.name, q.boxes.length]);

describe("numbers", () => {
  it("gives a new box a number no question had", () => {
    const edit = new PictureEdit(front(box("1"), box("4")), []);
    edit.add("rect", area);
    expect(asked(edit).map(([n]) => n)).toEqual([1, 4, 5]);
  });

  it("never gives a removed question's number to another box", () => {
    const edit = new PictureEdit(front(box("1"), box("2")), []);
    edit.remove(2);
    edit.add("rect", area);
    expect(asked(edit).map(([n]) => n)).toEqual([1, 3]);
  });

  it("nor one studied before this card was opened, nor a broken box's", () => {
    const edit = new PictureEdit(front(box("1"), "{{c9::image-occlusion:star:left=1}}"), [6]);
    edit.add("ellipse", area);
    expect(asked(edit).map(([n]) => n)).toEqual([1, 10]);
    expect(new PictureEdit(front(box("1")), [6]).next).toBe(7);
  });

  it("stays when a box is moved, resized, named or its picture changed", () => {
    const edit = new PictureEdit(front(box("3", "Nucleus")), []);
    const id = edit.boxes[0]?.id ?? -1;
    edit.place(id, area);
    edit.name(3, "Cell nucleus");
    edit.setImage("media/b.png");
    expect(readPicture(edit.front)).toMatchObject({ image: { src: "media/b.png" }, boxes: [{ numbers: [3], left: 0.5, width: 0.2, name: "Cell nucleus" }] });
  });

  it("gives every box of a new card's question its own", () => {
    const edit = new PictureEdit(front(box("1"), box("1"), box("1")), [], { fresh: true });
    edit.separate(1);
    expect(asked(edit).map(([n, , boxes]) => [n, boxes])).toEqual([[1, 1], [2, 1], [3, 1]]);
  });

  it("never writes one too high to be read", () => {
    const edit = new PictureEdit(front(box("3"), box("65535")), [1]);
    edit.add("rect", area);
    edit.add("rect", area);
    expect(asked(edit).map(([n]) => n)).toEqual([2, 3, 4, 65535]);
    edit.join(3, 2);
    edit.separate(3);
    expect(readPicture(edit.front).broken).toEqual([]);
    expect(asked(edit)).toHaveLength(4);
  });
});

describe("a card not added yet", () => {
  it("numbers its questions from one with no gaps, as nothing goes by them yet", () => {
    const edit = new PictureEdit(front(box("1", "A"), box("2", "B"), box("3", "C")), [], { fresh: true });
    edit.remove(2);
    expect(asked(edit)).toEqual([[1, "A", 1], [2, "C", 1]]);
    edit.add("rect", area);
    expect(asked(edit).map(([n]) => n)).toEqual([1, 2, 3]);
    edit.undo();
    edit.undo();
    expect(asked(edit).map(([, name]) => name)).toEqual(["A", "B", "C"]);
  });

  it("keeps a new box apart when the card it began from had a gap", () => {
    const edit = new PictureEdit(front(box("2")), [], { fresh: true });
    edit.add("rect", area);
    expect(asked(edit).map(([n, , boxes]) => [n, boxes])).toEqual([[1, 1], [2, 1]]);
  });
});

describe("telling of a change", () => {
  it("tells once for a whole drag, at its end, and for each letter typed", () => {
    let told = 0;
    const edit = new PictureEdit(front(box("1")), [], { onchange: () => (told += 1) });
    const id = edit.boxes[0]?.id ?? -1;
    edit.begin();
    edit.place(id, { ...area, left: 0.6 });
    edit.place(id, { ...area, left: 0.7 });
    expect(told).toBe(0);
    edit.settle();
    expect(told).toBe(1);
    edit.name(1, "N");
    edit.name(1, "Nu");
    expect(told).toBe(3);
    edit.undo();
    expect(told).toBe(4);
    edit.begin();
    edit.settle();
    expect(told).toBe(4);
  });

  it("puts a press given up back as it was, its number too", () => {
    const edit = new PictureEdit(front(box("1")), []);
    const before = edit.front;
    edit.begin();
    edit.add("rect", area);
    edit.abandon();
    expect(edit.front).toBe(before);
    expect(edit.next).toBe(2);
  });
});

describe("another type and back", () => {
  it("keeps the boxes, and takes the question as it reads now", () => {
    const edit = new PictureEdit(front(box("1", "A"), "{{c2::image-occlusion:star}}"), []);
    expect(edit.plain).toBe("Which?\n\n![](media/a.png)");
    edit.retext("Which one?\n\n![](media/b.png)");
    expect(edit.question).toBe("Which one?");
    expect(readPicture(edit.front)).toMatchObject({ image: { src: "media/b.png" }, boxes: [{ name: "A" }], broken: ["{{c2::image-occlusion:star}}"] });
  });
});

describe("what a removal loses", () => {
  const edit = () => new PictureEdit(front(box("1"), box("1"), box("2"), box("3,4")), [2, 3]);
  it("is each studied question with no box left", () => {
    expect(edit().lostWith([edit().boxes[0]?.id ?? -1])).toEqual([]);
    const now = edit();
    const at = (i: number) => now.boxes[i]?.id ?? -1;
    expect(now.lostWith([at(0), at(1)])).toEqual([]);
    expect(now.lostWith([at(2)])).toEqual([2]);
    expect(now.lostWith([at(3)])).toEqual([3]);
  });
});

describe("the text", () => {
  it("is left alone until something changes", () => {
    const text = front(box("1", "A", ":fill=#fff"), box("2"));
    expect(new PictureEdit(text, []).front).toBe(text);
  });

  it("keeps a broken box until it is taken out", () => {
    const edit = new PictureEdit(front(box("1"), "{{c2::image-occlusion:star}}"), []);
    edit.add("rect", area);
    expect(edit.front).toContain("{{c2::image-occlusion:star}}");
    edit.dropBroken();
    expect(edit.front).not.toContain("star");
  });

  it("has the question as typed", () => {
    const edit = new PictureEdit("", []);
    edit.setQuestion("What is\n\nthis?");
    edit.setImage("media/a.png");
    expect(edit.front).toBe("What is\n\nthis?\n\n![](media/a.png)");
  });
});

describe("joining", () => {
  it("makes two questions one, under the first chosen", () => {
    const edit = new PictureEdit(front(box("1", "A"), box("2", "B"), box("3", "C")), []);
    edit.join(3, 1);
    expect(asked(edit)).toEqual([[2, "B", 1], [3, "A, C", 2]]);
  });

  it("keeps the number studied, whichever was chosen first", () => {
    const edit = new PictureEdit(front(box("1", "A"), box("2", "B")), [2]);
    expect(edit.keptOf(1, 2)).toBe(2);
    expect(edit.keptOf(2, 1)).toBe(2);
    expect(new PictureEdit(front(box("1"), box("2")), [1, 2]).keptOf(2, 1)).toBe(2);
  });

  it("is undone by separating, each other box with a number of its own", () => {
    const edit = new PictureEdit(front(box("1", "A"), box("1", "B"), box("1", "C")), []);
    edit.separate(1);
    expect(asked(edit)).toEqual([[1, "A", 1], [2, "B", 1], [3, "C", 1]]);
  });

  it("names all its boxes at once", () => {
    const edit = new PictureEdit(front(box("1", "A"), box("1", "B")), []);
    edit.name(1, "Mitochondria");
    expect(asked(edit)).toEqual([[1, "Mitochondria", 2]]);
    expect(readPicture(edit.front).boxes.map((b) => b.name)).toEqual(["Mitochondria", ""]);
  });

  it("removes a question from a box asked in two without removing the box", () => {
    const edit = new PictureEdit(front(box("1,2", "A"), box("2", "B")), []);
    edit.remove(2);
    expect(asked(edit)).toEqual([[1, "A", 1]]);
  });
});

describe("covering", () => {
  it("covers every part to begin with, and for every box once changed", () => {
    const edit = new PictureEdit(front(), []);
    edit.add("rect", area);
    expect(edit.covers).toBe(true);
    edit.coverAll(false);
    edit.add("rect", area);
    expect(readPicture(edit.front).boxes.map((b) => b.covers)).toEqual([false, false]);
  });

  it("follows the card, and a mixed one is neither", () => {
    const one = new PictureEdit(front(box("1", "", "")), []);
    expect(one.covers).toBe(false);
    one.add("rect", area);
    expect(one.covers).toBe(false);
    expect(new PictureEdit(front(box("1", "", ""), box("2")), []).covers).toBeNull();
  });
});

describe("undo", () => {
  it("takes back one thing at a time", () => {
    const edit = new PictureEdit(front(box("1", "A")), []);
    const before = edit.front;
    const id = edit.boxes[0]?.id ?? -1;
    edit.begin();
    edit.place(id, { ...area, left: 0.6 });
    edit.place(id, { ...area, left: 0.7 });
    edit.settle();
    edit.add("rect", area);
    edit.undo();
    expect(edit.boxes).toHaveLength(1);
    edit.undo();
    expect(edit.front).toBe(before);
    expect(edit.canUndo).toBe(false);
  });

  it("keeps a name typed since, and brings a removed question back under its number", () => {
    const edit = new PictureEdit(front(box("1"), box("2", "B")), []);
    edit.remove(2);
    edit.name(1, "Typed since");
    edit.undo();
    expect(asked(edit)).toEqual([[1, "Typed since", 1], [2, "B", 1]]);
  });

  it("takes back a change of picture, but not the first one chosen", () => {
    const edit = new PictureEdit("", []);
    edit.setImage("media/a.png");
    expect(edit.canUndo).toBe(false);
    edit.setImage("media/b.png");
    edit.undo();
    expect(edit.image?.src).toBe("media/a.png");
  });

  it("gives joined boxes back the names they had, whatever was typed over them", () => {
    const edit = new PictureEdit(front(box("1", "Nucleus"), box("2", "Vacuole"), box("3", "Wall")), []);
    edit.join(1, 2);
    edit.name(1, "Organelles");
    edit.name(3, "Cell wall");
    edit.undo();
    expect(asked(edit).map(([, name]) => name)).toEqual(["Nucleus", "Vacuole", "Cell wall"]);
  });

  it("keeps a joined question's new name when something else is taken back", () => {
    const edit = new PictureEdit(front(box("1", "A"), box("1", "B"), box("2")), []);
    edit.remove(2);
    edit.name(1, "Organelles");
    edit.undo();
    expect(asked(edit)).toEqual([[1, "Organelles", 2], [2, "", 1]]);
  });

  it("keeps it too when one of its boxes was in the question brought back", () => {
    const edit = new PictureEdit(front(box("1,2", "A"), box("1"), box("2")), []);
    edit.remove(2);
    edit.name(1, "Organelles");
    edit.undo();
    expect(edit.boxes.map((b) => [b.box.numbers, b.box.name])).toEqual([[[1, 2], "Organelles"], [[1], ""], [[2], ""]]);
  });

  it("brings back a replaced picture with its words, which the new one doesn't take", () => {
    const edit = new PictureEdit(front(box("1")).replace("![]", "![A plant cell]"), []);
    edit.setImage("media/b.png");
    expect(edit.image).toMatchObject({ alt: "", line: "![](media/b.png)" });
    edit.undo();
    expect(edit.image?.alt).toBe("A plant cell");
  });

  it("has nothing to take back after a press that changed nothing", () => {
    const edit = new PictureEdit(front(box("1")), []);
    edit.begin();
    edit.settle();
    expect(edit.canUndo).toBe(false);
  });

  it("takes back what is covered, chosen while there was no box to say", () => {
    const edit = new PictureEdit(front(), []);
    edit.coverAll(false);
    expect(edit.covers).toBe(false);
    edit.undo();
    expect(edit.covers).toBe(true);
    edit.add("rect", area);
    expect(edit.boxes[0]?.box.covers).toBe(true);
  });

  it("says which studied questions it would take out", () => {
    const opened = front(box("1"));
    const edit = new PictureEdit(opened, [1]);
    edit.add("rect", area);
    expect(edit.lostToUndo()).toEqual([]);
    // Saved with it, and it was studied on another device since.
    edit.learn(edit.front, [1, 2], saved(edit.front));
    expect(edit.lostToUndo()).toEqual([2]);
    edit.undo();
    expect(edit.lostToUndo()).toEqual([]);
  });
});

describe("the card changed elsewhere, and mine kept", () => {
  it("gives a new box no number the other copy used or studied", () => {
    const opened = front(box("1"), box("2"));
    const edit = new PictureEdit(opened, []);
    edit.learn(front(box("1"), box("2"), box("3")), [5], saved(opened));
    expect(edit.next).toBe(6);
    expect(edit.isStudied(5)).toBe(true);
  });

  it("gives a box made here a number of its own when the other copy took its one", () => {
    const opened = front(box("1"), box("2"));
    const edit = new PictureEdit(opened, []);
    edit.add("rect", area);
    edit.learn(front(box("1"), box("2"), box("3")), [3], saved(opened));
    expect(asked(edit).map(([n]) => n)).toEqual([1, 2, 4]);
  });

  it("keeps the numbers the card was opened with, whatever it was saved as since", () => {
    const edit = new PictureEdit(front(box("1"), box("2")), [1]);
    // Saved as a basic card meanwhile, then made a picture again there and here.
    edit.learn(front(box("1"), box("2")), [1], { kind: "basic", front: "Which?" });
    expect(asked(edit).map(([n]) => n)).toEqual([1, 2]);
  });

  it("never brings back a box saved without under the number another took since", () => {
    const edit = new PictureEdit(front(box("1"), box("2"), box("3")), []);
    edit.remove(3);
    edit.learn(front(box("1"), box("2"), box("3")), [3], saved(front(box("1"), box("2"))));
    edit.undo();
    expect(asked(edit).map(([n]) => n)).toEqual([1, 2, 4]);
  });

  it("nor the last box, saved without", () => {
    const edit = new PictureEdit(front(box("1")), []);
    edit.remove(1);
    edit.learn(front(box("1", "Another")), [1], saved(front()));
    edit.undo();
    expect(asked(edit).map(([n]) => n)).toEqual([2]);
  });

  it("brings back a studied box under its own number while no other uses it", () => {
    const edit = new PictureEdit(front(box("1"), box("2"), box("3")), [1, 2, 3]);
    edit.remove(3);
    const now = front(box("1"), box("2"));
    edit.learn(now, [1, 2, 3], saved(now));
    edit.undo();
    expect(asked(edit).map(([n]) => n)).toEqual([1, 2, 3]);
  });

  it("never brings a box back under a number the other copy took, and still undoes the rest", () => {
    const opened = front(box("1"), box("2"));
    const edit = new PictureEdit(opened, []);
    const id = edit.add("rect", area);
    edit.place(id, { ...area, left: 0.7 });
    edit.remove(3);
    edit.learn(front(box("1"), box("2"), box("3")), [3], saved(opened));
    edit.undo();
    expect(asked(edit).map(([n]) => n)).toEqual([1, 2, 4]);
    expect(edit.next).toBe(5);
    edit.undo();
    expect(edit.boxes[2]?.box).toMatchObject({ numbers: [4], left: 0.5 });
    edit.undo();
    expect(asked(edit).map(([n]) => n)).toEqual([1, 2]);
  });
});

it("lists a label apart from the questions", () => {
  const edit = new PictureEdit(front(box("1"), "{{c0::image-occlusion:text:left=.1:top=.1:text=Heart}}"), []);
  expect(asked(edit)).toEqual([[1, "", 1]]);
  expect(edit.loose.map((b) => b.box.name)).toEqual(["Heart"]);
});

describe("since a card was sent to be added", () => {
  const lefts = (boxes: readonly { left: number }[]) => boxes.map((b) => b.left);
  const sent = (...boxes: string[]) => {
    const edit = new PictureEdit(front(...boxes), [], { fresh: true });
    return { edit, then: edit.now };
  };

  it("a box drawn is new, though it takes a number the card had", () => {
    const { edit, then } = sent(box("1"), box("2", "", ":oi=1", 0.3));
    expect(edit.since(then)).toEqual([]);
    edit.remove(1);
    edit.add("rect", area);
    expect(asked(edit).map(([n]) => n)).toEqual([1, 2]);
    expect(lefts(edit.since(then))).toEqual([0.5]);
  });

  it("one of the card's isn't, moved, named or asked on its own", () => {
    const { edit, then } = sent(box("1"), box("1", "", ":oi=1", 0.3));
    edit.separate(1);
    edit.place(edit.boxes[0]?.id ?? -1, area);
    edit.name(2, "Wall");
    expect(edit.since(then)).toEqual([]);
  });

  it("a question changed for another picture is that picture's, with every box it asks", () => {
    const { edit, then } = sent(box("1"), box("1", "", ":oi=1", 0.3), box("2", "", ":oi=1", 0.4));
    edit.setImage("media/b.png");
    edit.name(1, "Wall");
    expect(lefts(edit.since(then))).toEqual([0.1, 0.3]);
  });

  it("one moved or named on another picture is that picture's", () => {
    const { edit, then } = sent(box("1"), box("2", "", ":oi=1", 0.3), box("3", "", ":oi=1", 0.4));
    edit.setImage("media/b.png");
    edit.remove(1);
    edit.name(2, "Wall");
    expect(lefts(edit.since(then))).toEqual([0.4]);
  });
});

it("is at rest once a press has ended, either way", async () => {
  const edit = new PictureEdit(front(box("1")), []);
  await edit.rested();
  for (const end of [() => edit.settle(), () => edit.abandon()]) {
    let isAtRest = false;
    edit.begin();
    edit.add("rect", area);
    const rested = edit.rested().then(() => (isAtRest = true));
    await Promise.resolve();
    expect(isAtRest).toBe(false);
    end();
    await rested;
  }
});

it("counts every number a box that can't be read was written with", () => {
  const edit = new PictureEdit(front(box("65535"), "{{c1,2::image-occlusion:star:left=1}}"), []);
  edit.add("rect", area);
  expect(asked(edit).map(([n]) => n)).toEqual([3, 65535]);
});
