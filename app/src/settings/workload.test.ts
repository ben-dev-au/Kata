// SPDX-License-Identifier: AGPL-3.0-or-later
// "Your time" saves each change as it's made, in the order made, and reads
// the library again when a save fails.
import { expect, test, vi } from "vitest";
import { FakeCore } from "../core/fake";
import { WorkloadSettings } from "./workload.svelte";

async function loaded(core = new FakeCore({ specs: [] })): Promise<{ core: FakeCore; settings: WorkloadSettings }> {
  const settings = new WorkloadSettings(core);
  await settings.load();
  return { core, settings };
}

test("reads_the_library_and_saves_each_change", async () => {
  const { core, settings } = await loaded();
  expect(settings.workload?.dailyMinutes).toBeNull();
  await settings.setDailyMinutes(15);
  await settings.toggleEasyDay(7);
  await settings.toggleEasyDay(6);
  await settings.addHoliday("2027-01-04", "2027-01-08");
  const saved = await core.workload();
  expect([saved.dailyMinutes, saved.easyDays, saved.holidays]).toEqual([15, [6, 7], [{ from: "2027-01-04", to: "2027-01-08" }]]);
  expect(settings.workload).toEqual(saved);
  await settings.toggleEasyDay(7);
  await settings.removeHoliday({ from: "2027-01-04", to: "2027-01-08" });
  await settings.setDailyMinutes(null);
  expect(await core.workload()).toMatchObject({ dailyMinutes: null, easyDays: [6], holidays: [] });
});

test("changes_made_quickly_land_in_order", async () => {
  const { core, settings } = await loaded();
  const writes = [settings.setDailyMinutes(5), settings.setDailyMinutes(30), settings.toggleEasyDay(1), settings.toggleEasyDay(2)];
  expect(settings.workload).toMatchObject({ dailyMinutes: 30, easyDays: [1, 2] });
  await Promise.all(writes);
  expect(await core.workload()).toMatchObject({ dailyMinutes: 30, easyDays: [1, 2] });
});

test("a_holiday_ending_before_it_starts_is_refused_without_a_save", async () => {
  const { core, settings } = await loaded();
  const set = vi.spyOn(core, "setSetting");
  expect(await settings.addHoliday("2027-01-08", "2027-01-04")).toBe(false);
  expect(set).not.toHaveBeenCalled();
});

test("a_failed_save_says_so_and_shows_what_is_saved", async () => {
  const { core, settings } = await loaded();
  vi.spyOn(core, "setSetting").mockRejectedValueOnce(new Error("disk full"));
  await settings.setDailyMinutes(20);
  expect(settings.problem).toBe("Kata couldn't save that. Try again.");
  expect(settings.workload?.dailyMinutes).toBeNull();
  await settings.setDailyMinutes(20);
  expect(settings.problem).toBe("");
  expect((await core.workload()).dailyMinutes).toBe(20);
});
