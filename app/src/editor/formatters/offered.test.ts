// SPDX-License-Identifier: AGPL-3.0-or-later
import { describe, expect, it } from "vitest";
import { offeredTools, type Tools } from "./index";

const tools: Tools = {
  rustfmt: () => Promise.resolve({ kind: "formatted", code: "" }),
  clang: () => Promise.resolve(new Uint8Array()),
};

describe("offeredTools", () => {
  it("keeps the tools the build has", () => {
    const kept = offeredTools(tools, ["rustfmt", "clang"]);
    expect(kept.rustfmt).toBe(tools.rustfmt);
    expect(kept.clang).toBe(tools.clang);
  });

  it("leaves out the ones it lacks, so formatting says why not", () => {
    expect(offeredTools(tools, [])).toEqual({});
    expect(Object.keys(offeredTools(tools, ["clang"]))).toEqual(["clang"]);
  });
});
