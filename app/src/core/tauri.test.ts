// SPDX-License-Identifier: AGPL-3.0-or-later
import type { Channel } from "@tauri-apps/api/core";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { afterEach, expect, test, vi } from "vitest";
import { TauriCore } from "./tauri";

afterEach(() => clearMocks());

test("the_apps_hear_other_apps_on_one_channel", async () => {
  const opened: Channel<unknown>[] = [];
  mockIPC((command, args) => {
    if (command === "watch_library") opened.push((args as { onEvent: Channel<unknown> }).onEvent);
    return null;
  });
  const core = new TauriCore();
  const changed = vi.fn();
  const asked = vi.fn();
  core.onChangedElsewhere(changed);
  const stopAsking = core.onBrowseAsked(asked);
  await vi.waitFor(() => expect(opened).toHaveLength(1));
  const channel = opened[0];
  channel?.onmessage({ kind: "changed" });
  channel?.onmessage({ kind: "browse", query: "deck:Words", card: null });
  expect(changed).toHaveBeenCalledOnce();
  expect(asked).toHaveBeenCalledWith("deck:Words", null);
  stopAsking();
  channel?.onmessage({ kind: "browse", query: "again", card: null });
  expect(asked).toHaveBeenCalledOnce();
  expect(opened).toHaveLength(1);
});
