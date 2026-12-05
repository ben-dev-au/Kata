// SPDX-License-Identifier: AGPL-3.0-or-later
import { expect, test } from "vitest";
import { readSetting, writeSetting } from "./stored";

test("settings are kept, forgotten, and never throw", () => {
  localStorage.clear();
  writeSetting("kata.x", "on");
  expect(readSetting("kata.x")).toBe("on");
  writeSetting("kata.x", null);
  expect(readSetting("kata.x")).toBeNull();
  const broken = {
    getItem: () => {
      throw new Error("denied");
    },
    setItem: () => {
      throw new Error("full");
    },
  } as unknown as Storage;
  expect(readSetting("kata.x", broken)).toBeNull();
  expect(() => writeSetting("kata.x", "on", broken)).not.toThrow();
});
