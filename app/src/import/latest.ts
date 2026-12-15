// SPDX-License-Identifier: AGPL-3.0-or-later
// Replies to asks made one after another, where only the last one asked
// still matters.

export class Latest {
  #asked = 0;

  /** Hands on `reply`'s outcome, unless something else was asked since. */
  run<T>(reply: Promise<T>, done: (value: T) => void, failed: () => void): void {
    this.#asked += 1;
    const mine = this.#asked;
    reply.then(
      (value) => {
        if (mine === this.#asked) done(value);
      },
      () => {
        if (mine === this.#asked) failed();
      },
    );
  }

  /** Drops whatever reply is still to come. */
  cancel(): void {
    this.#asked += 1;
  }
}
