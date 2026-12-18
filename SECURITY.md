# Security

## Reporting a problem

Please report security problems privately, not in a public issue: on the repository's **Security** tab, choose **Report a vulnerability**. Only the maintainer sees the report. Say what you found, how to reproduce it, and what it lets someone do.

You'll get a reply as soon as the maintainer can look at it. Kata is maintained by one person, so please allow some time. Once a fix is out, the report is published with credit to you, unless you'd rather stay unnamed.

## What counts

Anything that lets someone read, change or destroy a person's cards without their say, or run code on their device. In particular:

- **Shared decks and imports:** a deck file, card or picture that runs script, reaches the network or writes outside the library when opened, studied or imported.
- **The local API:** a web page, program or other account on the same computer reaching the cards when Connections is off, or doing more than [the API's safety rules](docs/api.md#safety-rules) allow. The limits those rules already name are known.
- **The sync folder:** a file placed in the folder that makes a device write outside it, or corrupts a library beyond what restoring a backup fixes.

## Supported versions

Only the latest release gets fixes.
