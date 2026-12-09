// SPDX-License-Identifier: AGPL-3.0-or-later
// A study setting changed on You reaches what Home says is ready, without
// waiting for the window to be focused again.
import { expect, test, vi } from "vitest";
import { FakeCore } from "../core/fake";
import { todayInfo } from "../nav/day";
import { mountApp, reduceMotion } from "../test-app";

reduceMotion();

test("more new cards a day are ready on Home once saved", async () => {
  const core = new FakeCore({ specs: [{ name: "Words", collection: null, cards: 10, due: 0, mastered: 0, reviewedToday: 0 }] });
  await core.setSetting("new_per_day", "5");
  // The day's five new cards are begun: nothing more is ready.
  const page = await core.study({ scope: { kind: "all" }, mode: "flip", day: todayInfo(), cards: null }, null, 50);
  for (const asked of page.prompts) {
    await core.review(asked.view.prompt, "easy", "flip", 5_000);
  }
  const app = await mountApp(core);
  const ready = () => app.target.querySelector("[data-page=home] [data-ready]")?.textContent ?? "";
  await vi.waitFor(() => expect(ready()).toContain("Nothing due"));
  app.target.querySelector<HTMLElement>("[data-place=you]")?.click();
  await vi.waitFor(() => expect(app.top().dataset["page"]).toBe("you"));
  const choices = await vi.waitFor(() => {
    const group = app.top().querySelector<HTMLElement>("[data-setting=newPerDay]");
    if (!group) throw new Error("not read yet");
    return group;
  });
  app.button(choices, "10").click();
  await vi.waitFor(async () => expect((await core.workload()).newPerDay).toBe(10));
  app.target.querySelector<HTMLElement>("[data-place=home]")?.click();
  await vi.waitFor(() => expect(ready()).toContain("5 cards"));
  app.close();
});
