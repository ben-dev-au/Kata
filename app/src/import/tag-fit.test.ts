// SPDX-License-Identifier: AGPL-3.0-or-later
import { expect, test } from "vitest";
import { fitting } from "./tag-fit";

test("as many tags show as fit, leaving room for how many more", () => {
  expect(fitting(["verb", "hard"], 2)).toBe(2);
  expect(fitting(["verb", "hard", "greeting", "irregular"], 4)).toBe(2);
  expect(fitting([], 0)).toBe(0);
});

test("one tag always shows, however long, and wide letters take more room", () => {
  expect(fitting(["a-very-long-made-up-tag-name"], 1)).toBe(1);
  expect(fitting(["a-very-long-made-up-tag-name", "b"], 2)).toBe(1);
  expect(fitting(["動詞活用", "形容詞的"], 2)).toBe(1);
  expect(fitting(["abcd", "efgh"], 2)).toBe(2);
});
