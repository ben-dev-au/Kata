// SPDX-License-Identifier: AGPL-3.0-or-later
import { expect, test } from "vitest";
import { notSavedYet } from "./answers-waiting";

test("the answers waiting are counted, and another copy of Kata holding the library is said plainly", () => {
  expect(notSavedYet({ answers: 1, elsewhere: false, unlocked: 0 })).toBe("1 answer isn't saved yet.");
  expect(notSavedYet({ answers: 1_200, elsewhere: false, unlocked: 0 })).toBe("1,200 answers aren't saved yet.");
  expect(notSavedYet({ answers: 3, elsewhere: true, unlocked: 0 })).toBe("3 answers aren't saved yet. Another copy of Kata has this library open: close it, then try again.");
});

test("answers waiting because Kata couldn't lock its data folder say so, not that another copy has it open", () => {
  const said = notSavedYet({ answers: 3, elsewhere: false, unlocked: 3 });
  expect(said).toBe("3 answers aren't saved yet. Kata couldn't lock its data folder, so your answers from last time wait until it can. Try again to save them.");
  expect(said).not.toContain("Another copy");
});

test("beside answers of this session's own, only those from last time are said to wait for the lock", () => {
  expect(notSavedYet({ answers: 4, elsewhere: false, unlocked: 3 })).toBe("4 answers aren't saved yet. 3 of them are from last time: Kata couldn't lock its data folder, so they wait until it can. Try again to save them.");
  expect(notSavedYet({ answers: 2, elsewhere: false, unlocked: 1 })).toBe("2 answers aren't saved yet. 1 of them is from last time: Kata couldn't lock its data folder, so it waits until it can. Try again to save it.");
});
