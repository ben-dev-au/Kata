// SPDX-License-Identifier: AGPL-3.0-or-later
// The webview's own sanitiser, run on every card's HTML before it is shown,
// though the core's (ammonia) already ran: a second wall, allowing no more
// than the first (crates/kata-render/src/sanitise.rs). Keep the two lists
// the same. One thing more here: an image shows only from the library's own
// (`media/<name>`, turned into the `kata-media` address); any other goes.
// The core adds its cloze wrappers and a picture's boxes after ammonia runs
// (removing any a card wrote itself), so theirs are allowed here, checked.
import createDOMPurify, { type Config, type UponSanitizeAttributeHookEvent } from "dompurify";
import { imageAddress } from "./media";

const TAGS = ["a", "abbr", "b", "blockquote", "br", "code", "dd", "del", "details", "div", "dl", "dt", "em", "h1", "h2", "h3", "h4", "h5", "h6", "hr", "i", "img", "input", "ins", "kbd", "li", "mark", "ol", "p", "pre", "q", "s", "samp", "section", "small", "span", "strong", "sub", "summary", "sup", "table", "tbody", "td", "tfoot", "th", "thead", "tr", "u", "ul", "var"];

const CLOZE_ATTRIBUTES = ["data-cloze", "data-first", "data-hint"];

/** A picture card's box, which the core writes as it does a cloze's wrapper. */
const BOX_ATTRIBUTES = ["data-box", "data-form", "data-at", "data-turn", "data-points", "data-covers", "data-name"];

const TAG_ATTRIBUTES: Record<string, readonly string[]> = {
  a: ["href", "title", "id"],
  abbr: ["title"],
  div: ["data-math-style", "class", ...CLOZE_ATTRIBUTES],
  img: ["src", "alt", "title", "width", "height"],
  input: ["checked", "disabled", "type"],
  li: ["id"],
  ol: ["start"],
  span: ["data-math-style", "class", ...CLOZE_ATTRIBUTES, ...BOX_ATTRIBUTES],
  code: ["class"],
  sup: ["id"],
  td: ["align"],
  th: ["align"],
};

const GENERIC = new Set(["lang", "dir"]);

const MATH = "kata-math";
const CLOZE = "kata-cloze";
const PICTURE = "kata-picture";
const BOX = "kata-box";
const TOKENS = ["comment", "keyword", "string", "number", "function", "type", "variable", "property", "tag", "punctuation"].map((t) => `tok-${t}`);
const LANGUAGES = ["bash", "c", "cpp", "csharp", "css", "go", "html", "java", "javascript", "json", "kotlin", "lua", "markdown", "php", "python", "ruby", "rust", "sql", "swift", "toml", "tsx", "typescript", "yaml"].map((l) => `language-${l}`);

const CLASSES: Record<string, ReadonlySet<string>> = {
  span: new Set([...TOKENS, MATH, CLOZE, BOX]),
  div: new Set([MATH, CLOZE, PICTURE]),
  code: new Set(LANGUAGES),
};

const ID_PREFIX = "kata-";
const SCHEMES = new Set(["https", "http", "mailto"]);

/** A URL as a browser reads it: outer spaces and controls trimmed, tabs and newlines inside skipped. */
function asRead(url: string): string {
  return url.replace(/^[\0- ]+|[\0- ]+$/g, "").replace(/[\t\n\r]/g, "");
}

function scheme(url: string): string | undefined {
  return /^([a-z][a-z0-9+.-]*):/i.exec(asRead(url))?.[1]?.toLowerCase();
}

/** Whether a URL with no scheme names another host (`//host`), `\` read as `/`. */
function networkPath(url: string): boolean {
  return /^[/\\]{2}/.test(asRead(url));
}

/** Whether `value` is numbers alone, `count` allows how many, each from `least` to `most`. */
function numbers(value: string, count: (n: number) => boolean, least: number, most: number): boolean {
  const all = value.split(" ");
  return count(all.length) && all.every((n) => /^-?\d{1,5}(\.\d{1,20})?$/.test(n) && Number(n) >= least && Number(n) <= most);
}

/** Kept percent-encoded, for `hintText` to read; `undefined` for text that can't be. */
function encoded(value: string): string | undefined {
  try {
    return encodeURIComponent(value);
  } catch {
    return undefined;
  }
}

