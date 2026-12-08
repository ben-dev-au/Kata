// SPDX-License-Identifier: AGPL-3.0-or-later
// A cloze card asks one cloze at a time. The core marks each run of answer
// text with a `kata-cloze` wrapper (docs/rendering.md); this blanks the
// asked one, or marks it once the answer shows. Other clozes stay as plain
// text.

/** Which cloze to ask, and whether its answer shows yet. */
export interface Ask {
  readonly cloze: number;
  readonly shown: boolean;
}

import { hintText } from "./sanitise";

const KEY = /^c([1-9]\d{0,4})$/;
const MAX_CLOZE = 65535;

/** The cloze a prompt key asks (`c2` asks 2), or `null` for a side. */
export function askedCloze(key: string): number | null {
  const found = KEY.exec(key);
  const n = found ? Number(found[1]) : 0;
  return n >= 1 && n <= MAX_CLOZE ? n : null;
}

/** Blank or mark cloze `ask.cloze` in `html`, which is already sanitised. */
export function askCloze(html: string, ask: Ask): string {
  const box = document.createElement("template");
  box.innerHTML = html;
  const runs = box.content.querySelectorAll<HTMLElement>(`.kata-cloze[data-cloze="${String(ask.cloze)}"]`);
  for (const run of runs) {
    if (ask.shown) {
      run.classList.add("kata-cloze-shown");
    } else if (run.hasAttribute("data-first")) {
      const hint = run.dataset["hint"];
      run.replaceChildren(blank(hint === undefined ? undefined : hintText(hint)));
    } else {
      run.remove();
    }
  }
  return box.innerHTML;
}

function blank(hint: string | undefined): HTMLElement {
  const mark = document.createElement("span");
  mark.className = "kata-cloze-blank";
  mark.textContent = `[${hint === undefined || hint === "" ? "…" : hint}]`;
  return mark;
}
