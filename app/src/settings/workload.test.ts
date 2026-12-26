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

test("a_holiday_that_couldnt_be_saved_says_it_wasnt", async () => {
  const { core, settings } = await loaded();
  vi.spyOn(core, "setSetting").mockRejectedValueOnce(new Error("locked"));
  expect(await settings.addHoliday("2027-01-04", "2027-01-08")).toBe(false);
  expect(await settings.addHoliday("2027-01-04", "2027-01-08")).toBe(true);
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

test("saves_the_study_settings_by_name", async () => {
  const { core, settings } = await loaded();
  expect(settings.workload).toMatchObject({ newPerDay: 20, earlyDays: 2, currentShare: 50, currentDays: 14, nearDays: 5 });
  await settings.setNumber("newPerDay", 30);
  await settings.setNumber("earlyDays", 0);
  await settings.setNumber("currentShare", 75);
  await settings.setNumber("currentDays", 7);
  await settings.setNumber("nearDays", 10);
  await settings.setNumber("finalDays", 3);
  await settings.setFinalCards("every_card");
  const saved = await core.workload();
  expect(saved).toMatchObject({ newPerDay: 30, earlyDays: 0, currentShare: 75, currentDays: 7, nearDays: 10, finalDays: 3, finalCards: "every_card" });
  expect(settings.workload).toEqual(saved);
});

test("a_failed_save_with_more_queued_ends_showing_what_is_saved", async () => {
  const { core, settings } = await loaded();
  const set = core.setSetting.bind(core);
  vi.spyOn(core, "setSetting")
    .mockImplementationOnce(async () => {
      await new Promise((r) => setTimeout(r, 20));
      throw new Error("database is locked");
    })
    .mockImplementation(set);
  // Chosen while the first save is still running.
  await Promise.all([settings.setDailyMinutes(15), settings.toggleEasyDay(1), settings.toggleEasyDay(2)]);
  const saved = await core.workload();
  expect(saved).toMatchObject({ dailyMinutes: null, easyDays: [1, 2] });
  expect(settings.workload).toEqual(saved);
  expect(settings.problem).toBe("Kata couldn't save that. Try again.");
  await settings.toggleEasyDay(3);
  expect((await core.workload()).easyDays).toEqual([1, 2, 3]);
});

test("a_choice_made_while_a_failed_save_reads_again_is_kept", async () => {
  const { core, settings } = await loaded();
  vi.spyOn(core, "setSetting").mockRejectedValueOnce(new Error("disk full"));
  const read = core.workload.bind(core);
  let reading: () => void = () => undefined;
  const held = new Promise<void>((go) => (reading = go));
  vi.spyOn(core, "workload").mockImplementationOnce(async () => {
    const found = await read();
    await held;
    return found;
  });
  const failed = settings.setDailyMinutes(15);
  // Wait for the read again to begin, then choose Monday while it waits.
  await vi.waitFor(() => expect(core.workload).toHaveBeenCalled());
  const monday = settings.toggleEasyDay(1);
  expect(settings.workload?.easyDays).toEqual([1]);
  reading();
  await Promise.all([failed, monday]);
  expect(settings.workload?.easyDays, "shown once the read lands").toEqual([1]);
  await settings.toggleEasyDay(2);
  expect((await core.workload()).easyDays).toEqual([1, 2]);
  expect(settings.workload).toEqual(await core.workload());
});

test("each_pages_failed_save_is_its_own", async () => {
  const { core, settings } = await loaded();
  vi.spyOn(core, "setSetting").mockRejectedValueOnce(new Error("locked"));
  // The second is saved, while the first, from Daily time, isn't.
  await Promise.all([settings.setDailyMinutes(15), settings.setArrival("tools", "straight")]);
  expect([settings.problem, settings.arrivalProblem]).toEqual(["Kata couldn't save that. Try again.", ""]);
  vi.spyOn(core, "setSetting").mockRejectedValueOnce(new Error("locked"));
  await settings.setArrival("tools", "drafts");
  await settings.setDailyMinutes(15);
  expect([settings.problem, settings.arrivalProblem]).toEqual(["", "Kata couldn't save that. Try again."]);
});

test("a_page_drawn_out_of_sight_leaves_what_is_shown", async () => {
  const { core, settings } = await loaded();
  vi.spyOn(core, "setSetting").mockRejectedValueOnce(new Error("locked"));
  await settings.setDailyMinutes(15);
  const opened = settings.open(false);
  expect(settings.workload).not.toBeNull();
  await opened;
  expect(settings.problem).not.toBe("");
});

test("a_read_that_a_save_overtakes_is_made_again", async () => {
  const { core, settings } = await loaded();
  let answer: () => void = () => undefined;
  const read = core.workload.bind(core);
  vi.spyOn(core, "workload").mockImplementationOnce(async () => {
    const before = await read();
    await new Promise<void>((done) => (answer = done));
    return before;
  });
  const opened = settings.load();
  await settings.addHoliday("2027-01-04", "2027-01-08");
  answer();
  await opened;
  expect(settings.workload?.holidays).toEqual([{ from: "2027-01-04", to: "2027-01-08" }]);
});

test("opening_a_page_forgets_an_old_problem_but_not_a_save_still_waiting", async () => {
  const { core, settings } = await loaded();
  vi.spyOn(core, "setSetting").mockRejectedValueOnce(new Error("locked"));
  await settings.setDailyMinutes(15);
  // Not shown yet, as when it failed after its page closed: kept for the page that opens.
  await settings.open();
  expect(settings.problem).not.toBe("");
  const gone = settings.saying("problem")();
  expect(settings.problem).not.toBe("");
  gone();
  expect(settings.problem).toBe("");
  const saving = settings.setDailyMinutes(30);
  const opened = settings.open();
  expect(settings.workload?.dailyMinutes).toBe(30);
  await Promise.all([saving, opened]);
  expect(settings.workload?.dailyMinutes).toBe(30);
});
