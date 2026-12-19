# Contributing

Kata is a personal project, built mostly by one person, in the open. Bug reports and ideas are welcome as GitHub issues. Pull requests are welcome too, but for anything beyond a small fix, open an issue first so we can agree on the shape before you spend time on it.

## Licence of contributions

Kata is under the GNU Affero General Public License, version 3 or later. Anything you contribute is under the same licence. There is no contributor agreement.

## Before a pull request

- Run `scripts/check.sh`. It formats, lints and tests everything, checks the text rules below, and stops at the first failure. The README lists what it needs, under [Build it](README.md#build-it) and [Work on the code](README.md#work-on-the-code).
- Every change to behaviour comes with a test that fails without it.
- Tests use made-up data only: no real names, addresses, decks or file paths.

## Text rules

The checks enforce most of these:

- Australian or British spelling in names, comments and docs (`colour`, `behaviour`, `normalise`), except where a library forces otherwise.
- No long dashes (em or en dashes). Use a comma, colon, semicolon or parentheses; write ranges as "10 to 20".
- No raw invisible or direction-changing characters; write them as escapes.
- A licence line (`SPDX-License-Identifier: AGPL-3.0-or-later`) at the top of every source file.
- Plain words in anything a person reads: say what something does, not how it's built.

## Where things are

[docs/architecture.md](docs/architecture.md) maps the crates and the app. The file formats are in [docs/data-model.md](docs/data-model.md), [docs/sync-format.md](docs/sync-format.md) and [docs/import.md](docs/import.md); the local API is in [docs/api.md](docs/api.md).
