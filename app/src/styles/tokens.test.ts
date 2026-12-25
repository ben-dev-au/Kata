// SPDX-License-Identifier: AGPL-3.0-or-later
// The design tokens: both schemes for every colour, WCAG contrast for each
// pairing the screens use, and no colour written anywhere else.
import { readdirSync, readFileSync, statSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, test } from "vitest";

const STYLES = join(__dirname);
const SRC = join(__dirname, "..");
const css = readFileSync(join(STYLES, "tokens.css"), "utf8");

/** The declarations of the first block whose selector is exactly `selector`. */
function block(selector: string): Map<string, string> {
  const start = css.indexOf(`${selector} {`);
  expect(start, `no ${selector} block`).toBeGreaterThanOrEqual(0);
  const body = css.slice(css.indexOf("{", start) + 1, css.indexOf("}", start));
  const tokens = new Map<string, string>();
  for (const declaration of body.replace(/\/\*[\s\S]*?\*\//g, "").split(";")) {
    const at = declaration.indexOf(":");
    if (at > 0) {
      tokens.set(declaration.slice(0, at).trim(), declaration.slice(at + 1).trim());
    }
  }
  return tokens;
}

const root = block(":root");
const dark = block(':root[data-scheme="dark"]');

type Rgba = [number, number, number, number];

function parseColour(text: string): Rgba {
  const hex = /^#([0-9a-f]{6})$/i.exec(text);
  if (hex?.[1]) {
    const n = Number.parseInt(hex[1], 16);
    return [(n >> 16) & 255, (n >> 8) & 255, n & 255, 1];
  }
  const rgba = /^rgba\((\d+),\s*(\d+),\s*(\d+),\s*([\d.]+)\)$/.exec(text);
  if (rgba) {
    return [Number(rgba[1]), Number(rgba[2]), Number(rgba[3]), Number(rgba[4])];
  }
  throw new Error(`not a colour: ${text}`);
}

/** A token's colour in one scheme. */
function colour(name: string, scheme: 0 | 1): Rgba {
  const value = root.get(name) ?? "";
  const inner = /^light-dark\((.*)\)$/.exec(value)?.[1];
  if (inner === undefined) {
    throw new Error(`${name} is not a light-dark() pair: ${value}`);
  }
  // Split at the comma outside any parentheses.
  let depth = 0;
  for (let i = 0; i < inner.length; i++) {
    const c = inner[i];
    depth += c === "(" ? 1 : c === ")" ? -1 : 0;
    if (c === "," && depth === 0) {
      return parseColour((scheme === 0 ? inner.slice(0, i) : inner.slice(i + 1)).trim());
    }
  }
  throw new Error(`${name} has one colour: ${value}`);
}

function over(top: Rgba, under: Rgba): Rgba {
  const a = top[3];
  return [0, 1, 2].map((i) => Math.round((top[i] ?? 0) * a + (under[i] ?? 0) * (1 - a))).concat(1) as Rgba;
}

function luminance([r, g, b]: Rgba): number {
  const channel = (v: number) => {
    const s = v / 255;
    return s <= 0.04045 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4;
  };
  return 0.2126 * channel(r) + 0.7152 * channel(g) + 0.0722 * channel(b);
}

function contrast(fg: string, bg: string, scheme: 0 | 1): number {
  // A translucent ground (dark highlight) marks a card: lay it on one.
  const ground = colour(bg, scheme);
  const back = ground[3] < 1 ? over(ground, colour("--surface", scheme)) : ground;
  const [a, b] = [luminance(over(colour(fg, scheme), back)), luminance(back)].sort((x, y) => y - x) as [number, number];
  return (a + 0.05) / (b + 0.05);
}

const GROUNDS = ["--bg", "--soft", "--surface", "--sidebar", "--sunk"];

test("every_token_has_both_schemes", () => {
  for (const [name, value] of root) {
    const isColour = /#|rgba?\(|light-dark\(/.test(value);
    if (isColour && !value.startsWith("light-dark(")) {
      // Shadows can't be light-dark() pairs: they are set again for dark.
      expect(dark.has(name), `${name} has no dark value`).toBe(true);
    }
  }
  expect(root.size).toBeGreaterThan(20);
});

describe.each([
  ["light", 0],
  ["dark", 1],
] as const)("%s scheme", (_, scheme) => {
  test("text_tokens_meet_contrast", () => {
    const pairs: [string, string, number][] = [
      ...["--ink", "--muted"].flatMap((fg) => [...GROUNDS, "--select", "--code"].map((bg): [string, string, number] => [fg, bg, 4.5])),
      ["--action-ink", "--action", 4.5],
      // Card states and marks used as text, on cards and the ground.
      ...["--learn", "--done", "--stamp", "--pen"].flatMap((fg) => ["--surface", "--bg"].map((bg): [string, string, number] => [fg, bg, 4.5])),
      ...["--code-keyword", "--code-string", "--code-function", "--code-type"].map((fg): [string, string, number] => [fg, "--code", 4.5]),
      ["--highlight-ink", "--highlight", 4.5],
      // Marks and control edges: 3 to 1 (WCAG 1.4.11).
      ["--danger", "--surface", 3],
      // Due on every page, and done today in the ring, on a card and in the Ready panel's tray.
      ...["--due", "--spent"].flatMap((fg) => ["--surface", "--sunk"].map((bg): [string, string, number] => [fg, bg, 3])),
      ...GROUNDS.map((bg): [string, string, number] => ["--line", bg, 3]),
    ];
    for (const [fg, bg, least] of pairs) {
      expect(contrast(fg, bg, scheme), `${fg} on ${bg}`).toBeGreaterThanOrEqual(least);
    }
  });
});

function files(dir: string): string[] {
  return readdirSync(dir).flatMap((name) => {
    const path = join(dir, name);
    return statSync(path).isDirectory() ? files(path) : [path];
  });
}

test("no_colour_outside_tokens", () => {
  const written = /#[0-9a-f]{3,8}\b|rgba?\(|hsla?\(|oklch\(/i;
  const outside = files(SRC).filter((f) => /\.(svelte|css)$/.test(f) && !f.endsWith("tokens.css"));
  expect(outside.length).toBeGreaterThan(0);
  for (const file of outside) {
    const text = readFileSync(file, "utf8").replace(/\/\*[\s\S]*?\*\/|<!--[\s\S]*?-->/g, "");
    expect(written.exec(text)?.[0], file).toBeUndefined();
  }
});
