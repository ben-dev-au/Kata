// SPDX-License-Identifier: AGPL-3.0-or-later
// The card list tells screen readers when it has loaded, and shows an
// error only for the list it is showing now.
import { flushSync, mount, unmount } from "svelte";
import { expect, test } from "vitest";
import type { BrowsePage } from "../core/api";
import CardList from "./CardList.svelte";
import type { PageSource } from "./pages";

const ONE_ROW: BrowsePage = { total: 1, next: null, rows: [{ id: "c1", deck: "d", kind: "basic", front: "Q", state: "new", draft: null, due: null, studied: null, added: 0, known: null, suspended: false }] };

const NO_ROWS: BrowsePage = { total: 0, next: null, rows: [] };

/** A source that answers `page` at once. */
function answering(page: BrowsePage = ONE_ROW): PageSource {
  return { after: () => Promise.resolve(page), at: () => Promise.resolve(page) };
}

/** A source whose reads fail when the test says. */
function failing(): PageSource & { fail: () => void } {
  let fail: () => void = () => undefined;
  const read = () =>
    new Promise<BrowsePage>((_, reject) => {
      fail = () => {
        reject(new Error("unreadable"));
      };
    });
  return { after: read, at: read, fail: () => fail() };
}

test("the_list_is_not_busy_once_its_first_page_comes_even_empty", async () => {
  const target = document.createElement("div");
  const app = mount(CardList, { target, props: { source: answering(NO_ROWS), changes: 0, label: "Cards", onopen: () => undefined } });
  await expect.poll(() => target.querySelector("[data-card-list]")?.getAttribute("aria-busy")).toBe("false");
  await unmount(app);
});

test("a_failure_from_a_list_no_longer_shown_is_not_reported", async () => {
  const old = failing();
  let source = $state<PageSource>(old);
  let failed = $state(false);
  const target = document.createElement("div");
  const app = mount(CardList, {
    target,
    props: {
      get source() {
        return source;
      },
      changes: 0,
      label: "Cards",
      onopen: () => undefined,
      get failed() {
        return failed;
      },
      set failed(value: boolean) {
        failed = value;
      },
    },
  });
  // The first list asks for its rows; then a new search replaces it.
  flushSync();
  await new Promise((resolve) => setTimeout(resolve, 0));
  source = answering();
  flushSync();
  await expect.poll(() => target.querySelector("[data-card]")).not.toBeNull();
  old.fail();
  await new Promise((resolve) => setTimeout(resolve, 20));
  expect(failed).toBe(false);
  await unmount(app);
});

test("a_list_whose_first_read_fails_is_not_left_busy", async () => {
  const source = failing();
  const target = document.createElement("div");
  const app = mount(CardList, { target, props: { source, changes: 0, label: "Cards", onopen: () => undefined } });
  flushSync();
  await new Promise((resolve) => setTimeout(resolve, 0));
  expect(target.querySelector("[data-card-list]")?.getAttribute("aria-busy")).toBe("true");
  source.fail();
  await expect.poll(() => target.querySelector("[data-card-list]")?.getAttribute("aria-busy")).toBe("false");
  await unmount(app);
});

test("a_list_read_again_after_a_failure_is_busy_until_it_answers", async () => {
  const old = failing();
  let source = $state<PageSource>(old);
  const target = document.createElement("div");
  const app = mount(CardList, {
    target,
    props: {
      get source() {
        return source;
      },
      changes: 0,
      label: "Cards",
      onopen: () => undefined,
    },
  });
  flushSync();
  await new Promise((resolve) => setTimeout(resolve, 0));
  old.fail();
  await expect.poll(() => target.querySelector("[data-card-list]")?.getAttribute("aria-busy")).toBe("false");
  // A new search, whose first page hasn't come yet.
  source = failing();
  flushSync();
  await new Promise((resolve) => setTimeout(resolve, 0));
  expect(target.querySelector("[data-card-list]")?.getAttribute("aria-busy")).toBe("true");
  await unmount(app);
});
