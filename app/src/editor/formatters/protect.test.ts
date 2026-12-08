// SPDX-License-Identifier: AGPL-3.0-or-later
import { pythonLanguage } from "@codemirror/lang-python";
import { expect, test } from "vitest";
import { stringsBy } from "./index";
import { protect } from "./protect";

const python = stringsBy(pythonLanguage.parser);

/** What ruff gives for `code` once protected: its quotes turned to double. */
function ruffed(code: string): { code: string } | { refused: string } {
  const kept = protect(code, (name) => name);
  if (!kept.ok) {
    throw new Error("not protected");
  }
  return kept.restore(kept.text.replaceAll("'", '"'), python);
}

test("a python string over several lines keeps its quotes working", () => {
  expect(ruffed("x = '''one\nsay {{c1::\"hi\"}}'''")).toEqual({ refused: "quotes" });
});

test("a python string inside an f-string is the one read", () => {
  expect(ruffed("x = f'{\"a {{c1::\\\"b\\\"}}\"}'")).toEqual({ code: 'x = f"{"a {{c1::\\"b\\"}}"}"' });
  expect(ruffed("x = f'{len(y)} {{c1::\"b\"}}'")).toEqual({ refused: "quotes" });
});

test("a python cloze outside any string formats whatever quotes change", () => {
  expect(ruffed("print({{c1::'hi'}})\ny = 'a'")).toEqual({ code: "print({{c1::'hi'}})\ny = \"a\"" });
  expect(ruffed("# {{c1::don't}}\ny = 'a'")).toEqual({ code: "# {{c1::don't}}\ny = \"a\"" });
});
