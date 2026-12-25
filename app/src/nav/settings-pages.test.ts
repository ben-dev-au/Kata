// SPDX-License-Identifier: AGPL-3.0-or-later
import { describe, expect, it } from "vitest";
import { DEMO_CAPABILITIES, EVERY_CAPABILITY, type Capabilities } from "../core/api";
import { isSettingsPage, settingsGroups } from "./settings-pages";

const offered = (can: Capabilities) => settingsGroups(can).map(({ label, pages }) => [label, pages.map((p) => p.page)]);

describe("settingsGroups", () => {
  it("offers every page where the build can do everything", () => {
    expect(offered(EVERY_CAPABILITY)).toEqual([
      ["Studying", ["daily-time", "study-sessions", "editor-settings"]],
      ["This app", ["appearance", "sync", "connections", "about"]],
      ["Library", ["import", "archived", "deleted"]],
    ]);
  });

  it("leaves out what the build can't do", () => {
    expect(offered(DEMO_CAPABILITIES)).toEqual([
      ["Studying", ["daily-time", "study-sessions", "editor-settings"]],
      ["This app", ["appearance", "about"]],
      ["Library", ["archived", "deleted"]],
    ]);
  });

  it("leaves out only what is missing", () => {
    expect(offered({ ...EVERY_CAPABILITY, connections: false }).flatMap(([, pages]) => pages)).not.toContain("connections");
    expect(offered({ ...EVERY_CAPABILITY, connections: false }).flatMap(([, pages]) => pages)).toContain("sync");
  });
});

describe("isSettingsPage", () => {
  it("knows its own pages from the rest", () => {
    expect(isSettingsPage("appearance")).toBe(true);
    expect(isSettingsPage("archived")).toBe(true);
    expect(isSettingsPage("deck")).toBe(false);
    expect(isSettingsPage("settings")).toBe(false);
  });
});
