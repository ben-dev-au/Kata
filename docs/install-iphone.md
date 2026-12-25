# Installing Kata on an iPhone

Kata isn't on the App Store. You install it yourself with **SideStore**, a free app that installs apps signed with your own Apple Account. Kata and SideStore need iOS 15 or later, a free Apple Account, and a computer once, to set SideStore up.

## What to know first

- **Every 7 days** an app installed this way must be refreshed, which SideStore does when you open it (with its VPN on, see below). If you miss it, Kata won't open until you refresh it. **Your cards are safe:** they stay on the phone, and in your sync folder if you chose one, and are all there when Kata opens again.
- **A free Apple Account can have 3 such apps** at once. SideStore itself is one of them.
- **SideStore needs its VPN app on** (it stays on the phone; nothing leaves it) whenever it installs or refreshes an app.

## Set up SideStore

Follow SideStore's own guide at [docs.sidestore.io](https://docs.sidestore.io/docs/installation/prerequisites): it is kept up to date as iOS changes. In short, you install a small helper on your computer, connect the iPhone by cable, sign in with your Apple Account, and install SideStore. On the iPhone you then trust your Apple Account under **Settings › General › VPN & Device Management**, turn on **Developer Mode** under **Settings › Privacy & Security**, and install SideStore's VPN app.

The setup leaves a pairing file on the phone that lets SideStore sign apps without the computer. An iOS update can make it stop working; SideStore's guide says how to make a new one.

## Install Kata

1. On the iPhone, open the project's Releases page on GitHub in Safari, and download the `.ipa` file from the newest release. It goes to **Downloads** in Files.
2. Turn on SideStore's VPN.
3. Open **SideStore**, go to **My Apps**, tap **+**, and choose the `.ipa` in Files.
4. When it's done, Kata is on your Home Screen.

A newer version installs the same way, over the old one; your cards stay.

## Where your cards go

The first time Kata opens, it asks where to keep your cards:

- **iCloud Drive:** Files opens. It may open wherever Files last was: go to **iCloud Drive** itself (under **Browse**), and choose **Open** there. Kata makes its own `Kata` folder at the top of iCloud Drive, so you don't need to make one. If a Mac has made it already, you can open either iCloud Drive or that `Kata` folder: both lead to the same place.
- **Another folder…:** choose a folder another app shares, such as one in Dropbox (it appears in Files once that app is installed). Kata makes a `Kata` folder inside it, unless the folder you choose is already called `Kata`.
- **Only on this device for now:** you can turn on sync later, in **Settings**, under **Sync and backups**.

Kata doesn't open straight at iCloud Drive because that needs a paid developer membership.
