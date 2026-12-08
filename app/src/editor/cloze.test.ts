// SPDX-License-Identifier: AGPL-3.0-or-later
import { expect, test } from "vitest";
import { clozeAnswers, clozeNumbers, nextClozeNumber, scanClozes } from "./cloze";
import table from "./cloze-cases.json";

test("cloze_numbers_agree_with_the_core", () => {
  expect(table.cases.length).toBeGreaterThanOrEqual(20);
  for (const { text, numbers } of table.cases) {
    expect(clozeNumbers(text), text).toEqual(numbers);
  }
});

test("a cloze's parts are where the core finds them", () => {
  const text = "x {{c2::std::io::Read}} y";
  const [found] = scanClozes(text);
  expect(found).toEqual({ number: 2, from: 2, contentFrom: 8, hintFrom: 15, closeFrom: 21, to: 23 });
  expect(clozeAnswers(text, 2)).toEqual(["std::io"]);
  // Extra closing braces stay in the answer.
  expect(clozeAnswers("{{c1::fn f() { x }}}", 1)).toEqual(["fn f() { x }"]);
});

test("the next cloze number follows the highest, or repeats it", () => {
  expect(nextClozeNumber("", false)).toBe(1);
  expect(nextClozeNumber("", true)).toBe(1);
  expect(nextClozeNumber("{{c3::a}} {{c1::b}}", false)).toBe(4);
  expect(nextClozeNumber("{{c3::a}} {{c1::b}}", true)).toBe(3);
});
