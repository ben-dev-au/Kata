<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- You › Connections: the local server other apps and assistants reach
     Kata through, on this computer only. Off until turned on; apps send
     the key, and web pages at the addresses listed don't need it. -->
<script lang="ts">
  import { CoreError, type Arrival, type Connections, type Installed } from "../core/api";
  import { useApp } from "../nav/context";
  import type { Params } from "../nav/router.svelte";
  import { WorkloadSettings } from "../settings/workload.svelte";
  import PageHead from "./PageHead.svelte";
  import { claudeCodeLine, desktopSettings } from "./setup-lines";

  // Every opened page is given its params; this one needs none.
  // eslint-disable-next-line @typescript-eslint/no-unused-vars -- the prop is declared, not used
  const { params: _params }: { params: Params } = $props();
  const { library } = useApp();
  const time = new WorkloadSettings(library.core, () => library.settle());
  /** The New cards choices show once their settings are read. */
  let timeFailed = $state(false);
  function readTime(): void {
    timeFailed = false;
    void time.load().catch(() => (timeFailed = true));
  }
  readTime();

  const ARRIVALS: readonly [Arrival, string][] = [
    ["drafts", "As drafts"],
    ["straight", "Straight in"],
  ];

  /** `undefined` until read; `null` on a device without Connections. */
  let now = $state<Connections | null | undefined>(undefined);
  let readFailed = $state(false);
  let problem = $state("");
  let keyShown = $state(false);
  /** Which Copy button copied last, to say so on it. */
  let copied = $state("");
  let address = $state("");
  let addressProblem = $state("");
  /** The port typed; a number field gives `null` while it is empty. */
  let port = $state<number | null>(null);
  let installed = $state<Installed | null>(null);
  /** A change under way: each sends the whole of Connections, so the next waits for the one before. */
  let pending = $state(false);

  library.core.connections().then(
    (read) => {
      now = read;
      port = read?.port ?? null;
    },
    () => (readFailed = true),
  );

  const STATES = {
    off: () => "Off",
    listening: (p: number) => `On, at 127.0.0.1:${String(p)}`,
    // 8765 is AnkiConnect's own port, so Anki is the likely one there.
    portInUse: (p: number) =>
      `Port ${String(p)} is in use by another app${p === 8765 ? ", perhaps Anki with AnkiConnect" : ""}. Quit it, or choose another port below.`,
    failed: () => "Kata couldn't start listening. Turn it off and on again.",
  } as const;

  function words(error: unknown): string {
    const detail: object = error instanceof CoreError ? error.detail : {};
    return "message" in detail && typeof detail.message === "string" ? detail.message : "Kata couldn't change that.";
  }

  /** Changes Connections; what went wrong shows in `problem`, or in `addressProblem` for an address. */
  async function change(on: boolean, nextPort: number, allowed: string[], forAddress = false): Promise<boolean> {
    if (pending) return false;
    pending = true;
    problem = "";
    addressProblem = "";
    try {
      now = await library.core.setConnections(on, nextPort, allowed);
      port = now.port;
      return true;
    } catch (error) {
      if (forAddress) addressProblem = words(error);
      else problem = words(error);
      return false;
    } finally {
      pending = false;
    }
  }

  async function addAddress(c: Connections): Promise<void> {
    const text = address.trim();
    if (text === "") return;
    if (await change(c.on, c.port, [...c.allowed, text], true)) address = "";
  }

  async function newKey(): Promise<void> {
    if (pending) return;
    pending = true;
    problem = "";
    try {
      now = await library.core.newConnectionsKey();
      copied = "";
    } catch (error) {
      problem = words(error);
    } finally {
      pending = false;
    }
  }

  async function copy(what: string, text: string): Promise<void> {
    try {
      await navigator.clipboard.writeText(text);
      copied = what;
    } catch {
      problem = "Kata couldn't copy that; select the text and copy it instead.";
    }
  }

  async function install(): Promise<void> {
    try {
      installed = await library.core.installCli();
    } catch {
      installed = { kind: "refused", message: "Kata couldn't install the command." };
    }
  }
</script>

