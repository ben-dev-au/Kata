// SPDX-License-Identifier: AGPL-3.0-or-later
// Formatting a code block: Prettier and SQL Formatter run here as they do in
// the app; the WebAssembly formatters run in the browser tests.
import { expect, test } from "vitest";
import type { RustfmtOutcome } from "../../core/api";
import { DEFAULT_WIDTH, formatCode } from "./index";

test("formats_a_messy_block", async () => {
  expect(await formatCode("javascript", "const   x={a:1,b:[1,2]}")).toEqual({ ok: true, code: "const x = { a: 1, b: [1, 2] };" });
  expect(await formatCode("typescript", "let n:number=1")).toEqual({ ok: true, code: "let n: number = 1;" });
  expect(await formatCode("json", '{"a":1,"b":[true,null]}')).toEqual({ ok: true, code: '{ "a": 1, "b": [true, null] }' });
  expect(await formatCode("css", "a{color:red;margin:0}")).toEqual({ ok: true, code: "a {\n  color: red;\n  margin: 0;\n}" });
  expect(await formatCode("sql", "select a,b from t where a=1")).toEqual({ ok: true, code: "SELECT\n  a,\n  b\nFROM\n  t\nWHERE\n  a = 1" });
});

test("a_syntax_error_changes_nothing_and_names_the_line", async () => {
  expect(await formatCode("javascript", "const a = 1;\nconst b = ;\n")).toEqual({
    ok: false,
    line: 2,
    reason: "Line 2 can't be read as JavaScript, so nothing changed.",
  });
  expect(await formatCode("css", "a {\n  color: red;\n  }}\n")).toMatchObject({ ok: false, line: 3 });
  expect(await formatCode("sql", "select a\nfrom t\nwhere (a = 1")).toMatchObject({ ok: false });
});

test("clozes_survive_formatting", async () => {
  // Around a name, inside a string, and a whole line.
  const code = ['const {{c1::total}}=price*{{c2::quantity}}', 'console.log("{{c3::Total}}: "+total)', "  {{c4::let y = 2;}}", "if(y){y++}"].join("\n");
  expect(await formatCode("javascript", code)).toEqual({
    ok: true,
    code: ["const {{c1::total}} = price * {{c2::quantity}};", 'console.log("{{c3::Total}}: " + total);', "{{c4::let y = 2;}}", "if (y) {", "  y++;", "}"].join("\n"),
  });
  // A hint, and a cloze over several lines: SQL Formatter indents it into
  // the clause above, as it would a comment there.
  const sql = "select {{c1::name::a column}} from t\n{{c2::where a = 1\nand b = 2}}";
  expect(await formatCode("sql", sql)).toEqual({ ok: true, code: "SELECT\n  {{c1::name::a column}}\nFROM\n  t\n  {{c2::where a = 1\nand b = 2}}" });
});

test("a_cloze_in_a_string_keeps_its_quotes_working", async () => {
  // Prettier picks the quotes from what the string holds, and the placeholder holds none.
  expect(await formatCode("javascript", `const s = '{{c1::a"b}}'`)).toEqual({
    ok: false,
    line: null,
    reason: "A cloze in a string would have changed the string's quotes, so nothing changed.",
  });
  // The same with the cloze away from the quotes.
  expect(await formatCode("javascript", `const s = 'She said {{c1::"hello"}} to me'`)).toMatchObject({ ok: false });
  // A string elsewhere giving up two quote marks while this one gains two still counts.
  expect(await formatCode("javascript", `const a = 'x {{c1::"}} y'; const b = "say \\"hi\\"";`)).toMatchObject({ ok: false });
  // A quote only in the hint is never in the code.
  expect(await formatCode("javascript", `const s = '{{c1::ab::the "x" one}}'`)).toEqual({ ok: true, code: 'const s = "{{c1::ab::the "x" one}}";' });
  // Quotes the cloze doesn't hold can change as usual.
  expect(await formatCode("javascript", "const s = '{{c1::ab}}'")).toEqual({ ok: true, code: 'const s = "{{c1::ab}}";' });
});

test("a_string_around_a_cloze_is_found_past_comments_templates_and_other_clozes", async () => {
  const refused = { ok: false, line: null, reason: "A cloze in a string would have changed the string's quotes, so nothing changed." };
  // An apostrophe earlier on the line, in a comment, a regex or text.
  expect(await formatCode("javascript", `/* it's */ const s = 'a {{c1::"x"}} b';`)).toEqual(refused);
  expect(await formatCode("javascript", `/'/.test(t) && t === 'a {{c1::"x"}} b'`)).toEqual(refused);
  expect(await formatCode("css", `/* it's */ a::after { content: 'q {{c1::"x"}} r' }`)).toEqual(refused);
  // Lines joined by the formatter.
  expect(await formatCode("javascript", `const s = /* it's */\n  'a {{c1::"x"}} b';`)).toEqual(refused);
  // A string inside a template literal.
  expect(await formatCode("javascript", "const t = `${'a {{c1::\"x\"}} b'}`;")).toEqual(refused);
  // A JSX attribute's value, and a JSON key in single quotes (not JSON, but Prettier reads it).
  expect(await formatCode("javascript", `const a = <a title='say {{c1::"hi"}}' />;`)).toEqual(refused);
  expect(await formatCode("json", `{'a {{c1::"x"}}': 1}`)).toEqual(refused);
  // An earlier cloze's answer isn't read as code.
  expect(await formatCode("javascript", `f({{c1::it's}}, 'b {{c2::"c"}} d');`)).toEqual(refused);
});

