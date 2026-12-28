// SPDX-License-Identifier: AGPL-3.0-or-later
// A picture card's front: its question, its picture, and the boxes over the
// parts it asks. The core's rule (`crates/kata-render/src/picture.rs`): both
// read `core/picture-cases.json`, so they agree. Written back, a box not
// touched keeps its own text, and one that is keeps what Kata doesn't know.

export type BoxForm = "rect" | "ellipse" | "polygon" | "text";

export interface PictureBox {
  /** The questions it is asked in; none for a label or a plain cover. */
  readonly numbers: readonly number[];
  readonly form: BoxForm;
  /** Left, top, width and height as parts of the picture's own; a label's width is 0 and its height its letters'. */
  readonly left: number;
  readonly top: number;
  readonly width: number;
  readonly height: number;
  /** Degrees turned clockwise about its top left corner. */
  readonly turn: number;
  /** A polygon's corners, across then down, as percentages of its own size. */
  readonly points: readonly number[];
  /** Whether it stays covered while another box is asked. */
  readonly covers: boolean;
  /** The part's name, or a label's words. */
  readonly name: string;
  /** As written; `null` once changed. */
  readonly text: string | null;
  /** Properties Kata doesn't read, as written, to go back in. */
  readonly rest: readonly string[];
}

export interface PictureCard {
  question: string;
  image: { alt: string; src: string; line: string } | null;
  boxes: PictureBox[];
  /** The text of each box that can't be read: it asks nothing. */
  broken: string[];
}

