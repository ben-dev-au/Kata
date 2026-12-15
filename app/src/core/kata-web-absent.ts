// SPDX-License-Identifier: AGPL-3.0-or-later
// What "kata-web" resolves to outside the demo build: the apps never start
// the demo's worker, so none of this runs.
const ABSENT = "Kata's core for the browser is only in the web demo's build.";

export default function load(): Promise<unknown> {
  return Promise.reject(new Error(ABSENT));
}

export function open(): Promise<{ kept: boolean }> {
  return Promise.reject(new Error(ABSENT));
}

export function reset(): Promise<void> {
  return Promise.reject(new Error(ABSENT));
}

export function call(): Promise<unknown> {
  return Promise.reject(new Error(ABSENT));
}
