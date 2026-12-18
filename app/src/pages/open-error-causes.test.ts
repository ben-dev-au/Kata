// SPDX-License-Identifier: AGPL-3.0-or-later
import { describe, expect, it } from "vitest";
import { causeOf } from "./open-error-causes";

describe("causeOf", () => {
  it("speaks of the app in the app", () => {
    expect(causeOf("unknown", false)).toContain("Close Kata and open it again");
    expect(causeOf("locked", false)).toContain("Another copy of Kata");
  });

  it("never tells the demo's user to do what only the app's can", () => {
    for (const reason of ["newer", "locked", "damaged", "disk", "unknown"] as const) {
      const said = causeOf(reason, true);
      for (const appOnly of ["Update Kata", "folder", "Close Kata", "the disk"]) expect(said, reason).not.toContain(appOnly);
    }
  });

  it("speaks of the demo, not Kata, and says what a reload brings", () => {
    expect(causeOf("damaged", true)).toContain("so the demo can't read it");
    expect(causeOf("newer", true)).toContain("Reload the page to get the newer version");
  });

  it("speaks of a browser tab in the web demo, never of closing Kata or damage", () => {
    for (const reason of ["unknown", "locked"] as const) {
      const said = causeOf(reason, true);
      expect(said).not.toContain("Close Kata");
      expect(said).not.toContain("damaged");
      expect(said).toMatch(/reload/i);
    }
    expect(causeOf("unknown", true)).toContain("this browser");
  });
});
