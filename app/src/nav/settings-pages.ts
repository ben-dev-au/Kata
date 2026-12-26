// SPDX-License-Identifier: AGPL-3.0-or-later
// The pages of Settings, in the order its list shows them (decisions 173
// and 174): a topic each, then the library's own pages.
import type { Capabilities } from "../core/api";
import type { IconName } from "./Icon.svelte";

export const SETTINGS_PAGES = ["daily-time", "study-sessions", "editor-settings", "appearance", "sync", "connections", "about", "import", "archived", "deleted"] as const;
export type SettingsPageName = (typeof SETTINGS_PAGES)[number];

export interface SettingsPage {
  readonly page: SettingsPageName;
  readonly label: string;
  readonly icon: IconName;
  /** Whether the build can do what the page is for (decision 146); without one, every build can. */
  readonly needs?: (can: Capabilities) => boolean;
}

export interface SettingsGroup {
  readonly label: string;
  readonly pages: readonly SettingsPage[];
}

/** What a Mac shows beside the list before one is chosen. */
export const FIRST_PAGE: SettingsPageName = "daily-time";

const GROUPS: readonly SettingsGroup[] = [
  {
    label: "Studying",
    pages: [
      { page: "daily-time", label: "Daily time", icon: "clock" },
      { page: "study-sessions", label: "Study sessions", icon: "stack" },
      { page: "editor-settings", label: "Editor", icon: "text" },
    ],
  },
  {
    label: "This app",
    pages: [
      { page: "appearance", label: "Appearance", icon: "look" },
      { page: "sync", label: "Sync and backups", icon: "cloud", needs: (can) => can.sync },
      { page: "connections", label: "Connections", icon: "plug", needs: (can) => can.connections },
      { page: "about", label: "About", icon: "info" },
    ],
  },
  {
    label: "Library",
    pages: [
      { page: "import", label: "Import", icon: "import", needs: (can) => can.files },
      { page: "archived", label: "Archived", icon: "archive" },
      { page: "deleted", label: "Recently deleted", icon: "bin" },
    ],
  },
];

const LABELS: ReadonlyMap<string, string> = new Map(GROUPS.flatMap(({ pages }) => pages.map(({ page, label }) => [page, label])));

/** The groups of pages this build can offer. */
export function settingsGroups(can: Capabilities): SettingsGroup[] {
  return GROUPS.map(({ label, pages }) => ({ label, pages: pages.filter(({ needs }) => needs?.(can) ?? true) }));
}

export function isSettingsPage(page: string): page is SettingsPageName {
  return LABELS.has(page);
}

export function settingsLabel(page: SettingsPageName): string {
  return LABELS.get(page) ?? "";
}
