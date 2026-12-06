// SPDX-License-Identifier: AGPL-3.0-or-later
import "./styles/fonts.css";
import "./styles/tokens.css";
import "./styles/base.css";
import { mount } from "svelte";
import App from "./App.svelte";
import { setInkMask } from "./home/ink";
import { applyScheme, savedScheme } from "./styles/scheme";

applyScheme(savedScheme());
setInkMask();

const target = document.getElementById("app");
if (!target) {
  throw new Error("index.html has no #app element");
}
mount(App, { target });
