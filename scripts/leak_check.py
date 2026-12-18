# SPDX-License-Identifier: AGPL-3.0-or-later
"""Scans every file a git repo has ever stored, and every commit message,
for things that mustn't go public. Everything is found by its shape, never
by a list of anyone's names. Run through scripts/leak-check.sh."""

import io
import lzma
import os
import re
import subprocess
import sys
import zipfile
import zlib

try:  # Python 3.14 reads zstd, as modern Anki packages use inside their zip
    from compression import zstd
except ImportError:
    zstd = None

# This check holds the shapes it looks for (scanned for addresses and home
# folders only); the tests of it and of the release checks plant leaks on
# purpose (not scanned). The allow file is scanned like any other.
OWN = {"scripts/leak-check.sh", "scripts/leak_check.py"}
PLANTS = {"scripts/tests/leak-check.test.sh", "scripts/tests/release-checks.test.sh"}
ALLOW = os.path.join(os.path.dirname(os.path.abspath(__file__)), "leak-check-allow.txt")
IMAGES = (".png", ".jpg", ".jpeg", ".gif", ".webp", ".svg", ".heic", ".ico", ".icns")
# How each of those starts: git names stored bytes by one of their paths,
# which may not be the picture's, so a picture is known by its bytes too.
PICTURE = re.compile(rb"\A(?:\x89PNG\r\n\x1a\n|\xff\xd8\xff|GIF8[79]a|RIFF....WEBP|....ftyp(?:hei[cxms]|hev[cxms]|mif[12]|msf1|avi[fs])|\x00\x00\x01\x00[\x01-\xff]\x00|icns\x00)", re.S)
# A drawing is one whose first element is <svg; a declaration, comments
# or a doctype may come first. Text with a drawing inside it is not one.
SVG_ROOT = re.compile(rb"<svg[\s>/]", re.I)


# Pieces of a doctype's declarations read whole: comments, instructions.
PIECES = ((b"<!--", b"-->"), (b"<?", b"?>"))


def subset_close(head, at):
    """Where the doctype's own declarations, opened before `at`, end: the
    > after their ], stepping over quoted values, comments and
    instructions, where a ], a > or a quote ends nothing. -1 if they never
    close."""
    while at < len(head):
        piece = next(((start, stop) for start, stop in PIECES if head.startswith(start, at)), None)
        if piece:
            end = head.find(piece[1], at + len(piece[0]))
            at = end + len(piece[1]) if end >= 0 else len(head)
            continue
        char = head[at:at + 1]
        if char in (b'"', b"'"):
            end = head.find(char, at + 1)
            at = end + 1 if end >= 0 else len(head)
        elif char == b"]":
            at += 1
            while head[at:at + 1].isspace():
                at += 1
            if head.startswith(b">", at):
                return at
        else:
            at += 1
    return -1


def is_drawing(head):
    """Steps over the opening once, piece by piece, so no opening can make
    it slow (a pattern for the whole opening can be tried every way)."""
    at = 3 if head.startswith(b"\xef\xbb\xbf") else 0
    while True:
        while at < len(head) and head[at:at + 1].isspace():
            at += 1
        if head.startswith(b"<?", at):
            close, size = head.find(b"?>", at + 2), 2
        elif head.startswith(b"<!--", at):
            close, size = head.find(b"-->", at + 4), 3
        elif head[at:at + 9].upper() == b"<!DOCTYPE":
            # Its own declarations, if any, sit in [...] before its >.
            close, size = head.find(b">", at), 1
            bracket = head.find(b"[", at, close) if close >= 0 else -1
            if bracket >= 0:
                close = subset_close(head, bracket + 1)
        else:
            return bool(SVG_ROOT.match(head, at))
        if close < 0:  # a piece that never closes: no drawing starts here
            return False
        at = close + size


def is_picture(data):
    return bool(PICTURE.match(data) or is_drawing(data[:4096]))


