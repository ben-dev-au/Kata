// SPDX-License-Identifier: AGPL-3.0-or-later
// No guilt (decision 60): no words that scold, count a streak or say what
// was missed, anywhere a person reads them; and no exclamation marks in
// Home's or review's words.
import { readdirSync, readFileSync, statSync } from "node:fs";
import { join, relative } from "node:path";
import { expect, test } from "vitest";

const SRC = __dirname;

/** Words that make a day off feel like a debt. */
const GUILT = [/\bmissed\b/i, /\bbehind\b/i, /\boverdue\b/i, /\bstreaks?\b/i, /\bdon['\u2019]t forget\b/i, /\byou should\b/i, /\bfalling\b/i, /\blost\b/i];

/** Where an exclamation mark would shout: Home and review. */
const CALM = [/^home\//, /^pages\/Home\.svelte$/, /^review\//];

/** Source with its comments taken out. */
function uncommented(source: string): string {
  return source
    .replace(/<!--[\s\S]*?-->/g, " ")
    .replace(/\/\*[\s\S]*?\*\//g, " ")
    .replace(/(^|[^:"'`\\])\/\/.*$/gm, "$1");
}

/** What a person could read in a file: its string literals, and a component's markup text. */
export function visibleText(source: string, svelte: boolean): string[] {
  const code = uncommented(source);
  const found: string[] = [];
  for (const m of code.matchAll(/"((?:[^"\\\n]|\\.)*)"|'((?:[^'\\\n]|\\.)*)'|`((?:[^`\\]|\\.)*)`/g)) {
    found.push(m[1] ?? m[2] ?? m[3] ?? "");
  }
  if (svelte) {
    const markup = code.replace(/<script[\s\S]*?<\/script>/g, " ").replace(/<style[\s\S]*?<\/style>/g, " ");
    for (const text of markup.replace(/\{[^}]*\}/g, " ").split(/<[^>]*>/)) {
      if (text.trim() !== "") found.push(text.trim());
    }
  }
  return found;
}

/** Every source file the app is built from: no tests, no test data. */
function sources(dir: string): string[] {
  return readdirSync(dir).flatMap((name) => {
    const path = join(dir, name);
    if (statSync(path).isDirectory()) return sources(path);
    const kept = /\.(ts|svelte)$/.test(name) && !/\.test\.ts$/.test(name) && !/(^|\/)(fake|test-)[\w.-]*\.ts$/.test(path);
    return kept ? [path] : [];
  });
}

test("the_reader_finds_strings_and_markup_but_not_comments", () => {
  const svelte = `<script>const a = "You missed a day"; // streak\n</script>\n<!-- behind -->\n<p>Keep your streak!</p>`;
  expect(visibleText(svelte, true)).toEqual(["You missed a day", "Keep your streak!"]);
  expect(visibleText("/* lost */ const b = `falling ${'x'}`;", false)).toEqual(["falling ${'x'}"]);
});

test("words_have_no_guilt", () => {
  const found: string[] = [];
  for (const path of sources(SRC)) {
    const file = relative(SRC, path);
    for (const text of visibleText(readFileSync(path, "utf8"), path.endsWith(".svelte"))) {
      for (const word of GUILT) {
        if (word.test(text)) found.push(`${file}: ${text}`);
      }
      if (CALM.some((c) => c.test(file)) && /![\s"'`]*$|!\s/.test(text)) found.push(`${file}: ${text}`);
    }
  }
  expect(found).toEqual([]);
});
