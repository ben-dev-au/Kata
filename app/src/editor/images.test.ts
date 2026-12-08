// SPDX-License-Identifier: AGPL-3.0-or-later
// An image pasted, dropped or picked becomes a media file and a Markdown
// image naming it. One that can't go in a card says why (decision 53).
import { expect, test } from "vitest";
import { MAX_MEDIA_BYTES } from "../core/api";
import { FakeCore } from "../core/fake";
import { keepImage } from "./images";

const PNG = new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 1, 2, 3]);

test("an_image_becomes_a_media_file_named_by_its_content", async () => {
  const kept = await keepImage(new FakeCore({ specs: [] }), new File([PNG], "chart.png", { type: "image/png" }));
  expect(kept).toMatchObject({ ok: true });
  expect(kept.ok && kept.markdown).toMatch(/^!\[\]\(media\/[0-9a-f]{64}\.png\)$/);
});

test("an_svg_is_refused_with_a_reason", async () => {
  const svg = new File(['<svg xmlns="http://www.w3.org/2000/svg"><script>x()</script></svg>'], "logo.svg", { type: "image/svg+xml" });
  expect(await keepImage(new FakeCore({ specs: [] }), svg)).toEqual({ ok: false, why: "SVG images can't go in cards yet: they can carry scripts. Use PNG, JPEG, GIF or WebP." });
});

test("other_files_are_refused_by_what_they_hold", async () => {
  // Named as a PNG, but not one: the bytes decide.
  const text = new File(["just text"], "notes.png", { type: "image/png" });
  expect(await keepImage(new FakeCore({ specs: [] }), text)).toEqual({ ok: false, why: "Only PNG, JPEG, GIF and WebP images can go in cards." });
});

test("an_image_over_20_mb_is_refused_before_it_is_read", async () => {
  const big = new File([PNG], "huge.png", { type: "image/png" });
  Object.defineProperty(big, "size", { value: MAX_MEDIA_BYTES + 1 });
  expect(await keepImage(new FakeCore({ specs: [] }), big)).toEqual({ ok: false, why: "That image is over 20 MB." });
});

test("a_core_that_fails_says_to_try_again", async () => {
  const core = new FakeCore({ specs: [], failure: "locked" });
  expect(await keepImage(core, new File([PNG], "chart.png", { type: "image/png" }))).toEqual({ ok: false, why: "Kata couldn't keep that image. Try again." });
});
