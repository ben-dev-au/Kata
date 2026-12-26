// SPDX-License-Identifier: AGPL-3.0-or-later
// Settings › Connections over the made-up library: turning the local server on,
// the key shown, copied and renewed, addresses let in without it, how
// assistants' cards arrive, and the lines that set up an assistant.
import { expect, test, type Locator, type Page } from "@playwright/test";
import { openTopic } from "./open-settings";

interface Fake {
  connections(): Promise<{ on: boolean; port: number; key: string; allowed: string[] } | null>;
  takePort(port: number): void;
  slowWrites(ms: number): void;
  failWorkloadReads(fail: boolean): void;
  setConnections(on: boolean, port: number, allowed: string[]): Promise<unknown>;
  workload(): Promise<{ assistantCards: string; toolCards: string }>;
}

function top(page: Page): Locator {
  return page.locator("[data-page][data-top]");
}

function fake<T>(page: Page, read: (fake: Fake) => Promise<T>): Promise<T> {
  return page.evaluate(`(${read.toString()})(window.kataFake)`) as Promise<T>;
}

/** What the page has put on the clipboard, newest last. */
async function copied(page: Page): Promise<string[]> {
  return page.evaluate(() => (window as unknown as { copied: string[] }).copied);
}

async function openConnections(page: Page, first?: () => Promise<unknown>): Promise<Locator> {
  await page.addInitScript(() => {
    const w = window as unknown as { copied: string[] };
    w.copied = [];
    Object.defineProperty(navigator, "clipboard", {
      configurable: true,
      value: { writeText: (text: string) => (w.copied.push(text), Promise.resolve()) },
    });
  });
  await page.goto("/");
  await expect(page.locator("[data-page=home] [data-deck]").first()).toBeVisible();
  await first?.();
  await openTopic(page, "connections");
  await expect(top(page).getByRole("heading", { level: 1 })).toHaveText("Connections");
  return top(page);
}

test("turning_connections_on_shows_the_address_and_key", async ({ page }) => {
  const screen = await openConnections(page);
  const switchOn = screen.getByRole("switch", { name: "Let other apps use Kata" });
  await expect(switchOn).toHaveAttribute("aria-checked", "false");
  await expect(switchOn).toContainText("Off");
  await expect(screen.locator("[data-key]")).toBeHidden();
  await switchOn.click();
  await expect(switchOn).toHaveAttribute("aria-checked", "true");
  await expect(screen.locator("[data-connections-state]")).toHaveText("On, at 127.0.0.1:8765");
  expect((await fake(page, (f) => f.connections()))?.on).toBe(true);
  const key = (await fake(page, (f) => f.connections()))?.key ?? "";
  await expect(screen.locator("[data-key]")).not.toContainText(key);
  await screen.getByRole("button", { name: "Show key" }).click();
  await expect(screen.locator("[data-key]")).toHaveText(key);
  await switchOn.click();
  await expect(switchOn).toContainText("Off");
});

test("the_key_copies_and_renews", async ({ page }) => {
  const screen = await openConnections(page);
  await screen.getByRole("switch", { name: "Let other apps use Kata" }).click();
  const before = (await fake(page, (f) => f.connections()))?.key ?? "";
  await screen.getByRole("button", { name: "Copy key" }).click();
  expect(await copied(page)).toEqual([before]);
  await expect(screen.getByRole("button", { name: "Copy key" })).toContainText("Copied");
  await screen.getByRole("button", { name: "New key" }).click();
  await expect.poll(async () => (await fake(page, (f) => f.connections()))?.key).not.toBe(before);
  const after = (await fake(page, (f) => f.connections()))?.key ?? "";
  await screen.getByRole("button", { name: "Show key" }).click();
  await expect(screen.locator("[data-key]")).toHaveText(after);
});

