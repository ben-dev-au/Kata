// SPDX-License-Identifier: AGPL-3.0-or-later
import { describe, expect, it } from "vitest";
import cases from "../core/picture-cases.json";
import { boxText, boxValue, liftPicture, namesOf, percent, pictureNumbers, readPicture, writePicture, type PictureBox } from "./picture";

/** A box as the shared cases write it. */
function shown(box: PictureBox) {
  const { numbers, form, left, top, width, height, turn, covers, name, points } = box;
  return { numbers, form, at: [left, top, width, height].map(percent), turn, covers, name, ...(form === "polygon" ? { points } : {}) };
}

const AT = "left=0:top=0:width=.1:height=.1";

describe("reading a picture card", () => {
  it.each(cases)("$why", ({ front, question, image, boxes, broken }) => {
    const card = readPicture(front);
    expect(card.question).toBe(question);
    expect(card.image && { alt: card.image.alt, src: card.image.src }).toEqual(image);
    expect(card.boxes.map(shown)).toEqual(boxes);
    expect(card.broken).toHaveLength(broken);
  });

  it("reads huge and hostile fronts quickly", () => {
    const start = performance.now();
    for (const piece of ["{{c1::image-occlusion:", "{{c1::image-occlusion:rect:left=0", "{{c1,1,1", "\\", "![](", "}}{{c1::", ":=", `{{c1::image-occlusion:rect:${AT}}}`]) {
      readPicture(piece.repeat(Math.floor((256 * 1024) / piece.length)));
    }
    readPicture(`{{c1::image-occlusion:rect:${"a\\:b:".repeat(50_000)}}}`);
    expect(performance.now() - start).toBeLessThan(1_500);
  });
});

describe("writing one back", () => {
  it.each(cases)("changes nothing not touched: $why", ({ front }) => {
    const once = writePicture(readPicture(front));
    expect(readPicture(once)).toEqual(readPicture(front));
    expect(writePicture(readPicture(once))).toBe(once);
  });

  it("keeps a changed box's number, corners, turn and what Kata doesn't know", () => {
    const front = `![](media/a.png)\n{{c4::image-occlusion:polygon:left=.1:top=.7:points=0,0 .2,0 .1,.1:angle=1250:fill=#ff0000:oi=1}}`;
    const card = readPicture(front);
    const box = card.boxes[0];
    if (!box) {
      throw new Error("no box");
    }
    const moved = boxText({ ...box, left: 0.5, name: "a: {b}", text: null });
    expect(moved).toBe("{{c4::image-occlusion:polygon:left=.5:top=.7:points=.5,.7 .7,.7 .6,.8:angle=1250:fill=#ff0000:name=a\\: \\{b\\}:oi=1}}");
    expect(readPicture(moved).boxes.map(shown)[0]).toEqual({ ...shown(box), at: [50, 70, 20, 10], name: "a: {b}" });
  });

  it("writes numbers as Anki does", () => {
    const box: PictureBox = { numbers: [1], form: "ellipse", left: 0, top: 1 / 3, width: 0.2, height: 1, turn: 0, points: [], covers: false, name: "", text: null, rest: [] };
    expect(boxText(box)).toBe("{{c1::image-occlusion:ellipse:left=0:top=.3333:rx=.1:ry=.5}}");
    expect(boxText({ ...box, form: "text", numbers: [], name: "Hi", height: 0.04 })).toBe("{{c0::image-occlusion:text:left=0:top=.3333:fs=.04:text=Hi}}");
  });

  it("keeps the card's own picture when its question holds one on a line of its own", () => {
    const card = readPicture("![a](media/a.png)");
    const front = writePicture({ ...card, question: "Compare\n![b](media/b.png)" });
    expect(readPicture(front)).toMatchObject({ image: { src: "media/a.png" }, question: "Compare\n![b](media/b.png)" });
  });

  it("keeps any name", () => {
    for (const name of ["a:b", "{{c1::x}}", "}}", "\\", "a\\:b", "é 日本 🙂", "="]) {
      const front = `{{c1::image-occlusion:rect:${AT}:name=${boxValue(name)}}}`;
      expect(readPicture(front).boxes[0]?.name).toBe(name);
    }
    expect(boxValue(" two\nlines ")).toBe("two lines");
  });
});

