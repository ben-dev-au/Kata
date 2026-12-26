// SPDX-License-Identifier: AGPL-3.0-or-later
import { expect, test } from "vitest";
import { endsTag, offeredTags, typedTags, withTags } from "./tags";

test("a_space_comma_or_new_line_ends_a_tag", () => {
  expect(typedTags(" exam, chapter::1\nhard ")).toEqual({ tags: ["exam", "chapter::1", "hard"], tooLong: [] });
  expect(typedTags(" , ")).toEqual({ tags: [], tooLong: [] });
  expect(endsTag("exam")).toBe(false);
  expect(endsTag("exam ")).toBe(true);
});

test("a_tag_over_the_limit_is_left_out_and_said", () => {
  expect(typedTags(`fine ${"x".repeat(121)}`)).toEqual({ tags: ["fine"], tooLong: ["x".repeat(121)] });
  expect(typedTags("x".repeat(120)).tooLong).toEqual([]);
});

test("characters_that_hide_what_a_tag_says_go", () => {
  expect(typedTags("ex\u202eam\u0007").tags).toEqual(["exam"]);
});

test("each_tag_is_kept_once_whatever_its_case", () => {
  expect(withTags(["Exam", "two words"], ["exam", "hard", "HARD"])).toEqual(["Exam", "two words", "hard"]);
});

test("tags_in_use_are_offered_less_those_on_the_card", () => {
  const used = ["chapter::1", "chapter::2", "exam", "hard"];
  expect(offeredTags(used, ["EXAM"], "", 2)).toEqual(["chapter::1", "chapter::2"]);
  expect(offeredTags(used, ["exam"], "Ha", 6)).toEqual(["chapter::1", "chapter::2", "hard"]);
});

test("greek_tags_are_one_whichever_sigma_ends_them", () => {
  // As the core has it: `ΟΣ` lowers to a final sigma in JavaScript.
  expect(withTags(["ΟΣ"], ["οσ", "ος"])).toEqual(["ΟΣ"]);
  expect(offeredTags(["ΟΣ", "ΟΣΟ"], ["οσ"], "", 6)).toEqual(["ΟΣΟ"]);
  expect(offeredTags(["ΝΟΣΟΣ"], [], "οσ", 6)).toEqual(["ΝΟΣΟΣ"]);
});
