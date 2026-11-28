# Build the launcher anywhere

For the owner and the spare-key holders ([KEYS.md](KEYS.md)). Today every launcher release is built by GitHub
Actions. If GitHub is gone, or the main updater key went with it, any PC can build and sign a release that every
installed launcher accepts, as long as it is signed with the main updater key or one of the spare keys listed in
`launcher/branding.json` → `updates.backup_pubkeys`.

The script: `launcher/scripts/build_anywhere.py` (Python 3, standard library only). Its test:
`python3 launcher/scripts/test_build_anywhere.py`.

## What you need on the PC

- The source: a clone of the public repo (GitHub, or the Codeberg copy: `git clone https://codeberg.org/orionopenwow/leyline`).
- Node.js 20 or newer, and Rust (<https://rustup.rs>).
- Windows: nothing else. macOS: Xcode's command line tools (`xcode-select --install`). Linux (Debian/Ubuntu):
  `sudo apt install libwebkit2gtk-4.1-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev build-essential`.
- The signing key file and its `.pub` beside it (a USB stick; never copy the key onto the PC's disk if you can
  avoid it), and its password.

Each PC builds for its own system: a Windows PC makes the Windows installer, a Mac the macOS app, a Linux PC the
AppImage. Build on one, two or three PCs into the same folder: the script merges them into one `latest.json`.

## Build

From the repo folder:

    python3 launcher/scripts/build_anywhere.py --check --key E:\leyline-spare-updater.key
    python3 launcher/scripts/build_anywhere.py --key E:\leyline-spare-updater.key --out leyline-release --version 0.4.2

(On Windows use `py -3` for `python3`.) The first line only checks: the key's public half is one the launchers
trust, and Node and Rust are there. The second builds (about 10 to 20 minutes the first time) and asks for the key's
password. The key goes to the build in its environment only; it is never printed or saved anywhere else.

`--version` stamps the version into the launcher first. Use one above the newest release, or the launchers will
not take it (they never install the same or an older version).

When it finishes, `leyline-release/` holds:

    latest.json                       the manifest every launcher reads (all platforms built so far)
    SHA256SUMS.txt                    checksums of every file
    launcher-v0.4.2/                  the installer(s), their .sig files and a copy of latest.json

## Where the files go

The folder is laid out like every Leyline mirror, so launchers find it in any of these places:

1. **A mirror in branding.json.** Put the whole folder at an https address listed in `updates.mirrors` (today the
   old site's `/wrath/leyline/releases/`). Pass that address as `--base-url` when building (by default the script
   uses the first mirror in branding.json), because `latest.json` names its downloads under it.
2. **A mirror the release log names.** With the release key ([KEYS.md](KEYS.md)), add a `launcher` entry to the
   chain naming the folder's address (`hosting/kit/tools/wunet/releaselog.py append`, or
   `tools/release-mirror`). Launchers then look for `<address>launcher-v0.4.2/latest.json` there, checked against
   the sha256 in the entry. Any static https host works (Codeberg Pages, a friend's web space).
3. **Help share.** Once the release log names the files, players who help share (`p2p/share.rs`; on by default
   with Be a node) fetch them from that mirror and pass them on by torrent, so the files keep moving even if the
   mirror goes.

Whichever way, every launcher checks the download's signature with its built-in key and the spare keys before it
installs anything. A wrong or unsigned file is refused.

## If something goes wrong

- "this key's public half is not one the launchers trust": the key is not the main one and not listed in
  `updates.backup_pubkeys`. A spare must be listed (and that list shipped in a release) before it can sign one.
- "the build made no signed updater files": the password was wrong or the key file is not a Tauri signing key.
- A macOS build is not notarised (as today): players open it with right-click › Open the first time.

## Not done yet

- Uploading: the script fills the folder; putting it online is by hand.
- A GitHub release is not made (that is CI's job while GitHub is there).
