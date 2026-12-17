// SPDX-License-Identifier: AGPL-3.0-or-later
/**
 * Backups and libraries in the made-up library: the daily backups a test
 * sets, each restored into a library of its own, and which library is
 * open. Kept in session storage, so opening another library, which
 * reloads the page, keeps the list. Their cards aren't modelled: every
 * library shows the made-up library the page was opened with.
 */
import type { BackupInfo, LibraryInfo, RestoredLibrary } from "./api";
import { CoreError } from "./api";
import { dateWords } from "../nav/days";

const KEY = "kata-fake-libraries";

interface Kept {
  open: string;
  restored: { id: string; label: string }[];
}

function store(): Storage | null {
  return typeof sessionStorage === "undefined" ? null : sessionStorage;
}

export class FakeLibraries {
  #backups: BackupInfo[] = [];
  #kept: Kept = { open: "main", restored: [] };
  #made = 0;

  constructor() {
    const text = store()?.getItem(KEY);
    if (text) this.#kept = JSON.parse(text) as Kept;
  }

  #save(): void {
    store()?.setItem(KEY, JSON.stringify(this.#kept));
  }

  /** Tests: the backups there are, newest first. */
  setBackups(backups: BackupInfo[]): void {
    this.#backups = backups;
  }

  backups(): BackupInfo[] {
    return [...this.#backups];
  }

  restore(id: string): RestoredLibrary {
    const backup = this.#backups.find((b) => b.id === id);
    if (!backup) throw new CoreError({ kind: "badId", id });
    const base = `Backup of ${dateWords(backup.day)}`;
    const taken = (label: string) => this.#kept.restored.some((r) => r.label === label);
    let label = base;
    for (let n = 2; taken(label); n += 1) label = `${base} (${String(n)})`;
    this.#made += 1;
    const restored = { id: `restored-${String(Date.now())}-${String(this.#made)}`, label };
    this.#kept.restored.push(restored);
    this.#save();
    return { ...restored, missingImages: 0 };
  }

  list(): LibraryInfo[] {
    const open = this.#kept.open;
    return [{ id: "main", label: "Your library", open: open === "main" }, ...this.#kept.restored.map((r) => ({ ...r, open: r.id === open }))];
  }

  open(id: string): void {
    if (id !== "main" && !this.#kept.restored.some((r) => r.id === id)) throw new CoreError({ kind: "badId", id });
    this.#kept.open = id;
    this.#save();
  }

  /** The library open is a restored one, kept on this device only. */
  get restoredOpen(): boolean {
    return this.#kept.open !== "main";
  }
}
