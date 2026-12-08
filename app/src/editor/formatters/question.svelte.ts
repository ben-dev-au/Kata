// SPDX-License-Identifier: AGPL-3.0-or-later
// A yes-or-no question the editor shows in place (a download to agree to).

export class Question {
  text = $state<string | null>(null);
  #resolve: ((yes: boolean) => void) | null = null;

  /** Show `text`; resolves with the answer. A question still open is answered no. */
  ask(text: string): Promise<boolean> {
    this.answer(false);
    this.text = text;
    return new Promise((resolve) => {
      this.#resolve = resolve;
    });
  }

  answer(yes: boolean): void {
    const resolve = this.#resolve;
    this.#resolve = null;
    this.text = null;
    resolve?.(yes);
  }
}
