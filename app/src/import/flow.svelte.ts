// SPDX-License-Identifier: AGPL-3.0-or-later
// One import, from choosing a file to its summary. The core reads and plans
// it; nothing is written until Import. A plan is built again whenever a
// choice changes; progress is asked for while it runs.
import { CoreError, type AgainChoice, type CardKind, type ColumnRole, type CoreApi, type ImportId, type ImportPlan, type ImportRun, type ImportSummary, type PlanOptions } from "../core/api";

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
  options: PlanOptions = $state.raw({});
  /** Asked to stop; it stops after the batch being written. */
  stopping = $state(false);

  #id: ImportId | null = null;
  #timer: ReturnType<typeof setTimeout> | null = null;
  readonly #core: CoreApi;
  readonly #written: () => Promise<void>;

  /** `written` is told once cards are written, so the library reads again. */
  constructor(core: CoreApi, written: () => Promise<void>) {
    this.#core = core;
    this.#written = written;
  }

  async chooseFile(file: File): Promise<void> {
    await this.#begin(file.name, file.size, () =>
      this.#core.importFile(file, (sent) => {
        this.sent = sent;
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
    const id = await this.#core.importDropped();
    if (id === null) return false;
    await this.#begin("", 0, () => Promise.resolve(id));
    return true;
  }

  async #begin(name: string, size: number, start: () => Promise<ImportId>): Promise<void> {
    await this.forget();
    this.problem = "";
    this.reading = name;
    this.size = size;
    this.sent = 0;
    this.options = {};
    this.stage = "reading";
    try {
      this.#id = await start();
      this.plan = await this.#core.importPlan(this.#id, this.options);
      this.stage = "plan";
    } catch (error) {
      this.problem = problemOf(error);
      this.stage = "choose";
      await this.forget();
    }
  }

  /** Build the plan again with a choice changed. */
  async choose(change: PlanOptions): Promise<void> {
    if (this.#id === null || this.stage !== "plan") return;
    const options = { ...this.options, ...change };
    try {
      this.plan = await this.#core.importPlan(this.#id, options);
      this.options = options;
      this.problem = "";
    } catch (error) {
      this.problem = problemOf(error);
    }
  }

  again(choice: AgainChoice): Promise<void> {
    return this.choose({ again: choice });
  }

  role(column: number, role: ColumnRole): Promise<void> {
    const roles = [...(this.plan?.columns?.roles ?? [])];
    roles[column] = role;
    return this.choose({ roles });
  }

  kind(kind: CardKind): Promise<void> {
    return this.choose({ kind });
  }

  async start(): Promise<void> {
    if (this.#id === null || this.stage !== "plan") return;
    this.problem = "";
    this.stopping = false;
    try {
      await this.#core.importStart(this.#id);
    } catch {
      this.problem = "Kata couldn't start the import. Try again.";
      return;
    }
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

  /** Let the import go (leaving the screen). */
  async forget(): Promise<void> {
    if (this.#timer !== null) {
      clearTimeout(this.#timer);
      this.#timer = null;
    }
    const id = this.#id;
    this.#id = null;
    if (id !== null) await this.#core.importForget(id).catch(() => undefined);
  }
}
