// SPDX-License-Identifier: AGPL-3.0-or-later
import { flushSync } from "svelte";
import { expect, test } from "vitest";
import { Router } from "./router.svelte";

test("push and back move through a stack over the place's page", () => {
  const router = new Router();
  expect(router.place).toBe("home");
  expect(router.current.page).toBe("home");
  expect(router.depth).toBe(0);
  router.push("deck", { id: "a" });
  router.push("deck", { id: "b" });
  expect(router.depth).toBe(2);
  expect(router.current.params).toEqual({ id: "b" });
  expect(router.back()).toBe(true);
  expect(router.current.params).toEqual({ id: "a" });
  expect(router.back()).toBe(true);
  expect(router.back()).toBe(false);
  expect(router.current.page).toBe("home");
});

test("a place resets the stack, and the same place at its root keeps its page", () => {
  const router = new Router();
  const home = router.current;
  router.go("home");
  expect(router.current).toBe(home);
  router.push("deck", { id: "a" });
  router.go("browse");
  expect(router.entries.map((e) => e.page)).toEqual(["browse"]);
  router.go("home");
  expect(router.current).not.toBe(home);
});

test("opening a page over a place keeps that place's page when already at its root", () => {
  const router = new Router();
  const home = router.current;
  router.open("home", "deck", { id: "a" });
  expect(router.entries.map((e) => e.page)).toEqual(["home", "deck"]);
  // Home isn't drawn again, so it keeps where it was scrolled.
  expect(router.entries[0]).toBe(home);
  // From deeper in, or another place, the place starts afresh.
  router.open("home", "deck", { id: "b" });
  expect(router.entries.map((e) => e.page)).toEqual(["home", "deck"]);
  expect(router.current.params).toEqual({ id: "b" });
  router.go("browse");
  router.open("home", "deck", { id: "c" });
  expect(router.entries[0]?.page).toBe("home");
  expect(router.entries[0]).not.toBe(home);
});

test("back gives focus back to the control that opened the page", async () => {
  const router = new Router();
  const opener = document.createElement("button");
  document.body.append(opener);
  router.push("deck", { id: "a" }, opener);
  expect(router.lastMove).toBe("push");
  router.back();
  expect(router.lastMove).toBe("back");
  flushSync();
  await new Promise((resolve) => setTimeout(resolve, 0));
  expect(document.activeElement).toBe(opener);
  opener.remove();
});

/** Home's page as drawn: a list of deck buttons, each showing its due count. */
function drawHome(due: number): HTMLElement {
  const page = document.createElement("section");
  page.innerHTML = `<button data-deck="a" data-due="1">A</button><button data-deck="b" data-due="${String(due)}">B</button>`;
  document.body.append(page);
  return page;
}

test("back after a place's pages come back focuses its opener as drawn again", async () => {
  const router = new Router();
  let home = drawHome(3);
  const opener = home.querySelector<HTMLElement>("[data-deck=b]");
  router.push("deck", { id: "b" }, opener);
  router.go("settings");
  // Its pages left the screen, so they are drawn afresh when it comes back.
  home.remove();
  expect(router.returnToPrevious()).toBe(true);
  home = drawHome(4);
  router.back();
  flushSync();
  await new Promise((resolve) => setTimeout(resolve, 0));
  expect(document.activeElement).toBe(home.querySelector("[data-deck=b]"));
  home.remove();
});

test("an opener drawn again in another's place is not focused: the page's title is", async () => {
  const router = new Router();
  let home = drawHome(3);
  router.push("deck", { id: "a" }, home.querySelector<HTMLElement>("[data-deck=a]"));
  router.go("settings");
  home.remove();
  router.returnToPrevious();
  // Deck a is gone; b is drawn where it was.
  home = document.createElement("section");
  home.dataset["top"] = "";
  home.innerHTML = `<h1 tabindex="-1">Home</h1><button data-deck="b" data-due="1">B</button>`;
  document.body.append(home);
  router.back();
  flushSync();
  await new Promise((resolve) => setTimeout(resolve, 0));
  expect(document.activeElement).toBe(home.querySelector("h1"));
  home.remove();
});

