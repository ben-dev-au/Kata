// SPDX-License-Identifier: AGPL-3.0-or-later
// A dialog that asks for a change and stays open until it is made, so the
// outcome, a failure above all, is seen.

export class Saving {
  busy = $state(false);
  problem = $state("");
  readonly #dialog: () => HTMLDialogElement | null | undefined;
  readonly #onclose: () => void;

  /** `dialog` is nothing once its page has gone. */
  constructor(dialog: () => HTMLDialogElement | null | undefined, onclose: () => void) {
    this.#dialog = dialog;
    this.#onclose = onclose;
  }

  /** Makes the change, then closes; one that fails stays open and shows what `says` makes of it. */
  async run(change: () => Promise<unknown>, says: (error: unknown) => string): Promise<void> {
    if (this.busy) return;
    this.busy = true;
    this.problem = "";
    try {
      await change();
    } catch (error) {
      this.problem = says(error);
      this.busy = false;
      // Closed by the browser, its close event not yet run: open again now to show this.
      this.#reopen();
      return;
    }
    this.busy = false;
    this.#dialog()?.close();
  }

  /** For the dialog's cancel event: what a change being written does next belongs to this question. */
  readonly cancel = (event: Event): void => {
    if (this.busy) event.preventDefault();
  };

  /**
   * For its close event. A browser may close a modal dialog whatever its
   * cancel event says (a second Escape in Chromium): while a change is
   * written it opens again. A close event that runs once it is open again
   * is over.
   */
  readonly closed = (): void => {
    if (this.#dialog()?.open) return;
    if (this.busy && this.#reopen()) return;
    this.#onclose();
  };

  #reopen(): boolean {
    const dialog = this.#dialog();
    if (!dialog?.isConnected) return false;
    if (!dialog.open) dialog.showModal();
    return true;
  }
}
