# Privacy

**Status, 28 Nov 2026:** what this page says is built into the launcher and checked by its automated tests on one
PC. The test on two real PCs ([the way forward](way-forward.md), phase 1's gate) is still to do.

## What Leyline keeps

Nothing. We run no server, no relay and no lookup of our own, so there is nowhere for us to keep anything: no
accounts, no emails, no passwords, no internet addresses, no keys, no friend lists, no play time. Everything below
lives on your PCs, on your friends' PCs, or on public networks you choose to use.

## Your Passport on this PC

Your [Passport](passport.md) key is a file in Leyline's folder (`peer.key`). Whoever has that file, or your recovery
words, is you to your friends and their worlds.

- **A passphrase (optional).** **Your Passport**, **Privacy**, **A passphrase on this PC**: type one twice and press
  **Set a passphrase**. The key file is then locked (Argon2id and ChaCha20-Poly1305), and Leyline asks for the
  passphrase once each time it starts. Without one (the default), anyone who uses this PC as you can be you. If you
  forget it, your recovery words still bring your Passport back.
- **The old file is kept aside.** Setting a passphrase moves the plain key file into Leyline's `passport` folder;
  Leyline never deletes it. Once your passphrase has opened the lock, **Delete the plain copy** removes it (it asks
  for the passphrase again first).
- **Take it off** puts the plain file back and keeps the locked one aside.
- **No system keychain.** Leyline doesn't use your system's password store: on Linux that needs extra system
  software. This may come later.
- **While Leyline runs**, your key is open in its memory (it still opens your friends' sealed messages and proves
  your mailbox). The passphrase protects the file on disk, not a PC someone is already using as you.

### Your Passport key stays put

Each PC on your Passport has its own **device key** (`passport/device.key`, not locked). Day to day, your launcher
signs with it: your profile card, your half of a friendship, your messages to friends, your beacon on your home
network. Each of those carries a short record, signed once by your Passport key, saying "this device is mine".
Your friends check both. Your Passport key itself signs only the big things: adding or removing a device, your
guardians, moving to a new key, and stopping a theft.

The record that travels with your device's signatures has **no name in it**. Your PC's name (often your own name)
stays in the device list on your own PCs.

Records signed by your Passport key before device keys stay valid.

## Who sees what

| What | Who sees it |
|---|---|
| Your profile card | Your friends, and someone you send a friend request to |
| Your name, picture, status | As you choose, each one: **Only me**, **Friends** or **Anyone** |
| When you're online, what you're playing | Your friends only (**Only me** for "Playing now" hides what you play) |
| Your friendships | You and that friend |
| Your world key and account name on a world | That world's host |
| Your recovery words | Nobody. Never type them anywhere but Leyline |

Pick these in **Your Passport**, **Privacy**, **Who sees what**. Everything starts at **Friends**.

**Only me** never leaves your PC: a hidden name shows as "Hero" and four letters of your code. **Anyone** reaches
people who aren't your friends only while your Passport's **public pointer** is on (off by default; it has no switch
on a page yet). Showing that card to people who ask your PC for it is **coming**; until then, **Anyone** shows
nothing more than **Friends**.

## What each kind of record shows

- **Friend code** (`LF1-…`): your Passport's public key, a token that lets one person ask you, and the community
  relay whose mailbox you read. Give it only to people you want as friends.
- **Profile card**: your name, picture and status as you chose, the worlds you show friends, your mailbox's relay.
- **Friendship**: the two of your public keys and the day, signed by both.
- **Messages to friends** (requests, presence, invites): sealed to that friend. Only they can open them.
- **Beacon on your home network**: your public key and a port, every 10 seconds, to PCs on the same network. Your
  name too only if **Seen on this network by** (Friends, Your profile) is **Everyone**; **Nobody** stops it.
- **Login record on a world**: the world key, the world, your account name there and a number.
- **Character saves**: signed by the world key, never your Passport key. Backups on friends are sealed so they
  can't open them.

## What a host sees

A world's host sees the key your launcher made just for that world, never your Passport key, so two hosts can't
put their notes together. They see your account name there, your characters on their world, and (on the same
network, or straight across the internet) your internet address, as in any game with a friend. Through a mutual
friend or a community relay, they don't see your address.

## What a relay sees

- **A friend or community relay carrying a connection** sees sealed bytes it can't read, how much passes, and the
  internet addresses of the two ends it talks to.
- **A community relay's mailbox** holds sealed messages for a peer id. It sees that id, sizes and times, and the
  address of whoever posts or fetches. It can't read the messages or tell who wrote them.

## What the public lookup network (DHT) shows

- **Realms** a host chose to list: the realm's key, the devices it is served from, the addresses its host chose to
  publish, and where its signed record can be fetched.
- **Your Passport pointer**, only while your public pointer is on (off by default): your Passport's public key and this
  device's connection key. No name, no address unless you add one.
- Your launcher only asks; it answers no one's lookups.

## Bug reports

**Help**, **Report a bug** sends only what you type and, if you tick it, the launcher's last log lines. Before
anything leaves, Leyline takes out user names in folder paths, tokens and keys, emails, internet addresses, and any
recovery words pasted by mistake (12 or more in a row).

## How to delete things

- **A friend**: **Remove** on their name ends the friendship on both PCs.
- **A device**: **Your Passport**, **Devices**, **Remove**.
- **Your card's parts**: set them to **Only me**. Friends get the new card with your next update; a friend's PC may
  still hold the old one until then.
- **Your Passport pointer**: it is off unless you turned it on; turned off, public lookup nodes forget it within a few
  hours.
- **Everything on this PC**: close Leyline and delete its folder (keep your recovery words, or a backup file, if you
  want to be you again).
- **What your friends' PCs hold** (your card, sealed backups, your half of a friendship) is on their PCs. Removing
  them as a friend ends the friendship; the rest ages out.

## Still to come

- Telling friends when you remove a device, so they refuse its signatures too (today only your own PCs know).
- The **Anyone** card for people who aren't friends, while your pointer is on.
- Scanning the pairing QR code with a phone (the PC shows it today and takes its text).
