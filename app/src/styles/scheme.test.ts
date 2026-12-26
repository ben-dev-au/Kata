// SPDX-License-Identifier: AGPL-3.0-or-later
import { expect, test } from "vitest";
import { appliedScheme, applyScheme, saveScheme, savedScheme } from "./scheme";

test("the setting marks the root, and system clears it", () => {
  const root = document.createElement("html");
  applyScheme("dark", root);
  expect(root.dataset["scheme"]).toBe("dark");
  applyScheme("light", root);
  expect(root.dataset["scheme"]).toBe("light");
  applyScheme("system", root);
  expect(root.hasAttribute("data-scheme")).toBe(false);
});

test("the setting is kept, and anything else reads as system", () => {
  localStorage.clear();
  expect(savedScheme()).toBe("system");
  saveScheme("dark");
  expect(savedScheme()).toBe("dark");
  saveScheme("system");
  expect(localStorage.length).toBe(0);
  localStorage.setItem("kata.scheme", "purple");
  expect(savedScheme()).toBe("system");
});

test("the_scheme_in_use_is_read_from_the_page", () => {
  const root = document.createElement("html");
  expect(appliedScheme(root)).toBe("system");
  applyScheme("dark", root);
  expect(appliedScheme(root)).toBe("dark");
  applyScheme("system", root);
  expect(appliedScheme(root)).toBe("system");
});
