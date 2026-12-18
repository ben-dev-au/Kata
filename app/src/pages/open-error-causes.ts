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

const DEMO: Record<OpenFailure, string> = {
  newer: "A newer version of the demo saved this library. Reload the page to get the newer version. If this shows again, try again later.",
  locked: "The demo is open in another tab. Close that tab, then reload this one.",
  damaged: "The demo's library is damaged, so the demo can't read it.",
  disk: "This browser wouldn't let the demo read or save its library. Check the browser has space for this site, then reload the page.",
  unknown: "The demo couldn't start in this browser. Reload the page. If it happens again, this browser may not let the site keep data.",
};

export function causeOf(reason: OpenFailure, demo: boolean): string {
  return (demo ? DEMO : APP)[reason];
}
