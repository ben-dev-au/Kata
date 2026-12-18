// SPDX-License-Identifier: AGPL-3.0-or-later
import { describe, expect, it } from "vitest";
import { chooseCore } from "./choose";

function at(search: string): Window {
  return { location: { search } } as unknown as Window;
}

describe("chooseCore's made-up core", () => {
  it("can do everything by default", async () => {
    expect((await chooseCore(at(""))).capabilities).toEqual({ sync: true, files: true, connections: true, formatters: ["rustfmt", "clang"] });
  });

  it("acts as the web demo with ?build=demo, so its screens can be seen without building it", async () => {
    expect((await chooseCore(at("?build=demo"))).capabilities).toEqual({ sync: false, files: false, connections: false, formatters: [] });
  });
});