const OPENER = /\{\{c([\d,]*)::image-occlusion:/g;
const IMAGE = /^!\[((?:\\.|[^\]\\])*)\]\(([^\s()]+)\)$/;
const NUMBER = /^-?(?:\d+\.?\d*|\.\d+)$/;
const KNOWN = new Set(["left", "top", "width", "height", "rx", "ry", "points", "angle", "fs", "scale", "text", "name", "oi"]);
/** The highest number a question may have. */
export const MAX_NUMBER = 65_535;
const MAX_NUMBERS = 100;
const LABEL_HEIGHT = 0.05;
/** The largest width, height or radius, in the picture's own. */
const MAX_SIZE = 3;
/** The furthest a polygon's corner is written from the picture's, either way. */
const MAX_CORNER = 3;

/** A part of one as a percentage, to three places, as the core rounds it. */
export function percent(part: number): number {
  return Math.round(part * 100_000) / 1_000 + 0;
}

/** `value` as meant: only a mark `boxValue` writes after a backslash loses it. */
function unescaped(value: string): string {
  return value.replace(/\\([:\\{}])/g, "$1");
}

/** `text` as a value in a box: on one line, its marks written after a backslash. */
export function boxValue(text: string): string {
  return (
    text
      .trim()
      // eslint-disable-next-line no-control-regex
      .replace(/[\0-\x1f\x7f-\x9f\u2028\u2029]/g, " ")
      .replace(/[:\\{}]/g, "\\$&")
  );
}

function numberOf(value: string | undefined): number | null {
  return value !== undefined && value.length <= 32 && NUMBER.test(value) ? Number(value) : null;
}

/** `1`, `1,2`, or `0` for a box that asks nothing; `null` for anything else. */
function numbersOf(text: string): number[] | null {
  if (text === "0") {
    return [];
  }
  const parts = text.split(",");
  if (parts.length > MAX_NUMBERS || !parts.every((p) => /^\d+$/.test(p) && Number(p) >= 1 && Number(p) <= MAX_NUMBER)) {
    return null;
  }
  return [...new Set(parts.map(Number))].sort((a, b) => a - b);
}

/** Where the box whose content starts at `from` ends: its `}}`, or not closed. */
function endOf(line: string, from: number): { close: number | null; end: number } {
  for (let i = from; i < line.length; i += 1) {
    const c = line[i];
    if (c === "\\") {
      i += 1;
    } else if (c === "}" && line[i + 1] === "}") {
      return { close: i, end: i + 2 };
    } else if (c === "{" && line[i + 1] === "{") {
      return { close: null, end: i };
    }
  }
  return { close: null, end: line.length };
}

/** `content` split at each `:` not written after a backslash. */
function partsOf(content: string): string[] {
  const parts: string[] = [];
  let from = 0;
  for (let i = 0; i < content.length; i += 1) {
    if (content[i] === "\\") {
      i += 1;
    } else if (content[i] === ":") {
      parts.push(content.slice(from, i));
      from = i + 1;
    }
  }
  parts.push(content.slice(from));
  return parts;
}

/** `points` as parts of the shape's own size, and that size. */
function corners(points: string): { points: number[]; width: number; height: number } | null {
  const pairs: [number, number][] = [];
  for (const pair of points.split(/[ \t\n\f\r]+/).filter((p) => p !== "")) {
    const comma = pair.indexOf(",");
    const x = numberOf(pair.slice(0, comma));
    const y = numberOf(pair.slice(comma + 1));
    if (comma < 0 || x === null || y === null || Math.abs(x) > MAX_CORNER || Math.abs(y) > MAX_CORNER) {
      return null;
    }
    pairs.push([x, y]);
  }
  if (pairs.length < 3) {
    return null;
  }
  let [left, top, right, bottom] = [Infinity, Infinity, -Infinity, -Infinity];
  for (const [x, y] of pairs) {
    [left, top, right, bottom] = [Math.min(left, x), Math.min(top, y), Math.max(right, x), Math.max(bottom, y)];
  }
  const [width, height] = [right - left, bottom - top];
  if (width <= 0 || height <= 0) {
    return null;
  }
  return { points: pairs.flatMap(([x, y]) => [percent((x - left) / width), percent((y - top) / height)]), width, height };
}

function readBox(numbers: string, content: string, text: string): PictureBox | null {
  const asked = numbersOf(numbers);
  const [form = "", ...parts] = partsOf(content);
  if (asked === null) {
    return null;
  }
  const values = new Map<string, string>();
  const rest: string[] = [];
  let last = "";
  for (const part of parts) {
    const equals = part.indexOf("=");
    const name = part.slice(0, Math.max(0, equals));
    if (KNOWN.has(name)) {
      values.set(name, part.slice(equals + 1));
      last = name;
    } else if (/^[a-z]{1,32}$/.test(name)) {
      rest.push(part);
      last = "";
    } else if (last === "text" || last === "name") {
      // A colon written plainly, as older cards have them.
      values.set(last, `${values.get(last) ?? ""}:${part}`);
    }
  }
  const at = (name: string) => {
    const n = numberOf(values.get(name));
    return n !== null && n >= -1 && n <= 2 ? n : null;
  };
  const size = (name: string) => {
    const n = numberOf(values.get(name));
    return n !== null && n > 0 && n <= MAX_SIZE ? n : null;
  };
  const left = at("left");
  const top = at("top");
  const angle = values.has("angle") ? numberOf(values.get("angle")) : 0;
  if (left === null || top === null || angle === null) {
    return null;
  }
  let shape: { width: number | null; height: number | null; points: number[] } | null = null;
  if (form === "rect") {
    shape = { width: size("width"), height: size("height"), points: [] };
  } else if (form === "ellipse") {
    const [rx, ry] = [size("rx"), size("ry")];
    shape = { width: rx === null ? null : rx * 2, height: ry === null ? null : ry * 2, points: [] };
  } else if (form === "polygon") {
    shape = corners(values.get("points") ?? "");
  } else if (form === "text") {
    const letters = values.has("fs") ? size("fs") : LABEL_HEIGHT;
    const scale = values.has("scale") ? size("scale") : 1;
    shape = { width: 0, height: letters === null || scale === null ? null : letters * scale, points: [] };
  }
  if (shape?.width == null || shape.height === null) {
    return null;
  }
  return {
    numbers: form === "text" ? [] : asked,
    form: form as BoxForm,
    left,
    top,
    width: shape.width,
    height: shape.height,
    turn: percent((angle % 10_000) * 0.000_36),
    points: shape.points,
    covers: values.get("oi") === "1",
    name: unescaped(values.get(form === "text" ? "text" : "name") ?? "").trim(),
    text,
    rest,
  };
}

/** `line` without its boxes, each given to `take` as its numbers, its content (`null` if not closed) and its text. */
function takeBoxes(line: string, take: (numbers: string, content: string | null, text: string) => void): string {
  let out = "";
  let at = 0;
  OPENER.lastIndex = 0;
  for (let found = OPENER.exec(line); found; found = OPENER.exec(line)) {
    const from = found.index + found[0].length;
    const { close, end } = endOf(line, from);
    out += line.slice(at, found.index);
    take(found[1] ?? "", close === null ? null : line.slice(from, close), line.slice(found.index, end));
    at = end;
    OPENER.lastIndex = end;
  }
  return out + line.slice(at);
}

/** What a card says of `count` boxes it can't read. */
export function brokenSays(count: number): string {
  return count === 1 ? "A box can't be read, so it asks nothing." : `${String(count)} boxes can't be read, so they ask nothing.`;
}

/** `text` without its boxes, broken ones too, and the lines they leave empty: what a list may show. */
export function withoutBoxes(text: string): string {
  const kept: string[] = [];
  for (const line of text.split("\n")) {
    let had = false;
    const rest = takeBoxes(line, () => (had = true));
    if (!had || rest.trim() !== "") {
      kept.push(rest);
    }
  }
  return kept.join("\n");
}

/** `line` as a card's picture: a Markdown image and nothing else. */
function imageOf(line: string): PictureCard["image"] {
  const found = IMAGE.exec(line.trim());
  return found ? { alt: (found[1] ?? "").replace(/\\([!-/:-@[-`{-~])/g, "$1"), src: found[2] ?? "", line: line.trim() } : null;
}

export function readPicture(front: string): PictureCard {
  const card: PictureCard = { question: "", image: null, boxes: [], broken: [] };
  const kept: string[] = [];
  // Whether a line was just taken out, so the blank ones around it close up.
  let taken = false;
  for (const line of front.split(/\r?\n/)) {
    const image = card.image === null ? imageOf(line) : null;
    if (image) {
      card.image = image;
      taken = true;
      continue;
    }
    let had = false;
    const rest = takeBoxes(line, (numbers, content, text) => {
      had = true;
      const box = content === null ? null : readBox(numbers, content, text);
      if (box) {
        card.boxes.push(box);
      } else {
        card.broken.push(text);
      }
    });
    const blank = rest.trim() === "";
    if (blank && had) {
      taken = true;
    } else if (!(blank && taken && (kept.at(-1) ?? "").trim() === "")) {
      taken &&= blank;
      kept.push(rest);
    }
  }
  const start = kept.findIndex((l) => l.trim() !== "");
  card.question = start < 0 ? "" : kept.slice(start).join("\n").trimEnd();
  return card;
}

/** The questions a picture card asks, in order. */
export function pictureNumbers(front: string): number[] {
  return [...new Set(readPicture(front).boxes.flatMap((b) => b.numbers))].sort((a, b) => a - b);
}

/** The names of the boxes question `number` asks, each once, in order. */
export function namesOf(boxes: readonly PictureBox[], number: number): string[] {
  return [...new Set(boxes.filter((b) => b.numbers.includes(number) && b.name !== "").map((b) => b.name))];
}

/** A number for a box: four places, as Anki writes them, with no nought before the point. */
function written(n: number): string {
  const text = String(Math.round(n * 10_000) / 10_000 + 0);
  return text.replace(/^(-?)0\./, "$1.");
}

/** A size: never so small as to be written as nought, which isn't one. */
function sized(n: number): string {
  return written(Math.max(n, 0.0001));
}

/** Where a shape's corners start, as near `at` as keeps every one near enough to be read. */
function cornerFrom(at: number, size: number): number {
  return Math.max(-MAX_CORNER, Math.min(at, MAX_CORNER - size));
}

/** `boxes` with their questions numbered from one, in the same order, with no gaps. */
export function closeGaps(boxes: readonly PictureBox[]): readonly PictureBox[] {
  const had = [...new Set(boxes.flatMap((b) => b.numbers))].sort((a, b) => a - b);
  if (had.every((n, i) => n === i + 1)) {
    return boxes;
  }
  const now = new Map(had.map((n, i) => [n, i + 1]));
  return boxes.map((box) => ({ ...box, numbers: box.numbers.map((n) => now.get(n) ?? n), text: null }));
}

/** `box` as text. */
export function boxText(box: PictureBox): string {
  if (box.text !== null) {
    return box.text;
  }
  const { left, top, width, height, form } = box;
  const values = [`left=${written(left)}`, `top=${written(top)}`];
  if (form === "rect") {
    values.push(`width=${sized(width)}`, `height=${sized(height)}`);
  } else if (form === "ellipse") {
    values.push(`rx=${sized(width / 2)}`, `ry=${sized(height / 2)}`);
  } else if (form === "polygon") {
    const pairs: string[] = [];
    // Written where they lie on the picture, unless that is too far off to be read: only their shape is.
    const [x, y] = [cornerFrom(left, width), cornerFrom(top, height)];
    for (let i = 0; i + 1 < box.points.length; i += 2) {
      pairs.push(`${written(x + ((box.points[i] ?? 0) / 100) * Math.max(width, 0.0001))},${written(y + ((box.points[i + 1] ?? 0) / 100) * Math.max(height, 0.0001))}`);
    }
    values.push(`points=${pairs.join(" ")}`);
  } else {
    // Letters larger than a size may be are written as smaller ones, scaled.
    const scale = Math.max(1, Math.ceil(height / MAX_SIZE));
    values.push(`fs=${sized(height / scale)}`, ...(scale > 1 ? [`scale=${String(scale)}`] : []));
  }
  if (box.turn !== 0) {
    values.push(`angle=${String(Math.round(box.turn / 0.036))}`);
  }
  values.push(...box.rest);
  if (box.name.trim() !== "") {
    values.push(`${form === "text" ? "text" : "name"}=${boxValue(box.name)}`);
  }
  if (box.covers) {
    values.push("oi=1");
  }
  return `{{c${box.numbers.length === 0 ? "0" : box.numbers.join(",")}::image-occlusion:${form}:${values.join(":")}}}`;
}

/** The front these parts make. The picture goes before a question that holds a picture on a line of its own, so it stays the card's. */
export function writePicture(card: PictureCard): string {
  const question = card.question.trimEnd();
  const rival = card.image !== null && question.split("\n").some((l) => imageOf(l) !== null);
  const head = rival ? [card.image?.line ?? "", question] : [question, card.image?.line ?? ""];
  const boxes = [...card.boxes.map(boxText), ...card.broken].join("\n");
  return [...head, boxes].filter((part) => part !== "").join("\n\n");
}

/** The first image in `text` and where it starts, found in one pass however many begin. */
function inlineImage(text: string): { at: number; image: string } | null {
  const address = /\]\([^\s()]+\)/y;
  const lineEnds = /[\n\r\u2028\u2029]/;
  let at = text.indexOf("![");
  while (at >= 0) {
    let close = at + 2;
    let isWhole = true;
    while (isWhole && close < text.length && text[close] !== "]") {
      if (text[close] !== "\\") {
        close += 1;
      } else if (lineEnds.test(text[close + 1] ?? "")) {
        isWhole = false;
      } else {
        close += 2;
      }
    }
    if (close >= text.length) {
      return null;
    }
    address.lastIndex = close;
    if (isWhole && address.test(text)) {
      return { at, image: text.slice(at, address.lastIndex) };
    }
    // Any begun before this one stopped would stop here too.
    at = text.indexOf("![", close + 1);
  }
  return null;
}

/** `front` ready to be a picture card: with no picture on a line of its own, its first is given one. */
export function liftPicture(front: string): string {
  if (readPicture(front).image !== null) {
    return front;
  }
  const inline = inlineImage(front);
  if (!inline) {
    return front;
  }
  const question = front.slice(0, inline.at) + front.slice(inline.at + inline.image.length);
  // The picture is read from one line.
  const lines = inline.image.split(/[\n\r]/).map((line) => line.trim());
  const image = lines.filter((line) => line !== "").join(" ");
  return [question.trim(), image].filter((part) => part !== "").join("\n\n");
}
