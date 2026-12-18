# SPDX-License-Identifier: AGPL-3.0-or-later
"""Checks every third-party package the apps ship against the licences
that can go inside AGPL software, and writes docs/third-party.md from the
same lists. Run through scripts/licences.sh."""

import argparse
import json
import re
import sys

# Licences that can ship inside AGPL-3.0-or-later software. Adding one is a
# deliberate review step, as in deny.toml.
ALLOWED = {
    "0BSD", "Apache-2.0", "Apache-2.0 WITH LLVM-exception", "BSD-2-Clause", "BSD-3-Clause",
    "BSL-1.0", "CC0-1.0", "ISC", "MIT", "MIT-0", "MPL-2.0", "OFL-1.1", "Python-2.0",
    "Unicode-3.0", "Unicode-DFS-2016", "Unlicense", "Zlib",
}

# Shipped with the apps but from no package manager.
BUNDLED = [("IBM Plex fonts", "OFL-1.1", "app/static/fonts/LICENSE.txt")]


def allowed(expression):
    """Whether an SPDX expression can ship: an OR needs one side, an AND
    both. Older crates write `A/B` for `A OR B`."""
    if not expression:
        return False
    text = expression.replace("/", " OR ")
    tokens = re.findall(r"\(|\)|[^\s()]+", text)
    # Join `X WITH Y` into one licence.
    joined = []
    for token in tokens:
        if joined and joined[-1] == "WITH":
            joined.pop()
            if not joined:
                return False  # `WITH` with no licence before it
            joined[-1] = f"{joined[-1]} WITH {token}"
        else:
            joined.append(token)
    at = 0

    def either():
        nonlocal at
        result = both()
        while at < len(joined) and joined[at] == "OR":
            at += 1
            result = both() or result
        return result

    def both():
        nonlocal at
        result = one()
        while at < len(joined) and joined[at] == "AND":
            at += 1
            result = one() and result
        return result

    def one():
        nonlocal at
        token = joined[at] if at < len(joined) else ""
        at += 1
        if token == "(":
            result = either()
            # Only a closing bracket closes it, never the licence after;
            # a bracket left open is malformed, whatever the rest says.
            if at >= len(joined) or joined[at] != ")":
                raise ValueError("a bracket left open")
            at += 1
            return result
        return token in ALLOWED

    try:
        result = either()
    except (IndexError, ValueError):
        return False
    return result and at == len(joined)


def rust_packages(path):
    """Crates from the registry (our own workspace crates have no source)."""
    packages = json.load(open(path, encoding="utf-8"))["packages"]
    return sorted({(p["name"], p.get("license") or "") for p in packages if p.get("source")})


def js_packages(path):
    by_licence = json.load(open(path, encoding="utf-8"))
    return sorted({(p["name"], licence) for licence, packages in by_licence.items() for p in packages})


def section(title, packages):
    lines = [f"## {title}", ""]
    by_licence = {}
    for name, licence in packages:
        by_licence.setdefault(licence, []).append(name)
    for licence in sorted(by_licence):
        lines += [f"### {licence}", "", ", ".join(f"`{n}`" for n in sorted(by_licence[licence])), ""]
    return lines


def document(rust, js):
    lines = [
        "# Third-party software",
        "",
        "Written by `scripts/licences.sh` from the Rust and JavaScript packages the apps ship; don't edit it by hand.",
        "Each package is listed under its licence as it declares it. The full texts come with each package.",
        "",
        "## Bundled with the apps",
        "",
    ]
    lines += [f"- {name}: {licence}, text in `{where}`." for name, licence, where in BUNDLED]
    lines.append("")
    lines += section("Rust crates", rust)
    lines += section("JavaScript packages", js)
    return "\n".join(lines).rstrip() + "\n"


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--rust", required=True)
    parser.add_argument("--js", required=True)
    parser.add_argument("--out", required=True)
    parser.add_argument("--check", action="store_true", help="fail if the written list is out of date")
    args = parser.parse_args()
    rust, js = rust_packages(args.rust), js_packages(args.js)
    refused = [(kind, n, l) for kind, packages in (("crate", rust), ("package", js)) for n, l in packages if not allowed(l)]
    for kind, name, licence in refused:
        print(f"{kind} {name}: {licence or 'no licence given'}")
    text = document(rust, js)
    if args.check:
        try:
            current = open(args.out, encoding="utf-8").read()
        except FileNotFoundError:
            current = ""
        if current != text:
            print(f"{args.out} is out of date: run scripts/licences.sh --write")
            return 1
    else:
        with open(args.out, "w", encoding="utf-8") as out:
            out.write(text)
    return 1 if refused else 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Exception as error:  # the check failed: never read as "licences to look at"
        print(f"licences: {error!r}", file=sys.stderr)
        sys.exit(2)