# Addresses kept for made-up data: the names RFC 2606 and 6761 set aside,
# and `x` as tests use for any site (`x.com`, `www.x.org`).
MADE_UP_DOMAIN = re.compile(r"(^|\.)(example\.(com|org|net)|example|test|invalid|localhost)$|(^|\.)x\.(com|org|net)$")
# GitHub's own addresses: its merges, and its private commit addresses.
GITHUB = re.compile(r"^noreply@github\.com$|@users\.noreply\.github\.com$")
EMAIL = re.compile(rb"[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)*\.[A-Za-z]{2,}")
# Home folders, except the made-up names tests and docs use.
# A name with spaces counts only when a slash follows it, so prose after a
# path ("in /Users/you and ...") isn't read as part of the name.
# Never inside a relative path (`../home/x`, `src/home/x`, `my-a/home/x`),
# but after a file URL (`file:///`, `file://localhost/`, `vscode://file/`),
# a compiler flag standing alone (`-I/Users/you/include`, `-isystem/...`),
# or `/var` (where some Linux systems keep homes).
HOME = re.compile(
    rb"(?:(?<![\w.~/-])|(?<=//)|(?<=//localhost)|(?<=://file)|(?<=-isystem)"
    rb"|(?<=-[A-Za-z])(?<![\w.~/-]-[A-Za-z])|(?<=/var)(?<![\w.~/-]/var))"
    rb"(?:/Users|/home)/(?:([A-Za-z0-9._-]+(?: [A-Za-z0-9._-]+)+)/|([A-Za-z0-9._-]+))")
WINDOWS_HOME = re.compile(rb"[A-Za-z]:\\{1,2}Users\\{1,2}([A-Za-z0-9._-]+)")
# Names tests and docs use for a home folder: placeholders, system folders,
# and a made-up person the install-line tests quote.
MADE_UP_HOMES = {b"someone", b"you", b"me", b"user", b"username", b"name", b"example", b"runner", b"Shared", b"person", b"Public", b"Default", b"Jane Doe"}
SHAPES = [
    ("an Apple team id", re.compile(rb"(DEVELOPMENT_TEAM|TeamIdentifier|developmentTeam|teamID|team-identifier)(?:[^A-Za-z0-9\n]{1,20}|</key>\s*<string>)[A-Z0-9]{10}\b")),
    ("a private key", re.compile(rb"-----BEGIN [A-Z ]*PRIVATE KEY-----")),
    ("a token", re.compile(rb"\b(ghp_[A-Za-z0-9]{36}|github_pat_[A-Za-z0-9_]{20,}|sk-(ant-)?[A-Za-z0-9_-]{24,}|xox[abp]-[A-Za-z0-9-]{10,}|AKIA[0-9A-Z]{16})")),
    ("an AI tooling header", re.compile(rb"For agentic workers|REQUIRED SUB-SKILL|superpowers:")),
]
TRAILER = re.compile(r"^(Co-Authored-By:.*(Claude|Copilot|GPT|Codex|Gemini|assistant|anthropic|openai).*|Claude-Session:.*|.*Generated with \[?(Claude|Copilot|ChatGPT).*)$", re.M | re.I)
PROVENANCE = re.compile(rb"c2pa|contentauth|C2PA")


def git(*args):
    return subprocess.run(["git", *args], check=True, capture_output=True).stdout


def public_addresses(identities):
    """The addresses meant to be public: each one the allow file names that
    commits are also made with. Listing an address makes nothing else
    public: one that is no commit's address is still reported."""
    listed = {line.strip().lower() for line in open(ALLOW, encoding="utf-8") if line.strip() and not line.startswith("#")}
    return listed & identities


# Past this, a zip or zstd member is read no further (a bomb stays small here).
ZIP_MEMBER_LIMIT = 64 * 1024 * 1024
# What one stored file may unpack to in all, members and nested archives
# together; past it the scan fails rather than fill memory.
UNPACKED_LIMIT = 256 * 1024 * 1024


# A zip member that won't unpack raises its own codec's error.
UNPACKING = (zstd.ZstdError,) if zstd is not None else ()


class Unreadable(Exception):
    """Data this Python can't read, so the scan can't vouch for it."""


