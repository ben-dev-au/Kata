// SPDX-License-Identifier: AGPL-3.0-or-later
// The editor's settings on this device: Source mode, and which Markdown
// markers its buttons and shortcuts insert. Both last across launches.
import { afterEach, expect, test } from "vitest";
import { markdownStyle, STYLE_KEY } from "./commands";
import { EditorSettings, SOURCE_KEY, WIDTH_KEY } from "./settings.svelte";

afterEach(() => {
  localStorage.clear();
});

test("live_preview_is_the_default_and_source_mode_lasts", () => {
  expect(new EditorSettings().source).toBe(false);
  const settings = new EditorSettings();
  settings.source = true;
  expect(localStorage.getItem(SOURCE_KEY)).toBe("true");
  expect(new EditorSettings().source).toBe(true);
});

test("an_unreadable_source_setting_is_off", () => {
  localStorage.setItem(SOURCE_KEY, "maybe");
  expect(new EditorSettings().source).toBe(false);
});

test("the_markdown_style_is_what_the_commands_insert", () => {
  const settings = new EditorSettings();
  expect(settings.style).toEqual({ bold: "**", italic: "*", bullet: "-" });
  settings.setStyle("bold", "__");
  settings.setStyle("bullet", "+");
  expect(markdownStyle()).toEqual({ bold: "__", italic: "*", bullet: "+" });
  expect(JSON.parse(localStorage.getItem(STYLE_KEY) ?? "{}")).toEqual({ bold: "__", italic: "*", bullet: "+" });
  expect(new EditorSettings().style.bold).toBe("__");
});

test("code_is_formatted_60_wide_unless_chosen_otherwise", () => {
  expect(new EditorSettings().width).toBe(60);
  const settings = new EditorSettings();
  settings.width = 100;
  expect(new EditorSettings().width).toBe(100);
  localStorage.setItem(WIDTH_KEY, "75");
  expect(new EditorSettings().width).toBe(60);
});
