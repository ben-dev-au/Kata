// SPDX-License-Identifier: AGPL-3.0-or-later
// When the core doesn't know the device's time zone, days run in UTC and a
// notice says so, naming the zone: never silently a few hours out.
import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, test, vi } from "vitest";
import { FakeCore, SCREENSHOT } from "../core/fake";
import { pinDeviceZone } from "../core/pinned-zone";
import { unknownZoneWords } from "./day";
import { Library } from "./library.svelte";
import ZoneNotice from "./ZoneNotice.svelte";

afterEach(() => {
  vi.restoreAllMocks();
});

test("the notice names the zone and says days run from midnight UTC", () => {
  expect(unknownZoneWords("Mars/Olympus_Mons")).toBe(
    "Kata doesn't know this device's time zone, Mars/Olympus_Mons, so your days run from midnight UTC. Check the time zone in the device's settings, or update Kata.",
  );
  expect(unknownZoneWords("")).toBe("Kata can't tell this device's time zone, so your days run from midnight UTC. Check the time zone in the device's settings, or update Kata.");
});

test("an unknown zone is said once it is read, and OK puts it away until another is", async () => {
  pinDeviceZone("Mars/Olympus_Mons");
  const library = new Library(new FakeCore(SCREENSHOT));
  const target = document.createElement("div");
  const shown = mount(ZoneNotice, { target, props: { library } });
  expect(target.querySelector("[data-zone-notice]")).toBeNull();
  await library.load();
  flushSync();
  expect(target.querySelector("[data-zone-notice]")?.textContent).toContain("Mars/Olympus_Mons");
  target.querySelector("button")?.click();
  flushSync();
  expect(target.querySelector("[data-zone-notice]")).toBeNull();
  pinDeviceZone("Etc/Unknown");
  await library.load();
  flushSync();
  expect(target.querySelector("[data-zone-notice]")?.textContent).toContain("can't tell");
  void unmount(shown);
});

test("the notice waits while the library couldn't be read, so the line saying so shows alone", async () => {
  pinDeviceZone("Mars/Olympus_Mons");
  const core = new FakeCore(SCREENSHOT);
  const library = new Library(core);
  const target = document.createElement("div");
  const shown = mount(ZoneNotice, { target, props: { library } });
  await library.load();
  flushSync();
  expect(target.querySelector("[data-zone-notice]")).not.toBeNull();
  const decks = vi.spyOn(core, "decks").mockRejectedValue(new Error("unreadable"));
  await library.load().catch(() => undefined);
  flushSync();
  expect(library.unread).toBe(true);
  expect(target.querySelector("[data-zone-notice]")).toBeNull();
  decks.mockRestore();
  await library.load();
  flushSync();
  expect(target.querySelector("[data-zone-notice]")?.textContent).toContain("Mars/Olympus_Mons");
  void unmount(shown);
});