def text_of(data, budget=None):
    """The bytes as stored; as UTF-8 when they are UTF-16 text; and each
    member's, when they are a zip (Anki packages and spreadsheets are).
    `budget` is what the stored file may still unpack to, shared by its
    nested archives."""
    if budget is None:
        budget = [UNPACKED_LIMIT]

    def spend(size):
        budget[0] -= size
        if budget[0] < 0:
            raise Unreadable(f"an archive unpacks past {UNPACKED_LIMIT // (1024 * 1024)} MB in all")

    texts = [data]
    if data[:2] in (b"\xff\xfe", b"\xfe\xff"):
        texts.append(data.decode("utf-16", "replace").encode("utf-8"))
    mb = ZIP_MEMBER_LIMIT // (1024 * 1024)
    # A zstd frame, or a skippable one (zstd allows those first too).
    if data[:4] == b"\x28\xb5\x2f\xfd" or (len(data) >= 4 and data[0] & 0xF0 == 0x50 and data[1:4] == b"\x2a\x4d\x18"):
        if zstd is None:
            raise Unreadable("zstd data needs Python 3.14 or later to be read")
        # Frame by frame: each unpacked whole, or the scan can't vouch for it.
        rest = data
        frames = []
        while rest:
            frame = zstd.ZstdDecompressor()
            try:
                whole = frame.decompress(rest, max_length=ZIP_MEMBER_LIMIT)
            except zstd.ZstdError as error:
                raise Unreadable(f"zstd data that won't unpack: {error}") from error
            if not frame.eof:
                if frame.needs_input:
                    raise Unreadable("zstd data that won't unpack: it ends early")
                raise Unreadable(f"a zstd frame unpacks past {mb} MB")
            spend(len(whole))
            texts.extend(text_of(whole, budget))
            if whole:  # a skippable frame holds nothing
                frames.append(whole)
            rest = frame.unused_data
        # And as one stream, since a writer can end a frame mid-word. The
        # joined copy counts against the budget like the frames did.
        if len(frames) > 1:
            spend(sum(map(len, frames)))
            texts.extend(text_of(b"".join(frames), budget))
    if data[:4] == b"PK\x03\x04":
        try:
            with zipfile.ZipFile(io.BytesIO(data)) as archive:
                members = archive.infolist()
                if any(m.file_size > ZIP_MEMBER_LIMIT for m in members):
                    raise Unreadable(f"a zip member unpacks past {mb} MB")
                # Read no further than each member's stated size, so the sum
                # is known before anything is unpacked.
                spend(sum(m.file_size for m in members))
                for member in members:
                    texts.extend(text_of(archive.read(member), budget))
        except (zipfile.BadZipFile, NotImplementedError, OSError, RuntimeError, EOFError, zlib.error, lzma.LZMAError, *UNPACKING) as error:
            raise Unreadable(f"a zip member that won't unpack: {error}") from error
    return texts


def scan(path, data, public, hits, shapes=True, named_picture=False):
    def hit(kind, shown=""):
        hits.add(f"{path}: {kind}{': ' + shown if shown else ''}")

    try:
        texts = text_of(data)
    except Unreadable as error:
        raise Unreadable(f"{path}: {error}") from error
    for text in texts:
        for m in EMAIL.finditer(text):
            address = m.group().decode("ascii", "replace").lower()
            domain = address.rsplit("@", 1)[1]
            # An image's `name@2x.png` is a file name, not an address.
            if domain.endswith(IMAGES):
                continue
            if address not in public and not MADE_UP_DOMAIN.search(domain) and not GITHUB.search(address):
                hit("an email address", address)
        for m in HOME.finditer(text):
            # A name with an apostrophe (the install-line tests quote
            # O'Neil) can't be a Mac or Linux account's short name.
            if text[m.end():m.end() + 1] == b"'":
                continue
            if (m.group(1) or m.group(2)) not in MADE_UP_HOMES:
                hit("a home folder", m.group().decode("utf-8", "replace"))
        for m in WINDOWS_HOME.finditer(text):
            if m.group(1) not in MADE_UP_HOMES:
                hit("a home folder", m.group().decode("utf-8", "replace"))
        if shapes:
            for kind, shape in SHAPES:
                if shape.search(text):
                    hit(kind)
    # A picture by any name it was stored at, or by its bytes: stored as
    # it is, or inside an archive (an Anki package's media).
    named = named_picture or path.lower().endswith(IMAGES)
    if (named and PROVENANCE.search(data)) or any(is_picture(text) and PROVENANCE.search(text) for text in texts):
        hit("a provenance block")