it("asks each number once, and says each name once", () => {
  const front = `{{c2,5::image-occlusion:rect:${AT}:name=A}}{{c1::image-occlusion:rect:${AT}}}{{c2::image-occlusion:rect:${AT}:name=A}}{{c2::image-occlusion:rect:${AT}:name=B}}`;
  expect(pictureNumbers(front)).toEqual([1, 2, 5]);
  expect(namesOf(readPicture(front).boxes, 2)).toEqual(["A", "B"]);
});

it("gives a card's first picture a line of its own when it becomes a picture card", () => {
  expect(liftPicture("What is ![x](media/a.png) this?")).toBe("What is  this?\n\n![x](media/a.png)");
  expect(liftPicture("Where?\n![](media/a.png)")).toBe("Where?\n![](media/a.png)");
  expect(liftPicture("No picture")).toBe("No picture");
});

it.each([
  "{{c1::image-occlusion:ellipse:left=.1:top=.1:rx=.00002:ry=.00003}}",
  "{{c1::image-occlusion:rect:left=.1:top=.1:width=.00001:height=2.9}}",
  "{{c1::image-occlusion:polygon:left=.1:top=.1:points=.1,.1 .10001,.1 .1,.10001}}",
  "{{c0::image-occlusion:text:left=.1:top=.1:fs=2:scale=3:text=Big}}",
])("a box read is still read once its name is changed: %s", (text) => {
  const { boxes } = readPicture(text);
  const again = readPicture(boxes.map((b) => boxText({ ...b, name: "New", text: null })).join("\n"));
  expect(again.broken).toEqual([]);
  expect(again.boxes[0]?.name).toBe("New");
  expect(again.boxes[0]?.height).toBeCloseTo(boxes[0]?.height ?? 0, 3);
});

it("a corner far from the picture's own is still read once its box is changed", () => {
  for (const text of ["left=0:top=0:points=-3,0 3,0 0,1", "left=2:top=-1:points=0,0 2.5,0 0,3", "left=-1:top=2:points=-3,-3 3,3 0,1"]) {
    const [box] = readPicture(`{{c1::image-occlusion:polygon:${text}}}`).boxes;
    if (!box) throw new Error("no box");
    const again = readPicture(boxText({ ...box, name: "New", text: null }));
    expect(again.broken).toEqual([]);
    expect(again.boxes.map(shown)).toEqual([{ ...shown(box), name: "New" }]);
  }
});

it("finds a card's first picture in one pass", () => {
  expect(liftPicture("![a ![b](media/a.png) c")).toBe("c\n\n![a ![b](media/a.png)");
  expect(liftPicture("![a](not one) ![b](media/a.png)")).toBe("![a](not one)\n\n![b](media/a.png)");
  const escaped = "![a\\](x) ![b\\]c](media/a.png)";
  expect(liftPicture(`What? ${escaped}`)).toBe(`What?\n\n${escaped}`);
  // Words over two lines are put on one, as the picture's own line is; a backslash that ends a line ends them.
  expect(liftPicture("Q ![a\nb](media/a.png)")).toBe("Q\n\n![a b](media/a.png)");
  expect(liftPicture("![todo\\\nSee ![A cell](media/a.png)")).toBe("![todo\\\nSee\n\n![A cell](media/a.png)");
  const start = performance.now();
  for (const piece of ["![", "![]", "![](", "![](a", "![\\]", "[](a)", "![]("]) {
    liftPicture(piece.repeat(Math.floor((64 * 1024) / piece.length)));
  }
  liftPicture(`Q ![x${" ".repeat(64 * 1024)}y](media/a.png)`);
  expect(performance.now() - start).toBeLessThan(500);
});
