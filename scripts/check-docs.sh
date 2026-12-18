#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# Fails if a relative link in any tracked Markdown file names a file that
# isn't there, or a heading (#anchor) that file doesn't have. Links to other
# sites are left alone: checking them would need the network. Long dashes
# and invisible characters are checked by their own scripts, over every file.
# Run from anywhere in the repo; pass a folder to check another tree (tests).
set -uo pipefail
root="${1:-$(git rev-parse --show-toplevel)}"
cd "$root" || exit 2

if [ -d .git ] || git rev-parse --git-dir >/dev/null 2>&1; then
  # Test inputs hold broken links on purpose.
  # Names as they are, not quoted, so one beyond ASCII can be opened.
  files=$(git -c core.quotepath=off ls-files -- '*.md' ':(exclude)**/tests/**') || { echo "check-docs: git couldn't list the docs" >&2; exit 2; }
else
  files=$(find . -name '*.md' -not -path './node_modules/*' | sed 's|^\./||') || { echo "check-docs: couldn't list the docs" >&2; exit 2; }
fi

printf '%s\n' "$files" | python3 -I -c '
import re, sys, os

def slug(heading, seen):
    # GitHub: lower case, drop what is not a letter, digit, space, hyphen or
    # underscore, spaces become hyphens; repeats get -1, -2 and so on.
    # Emphasis goes (an underscore at a word edge); snake_case keeps its own.
    text = re.sub(r"`|\*|(?<!\w)_|_(?!\w)", "", heading.strip()).lower()
    text = "".join(c for c in text if c.isalnum() or c in " -_")
    text = text.replace(" ", "-")
    n = seen.get(text, 0)
    seen[text] = n + 1
    return text if n == 0 else f"{text}-{n}"

def anchors(path, cache={}):
    if path not in cache:
        seen, found, fenced = {}, set(), False
        for line in open(path, encoding="utf-8"):
            if line.lstrip().startswith("```"):
                fenced = not fenced
            elif not fenced and (m := re.match(r"#{1,6}\s+(.*?)\s*#*\s*$", line)):
                found.add(slug(m.group(1), seen))
        cache[path] = found
    return cache[path]

# A link, whose text may hold an image (a linked logo), and an image, each
# found on its own so both targets of a linked image are checked.
link = re.compile(r"(?<!!)\[(?:[^\[\]]|!\[[^\]]*\]\([^)\s]*(?:\s+\"[^\"]*\")?\))*\]\(([^)\s]+)(?:\s+\"[^\"]*\")?\)")
image = re.compile(r"!\[[^\]]*\]\(([^)\s]+)")
# A reference-style link or image takes its target from a definition line,
# so each definition is checked: `[name]: target "title"`, or `<a target>`
# when it holds a space. A footnote (`[^1]: text`) names no file.
definition = re.compile(r"^ {0,3}\[(?!\^)[^\]]+\]:\s*(?:<([^>]+)>|(\S+))")

def main():
    bad = 0
    for doc in filter(None, sys.stdin.read().split("\n")):
        fenced = False
        for number, line in enumerate(open(doc, encoding="utf-8"), 1):
            if line.lstrip().startswith("```"):
                fenced = not fenced
                continue
            if fenced:
                continue
            line = re.sub(r"`[^`]*`", "", line)
            for m in [*link.finditer(line), *image.finditer(line), *definition.finditer(line)]:
                target = m.group(1) or m.group(m.lastindex)
                if re.match(r"[a-z][a-z0-9+.-]*:", target, re.I):
                    continue
                path, _, anchor = target.partition("#")
                here = os.path.normpath(os.path.join(os.path.dirname(doc), path)) if path else doc
                if path and not os.path.exists(here):
                    print(f"{doc}:{number}: no file {path}")
                    bad += 1
                elif anchor and here.endswith(".md") and anchor not in anchors(here):
                    print(f"{doc}:{number}: no heading #{anchor} in {here}")
                    bad += 1
    return 1 if bad else 0

try:
    sys.exit(main())
except Exception as error:
    # The check itself failed (a doc that will not open): never "broken links".
    print(f"check-docs: {error}", file=sys.stderr)
    sys.exit(2)
'
status=$?
case $status in
  0) exit 0 ;;
  1) echo "Broken links in the docs (lines above)." >&2; exit 1 ;;
  *) echo "check-docs: the check itself failed (status $status)" >&2; exit 2 ;;
esac
