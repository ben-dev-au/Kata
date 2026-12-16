// SPDX-License-Identifier: AGPL-3.0-or-later
// The lines Connections offers to copy, to start the kata command from an
// assistant.

/** `text` as one word to a POSIX shell: as it is when nothing in it is special, else in single quotes. */
function shellWord(text: string): string {
  return /^[\w@%+=:,./-]+$/.test(text) ? text : `'${text.replaceAll("'", "'\\''")}'`;
}

/** Claude Desktop's settings: JSON keeps the path whole as it is. */
export function desktopSettings(command: string): string {
  return JSON.stringify({ mcpServers: { kata: { command, args: ["mcp"] } } }, null, 2);
}

/** The line that adds Kata to Claude Code, typed in a terminal. */
export function claudeCodeLine(command: string): string {
  return `claude mcp add kata -- ${shellWord(command)} mcp`;
}