{#snippet arrival(id: string, label: string, from: "assistants" | "tools", value: Arrival | undefined, note: string)}
  <p class="label" id={id}>{label}</p>
  <div class="choices" role="group" aria-labelledby={id}>
    {#each ARRIVALS as [choice, name] (choice)}
      <button aria-pressed={value === choice} onclick={() => void time.setArrival(from, choice)}>{name}</button>
    {/each}
  </div>
  <p class="note">{note}</p>
{/snippet}

{#snippet copyable(what: string, label: string, text: string)}
  <div class="copyable">
    <pre dir="ltr">{text}</pre>
    <button class="plain" aria-label={label} onclick={() => void copy(what, text)}>{copied === what ? "Copied" : "Copy"}</button>
  </div>
{/snippet}

<PageHead title="Connections" sub="How other apps and assistants reach your cards on this computer." back />
{#if readFailed}
  <p class="note" role="alert">Kata couldn't read Connections. Try again soon.</p>
{:else if now === null}
  <p class="note">Other apps and assistants connect to Kata on a Mac. Cards they write show here in Browse's Drafts.</p>
{:else if now !== undefined}
  {@const c = now}
  <section aria-labelledby="server">
    <h2 id="server" class="section">Local server</h2>
    <button class="toggle" aria-pressed={c.on} disabled={pending} onclick={() => void change(!c.on, c.port, c.allowed)}>Let other apps use Kata</button>
    <p class="state" data-state={c.state}>
      <span class="mark" aria-hidden="true"></span>
      <span data-connections-state>{STATES[c.state](c.port)}</span>
    </p>
    <form
      class="row"
      onsubmit={(e) => {
        e.preventDefault();
        if (port !== null && port !== c.port) void change(c.on, port, c.allowed);
      }}
    >
      <label class="field">Port <input type="number" inputmode="numeric" min="1024" max="65535" bind:value={port} /></label>
      {#if port !== null && port !== c.port}<button class="plain" type="submit" disabled={pending}>Use port {port}</button>{/if}
    </form>
    <p class="note">Only apps on this computer can connect. Tools built for AnkiConnect, such as Yomitan, use port 8765.</p>
    {#if problem}<p class="note problem" role="alert">{problem}</p>{/if}
  </section>

  {#if c.on}
    <section aria-labelledby="key">
      <h2 id="key" class="section">Key</h2>
      <p class="key" data-key dir="ltr">{keyShown ? c.key : "•".repeat(24)}</p>
      <div class="row">
        <button class="plain" onclick={() => (keyShown = !keyShown)}>{keyShown ? "Hide key" : "Show key"}</button>
        <button class="plain" aria-label="Copy key" onclick={() => void copy("key", c.key)}>{copied === "key" ? "Copied" : "Copy"}</button>
        <button class="plain" disabled={pending} onclick={() => void newKey()}>New key</button>
      </div>
      <p class="note">Apps send this to be let in; the kata command and assistants read it themselves. A new key shuts out apps holding the old one.</p>
    </section>
  {/if}

  <section aria-labelledby="allowed">
    <h2 id="allowed" class="section">Allowed addresses</h2>
    {#if c.allowed.length > 0}
      <ul class="allowed" data-allowed aria-labelledby="allowed">
        {#each c.allowed as a (a)}
          <li><span dir="ltr">{a}</span><button class="plain" aria-label="Remove {a}" disabled={pending} onclick={() => void change(c.on, c.port, c.allowed.filter((x) => x !== a))}>Remove</button></li>
        {/each}
      </ul>
    {/if}
    <form
      class="row"
      onsubmit={(e) => {
        e.preventDefault();
        void addAddress(c);
      }}
    >
      <input class="address" type="text" inputmode="url" aria-label="Web address" placeholder="https://example.com" bind:value={address} />
      <button class="plain" type="submit" disabled={pending}>Add address</button>
    </form>
    {#if addressProblem}<p class="note problem" role="alert" data-address-problem>{addressProblem}</p>{/if}
    <p class="note">Web pages at these addresses don't need the key. Browser extensions always send it.</p>
  </section>

  <section aria-labelledby="arrive">
    <h2 id="arrive" class="section">New cards</h2>
    {#if timeFailed}
      <div class="failed" role="alert" data-arrivals-failed>
        <p class="note">How new cards arrive couldn't be read.</p>
        <button class="plain" onclick={readTime}>Try again</button>
      </div>
    {:else if time.workload}
      {@render arrival("from-assistants", "Cards from assistants", "assistants", time.workload.assistantCards, "Drafts wait in Browse until you keep them; an assistant's edit waits there too, as a suggested change.")}
      {@render arrival("from-tools", "Cards from other apps", "tools", time.workload.toolCards, "Apps built for AnkiConnect, such as Yomitan and Obsidian_to_Anki.")}
    {/if}
    {#if time.problem}<p class="note problem" role="alert">{time.problem}</p>{/if}
  </section>

  {#if c.command !== null}
    {@const command = c.command}
    <section aria-labelledby="assistant">
      <h2 id="assistant" class="section">Set up an assistant</h2>
      <p class="label">Claude Desktop</p>
      <p class="note">In Settings, Developer, Edit Config, add:</p>
      {@render copyable("desktop", "Copy the Claude Desktop settings", desktopSettings(command))}
      <p class="label">Claude Code</p>
      <p class="note">In a terminal:</p>
      {@render copyable("code", "Copy the Claude Code line", claudeCodeLine(command))}
      <p class="note">Both start the kata command, installed below. Other assistants take the same command, with <code>mcp</code> after it.</p>
    </section>

    <section aria-labelledby="command">
      <h2 id="command" class="section">The kata command</h2>
      <button class="plain" onclick={() => void install()}>{c.installed || installed?.kind === "installed" ? "Install again" : "Install the kata command"}</button>
      {#if installed?.kind === "installed"}
        <p class="note" data-installed>Installed at {installed.path}.</p>
      {:else if installed?.kind === "refused"}
        <p class="note problem" role="alert" data-installed>{installed.message}</p>
      {:else if c.installed}
        <p class="note" data-installed>Installed at {command}.</p>
      {/if}
      <p class="note">Your cards from a terminal: <code>kata find</code>, <code>kata add</code> and more; <code>kata --help</code> lists them. With Kata open it goes through Connections; with Kata closed it opens your library itself. If your terminal can't find it, add <code>~/.local/bin</code> to your PATH.</p>
    </section>
  {/if}
{/if}

<style>
  section + section {
    margin-top: 1.5rem;
  }

  .section {
    margin: 0 0 0.5rem;
    color: var(--muted);
    font-size: 0.8125rem;
    font-weight: 600;
  }

  .label {
    margin: 1rem 0 0.375rem;
    font-size: 0.875rem;
    font-weight: 600;
  }

  .note {
    max-width: 34rem;
    margin: 0.375rem 0 0;
    color: var(--muted);
    font-size: 0.8125rem;
  }

  .problem {
    color: var(--ink);
  }

  code,
  pre,
  .key,
  .allowed span {
    font-family: var(--font-mono);
  }

  button {
    min-height: 2.25rem;
    padding: 0 1rem;
    border: 0;
    border-radius: 999px;
    background: none;
    color: var(--muted);
    font-weight: 600;
    cursor: pointer;
  }

  .toggle {
    background: var(--sunk);
  }

  button[aria-pressed="true"] {
    background: var(--surface);
    box-shadow: var(--shadow);
    color: var(--ink);
  }

  .plain {
    background: var(--sunk);
    color: var(--ink);
  }

  /* Listening: a filled dot; off: an empty ring; a problem: a ring with a bar through it. */
  .state {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    margin: 0.625rem 0 0;
    font-size: 0.9375rem;
  }

  .mark {
    flex: none;
    width: 0.625rem;
    height: 0.625rem;
    border: 2px solid var(--ink);
    border-radius: 999px;
  }

  [data-state="listening"] .mark {
    background: var(--ink);
  }

  [data-state="off"] .mark {
    border-color: var(--muted);
  }

  [data-state="portInUse"] .mark,
  [data-state="failed"] .mark {
    border-color: var(--danger);
    background: linear-gradient(var(--danger), var(--danger)) center / 100% 2px no-repeat;
  }

  .row {
    display: flex;
    flex-wrap: wrap;
    align-items: end;
    gap: 0.5rem;
    margin-top: 0.625rem;
  }

  .field {
    display: grid;
    gap: 0.25rem;
    color: var(--muted);
    font-size: 0.8125rem;
    font-weight: 600;
  }

  input {
    min-height: 2.25rem;
    padding: 0 0.625rem;
    border: 1px solid var(--line);
    border-radius: 0.5rem;
    background: var(--surface);
    color: var(--ink);
    font: inherit;
  }

  .field input {
    width: 7rem;
    font-size: 0.9375rem;
    font-weight: 400;
  }

  .address {
    flex: 1;
    min-width: 12rem;
    max-width: 24rem;
  }

  .key {
    max-width: 34rem;
    margin: 0;
    padding: 0.625rem 0.75rem;
    border-radius: var(--radius);
    background: var(--surface);
    box-shadow: var(--shadow);
    font-size: 0.8125rem;
    overflow-wrap: anywhere;
  }

  .allowed {
    display: grid;
    gap: 0.25rem;
    max-width: 34rem;
    margin: 0;
    padding: 0;
    list-style: none;
    font-size: 0.875rem;
  }

  .allowed li {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 0.75rem;
  }

  .allowed span {
    min-width: 0;
    overflow-wrap: anywhere;
  }

  .choices {
    display: flex;
    flex-wrap: wrap;
    gap: 0.25rem;
    padding: 0.25rem;
    border-radius: 999px;
    background: var(--sunk);
    width: fit-content;
    max-width: 100%;
  }

  .copyable {
    display: flex;
    align-items: start;
    gap: 0.5rem;
    max-width: 40rem;
    margin-top: 0.375rem;
  }

  pre {
    flex: 1;
    min-width: 0;
    margin: 0;
    padding: 0.625rem 0.75rem;
    border-radius: var(--radius);
    background: var(--code);
    box-shadow: inset 0 0 0 1px var(--code-edge);
    font-size: 0.8125rem;
    overflow-x: auto;
  }
</style>
