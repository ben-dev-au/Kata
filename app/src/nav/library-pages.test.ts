// SPDX-License-Identifier: AGPL-3.0-or-later
import { describe, expect, it } from "vitest";
import { DEMO_CAPABILITIES, EVERY_CAPABILITY } from "../core/api";
import { offeredPages } from "./library-pages";

describe("offeredPages", () => {
  it("offers every page where the build can do everything", () => {
    expect(offeredPages(EVERY_CAPABILITY).map((p) => p.page)).toEqual(["import", "archived", "deleted", "connections"]);
  });

  it("leaves out importing without files and Connections without a server", () => {
    expect(offeredPages(DEMO_CAPABILITIES).map((p) => p.page)).toEqual(["archived", "deleted"]);
  });

  it("leaves out only what is missing", () => {
    expect(offeredPages({ ...EVERY_CAPABILITY, connections: false }).map((p) => p.page)).toEqual(["import", "archived", "deleted"]);
    expect(offeredPages({ ...EVERY_CAPABILITY, files: false }).map((p) => p.page)).toEqual(["archived", "deleted", "connections"]);
  });
});
