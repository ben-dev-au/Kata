// SPDX-License-Identifier: AGPL-3.0-or-later
// The stand-in's sync: off until a folder is chosen, never a path.
import { expect, test } from "vitest";
import { FakeCore, SCREENSHOT } from "./fake";

test("sync is off until a folder is chosen, and off again on this device only", async () => {
  const core = new FakeCore(SCREENSHOT);
  expect((await core.syncStatus()).state).toEqual({ kind: "off" });
  await core.syncNow();
  expect((await core.syncStatus()).state).toEqual({ kind: "off" });
  const chosen = await core.syncChoose();
  expect(chosen.state).toEqual({ kind: "synced" });
  expect(chosen.folder).toBe("Dropbox › Kata");
  expect(chosen.line).toBe("Synced just now");
  const off = await core.syncDeviceOnly();
  expect(off.state).toEqual({ kind: "off" });
  expect(off.folder).toBeNull();
  expect(off.line).toBe("Not syncing. This library is on this device only.");
});
