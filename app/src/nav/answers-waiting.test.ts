// SPDX-License-Identifier: AGPL-3.0-or-later
import { expect, test } from "vitest";
import { notSavedYet } from "./answers-waiting";

test("the answers waiting are counted, and another copy of Kata holding the library is said plainly", () => {
  expect(notSavedYet({ answers: 1, elsewhere: false, unlocked: false })).toBe("1 answer isn't saved yet.");
  expect(notSavedYet({ answers: 1_200, elsewhere: false, unlocked: false })).toBe("1,200 answers aren't saved yet.");
  expect(notSavedYet({ answers: 3, elsewhere: true, unlocked: false })).toBe("3 answers aren't saved yet. Another copy of Kata has this library open: close it, then try again.");
});

test("answers waiting because Kata couldn't lock its data folder say so, not that another copy has it open", () => {
  const said = notSavedYet({ answers: 3, elsewhere: false, unlocked: true });
  expect(said).toBe("3 answers aren't saved yet. Kata couldn't lock its data folder, so your answers from last time wait until it can. Try again to save them.");
  expect(said).not.toContain("Another copy");
});
