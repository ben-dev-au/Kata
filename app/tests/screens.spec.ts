// SPDX-License-Identifier: AGPL-3.0-or-later
// Screenshots of each shell (Home, Browse, Stats, You, the error screen),
// light and dark, at the phone and desktop sizes, in WebKit as on the Mac
// and iPhone. Saved only when KATA_SCREENS names a folder:
//   KATA_SCREENS=/some/folder pnpm exec playwright test screens
import { expect, test, type Page } from "@playwright/test";
import path from "node:path";

const folder = process.env["KATA_SCREENS"];
const BREAKPOINT = 760;

const SHELLS = [
  { name: "home", url: "/", place: "home", heading: "Home" },
  { name: "browse", url: "/", place: "browse", heading: "Browse" },
  { name: "stats", url: "/", place: "stats", heading: "Stats" },
  { name: "you", url: "/", place: "you", heading: "You" },
  { name: "error", url: "/?fail=locked", place: null, heading: null },
] as const;

async function show(page: Page, shell: (typeof SHELLS)[number]): Promise<void> {
  await page.goto(shell.url);
  if (shell.place === null) {
    await expect(page.locator("[data-open-error]")).toBeVisible();
  } else {
    const wide = (page.viewportSize()?.width ?? 0) >= BREAKPOINT;
    if (shell.place !== "home") {
      await page.locator(wide ? "[data-sidebar]" : "[data-tabs]").locator(`[data-place=${shell.place}]`).click();
    }
    const top = page.locator("[data-page][data-top]");
    await expect(top).toHaveAttribute("data-page", shell.place);
    await expect(top.getByRole("heading", { level: 1 })).toHaveText(shell.heading);
  }
  await page.evaluate(() => document.fonts.ready);
}

for (const scheme of ["light", "dark"] as const) {
  for (const shell of SHELLS) {
    test(`screenshot ${shell.name} ${scheme}`, async ({ page }, info) => {
      test.skip(folder === undefined, "set KATA_SCREENS to a folder to save screenshots");
      test.skip(!info.project.name.endsWith("-webkit"), "screenshots are taken in WebKit only");
      await page.emulateMedia({ colorScheme: scheme, reducedMotion: "reduce" });
      await show(page, shell);
      const size = info.project.name.replace("-webkit", "");
      await page.screenshot({ path: path.join(folder ?? "", `${shell.name}-${scheme}-${size}.png`), animations: "disabled" });
    });
  }
}
