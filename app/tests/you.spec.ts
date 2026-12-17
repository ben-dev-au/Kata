// SPDX-License-Identifier: AGPL-3.0-or-later
// You gathers every setting, in one order on every device: your time,
// studying, the editor, how Kata looks and moves, sync and backups, and
// about.
import { expect, test, type Page } from "@playwright/test";

const top = (page: Page) => page.locator("[data-page][data-top]");

test("you_gathers_every_setting_in_order", async ({ page }) => {
  await page.goto("/?library=stacks");
  await expect(top(page)).toHaveAttribute("data-page", "home");
  await page.locator("[data-place=you]").first().click();
  await expect(top(page)).toHaveAttribute("data-page", "you");
  const phone = (page.viewportSize()?.width ?? 0) < 760;
  const headings = top(page).locator("section > h2:visible");
  await expect(headings).toHaveText([
    ...(phone ? ["Library"] : []),
    "Your time",
    "Study",
    "Editor",
    "Appearance",
    "Motion",
    "Sync and backups",
    "About",
  ]);
  const section = (name: string) => top(page).getByRole("region", { name });
  for (const label of ["Daily time", "Easy days", "Holidays"]) await expect(section("Your time")).toContainText(label);
  for (const label of ["Grading buttons", "Cards per session"]) await expect(section("Study")).toContainText(label);
  await expect(section("About").locator("[data-version]")).toHaveText("Kata 0.1.0");
  await expect(section("About")).toContainText("Free software under the GNU Affero General Public License, version 3 or later.");
});
