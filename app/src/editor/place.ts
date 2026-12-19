// SPDX-License-Identifier: AGPL-3.0-or-later
// A place in the text that moves with it: held while something slow runs
// (a formatter), so a change elsewhere doesn't lose it.
import { MapMode, StateEffect, StateField } from "@codemirror/state";
import type { EditorView } from "@codemirror/view";

const hold = StateEffect.define<{ key: symbol; at: number }>();
const letGo = StateEffect.define<symbol>();

/** The places held, each `null` once the character after it is deleted. */
export const places = StateField.define<ReadonlyMap<symbol, number | null>>({
  create: () => new Map(),
  update(held, tr) {
    const effects = tr.effects.filter((e) => e.is(hold) || e.is(letGo));
    if (effects.length === 0 && (held.size === 0 || !tr.docChanged)) {
      return held;
    }
    const next = new Map([...held].map(([key, at]) => [key, at === null ? null : tr.changes.mapPos(at, 1, MapMode.TrackAfter)]));
    for (const effect of effects) {
      if (effect.is(hold)) {
        next.set(effect.value.key, effect.value.at);
      } else if (effect.is(letGo)) {
        next.delete(effect.value);
      }
    }
    return next;
  },
});

export interface Place {
  /** Where it is now; `null` once the character after it is deleted. */
  now(): number | null;
  /** Stop following it. */
  release(): void;
}

/** Follow the place just before the character at `at`. */
export function holdPlace(view: EditorView, at: number): Place {
  const key = Symbol("place");
  view.dispatch({ effects: hold.of({ key, at }) });
  return {
    now: () => view.state.field(places).get(key) ?? null,
    release: () => {
      view.dispatch({ effects: letGo.of(key) });
    },
  };
}
