// SPDX-License-Identifier: AGPL-3.0-or-later
import { expect, test } from "vitest";
import { claudeCodeLine } from "./setup-lines";

test("the command's path is one word to a shell, whatever it holds", () => {
  expect(claudeCodeLine("/Users/someone/.local/bin/kata")).toBe("claude mcp add kata -- /Users/someone/.local/bin/kata mcp");
  expect(claudeCodeLine("/Users/Jane Doe/.local/bin/kata")).toBe("claude mcp add kata -- '/Users/Jane Doe/.local/bin/kata' mcp");
  expect(claudeCodeLine("/Users/O'Neil/bin/kata")).toBe("claude mcp add kata -- '/Users/O'\\''Neil/bin/kata' mcp");
  expect(claudeCodeLine("/tmp/$HOME/kata")).toBe("claude mcp add kata -- '/tmp/$HOME/kata' mcp");
});
