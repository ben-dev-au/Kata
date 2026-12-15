# SPDX-License-Identifier: AGPL-3.0-or-later
"""Scans every file a git repo has ever stored, and every commit message,
for things that mustn't go public. Everything is found by its shape, never
by a list of anyone's names. Run through scripts/leak-check.sh."""

import os
import re
import subprocess
import sys

# This check and its test hold the shapes they look for.
OWN = {"scripts/leak-check.sh", "scripts/leak_check.py", "scripts/tests/leak-check.test.sh", "scripts/leak-check-allow.txt"}
ALLOW = os.path.join(os.path.dirname(os.path.abspath(__file__)), "leak-check-allow.txt")
IMAGES = (".png", ".jpg", ".jpeg", ".gif", ".webp", ".svg", ".heic", ".ico", ".icns")

# Addresses kept for made-up data (RFC 2606 and 6761) and GitHub's private
# commit addresses.
MADE_UP_DOMAIN = re.compile(r"(^|\.)(example\.(com|org|net)|example|test|invalid|localhost)$|^users\.noreply\.github\.com$")
EMAIL = re.compile(rb"[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)*\.[A-Za-z]{2,}")
# Home folders, except the made-up names tests and docs use.
HOME = re.compile(rb"(/Users|/home)/([A-Za-z0-9._-]+)/")
MADE_UP_HOMES = {b"someone", b"you", b"me", b"user", b"username", b"name", b"example", b"runner", b"Shared", b"person"}
SHAPES = [
    ("an Apple team id", re.compile(rb"(DEVELOPMENT_TEAM|TeamIdentifier|developmentTeam)[^A-Za-z0-9\n]{1,20}[A-Z0-9]{10}\b")),
    ("a private key", re.compile(rb"-----BEGIN [A-Z ]*PRIVATE KEY-----")),
    ("a token", re.compile(rb"\b(ghp_[A-Za-z0-9]{36}|github_pat_[A-Za-z0-9_]{20,}|sk-(ant-)?[A-Za-z0-9_-]{24,}|xox[abp]-[A-Za-z0-9-]{10,}|AKIA[0-9A-Z]{16})")),
    ("an AI tooling header", re.compile(rb"For agentic workers|REQUIRED SUB-SKILL|superpowers:")),
]
TRAILER = re.compile(r"^(Co-Authored-By:.*(Claude|Copilot|GPT|Codex|Gemini|[Aa]ssistant|anthropic|openai).*|.*Generated with \[?(Claude|Copilot|ChatGPT).*)$", re.M)
PROVENANCE = re.compile(rb"c2pa|contentauth|C2PA")


def git(*args):
    return subprocess.run(["git", *args], check=True, capture_output=True).stdout


def public_addresses():
    """The addresses commits were made with (public in the history itself),
    and the made-up ones tests use."""
    made_up = [line.strip().lower() for line in open(ALLOW, encoding="utf-8") if line.strip() and not line.startswith("#")]
    return {a.lower() for a in git("log", "--all", "--format=%ae%n%ce").decode().split()} | set(made_up)


def scan(path, data, public, hits):
    def hit(kind, shown=""):
        hits.add(f"{path}: {kind}{': ' + shown if shown else ''}")

    for m in EMAIL.finditer(data):
        address = m.group().decode("ascii", "replace")
        domain = address.rsplit("@", 1)[1].lower()
        # An image's `name@2x.png` is a file name, not an address.
        if domain.endswith(IMAGES):
            continue
        if address.lower() not in public and not MADE_UP_DOMAIN.search(domain) and not address.lower().startswith("noreply@"):
            hit("an email address", address)
    for m in HOME.finditer(data):
        if m.group(2) not in MADE_UP_HOMES:
            hit("a home folder", m.group().decode("utf-8", "replace"))
    for kind, shape in SHAPES:
        if shape.search(data):
            hit(kind)
    if path.lower().endswith(IMAGES) and PROVENANCE.search(data):
        hit("a provenance block")


def main():
    public = public_addresses()
    hits = set()
    # Every object, with every path it was stored at (the same bytes can
    # be stored at several).
    paths = {}
    for line in git("rev-list", "--objects", "--all").decode("utf-8", "replace").splitlines():
        sha, _, path = line.partition(" ")
        if path:
            paths.setdefault(sha, []).append(path)
    batch = subprocess.Popen(["git", "cat-file", "--batch"], stdin=subprocess.PIPE, stdout=subprocess.PIPE)
    for sha, stored in paths.items():
        stored = [path for path in stored if path not in OWN]
        if not stored:
            continue
        path = stored[0]
        batch.stdin.write(sha.encode() + b"\n")
        batch.stdin.flush()
        header = batch.stdout.readline().split()
        size = int(header[2]) if len(header) == 3 else 0
        data = batch.stdout.read(size)
        batch.stdout.read(1)
        if len(header) == 3 and header[1] == b"blob":
            scan(path, data, public, hits)
    batch.stdin.close()
    batch.wait()
    # Every path any commit ever touched (one object can sit at several).
    for path in set(git("log", "--all", "--name-only", "--format=").decode("utf-8", "replace").splitlines()):
        if "gen/apple/" in path:
            hits.add(f"{path}: a file under gen/apple")
    for commit in git("log", "--all", "--format=%H%x00%B%x01").decode("utf-8", "replace").split("\x01"):
        sha, _, message = commit.strip().partition("\x00")
        for m in TRAILER.finditer(message):
            hits.add(f"commit {sha[:12]}: an AI trailer: {m.group().strip()}")
        scan(f"commit {sha[:12]}", message.encode(), public, hits)
    for line in sorted(hits):
        print(line)
    return 1 if hits else 0


if __name__ == "__main__":
    sys.exit(main())
