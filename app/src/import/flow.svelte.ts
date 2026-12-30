// SPDX-License-Identifier: AGPL-3.0-or-later
// One import, from choosing a file to its summary. The core reads and plans
// it; nothing is written until Import. A plan is built again whenever a
// choice changes; progress is asked for while it runs.
import { CoreError, type AgainChoice, type CardAs, type CardRow, type ColumnRole, type CoreApi, type ImportId, type ImportNotes, type ImportPlan, type ImportRun, type ImportSummary, type IntoCollection, type NotesOf, type RowTag } from "../core/api";
import { asPlanned, heldBy, isAny, NONE, toOptions, type Choices, type RowRef } from "./choices";
import { cameIn, letGo, recall, remember } from "./remember";

export type Stage = "choose" | "reading" | "plan" | "importing" | "done";

/** How often a running import is asked how it's going. */
export const POLL_MS = 250;

/** How often the Import screen asks for a file dropped on the window. */
export const DROP_POLL_MS = 500;

/** What to do about a file that can't be read, after the core's words for what's wrong. */
export const UNREADABLE_NEXT = "Export it again from the app it came from, then choose the new file. Or choose another file.";

/** A problem in words to show: the core's own for a file it can't read. */
export function problemOf(error: unknown): string {
  if (error instanceof CoreError && error.detail.kind === "unreadable") {
    return `${error.detail.message} ${UNREADABLE_NEXT}`;
  }
  return "Kata couldn't read that. Try again.";
}

/** Notes where an import's cards went. */
function finished(plan: ImportPlan | null, run: ImportRun): void {
  if (plan !== null && run.state === "done") cameIn(plan, run.summary.collections, run.summary.stoppedAt === null);
}

/** An import left running when its screen closed, followed to its end;
 * the next Import screen on the same core takes it back. */
interface Carried {
  core: CoreApi;
  id: ImportId;
  plan: ImportPlan | null;
  run: ImportRun | null;
  timer: ReturnType<typeof setTimeout> | null;
}

let carried: Carried | null = null;

/** A plan asked for, and once answered, the plan. */
interface Ask {
  choices: Choices;
  recalled: boolean;
  plan: ImportPlan | null;
}

export class ImportFlow {
  stage: Stage = $state("choose");
  plan: ImportPlan | null = $state.raw(null);
  run: ImportRun | null = $state.raw(null);
  summary: ImportSummary | null = $state.raw(null);
  problem = $state("");
  /** Bytes of the chosen file sent so far, and its size, while reading. */
  sent = $state(0);
  size = $state(0);
  /** The file's name while reading; empty for text. */
  reading = $state("");
  /** What the plan shown was built with. */
  choices: Choices = $state.raw(NONE);
  /** The plan started from what was chosen for this file last time. */
  recalled = $state(false);
  /** Asked to stop; it stops after the batch being written. */
  stopping = $state(false);
  /** A plan is being built again; Import waits for it. */
  planning = $state(false);

  #id: ImportId | null = null;
  /** Import pressed and not yet answered: leaving waits for it. */
  #starting: Promise<void> | null = null;
  #timer: ReturnType<typeof setTimeout> | null = null;
  /** Counts each let-go, so a reply for an import let go since is dropped. */
  #generation = 0;
  /** Counts each plan asked for, so only the latest reply is shown. */
  #asked = 0;
  /** Each plan asked for that may yet be shown, and the one that is, by when it was asked for. One that fails goes. */
  // eslint-disable-next-line svelte/prefer-svelte-reactivity -- nothing shown reads it
  readonly #asks = new Map<number, Ask>();
  /** Something was chosen since the file was read. */
  #changed = false;
  readonly #waiting: (() => void)[] = [];
  /** The file's plan with nothing chosen. */
  #asRead: ImportPlan | null = null;
  /** Which plan asked for is shown, and which last failed. */
  #shown = 0;
  #failed = -1;
  readonly #core: CoreApi;
  readonly #written: () => Promise<void>;

  /** `written` is told once cards are written, so the library reads again. */
  constructor(core: CoreApi, written: () => Promise<void>) {
    this.#core = core;
    this.#written = written;
  }

