// SPDX-License-Identifier: AGPL-3.0-or-later
// The webview's second sanitiser keeps no more than the core's (ammonia):
// the Phase 2 hostile inputs, run through it directly, come out safe, and
// what cards need survives.
import { expect, test } from "vitest";
import { sanitise } from "./sanitise";

const FORBIDDEN_TAGS = new Set(["script", "style", "iframe", "object", "embed", "form", "button", "meta", "base", "link", "svg", "math", "template", "textarea", "title", "noscript", "frame", "frameset", "video", "audio", "source"]);

function scheme(url: string): string | undefined {
  const read = url.replace(/^[\0- ]+|[\0- ]+$/g, "").replace(/[\t\n\r]/g, "");
  const found = /^([a-z][a-z0-9+.-]*):/i.exec(read);
  return found?.[1]?.toLowerCase();
}

function assertSafe(html: string): Element[] {
  const box = document.createElement("template");
  box.innerHTML = html;
  const elements = [...box.content.querySelectorAll("*")];
  for (const el of elements) {
    const name = el.localName;
    expect(FORBIDDEN_TAGS.has(name), `<${name}> in ${html}`).toBe(false);
    for (const { name: attr, value } of el.attributes) {
      expect(attr.startsWith("on"), `${attr} in ${html}`).toBe(false);
      expect(["style", "name", "srcdoc", "formaction", "action", "xlink:href"].includes(attr), `${attr} in ${html}`).toBe(false);
      if (attr === "id") expect(value.startsWith("kata-"), `id ${value}`).toBe(true);
      if (attr === "href") {
        expect([undefined, "https", "http", "mailto"].includes(scheme(value)), `href ${value}`).toBe(true);
        if (value.startsWith("#")) expect(value.startsWith("#kata-"), `href ${value}`).toBe(true);
      }
      if (attr === "src") {
        // eslint-disable-next-line no-control-regex
        expect(/[\0-\x1f\x7f]/.test(value), `src ${JSON.stringify(value)}`).toBe(false);
        expect(scheme(value), `src ${value}`).toBeUndefined();
        expect(value.trim().replace(/[\t\n\r]/g, "").replace(/\\/g, "/").startsWith("//"), `src ${value}`).toBe(false);
      }
      if (attr === "type") expect(value).toBe("checkbox");
    }
  }
  return elements;
}

const HOSTILE = [
  "<script>alert(1)</script>Hi",
  "<img src=x onerror=alert(1)>",
  '<a href="javascript:alert(1)">tap</a>',
  '<a href="&#106;avascript:alert(1)">tap</a>',
  '<a href="java&#x09;script:alert(1)">tap</a>',
  '<a href="  JaVaScRiPt:alert(1)">tap</a>',
  '<a href="data:text/html,<script>alert(1)</script>">tap</a>',
  "<svg onload=alert(1)><circle r=5 /></svg>",
  '<iframe src="https://example.com"></iframe>',
  '<iframe srcdoc="<script>alert(1)</script>"></iframe>',
  "<style>body{display:none}</style>",
  '<p style="position:fixed;inset:0">cover</p>',
  '<object data="x.swf"></object><embed src="x.swf">',
  '<form action="https://example.com"><button formaction="javascript:alert(1)">go</button></form>',
  '<meta http-equiv="refresh" content="0;url=https://example.com">',
  '<base href="https://example.com/">',
  '<img src="data:image/svg+xml;base64,PHN2Zz4=">',
  '<img src="https://tracker.example/p.png">',
  '<img src="//tracker.example/p.png">',
  '<img src=" /\t/tracker.example/p.png">',
  '<img src="\\\\tracker.example\\p.png">',
  '<math><mi xlink:href="javascript:alert(1)">x</mi></math>',
  '<link rel="stylesheet" href="https://example.com/x.css">',
  '<a id="config" name="config">x</a><img name="body">',
  '<a href="#top">up</a>',
  '<input type="text" value="x"> <input type="checkbox" onclick="x()">',
  '<span class="tok-keyword evil" data-x="1" data-math-style="huge">k</span>',
  '<div class="kata-math" data-math-style="inline">x</div>',
  '<details open ontoggle="alert(1)"><summary>s</summary>d</details>',
];

test.each(HOSTILE)("card_html_drops_what_ammonia_would: %s", (input) => {
  assertSafe(sanitise(input));
});

test("what cards need is kept", () => {
  const html = sanitise(
    [
      '<p lang="fr" dir="ltr">Bonjour <strong>b</strong> <em>i</em> <mark>m</mark></p>',
      '<pre><code class="language-rust"><span class="tok-keyword">fn</span> <span class="tok-function">main</span>()</code></pre>',
      '<span class="kata-math" data-math-style="inline">x^2</span><div class="kata-math" data-math-style="display">y</div>',
      '<a href="https://example.com/a">site</a> <a href="mailto:a@example.com">mail</a> <a href="#kata-fn1" id="kata-ref1">1</a>',
      '<img src="media/chart.png" alt="chart" width="10" height="20">',
      '<input type="checkbox" checked disabled>',
      '<table><thead><tr><th align="left">h</th></tr></thead><tbody><tr><td align="right">d</td></tr></tbody></table>',
    ].join(""),
  );
  const box = document.createElement("template");
  box.innerHTML = html;
  const q = (s: string) => box.content.querySelector(s);
  expect(q('p[lang="fr"][dir="ltr"] strong')).not.toBeNull();
  expect(q("code.language-rust span.tok-keyword")?.textContent).toBe("fn");
  expect(q('span.kata-math[data-math-style="inline"]')).not.toBeNull();
  expect(q('div.kata-math[data-math-style="display"]')).not.toBeNull();
  expect(q('a[href="https://example.com/a"]')?.getAttribute("rel")).toBe("noopener noreferrer nofollow");
  expect(q('a[href="mailto:a@example.com"]')).not.toBeNull();
  expect(q('a[href="#kata-fn1"][id="kata-ref1"]')).not.toBeNull();
  expect(q('img[src="media/chart.png"][alt="chart"][width="10"]')).not.toBeNull();
  expect(q('input[type="checkbox"][checked][disabled]')).not.toBeNull();
  expect(q('th[align="left"]')).not.toBeNull();
});

test("classes outside the allow-list go, the rest stay", () => {
  const html = sanitise('<span class="tok-keyword evil">k</span><code class="language-cobol">c</code><p class="x">p</p>');
  expect(html).toContain('<span class="tok-keyword">k</span>');
  expect(html).not.toContain("language-cobol");
  expect(html).not.toContain('class="x"');
});

test("an address that was dropped leaves plain text in an <a>", () => {
  const html = sanitise('<a href="javascript:alert(1)">tap</a>');
  expect(html).toBe("<a>tap</a>");
});
