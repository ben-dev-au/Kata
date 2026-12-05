// SPDX-License-Identifier: AGPL-3.0-or-later
// Settings kept on this device only, in the webview's storage. Reading or
// writing never throws: private browsing or a full disk only means the
// setting lasts until the app closes.

export function readSetting(key: string, storage: Storage | undefined = globalThis.localStorage): string | null {
  try {
    return storage?.getItem(key) ?? null;
  } catch {
    return null;
  }
}

/** Keep `value` under `key`, or forget the key when it is `null`. */
export function writeSetting(key: string, value: string | null, storage: Storage | undefined = globalThis.localStorage): void {
  try {
    if (value === null) {
      storage?.removeItem(key);
    } else {
      storage?.setItem(key, value);
    }
  } catch {
    // Kept until the app closes.
  }
}
