// SPDX-License-Identifier: AGPL-3.0-or-later
import { expect, test } from "vitest";
import { notSavedYet } from "./answers-waiting";

test("the answers waiting are counted, and another copy of Kata holding the library is said plainly", () => {
  expect(notSavedYet({ answers: 1, elsewhere: false })).toBe("1 answer isn't saved yet.");
  expect(notSavedYet({ answers: 1_200, elsewhere: false })).toBe("1,200 answers aren't saved yet.");
  expect(notSavedYet({ answers: 3, elsewhere: true })).toBe("3 answers aren't saved yet. Another copy of Kata has this library open: close it, then try again.");
});