test("an_address_is_added_and_removed", async ({ page }) => {
  const screen = await openConnections(page);
  const address = screen.getByRole("textbox", { name: "Web address" });
  await address.fill("not an address");
  await screen.getByRole("button", { name: "Add address" }).click();
  await expect(screen.locator("[data-address-problem]")).toContainText("isn't a web address");
  await address.fill("https://example.com");
  await screen.getByRole("button", { name: "Add address" }).click();
  await expect(screen.locator("[data-allowed] li")).toHaveText(["https://example.comRemove"]);
  await expect(address).toHaveValue("");
  expect((await fake(page, (f) => f.connections()))?.allowed).toEqual(["https://example.com"]);
  await screen.getByRole("button", { name: "Remove https://example.com" }).click();
  await expect(screen.locator("[data-allowed] li")).toHaveCount(0);
  expect((await fake(page, (f) => f.connections()))?.allowed).toEqual([]);
});

test("assistants_cards_arrive_as_chosen_and_the_setup_lines_copy", async ({ page }) => {
  const screen = await openConnections(page);
  const assistants = screen.getByRole("group", { name: "Cards from assistants" });
  await expect(assistants.getByRole("button", { name: "As drafts" })).toHaveAttribute("aria-pressed", "true");
  await assistants.getByRole("button", { name: "Straight in" }).click();
  await expect.poll(async () => (await fake(page, (f) => f.workload())).assistantCards).toBe("straight");
  await screen.getByRole("button", { name: "Copy the Claude Desktop settings" }).click();
  const desktop = JSON.parse((await copied(page)).at(-1) ?? "") as { mcpServers: { kata: { command: string; args: string[] } } };
  expect(desktop.mcpServers.kata).toEqual({ command: "/Users/someone/.local/bin/kata", args: ["mcp"] });
  await screen.getByRole("button", { name: "Copy the Claude Code line" }).click();
  expect((await copied(page)).at(-1)).toBe("claude mcp add kata -- /Users/someone/.local/bin/kata mcp");
  await screen.getByRole("button", { name: "Install the kata command" }).click();
  await expect(screen.locator("[data-installed]")).toHaveText("Installed at /Users/someone/.local/bin/kata.");
});

test("the_port_offers_to_change_only_when_it_differs", async ({ page }) => {
  const connections = await openConnections(page);
  const port = connections.getByRole("spinbutton", { name: "Port" });
  await port.fill("8766");
  await expect(connections.getByRole("button", { name: "Use port 8766" })).toBeVisible();
  await port.fill("8765");
  await expect(connections.getByRole("button", { name: /^Use port/ })).toHaveCount(0);
  await port.fill("");
  await expect(connections.getByRole("button", { name: /^Use port/ })).toHaveCount(0);
});

test("a_port_another_app_holds_names_the_likely_one", async ({ page }) => {
  const screen = await openConnections(page);
  await fake(page, (f) => Promise.resolve(f.takePort(8765)));
  await screen.getByRole("switch", { name: "Let other apps use Kata" }).click();
  await expect(screen.locator("[data-connections-state]")).toHaveText(
    "Port 8765 is in use by another app, perhaps Anki with AnkiConnect. Quit it, or choose another port below.",
  );
  // Anki is named only on its own port.
  await fake(page, (f) => Promise.resolve(f.takePort(9000)));
  await screen.getByRole("spinbutton", { name: "Port" }).fill("9000");
  await screen.getByRole("button", { name: "Use port 9000" }).click();
  await expect(screen.locator("[data-connections-state]")).toHaveText(
    "Port 9000 is in use by another app. Quit it, or choose another port below.",
  );
});

test("two_removes_at_once_remove_both", async ({ page }) => {
  const screen = await openConnections(page, () => fake(page, (f) => f.setConnections(false, 8765, ["https://a.example", "https://b.example"])));
  await fake(page, (f) => Promise.resolve(f.slowWrites(300)));
  await screen.getByRole("button", { name: "Remove https://a.example" }).click();
  await screen.getByRole("button", { name: "Remove https://b.example" }).click();
  await expect(screen.locator("[data-allowed] li")).toHaveCount(0);
  expect((await fake(page, (f) => f.connections()))?.allowed).toEqual([]);
});

