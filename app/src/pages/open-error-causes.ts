// SPDX-License-Identifier: AGPL-3.0-or-later
// What the open error screen says each failure means: in the app, or in the
// web demo, where Kata is a browser tab and the library is the browser's.
import type { OpenFailure } from "../core/api";

const APP: Record<OpenFailure, string> = {
  newer: "This library was saved by a newer version of Kata. Update Kata to open it.",
  locked: "Another copy of Kata has this library open. Close it, then open Kata again.",
  damaged: "This library file is damaged, so Kata can't read it.",
  disk: "Kata couldn't read or write its folder. Check the disk has free space and Kata may use the folder.",
  unknown: "Kata hit a problem reading your library. Close Kata and open it again. If it happens again, the library may be damaged.",
};

const DEMO: Partial<Record<OpenFailure, string>> = {
  locked: "The demo is open in another tab. Close that tab, then reload this one.",
  unknown: "The demo couldn't start in this browser. Reload the page. If it happens again, this browser may not let the site keep data.",
};

export function causeOf(reason: OpenFailure, demo: boolean): string {
  return (demo ? DEMO[reason] : undefined) ?? APP[reason];
}
