# Keys: what exists, who holds spares, what to do if one leaks

For the owner. No real key is in this repo, and none must ever be: only the public halves appear in
`launcher/branding.json` and `launcher/src-tauri/tauri.conf.json`. Test keys in the tests are labelled as such and
sign nothing real.

## The keys

| Key | What it signs | Public half lives in | Private half today | Spare? |
|---|---|---|---|---|
| **Updater key** (minisign, Tauri) | Every launcher download. Launchers install nothing else. | `tauri.conf.json` `plugins.updater.pubkey` | GitHub secret `TAURI_SIGNING_PRIVATE_KEY` only | Yes: `branding.json` `updates.backup_pubkeys` (none listed yet). Any listed spare signs releases too (`update.rs` `spare_keys`). |
| **Release-log key** (Ed25519) | The release log ("the chain"): every release, Host pack, addons pack, pinned server source. Also the allow-list for Help share. | `branding.json` `release_log.public_key`, `hosting/kit/tools/wunet/release-log.json` (empty: not made yet) | The owner's PC (`%USERPROFILE%\.leyline\release-log.key`) once made | A copy of the same key, offline. A second, different release-log key is NOT supported yet (it would need a signed hand-over entry). |
| **Council keys** (Ed25519, three) | Blocks of a realm or relay: valid with 2 of the 3 signatures, a reason and an expiry (`p2p/mesh.rs`, `wunet/mesh.py`). | `branding.json` `council_keys` (empty: no council block is valid) | Three different people, one key each | The council is its own spare: any two of three still work. |
| **Realm keys** (Ed25519, one per hosted world) | The world's listing heartbeat and its half of character saves and login agreements. | Inside each signed record | The host PC (`peer.key` / the host kit's realm key) | Back up with the world (Host › Back up). A lost realm key = the world gets a new id; players' characters are kept by their own saves. |
| **Passport keys** (each player's own) | The player's devices, world keys, friendships. | The player's records | The player's PC; the 12-word phrase brings it back | The phrase, and 2 guardians. Not the owner's to hold. |

## Who should hold spares

TODO(owner): name them. A suggestion:

| Key | Holder 1 | Holder 2 | Holder 3 |
|---|---|---|---|
| Spare updater key A | TODO(owner) | | |
| Spare updater key B | TODO(owner) | | |
| Release-log key (copy) | the owner (USB stick) | TODO(owner) (sealed envelope) | |
| Council key 1 / 2 / 3 | TODO(owner) | TODO(owner) | TODO(owner) |

Pick people who don't all live together, don't all use the same cloud, and would still answer if the owner
couldn't. Two spare updater keys with two different people means losing one person or one stick is not the end.

## Making a spare updater key and handing it over offline

1. On a PC that is not connected to anything you don't trust (offline is best), with Node.js:

       npx @tauri-apps/cli signer generate -w E:\leyline-spare-A.key

   straight onto a USB stick (`E:` here). Choose a strong password. It writes `leyline-spare-A.key` (the private
   key, encrypted with the password) and `leyline-spare-A.key.pub` (the public half).
2. Put the public half (the text of the `.pub` file) into `launcher/branding.json` → `updates.backup_pubkeys` and
   ship a release. From that release on, launchers accept builds signed with this spare.
3. Hand the stick over in person. Give the password separately (on paper, or said aloud), never in the same
   envelope and never in a chat, e-mail or screenshot.
4. The holder keeps the stick somewhere safe and offline, tests once that it builds
   (`python3 launcher/scripts/build_anywhere.py --check --key E:\leyline-spare-A.key`), and does nothing else with
   it until it is needed ([BUILD-ANYWHERE.md](BUILD-ANYWHERE.md)).

The release-log key is copied the same way: the file onto two sticks, one with the owner, one sealed with a second
person. Council keys are each made by their own holder on their own PC
(`python3 -m wunet.releaselog keygen --out <file>` makes an Ed25519 key the same way and prints only the public
half); only the public halves come to the owner for `council_keys`.

## If a key leaks (or might have)

**An updater key (main or spare).** Someone could sign a launcher that installs.
1. Ship a release, signed with a key that did not leak, whose `tauri.conf.json` / `backup_pubkeys` no longer list
   the leaked key (and that lists a new spare). Launchers that update to it stop trusting the leaked key.
2. Until they update, they could accept a bad build only if it also reaches them through a source they read (GitHub
   releases, the mirrors, the chain's mirrors). Watch those; say what happened on the Discord and the site.
3. If the main key leaked, make the new main key on an offline PC and put it in GitHub's secret.

**The release-log key.** Someone could sign false chain entries (false mirrors, false file hashes; never a launcher
install, which still needs the updater key).
1. Stop signing with it. Make a new release-log key.
2. Ship a launcher release with the new public key in `branding.json` (`release_log.public_key`). Launchers then
   refuse chains under the old key; the new chain starts fresh (its first entries re-list the current files).
3. Help share pauses on each PC until its new chain arrives (it only shares what the trusted chain lists).

**A council key.** One key alone can't block anything (it needs two).
1. Ship a release with a new third key in `council_keys` in place of the leaked one.
2. If two leaked: ship that release first, with two new keys. Blocks expire within 90 days at most anyway.

**A realm key.** The host makes a new world key (the world gets a new id); its old records expire within 15 minutes.

## What is never done

No key in the repo, in a chat, in a cloud folder, in a screenshot, in the issue tracker or in a log. The tools print
only public halves. If you are not sure whether something is a public or a private half, treat it as private.
