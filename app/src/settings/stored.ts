// SPDX-License-Identifier: AGPL-3.0-or-later
// Settings kept on this device only, in the webview's storage. Reading or
// writing never throws: private browsing or a full disk only means the
// setting lasts until the app closes.

/** The webview's storage, looked up only inside a caller's `try`: where
 * storage is blocked, even reaching `localStorage` throws. */
function local(): Storage | undefined {
  return globalThis.localStorage;
}

export function readSetting(key: string, storage?: Storage): string | null {
  try {
    return (storage ?? local())?.getItem(key) ?? null;
  } catch {
    return null;
  }
}

/** Keep `value` under `key`, or forget the key when it is `null`. */
export function writeSetting(key: string, value: string | null, storage?: Storage): void {
  try {
    const store = storage ?? local();
    if (value === null) {
      store?.removeItem(key);
    } else {
      store?.setItem(key, value);
    }
  } catch {
    // Kept until the app closes.
  }
}
