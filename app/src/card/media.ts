// SPDX-License-Identifier: AGPL-3.0-or-later
// Where a card's images are shown from: the `kata-media` scheme, which
// serves the library's own images by name and nothing else
// (crates/kata-app/src/media_scheme.rs).

/** A stored image's file name exactly, as the core's `is_media_name`. */
export const MEDIA_NAME = /^[0-9a-f]{64}\.(png|jpg|gif|webp|svg)$/;

const SCHEME = "kata-media";

interface TauriInternals {
  convertFileSrc(path: string, protocol: string): string;
}

/** The address of stored image `name`. A plain browser (tests, the web demo) uses the form Windows and Android use. */
export function mediaAddress(name: string): string {
  const tauri = (window as unknown as { __TAURI_INTERNALS__?: TauriInternals }).__TAURI_INTERNALS__;
  return tauri ? tauri.convertFileSrc(name, SCHEME) : `http://${SCHEME}.localhost/${name}`;
}

/** The address an image's `src` is shown from, or `undefined` for one that isn't the card's own image. */
export function imageAddress(src: string): string | undefined {
  const name = src.startsWith("media/") ? src.slice("media/".length) : undefined;
  return name !== undefined && MEDIA_NAME.test(name) ? mediaAddress(name) : undefined;
}