/** The attribute's kept value, or `undefined` to drop it. */
function judge(tag: string, name: string, value: string): string | undefined {
  if (!GENERIC.has(name) && !(TAG_ATTRIBUTES[tag] ?? []).includes(name)) {
    return undefined;
  }
  switch (name) {
    case "class": {
      const allowed = CLASSES[tag];
      const kept = value.split(/\s+/).filter((c) => allowed?.has(c));
      return kept.length > 0 ? kept.join(" ") : undefined;
    }
    case "id":
      return value.startsWith(ID_PREFIX) ? value : undefined;
    case "href":
      if (value.startsWith("#")) {
        return value.startsWith(`#${ID_PREFIX}`) ? value : undefined;
      }
      return scheme(value) === undefined || SCHEMES.has(scheme(value) ?? "") ? value : undefined;
    case "src":
      // eslint-disable-next-line no-control-regex
      return /[\0-\x1f\x7f]/.test(value) || scheme(value) !== undefined || networkPath(value) ? undefined : value;
    case "data-math-style":
      return value === "display" || (tag === "span" && value === "inline") ? value : undefined;
    case "type":
      return "checkbox";
    case "data-cloze":
      return /^[1-9]\d{0,4}$/.test(value) && Number(value) <= 65535 ? value : undefined;
    case "data-first":
    case "data-covers":
      return "";
    case "data-box":
      return /^[1-9]\d*( [1-9]\d*)*$/.test(value) && numbers(value, () => true, 1, 65535) ? value : undefined;
    case "data-form":
      return ["rect", "ellipse", "polygon", "text"].includes(value) ? value : undefined;
    case "data-at":
      return numbers(value, (n) => n === 4, -100, 900) ? value : undefined;
    case "data-turn":
      return numbers(value, (n) => n === 1, -360, 360) ? value : undefined;
    case "data-points":
      return numbers(value, (n) => n >= 6 && n % 2 === 0, 0, 100) ? value : undefined;
    case "data-name":
      return encoded(value);
    case "data-hint":
      // Kept percent-encoded: DOMPurify drops any attribute holding `-->`,
      // `]>` or `</style`, or reading as an address with an unknown scheme
      // (`note: river`), which a hint may well say. `hintText` reads it. Half
      // a character (only script can make one) can't be encoded: no hint.
      return encoded(value);
    default:
      return value;
  }
}

const purify = createDOMPurify(window);

purify.addHook("uponSanitizeAttribute", (node: Element, data: UponSanitizeAttributeHookEvent) => {
  const kept = judge(node.localName, data.attrName, data.attrValue);
  if (kept === undefined) {
    data.keepAttr = false;
  } else {
    // DOMPurify's own checks still run after, and can only drop more.
    data.attrValue = kept;
  }
});

purify.addHook("afterSanitizeAttributes", (node: Element) => {
  if (node.localName === "a" && node.hasAttribute("href")) {
    node.setAttribute("rel", "noopener noreferrer nofollow");
  }
  if (node.localName === "input") {
    node.setAttribute("type", "checkbox");
  }
  if (node.localName === "img") {
    const address = imageAddress(node.getAttribute("src") ?? "");
    if (address === undefined) {
      node.removeAttribute("src");
    } else {
      node.setAttribute("src", address);
    }
  }
});

const CONFIG: Config = {
  ALLOWED_TAGS: TAGS,
  ALLOWED_ATTR: [...new Set([...Object.values(TAG_ATTRIBUTES).flat(), ...GENERIC])],
  ALLOW_DATA_ATTR: false,
  ALLOW_ARIA_ATTR: false,
  FORBID_CONTENTS: ["script", "style", "template", "textarea", "title", "noscript"],
  KEEP_CONTENT: true,
};

/** A cloze hint or a box's name as written, from the attribute that `sanitise` kept. */
export function hintText(kept: string): string {
  try {
    return decodeURIComponent(kept);
  } catch {
    return kept;
  }
}

/**
 * Card HTML, made safe to insert. Sanitise once: a second pass would encode
 * each hint again.
 */
export function sanitise(html: string): string {
  return purify.sanitize(html, CONFIG);
}