def stored_at():
    """Each (object, path) any commit wrote: what every commit added or
    changed, against each parent, the first commit included."""
    # Settings that change this output (combined merges, signatures shown,
    # renames as one entry) are set here, so the parse never depends on them.
    fields = git("log", "--all", "--raw", "--diff-merges=separate", "--no-show-signature", "--no-renames", "--root", "--no-abbrev", "-z", "--format=").split(b"\0")
    at = 0
    while at < len(fields):
        meta = fields[at].rsplit(b"\n", 1)[-1]
        at += 1
        if not meta.startswith(b":"):
            continue
        _, _, _, sha, status = meta.split()[:5]
        count = 2 if status[:1] in (b"R", b"C") else 1
        names = fields[at:at + count]
        at += count
        if names and sha.strip(b"0"):
            yield sha.decode(), names[-1].decode("utf-8", "replace")


def main():
    # A shallow clone holds only part of the history this check vouches for.
    if git("rev-parse", "--is-shallow-repository").strip() == b"true":
        raise Unreadable("a shallow clone holds only part of the history; fetch it all first (git fetch --unshallow)")
    # Only what can be published names an address public: a stash or other
    # local ref can't.
    identities = {a.lower() for a in git("log", "--branches", "--tags", "--remotes", "--format=%ae%n%ce").decode().split()}
    tags = [t for t in git("for-each-ref", "refs/tags", "--format=%(objecttype) %(refname)").decode().splitlines() if t.startswith("tag ")]
    identities |= {a.strip("<>").lower() for a in git("for-each-ref", "refs/tags", "--format=%(taggeremail)").decode().split() if a}
    public = public_addresses(identities)
    hits = set()
    # Every object, with every path it was stored at: the same bytes can be
    # stored at several, and rev-list names each object by one only.
    paths = {}
    for line in git("rev-list", "--objects", "--all").decode("utf-8", "replace").splitlines():
        sha, _, path = line.partition(" ")
        if path:
            paths.setdefault(sha, []).append(path)
    for sha, path in stored_at():
        if sha in paths and path not in paths[sha]:
            paths[sha].append(path)
    batch = subprocess.Popen(["git", "cat-file", "--batch"], stdin=subprocess.PIPE, stdout=subprocess.PIPE)
    for sha, stored in paths.items():
        stored = [path for path in stored if path not in PLANTS]
        if not stored:
            continue
        theirs = [path for path in stored if path not in OWN]
        batch.stdin.write(sha.encode() + b"\n")
        batch.stdin.flush()
        header = batch.stdout.readline().split()
        # Every object rev-list named is there, so anything but its header
        # (git stopped, or said "missing") means the scan can't finish.
        if len(header) != 3:
            raise Unreadable(f"git gave no object for {sha}: {b' '.join(header).decode('utf-8', 'replace') or 'nothing'}")
        data = batch.stdout.read(int(header[2]))
        if len(data) != int(header[2]):
            raise Unreadable(f"git gave only part of {sha}")
        batch.stdout.read(1)
        if header[1] == b"blob":
            # This check's own files hold the shapes it looks for, but never
            # an address or a home folder.
            pictured = any(path.lower().endswith(IMAGES) for path in stored)
            scan(theirs[0] if theirs else stored[0], data, public, hits, shapes=bool(theirs), named_picture=pictured)
    batch.stdin.close()
    if batch.wait() != 0:
        raise Unreadable("git's object reader failed")
    # Every path any commit ever touched (one object can sit at several).
    for path in set(git("log", "--all", "--name-only", "--format=").decode("utf-8", "replace").splitlines()):
        if "gen/apple/" in path:
            hits.add(f"{path}: a file under gen/apple")
    messages = [
        tuple(c.strip().split("\x00", 3))
        for c in git("log", "--all", "--format=%H%x00%ae%x00%ce%x00%B%x01").decode("utf-8", "replace").split("\x01")
        if c.strip()
    ]
    for tag in tags:
        name = tag.split(" ", 1)[1]
        messages.append((name, "", "", git("cat-file", "tag", name).decode("utf-8", "replace")))
    for sha, author, committer, message in messages:
        where = f"commit {sha[:12]}" if not sha.startswith("refs/") else sha
        for m in TRAILER.finditer(message):
            hits.add(f"{where}: an AI trailer: {m.group().strip()}")
        scan(where, f"{author}\n{committer}\n{message}".encode(), public, hits)
    for line in sorted(hits):
        print(line)
    return 1 if hits else 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Unreadable as error:  # the scan couldn't finish: never "possible leaks"
        print(f"leak-check: couldn't finish: {error}", file=sys.stderr)
        sys.exit(2)
    except Exception as error:  # the scan itself failed
        print(f"leak-check: {error!r}", file=sys.stderr)
        sys.exit(2)
