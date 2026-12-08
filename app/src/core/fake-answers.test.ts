// SPDX-License-Identifier: AGPL-3.0-or-later
// The made-up core's cloze answers, on the same cases as the core's
// `a_cloze_in_code_or_maths_keeps_its_double_colons`.
import { expect, test } from "vitest";
import { answerOf } from "./fake-answers";

const asked = (front: string) => answerOf("cloze", "c1", front, "");

test("a cloze in code or maths keeps its double colons", () => {
  expect(asked("`{{c1::std::io::Read}}`")).toEqual({ text: "std::io::Read", code: false });
  expect(asked("$${{c1::a::b}}$$")).toEqual({ text: "a::b", code: false });
});

test("in prose the last double colon starts a hint", () => {
  expect(asked("{{c1::std::io::Read}}")).toEqual({ text: "std::io", code: false });
  expect(asked("{{c1::Paris::a city}}")).toEqual({ text: "Paris", code: false });
});
