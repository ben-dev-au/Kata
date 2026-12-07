// SPDX-License-Identifier: AGPL-3.0-or-later
// CardHtml shows only sanitised HTML, never leaves the page through a
// link, and styles as links only the anchors that kept an address.
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, test } from "vitest";
import CardHtml from "./CardHtml.svelte";
import { MEDIA_NAME } from "./media";
import mediaNames from "./media-names.json";

let cleanup: (() => void)[] = [];
afterEach(() => {
  for (const undo of cleanup) undo();
  cleanup = [];
});

function show(html: string): HTMLElement {
  const target = document.createElement("div");
  document.body.append(target);
  const card = mount(CardHtml, { target, props: { html } });
  flushSync();
  cleanup.push(() => {
    void unmount(card);
    target.remove();
  });
  return target;
}

test("card_html_drops_what_ammonia_would, through the component", () => {
  const shown = show('<p>Hi</p><script>alert(1)</script><img src=x onerror=alert(1)><a href="javascript:alert(1)">tap</a>');
  expect(shown.querySelector("script")).toBeNull();
  expect(shown.querySelector("[onerror]")).toBeNull();
  expect(shown.querySelector("a")?.hasAttribute("href")).toBe(false);
  expect(shown.textContent).toContain("Hi");
});

test("a link never takes the page away", () => {
  const shown = show('<a href="https://example.com/">site</a>');
  const click = new MouseEvent("click", { bubbles: true, cancelable: true });
  shown.querySelector("a")?.dispatchEvent(click);
  expect(click.defaultPrevented).toBe(true);
});

test("an in-card link scrolls to its target in the same card", () => {
  const shown = show('<p><a href="#kata-fn1">1</a></p><ol><li id="kata-fn1">note</li></ol>');
  const target = shown.querySelector<HTMLElement>("#kata-fn1");
  let scrolled = false;
  if (target) target.scrollIntoView = () => (scrolled = true);
  const click = new MouseEvent("click", { bubbles: true, cancelable: true });
  shown.querySelector("a")?.dispatchEvent(click);
  expect(click.defaultPrevented).toBe(true);
  expect(scrolled).toBe(true);
});

test("only anchors with an address look like links", () => {
  const style = document.createElement("style");
  style.textContent = readFileSync(join(__dirname, "card.css"), "utf8");
  document.head.append(style);
  cleanup.push(() => style.remove());
  const shown = show('<p><a href="https://example.com/">kept</a> <a href="javascript:x">dropped</a></p>');
  const [kept, dropped] = [...shown.querySelectorAll("a")];
  expect(kept && getComputedStyle(kept).textDecorationLine).toBe("underline");
  expect(dropped && getComputedStyle(dropped).textDecorationLine).toBe("none");
  expect(dropped && getComputedStyle(dropped).cursor).toBe("text");
});

const NAME = `${"0123456789abcdef".repeat(4)}.png`;

test("media_paths_become_scheme_addresses", () => {
  const shown = show(`<p><img src="media/${NAME}" alt="chart"></p>`);
  const img = shown.querySelector("img");
  // A plain browser has no custom schemes: the address Windows and Android use.
  expect(img?.getAttribute("src")).toBe(`http://kata-media.localhost/${NAME}`);
  expect(img?.getAttribute("alt")).toBe("chart");
});

test("other_image_addresses_still_go", () => {
  // An address is read trimmed, so a name with spaces round it is the same image.
  for (const name of mediaNames.notNames.filter((n) => !MEDIA_NAME.test(n.trim()))) {
    const shown = show(`<img src="media/${name}" alt="a">`);
    expect(shown.querySelector("img")?.hasAttribute("src"), name).toBe(false);
  }
  for (const src of ["chart.png", NAME, `/media/${NAME}`, `./media/${NAME}`, `media/${NAME}#x`, "https://example.com/p.png", `kata-media://localhost/${NAME}`]) {
    const shown = show(`<img src="${src}" alt="a">`);
    expect(shown.querySelector("img")?.hasAttribute("src"), src).toBe(false);
  }
});

test("the_webview_agrees_with_the_core_on_names", () => {
  for (const name of mediaNames.names) expect(MEDIA_NAME.test(name), name).toBe(true);
  for (const name of mediaNames.notNames) expect(MEDIA_NAME.test(name), name).toBe(false);
});
