// SPDX-License-Identifier: AGPL-3.0-or-later
// The library's own pages, opened over You: Archived (decision 113) and
// Recently deleted (decision 122). The Mac's sidebar foot lists them, and
// You does on a phone.
import type { IconName } from "./Icon.svelte";
import type { Router } from "./router.svelte";

export interface LibraryPage {
  readonly page: "archived" | "deleted";
  readonly label: string;
  readonly icon: IconName;
  readonly open: (router: Router, from: HTMLElement) => void;
}

export const LIBRARY_PAGES: readonly LibraryPage[] = [
  { page: "archived", label: "Archived", icon: "archive", open: (router, from) => router.open("you", "archived", {}, from) },
  { page: "deleted", label: "Recently deleted", icon: "bin", open: (router, from) => router.open("you", "deleted", {}, from) },
];