  async chooseFile(file: File): Promise<void> {
    await this.#begin(file.name, file.size, (current) =>
      this.#core.importFile(file, (sent) => {
        if (current()) this.sent = sent;
      }),
    );
  }

  async pasteText(text: string): Promise<void> {
    if (text.trim() === "") {
      this.problem = "Paste some text first: one card on each line.";
      return;
    }
    await this.#begin("", text.length, () => this.#core.importText(text));
  }

  /** A file dropped on the window, if one was; `true` when it was taken. */
  async checkDropped(): Promise<boolean> {
    if (this.stage !== "choose") return false;
    const generation = this.#generation;
    const id = await this.#core.importDropped();
    if (id === null) return false;
    // Something else began while asking: the drop isn't wanted.
    if (this.stage !== "choose" || generation !== this.#generation) {
      await this.#core.importForget(id).catch(() => undefined);
      return false;
    }
    await this.#begin("", 0, () => Promise.resolve(id));
    return true;
  }

  async #begin(
    name: string,
    size: number,
    start: (current: () => boolean) => Promise<ImportId>,
  ): Promise<void> {
    const generation = ++this.#generation;
    const current = () => generation === this.#generation;
    await this.#letGo();
    // Another choice made while the last import was let go is the one shown.
    if (!current()) return;
    this.problem = "";
    this.reading = name;
    this.size = size;
    this.sent = 0;
    this.choices = NONE;
    this.recalled = false;
    this.stage = "reading";
    let id: ImportId | null = null;
    try {
      id = await start(current);
      if (!current()) {
        // Let go while it was still being sent.
        await this.#core.importForget(id).catch(() => undefined);
        return;
      }
      this.#id = id;
      const plan = await this.#core.importPlan(id, toOptions(NONE));
      if (!current()) return;
      this.#asRead = plan;
      const again = await this.#asLastTime(id, plan);
      if (!current()) return;
      this.plan = again.plan;
      this.choices = again.choices;
      this.recalled = again.choices !== NONE;
      this.stage = "plan";
    } catch (error) {
      if (!current()) {
        if (id !== null) await this.#core.importForget(id).catch(() => undefined);
        return;
      }
      this.problem = problemOf(error);
      this.stage = "choose";
      await this.forget();
    }
  }

  /** `plan` made again with what was chosen for its file last time, if anything was; without it, should it no longer do. */
  async #asLastTime(id: ImportId, plan: ImportPlan): Promise<{ plan: ImportPlan; choices: Choices }> {
    try {
      const here = await this.#collections();
      // What is kept on the device may be damaged: read inside here too.
      const last = recall(plan, here);
      if (last === null) return { plan, choices: NONE };
      const again = await this.#core.importPlan(id, toOptions(last));
      const choices = heldBy(asPlanned(last, again), again);
      return { plan: again, choices: isAny(choices) ? choices : NONE };
    } catch {
      return { plan: await this.#core.importPlan(id, toOptions(NONE)), choices: NONE };
    }
  }

  /** Every collection here, archived ones last. */
  async #collections(): Promise<IntoCollection[]> {
    const [live, archived] = await Promise.all([this.#core.collections(), this.#core.archived().catch(() => [])]);
    return [...live, ...archived.flatMap(({ what, name }) => (what.kind === "collection" ? [{ id: what.id, name }] : []))];
  }

  /** Lets go of what was chosen last time. */
  async startFresh(): Promise<void> {
    await this.#change(({ again, restore }) => ({ ...NONE, ...(again === undefined ? {} : { again }), ...(restore === undefined ? {} : { restore }) }), false);
  }

  /** Build the plan again with a choice changed; only the latest reply is shown. `false` when it can't be planned. */
  choose(change: (choices: Choices) => Choices): Promise<boolean> {
    return this.#change(change, this.#wanted.recalled);
  }

  /** What the next change builds on: the last asked for that hasn't failed. */
  get #wanted(): Pick<Ask, "choices" | "recalled"> {
    return [...this.#asks.values()].at(-1) ?? { choices: this.choices, recalled: this.recalled };
  }

  /** `recalled`: whether what was chosen last time is still among the choices. */
  async #change(change: (choices: Choices) => Choices, recalled: boolean): Promise<boolean> {
    const id = this.#id;
    if (id === null || this.stage !== "plan") return false;
    this.#changed = true;
    const choices = change(this.#wanted.choices);
    const asked = ++this.#asked;
    const ask: Ask = { choices, recalled, plan: null };
    this.#asks.set(asked, ask);
    this.planning = true;
    const current = () => id === this.#id && this.stage === "plan";
    const latest = () => asked === this.#asked && current();
    try {
      ask.plan = await this.#core.importPlan(id, toOptions(choices));
      if (!current() || (!latest() && this.#failed !== this.#asked)) return true;
      this.#showLast();
      if (latest()) this.problem = "";
      return true;
    } catch (error) {
      this.#asks.delete(asked);
      if (!latest()) return false;
      this.problem = problemOf(error);
      this.#failed = asked;
      this.#showLast();
      return false;
    } finally {
      // After one that failed, an earlier one may still change what is shown.
      if (id === this.#id) this.#setPlanning([...this.#asks.values()].some((one) => one.plan === null));
    }
  }

  #setPlanning(on: boolean): void {
    this.planning = on;
    if (!on) this.#waiting.splice(0).forEach((go) => go());
  }

  /** Once no plan is still being made: the one shown holds every choice that could be planned. */
  planned(): Promise<void> {
    return this.planning ? new Promise((go) => this.#waiting.push(go)) : Promise.resolve();
  }

  /** Shows the last plan that could be made, letting go of any asked for before it. */
  #showLast(): void {
    const last = [...this.#asks].reverse().find(([, ask]) => ask.plan !== null);
    if (last === undefined) return;
    const [asked, ask] = last;
    if (ask.plan === null || asked <= this.#shown) return;
    this.#shown = asked;
    this.plan = ask.plan;
    this.choices = asPlanned(ask.choices, ask.plan);
    // Let go of here, they don't come back with the file.
    if (this.recalled && !ask.recalled) letGo(ask.plan.file);
    this.recalled = ask.recalled;
    ask.choices = this.choices;
    for (const before of [...this.#asks.keys()].filter((one) => one < asked)) this.#asks.delete(before);
  }

  again(choice: AgainChoice): Promise<boolean> {
    return this.choose((choices) => ({ ...choices, again: choice }));
  }

  /** Whether cards deleted here come back. */
  restore(on: boolean): Promise<boolean> {
    return this.choose((choices) => ({ ...choices, restore: on }));
  }

  /** The plan whose columns a change starts from: once last time's choices are let go of, as the file has them. */
  get #from(): ImportPlan | null {
    return this.#wanted.recalled ? this.plan : this.#asRead;
  }

  role(column: number, role: ColumnRole): Promise<boolean> {
    return this.choose((choices) => {
      const roles = [...(choices.roles ?? this.#from?.columns?.roles ?? [])];
      roles[column] = role;
      return { ...choices, roles };
    });
  }

  /** Cards of the deck at `path` itself, as last planned, from the `from`th. */
  cards(path: readonly string[], from: number, count: number): Promise<CardRow[]> {
    return this.#ask((id) => this.#core.importRows(id, [...path], from, count));
  }

  /** The card with this key as it will come in; `null` when it can't. */
  look(path: readonly string[], key: string): Promise<CardAs | null> {
    return this.#ask((id) => this.#core.importCard(id, [...path], key));
  }

  /** Notes with their fields, as last planned, from the `from`th. */
  notes(of: NotesOf, from: number, count: number): Promise<ImportNotes> {
    return this.#ask((id) => this.#core.importNotes(id, of, from, count));
  }

  /** Every tag on the row, left out or not. */
  tags(ref: RowRef): Promise<RowTag[]> {
    return this.#ask((id) => this.#core.importTags(id, [...ref.path], ref.card));
  }

  #ask<T>(ask: (id: ImportId) => Promise<T>): Promise<T> {
    return this.#id === null ? Promise.reject(new Error("the import was let go")) : ask(this.#id);
  }

  /** Writes the plan shown; pressed again while starting, the same start. */
  start(): Promise<void> {
    if (this.#starting !== null) return this.#starting;
    const starting = this.#start().finally(() => {
      this.#starting = null;
    });
    this.#starting = starting;
    return starting;
  }

  async #start(): Promise<void> {
    const { plan, choices } = this;
    if (this.#id === null || this.stage !== "plan" || this.planning || plan === null) return;
    this.problem = "";
    this.stopping = false;
    const generation = this.#generation;
    try {
      await this.#core.importStart(this.#id, plan.version);
    } catch (error) {
      // Let go while starting (another file chosen): nothing to show.
      if (generation !== this.#generation) return;
      if (error instanceof CoreError && error.detail.kind === "unreadable") {
        // The file is no longer the one planned: it's chosen again.
        const why = error.detail.message;
        await this.restart();
        this.problem = why;
        return;
      }
      if (error instanceof CoreError && error.detail.kind === "badInput") {
        // Another import is writing, or wrote since this plan: the plan
        // is made again, and says why.
        const why = error.detail.message;
        await this.choose((choices) => choices);
        this.problem = why;
        return;
      }
      this.problem = "Kata couldn't start the import. Try again.";
      return;
    }
    remember(plan, choices);
    // Let go while starting: letting go stopped it, and the screen has moved on.
    if (generation !== this.#generation) return;
    this.run = { state: "running", done: 0, total: this.plan?.cards ?? 0, stage: "media" };
    this.stage = "importing";
    this.#poll();
  }

  #poll(): void {
    const id = this.#id;
    if (id === null) return;
    this.#timer = setTimeout(() => {
      this.#timer = null;
      void this.#core.importProgress(id).then(
        async (run) => {
          if (this.#id !== id) return;
          this.run = run;
          if (run.state === "done") {
            this.summary = run.summary;
            finished(this.plan, run);
            this.stage = "done";
            await this.#written();
          } else if (run.state === "failed") {
            this.problem = `The import stopped: ${run.message} Cards written before it stay; import the file again to bring in the rest.`;
            this.stage = "done";
            await this.#written();
          } else {
            this.#poll();
          }
        },
        () => {
          if (this.#id === id) this.#poll();
        },
      );
    }, POLL_MS);
  }

  /** Leaving the screen: an import running carries on to its end, then
   * the library reads again and the import goes; any other is let go. */
  async leave(): Promise<void> {
    // An import being started is either running once it answers, and
    // carries on, or never started, and goes.
    if (this.#starting !== null) await this.#starting;
    const id = this.#id;
    if (id === null || this.stage !== "importing") {
      await this.forget();
      return;
    }
    if (this.#timer !== null) {
      clearTimeout(this.#timer);
      this.#timer = null;
    }
    this.#id = null;
    this.#generation += 1;
    const core = this.#core;
    const written = this.#written;
    const mine: Carried = { core, id, plan: this.plan, run: this.run, timer: null };
    carried = mine;
    // Each step stands down once another screen has taken the import back.
    const follow = (): void => {
      mine.timer = setTimeout(() => {
        mine.timer = null;
        void core.importProgress(id).then(
          async (run) => {
            if (carried !== mine) return;
            mine.run = run;
            if (run.state === "running" || run.state === "waiting") {
              follow();
              return;
            }
            carried = null;
            finished(mine.plan, run);
            await written();
            await core.importForget(id).catch(() => undefined);
          },
          (error: unknown) => {
            if (carried !== mine) return;
            // Gone: nothing left to follow. Any other failure may pass, so ask again.
            if (error instanceof CoreError && error.detail.kind === "badId") carried = null;
            else follow();
          },
        );
      }, POLL_MS);
    };
    follow();
  }

  /** Takes back an import a closed Import screen left running, showing
   * its progress to its end; `false` when there is none. */
  resume(): boolean {
    const mine = carried;
    if (mine?.core !== this.#core || this.stage !== "choose" || this.#id !== null) return false;
    carried = null;
    if (mine.timer !== null) clearTimeout(mine.timer);
    this.#generation += 1;
    this.#id = mine.id;
    this.plan = mine.plan;
    this.run = mine.run;
    this.stage = "importing";
    this.#poll();
    return true;
  }

  async stop(): Promise<void> {
    if (this.#id === null || this.stage !== "importing") return;
    this.stopping = true;
    await this.#core.importStop(this.#id);
  }

  /** Back to choosing a file; the import and its copy of the file go. */
  async restart(): Promise<void> {
    await this.forget();
    this.plan = null;
    this.run = null;
    this.summary = null;
    this.problem = "";
    this.stage = "choose";
  }

  /** Let the import go, stopping one that is running. What was chosen for a file is kept on this device: choosing it again goes on from there. */
  async forget(): Promise<void> {
    if (this.stage === "plan" && this.#changed && this.plan !== null) {
      // The last asked for, though its plan may not have come yet.
      const { choices, recalled } = this.#wanted;
      const isKept = isAny(choices);
      if (this.recalled && !(recalled && isKept)) letGo(this.plan.file);
      if (isKept) remember(this.plan, choices);
    }
    this.#changed = false;
    this.#generation += 1;
    await this.#letGo();
  }

  async #letGo(): Promise<void> {
    if (this.#timer !== null) {
      clearTimeout(this.#timer);
      this.#timer = null;
    }
    const id = this.#id;
    this.#id = null;
    this.#asks.clear();
    this.#setPlanning(false);
    if (id !== null) await this.#core.importForget(id).catch(() => undefined);
  }
}
