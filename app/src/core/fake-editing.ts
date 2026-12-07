// SPDX-License-Identifier: AGPL-3.0-or-later
// The editor's rules for the made-up core, as the core keeps them: field
// sizes, seen stamps, images and deck code languages.
import { CoreError, MAX_FIELD_BYTES, MAX_LANGUAGE, MAX_MEDIA_BYTES, type CardEdit, type CardInput, type FieldName } from "./api";

const encoder = new TextEncoder();
const SEEN = /^[0-9a-f]{56}$/;
const LANGUAGE = new RegExp(`^[a-z0-9+#_-]{0,${String(MAX_LANGUAGE)}}$`);

function tooLarge(field: FieldName): CoreError {
  return new CoreError({ kind: "tooLarge", field });
}

function fits(field: FieldName, texts: readonly string[] | undefined): void {
  if (texts && texts.reduce((sum, t) => sum + encoder.encode(t).length, 0) > MAX_FIELD_BYTES) {
    throw tooLarge(field);
  }
}

/** Refuse a card with a field past `MAX_FIELD_BYTES`, by the field's name. */
export function checkCard(card: CardInput): void {
  fits("front", [card.front]);
  fits("back", [card.back]);
  fits("extra", [card.extra]);
  fits("choices", card.choices);
}

/** As `checkCard`, for the fields an edit changes. */
export function checkEdit(edit: CardEdit): void {
  fits("front", edit.front === undefined ? undefined : [edit.front]);
  fits("back", edit.back === undefined ? undefined : [edit.back]);
  fits("extra", edit.extra === undefined ? undefined : [edit.extra]);
  fits("choices", edit.choices);
}

/** The stamp for change number `n`, spelled as the core spells a clock reading. */
export function seenOf(n: number): string {
  return n.toString(16).padStart(56, "0");
}

/** The change number a stamp names, or `badInput`. */
export function parsedSeen(text: string): number {
  if (!SEEN.test(text)) {
    throw new CoreError({ kind: "badInput", message: "not a clock reading" });
  }
  return Number.parseInt(text, 16);
}

/** Refuse anything but a short lower-case language name, or none. */
export function checkLanguage(language: string): void {
  if (!LANGUAGE.test(language)) {
    throw new CoreError({ kind: "badInput", message: "a code language is a short lower-case name" });
  }
}

function startsWith(bytes: Uint8Array, prefix: readonly number[], at = 0): boolean {
  return bytes.length >= at + prefix.length && prefix.every((b, i) => bytes[at + i] === b);
}

const ascii = (text: string) => [...text].map((c) => c.charCodeAt(0));

/** The image type read from the bytes, never a name: png, jpg, gif or webp. */
function extension(bytes: Uint8Array): string | null {
  if (startsWith(bytes, [0x89, ...ascii("PNG\r\n"), 0x1a, 0x0a])) {
    return "png";
  }
  if (startsWith(bytes, [0xff, 0xd8, 0xff])) {
    return "jpg";
  }
  if (startsWith(bytes, ascii("GIF87a")) || startsWith(bytes, ascii("GIF89a"))) {
    return "gif";
  }
  return startsWith(bytes, ascii("RIFF")) && startsWith(bytes, ascii("WEBP"), 8) ? "webp" : null;
}

/** The path a card names `bytes` by, `media/<sha256>.<ext>`; `notAnImage` or `tooLarge` as the core refuses. */
export async function mediaPath(bytes: Uint8Array): Promise<string> {
  const ext = extension(bytes);
  if (ext === null) {
    throw new CoreError({ kind: "notAnImage" });
  }
  if (bytes.length > MAX_MEDIA_BYTES) {
    throw tooLarge("image");
  }
  const digest = new Uint8Array(await crypto.subtle.digest("SHA-256", new Uint8Array(bytes)));
  const hex = [...digest].map((b) => b.toString(16).padStart(2, "0")).join("");
  return `media/${hex}.${ext}`;
}
