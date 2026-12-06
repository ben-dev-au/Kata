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

test("storage the webview won't even hand over doesn't throw either", () => {
  const own = Object.getOwnPropertyDescriptor(globalThis, "localStorage");
  Object.defineProperty(globalThis, "localStorage", {
    configurable: true,
    get: () => {
      throw new DOMException("storage is blocked", "SecurityError");
    },
  });
  try {
    expect(readSetting("kata.x")).toBeNull();
    expect(() => writeSetting("kata.x", "on")).not.toThrow();
  } finally {
    if (own) {
      Object.defineProperty(globalThis, "localStorage", own);
    }
  }
});