test("an opener with nothing to know it by is not taken for what is drawn in its place", async () => {
  const router = new Router();
  let home = document.createElement("section");
  home.innerHTML = `<button class="more">More</button>`;
  document.body.append(home);
  router.push("deck", { id: "a" }, home.querySelector<HTMLElement>("button"));
  router.go("settings");
  home.remove();
  router.returnToPrevious();
  // Another button, just as bare, is drawn where it was.
  home = document.createElement("section");
  home.dataset["top"] = "";
  home.innerHTML = `<button class="more">Delete</button><h1 tabindex="-1">Home</h1>`;
  document.body.append(home);
  router.back();
  flushSync();
  await new Promise((resolve) => setTimeout(resolve, 0));
  expect(document.activeElement).toBe(home.querySelector("h1"));
  home.remove();
});

test("a page closed by back is kept, leaving, until forgotten", () => {
  const router = new Router();
  router.push("deck", { id: "a" });
  const deck = router.current;
  router.back();
  expect(router.leaving).toEqual([deck]);
  expect(router.rendered.map((e) => e.page)).toEqual(["home", "deck"]);
  expect(router.current.page).toBe("home");
  router.forget(deck.key);
  expect(router.rendered.map((e) => e.page)).toEqual(["home"]);
});

test("choosing a place drops pages still leaving", () => {
  const router = new Router();
  router.push("deck", { id: "a" });
  router.back();
  router.go("stats");
  expect(router.leaving).toEqual([]);
  expect(router.rendered.map((e) => e.page)).toEqual(["stats"]);
});

test("a_hold_refuses_leaving_until_it_lets_go", () => {
  const router = new Router();
  router.push("editor", { deck: "d" });
  let retry: (() => void) | null = null;
  const release = router.hold((again) => {
    retry = again;
    return false;
  });
  router.go("browse");
  expect(router.back()).toBe(false);
  expect(router.current.page).toBe("editor");
  release();
  (retry as (() => void) | null)?.();
  expect(router.current.page).toBe("home");
  router.push("editor", { deck: "d" });
  router.go("browse");
  expect(router.place).toBe("browse");
});

test("settings goes back to the screen it was chosen from, with its open pages", () => {
  const router = new Router();
  router.open("home", "deck", { id: "a" });
  const left = router.entries;
  expect(router.previous).toBeNull();
  router.go("settings");
  expect(router.previous).toMatchObject({ page: "deck", params: { id: "a" } });
  expect(router.returnToPrevious()).toBe(true);
  expect(router.place).toBe("home");
  expect(router.entries).toEqual(left);
  expect(router.previous).toBeNull();
  // Chosen with nothing before it to go back to (already there), it offers none.
  router.go("settings");
  router.go("browse");
  router.go("settings");
  expect(router.previous).toMatchObject({ page: "browse" });
  router.go("settings");
  expect(router.previous).toMatchObject({ page: "browse" });
});

test("going back from settings asks the holds first", () => {
  const router = new Router();
  router.go("settings");
  let letGo = (): void => undefined;
  const stop = router.hold((retry) => {
    letGo = retry;
    return false;
  });
  expect(router.returnToPrevious()).toBe(false);
  expect(router.place).toBe("settings");
  stop();
  letGo();
  expect(router.place).toBe("home");
});

test("a page still sliding away keeps the page it was opened over", () => {
  const router = new Router();
  router.push("deck", { id: "a" });
  router.push("card", { id: "c" });
  router.push("editor", { id: "c" });
  const [home, deck, card, editor] = router.entries;
  // Twice, before either has finished sliding.
  router.back();
  router.back();
  expect(editor?.over).toBe(card);
  expect(card?.over).toBe(deck);
  expect(deck?.over).toBe(home);
  expect(home?.over).toBeNull();
});
