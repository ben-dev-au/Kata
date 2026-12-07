// SPDX-License-Identifier: AGPL-3.0-or-later
// The form's name rule agrees with the core's on every shared case
// (`name-cases.json`, which the core's own tests read too).
import { expect, test } from "vitest";
import cases from "./name-cases.json";
import { FakeCore } from "./fake";
import { nameProblem, trimmedName } from "./names";

test.each(cases)("the name $text", async (c) => {
  expect(nameProblem(c.text)).toBe(c.problem ?? null);
  const core = new FakeCore({ specs: [] });
  if (c.name === undefined) {
    await expect(core.createCollection(c.text)).rejects.toMatchObject({ detail: { kind: "badName", reason: c.problem } });
  } else {
    const id = await core.createCollection(c.text);
    expect((await core.collections()).find((k) => k.id === id)?.name).toBe(c.name);
  }
});

test("a_long_gap_inside_a_name_is_trimmed_quickly", () => {
  const name = `a${" ".repeat(100_000)}b`;
  const start = performance.now();
  expect(trimmedName(` ${name}\u3000`)).toBe(name);
  // Matching from each place in the gap took seconds.
  expect(performance.now() - start).toBeLessThan(200);
});
