// SPDX-License-Identifier: AGPL-3.0-or-later
// The web demo's worker: Kata's core in WebAssembly, answering WasmCore's
// requests (worker-serve.ts says how).
import load, { call, open, reset } from "kata-web";
import { serve, type Scope } from "./worker-serve";

serve(self as unknown as Scope, { load, open, reset, call });
