// SPDX-License-Identifier: AGPL-3.0-or-later
// Rust, formatted by the computer's rustfmt through the app (desktop only).

import type { RustfmtOutcome } from "../../core/api";
import { type Run, Unavailable, Unreadable, type Width } from "./types";

export type Rustfmt = (code: string, width: Width) => Promise<RustfmtOutcome>;

export function rust(rustfmt: Rustfmt): Run {
  return async (code, options) => {
    const outcome = await rustfmt(code, options.width);
    switch (outcome.kind) {
      case "formatted":
        return outcome.code;
      case "unreadable":
        throw new Unreadable(outcome.line, outcome.message);
      case "missing":
        throw new Unavailable("rustfmt isn't installed on this Mac.");
      case "timedOut":
        throw new Unavailable("rustfmt took too long.");
      case "failed":
        // rustfmt's own fault: say so and change nothing. The simple re-indent
        // isn't safe to offer instead, as it can move a raw string's text.
        throw new Error(outcome.message);
    }
  };
}