test("a_key_that_is_a_cloze_keeps_its_quotes", async () => {
  expect(await formatCode("javascript", `const o = { '{{c1::a-b}}': 1 };`)).toEqual({ ok: true, code: `const o = { "{{c1::a-b}}": 1 };` });
  expect(await formatCode("typescript", `type T = { "{{c1::a-b}}": number };`)).toEqual({ ok: true, code: `type T = { "{{c1::a-b}}": number };` });
});

test("a_cloze_outside_a_string_formats_whatever_quotes_change_elsewhere", async () => {
  expect(await formatCode("javascript", "// {{c1::don't}} do this\nconst y = 'a'")).toEqual({ ok: true, code: "// {{c1::don't}} do this\nconst y = \"a\";" });
  expect(await formatCode("javascript", `const o = { "a": {{c1::"x"}} }`)).toEqual({ ok: true, code: `const o = { "a": {{c1::"x"}} };` });
  expect(await formatCode("javascript", `f('a', {{c1::"x"}}, 'b')`)).toEqual({ ok: true, code: `f("a", {{c1::"x"}}, "b");` });
  expect(await formatCode("css", `p { font-family: {{c1::"Helvetica Neue"}}, 'Arial' }`)).toMatchObject({ ok: true });
});

test("a_cloze_inside_a_token_refuses", async () => {
  const code = "const a = 1;\nprint{{c1::Line}}(a)";
  expect(await formatCode("javascript", code)).toEqual({
    ok: false,
    line: 2,
    reason: "Line 2 has a cloze inside a word. Put the whole word in the cloze to format.",
  });
});

test("a_language_with_no_formatter_says_so", async () => {
  expect(await formatCode("html", "<p>a</p>")).toEqual({ ok: false, line: null, reason: "HTML has no formatter here yet.", fallback: true });
  expect(await formatCode("", "x")).toEqual({ ok: false, line: null, reason: "This block has no language to format.", fallback: true });
});

test("rust_is_formatted_by_the_computers_rustfmt", async () => {
  const asked: [string, number][] = [];
  const tools = {
    rustfmt: (code: string, width: 60 | 80 | 100): Promise<RustfmtOutcome> => {
      asked.push([code, width]);
      return Promise.resolve({ kind: "formatted", code: "fn main() {\n    let kataCloze0x = 1;\n}\n" });
    },
  };
  expect(await formatCode("rust", "fn main(){let {{c1::x}}=1;}", 80, tools)).toEqual({ ok: true, code: "fn main() {\n    let {{c1::x}} = 1;\n}" });
  expect(asked).toEqual([["fn main(){let kataCloze0x=1;}", 80]]);
  const say = (outcome: RustfmtOutcome) => formatCode("rust", "fn main() {}", 60, { rustfmt: () => Promise.resolve(outcome) });
  expect(await say({ kind: "unreadable", line: 3, message: "expected expression" })).toEqual({
    ok: false,
    line: 3,
    reason: "Line 3 can't be read as Rust, so nothing changed.",
  });
  expect(await say({ kind: "missing" })).toEqual({ ok: false, line: null, reason: "rustfmt isn't installed on this Mac.", fallback: true });
  expect(await say({ kind: "timedOut" })).toEqual({ ok: false, line: null, reason: "rustfmt took too long.", fallback: true });
  // A crash is rustfmt's fault, never the code's.
  // Nor is it the simple re-indent's to fix: that can change a raw string's text, so nothing changes.
  expect(await say({ kind: "failed", message: "thread 'main' panicked" })).toEqual({ ok: false, line: null, reason: "The Rust formatter stopped, so nothing changed." });
  // No computer (a phone, the web): re-indent.
  expect(await formatCode("rust", "fn main() {}")).toEqual({ ok: false, line: null, reason: "Rust is formatted on a computer only.", fallback: true });
});

test("width_60_is_the_default", async () => {
  expect(DEFAULT_WIDTH).toBe(60);
  const call = "someFunction(argumentNumberOne, argumentNumberTwo, argumentNumberThree);";
  const narrow = await formatCode("javascript", call);
  expect(narrow.ok && narrow.code.split("\n").length).toBe(5);
  expect(await formatCode("javascript", call, 80)).toEqual({ ok: true, code: call });
});

test("a_placeholder_already_in_the_code_is_not_confused_with_a_cloze", async () => {
  const code = "const kataCloze0 = 1;\nconst b = {{c1::kataCloze0}}";
  expect(await formatCode("javascript", code)).toEqual({ ok: true, code: "const kataCloze0 = 1;\nconst b = {{c1::kataCloze0}};" });
});
