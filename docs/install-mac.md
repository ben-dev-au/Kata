# Installing Kata on a Mac

Kata needs macOS 11 (Big Sur) or later.

Kata isn't signed by Apple (that needs a paid developer membership), so the first time you open it, macOS stops it and you allow it once in System Settings. After that it opens like any other app.

## Download and install

1. From the project's Releases page on GitHub, download the `.dmg` file from the newest release.
2. Open the `.dmg`, and drag **Kata** onto **Applications**.
3. Eject the `.dmg` (in Finder's sidebar), and delete it if you like.

## Open it the first time

1. Open **Kata** from Applications. macOS says it can't check Kata for malicious software. Choose **Done** (not **Move to Bin**).
2. Open **System Settings**, then **Privacy & Security**, and scroll down to **Security**. It says Kata was blocked. Choose **Open Anyway**, and enter your Mac's password.
3. macOS asks once more. Choose **Open Anyway**.

On macOS 14 (Sonoma) or earlier there is a shorter way: in Applications, Control-click **Kata**, choose **Open**, then **Open** again. Older versions call System Settings "System Preferences", and its **Open Anyway** is under **Security & Privacy**, **General**.

From now on, Kata opens normally. A newer version, installed the same way, asks once again.

## Where your cards go

The first time Kata opens, it asks where to keep your cards:

- **iCloud Drive:** your Mac and iPhone keep the same cards, in a folder called `Kata` at the top of iCloud Drive. Kata makes it, or uses the one already there.
- **Another folder…:** any folder your devices share, such as one in Dropbox. Kata makes a `Kata` folder inside it, unless the folder you choose is already called `Kata`.
- **Only on this device for now:** you can turn on sync later, in **Settings**, under **Sync and backups**.

Your library itself stays in Kata's own folder on the Mac; the sync folder holds the changes your devices share, and daily backups.

## Removing Kata

Drag Kata from Applications to the Bin. Your cards stay in `~/Library/Application Support/au.ben-dev.kata/` (and in the sync folder, if you chose one) until you delete those too.