test("new_cards_settings_that_cant_be_read_say_so_and_try_again", async ({ page }) => {
  const screen = await openConnections(page, () => fake(page, (f) => Promise.resolve(f.failWorkloadReads(true))));
  await expect(screen.locator("[data-arrivals-failed]")).toContainText("couldn't be read");
  await expect(screen.getByRole("group", { name: "Cards from assistants" })).toHaveCount(0);
  await fake(page, (f) => Promise.resolve(f.failWorkloadReads(false)));
  await screen.getByRole("button", { name: "Try again" }).click();
  await expect(screen.getByRole("group", { name: "Cards from assistants" }).getByRole("button", { name: "As drafts" })).toHaveAttribute("aria-pressed", "true");
});

test("connections_paused_by_another_library_say_so", async ({ page }) => {
  const pause = () =>
    page.evaluate(() => {
      const { kataFake } = window as unknown as { kataFake: { connections(): Promise<object | null> } };
      const read = kataFake.connections.bind(kataFake);
      kataFake.connections = async () => ({ ...(await read()), on: true, state: "off" });
    });
  const connections = await openConnections(page, pause);
  await expect(connections.getByRole("switch", { name: "Let other apps use Kata" })).toHaveAttribute("aria-checked", "true");
  await expect(connections.locator("[data-connections-state]")).toHaveText("Paused while another library, or another copy of Kata, is open.");
  if ((page.viewportSize()?.width ?? 0) < 760) {
    await top(page).getByRole("button", { name: "Back to Settings" }).click();
    await expect(top(page).locator("[data-page-link=connections] [data-topic-now]")).toHaveText("Paused");
  }
});

test("an_address_or_port_typed_while_a_change_saves_is_kept", async ({ page }) => {
  const connections = await openConnections(page);
  await page.evaluate(() => {
    const w = window as unknown as { letGo: () => void; kataFake: { setConnections(...args: unknown[]): Promise<unknown> } };
    const save = w.kataFake.setConnections.bind(w.kataFake);
    const held = new Promise<void>((done) => (w.letGo = done));
    w.kataFake.setConnections = async (...args) => {
      await held;
      return save(...args);
    };
  });
  const [address, port] = [connections.getByLabel("Web address"), connections.getByLabel("Port")];
  await address.fill("https://one.example");
  await connections.getByRole("button", { name: "Add address" }).click();
  await address.fill("https://two.example");
  await port.fill("9100");
  await page.evaluate(() => (window as unknown as { letGo: () => void }).letGo());
  await expect(connections.locator("[data-allowed] li")).toHaveCount(1);
  await expect(address).toHaveValue("https://two.example");
  await expect(port).toHaveValue("9100");
});

test("a_port_typed_back_while_another_saves_is_kept", async ({ page }) => {
  const connections = await openConnections(page);
  await page.evaluate(() => {
    const w = window as unknown as { letGo: () => void; kataFake: { setConnections(...args: unknown[]): Promise<unknown> } };
    const save = w.kataFake.setConnections.bind(w.kataFake);
    const held = new Promise<void>((done) => (w.letGo = done));
    w.kataFake.setConnections = async (...args) => {
      await held;
      return save(...args);
    };
  });
  const port = connections.getByLabel("Port");
  const before = await port.inputValue();
  await port.fill("9100");
  await connections.getByRole("button", { name: "Use port 9100" }).click();
  await port.fill(before);
  await page.evaluate(() => (window as unknown as { letGo: () => void }).letGo());
  // Offered only once the new port is the one in use.
  await expect(connections.getByRole("button", { name: `Use port ${before}` })).toBeVisible();
  await expect(port).toHaveValue(before);
});
