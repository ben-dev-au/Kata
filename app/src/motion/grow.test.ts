// SPDX-License-Identifier: AGPL-3.0-or-later
import { expect, test } from "vitest";
import { boxTransform } from "./grow";

test("the transform draws the full box over the button", () => {
  const button = { left: 20, top: 600, width: 120, height: 48 };
  const screen = { left: 0, top: 0, width: 400, height: 800 };
  expect(boxTransform(button, screen)).toBe("translate(20px, 600px) scale(0.3, 0.06)");
  expect(boxTransform(screen, screen)).toBe("translate(0px, 0px) scale(1, 1)");
  expect(boxTransform(button, { left: 0, top: 0, width: 0, height: 0 })).toBe("translate(20px, 600px) scale(120, 48)");
});
