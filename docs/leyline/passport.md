# The Passport

**Status, 28 Nov 2026:** partly works today. The recovery phrase, devices, guardians, a key for each world and the
login record are built and tested inside the launcher. The test on two real PCs ([the way forward](way-forward.md),
phase 1's gate) is still to do, so treat it as new.

The Passport is how you log in with Leyline when no website and no server of ours is there to log in to. It is a
key on your PC. Your friends and the worlds you play on know you by it. You find it with your friends: **Single
player**, **Friends**, **Your Passport**.

## What works today

### Your Passport key and your recovery phrase

Your launcher has its own key, in a file called `peer.key` in Leyline's own folder. It never leaves your PC unless
you move it to your own other PC. Your **friend code** (`LF1-…`) is made from it, your friendships are signed with
it, and your friends' worlds know you by it.

- **A new launcher** makes its key from **12 words**. The first time you open Your Passport, give a name (and a
  picture if you like), press **Make my Passport**, write the 12 words on paper, tick **I wrote these words down**
  and press **Done**. With those words, any PC becomes you again.
- **A launcher from before the Passport** keeps the key it has, so your friends and your characters stay as they
  are. Its phrase is **24 words** (**Back up**, **Show my phrase**). They bring back the same key.
- **Back up** also has **Save a backup file…**: the same key as a file. Keep it private.
- **A passphrase on this PC (optional)**: **Privacy**, **A passphrase on this PC**. Your key file is then locked and
  Leyline asks for the passphrase once each time it starts. Your old plain file is kept aside until you delete it.
  See [Privacy](privacy.md).
- **Recover**, **With your recovery phrase**: type the words and this PC is you again (the key it had is kept aside
  in Leyline's folder). Restart Leyline after.

### Your devices

- **Devices** lists every PC on your Passport.
- **Add a device**: on the new PC, open **Your Passport**, **Recover**, **From my other PC**, **Add this PC**. On the
  PC that has your Passport, **Devices**, **Find it**. The new PC shows a 6-digit code; type it on the old one and
  press **Send my Passport**. Both PCs need to be on the same network (or the new one reachable at an address you
  type). Nothing goes through a website. If the code doesn't match, nothing is sent.
- **No network between them?** **Use a file**: the old PC saves a sealed file and shows 6 words. On the new PC, pick
  the file and type the 6 words.
- **Or scan a QR code**: beside the 6 digits, the new PC shows a QR code with the same code and a short hint of
  which PC it is. The PC with your Passport takes its text in the code box, and refuses it if the hint is another
  PC's. (A phone that scans it is coming.)
- **Remove** takes a device off your Passport. Every device holds your whole Passport today, so if a PC was lost,
  also think about guardians or a new phrase.

### Device keys for every day

Each device signs day to day with its own key: your card, your half of a friendship, messages to friends, your
beacon at home. A short record signed by your Passport key says the device is yours, and friends check it. Your
Passport key signs only device changes, guardians, moving to a new key and stopping a theft. Records signed the
old way stay good. (Your friends hear about a removed device only from your own PCs today; telling them is coming.)

### Who sees your card

**Privacy**, **Who sees what**: your name, picture, status and what you're playing, each **Only me**, **Friends** or
**Anyone**. Everything starts at **Friends**; when you're online is only ever told to friends. See
[Privacy](privacy.md).

### A different key for each world

When you join a friend's world for the first time, your launcher uses a key made only for that world. The host sees
that key, never your Passport key, so two hosts can't put their notes together to follow you. Your account name on
that world is made from the world key, the same every time. Worlds you joined before keep the login they gave you.

### The login record

When you join, your launcher and the host's launcher write one short record together: this world key, this world,
this account name, and a number that goes up each time. Both launchers sign it and both keep a copy. If the host
loses their list of friends but keeps their world, your copy brings your account back.

### Guardians

**Back up**, **Guardians**: pick 2 to 5 friends and press **Save guardians**. Their launchers get the list.

- If you lose every PC and your words: on a new PC, **Recover**, **Ask 2 guardians**. It shows a code (`LR1-…`).
  Call or meet two guardians; each opens **Your Passport**, **Help a friend**, pastes your code and sends you back
  an answer (`LG1-…`). Paste both answers. Your new PC is your Passport, with new 12 words to write down.
- One guardian alone can't do it.
- Your friends see the change after **3 days**. If someone else tries it, any PC that still has your Passport hears
  of it and shows **Stop it**.
- Worlds you joined before the Passport follow you to the new key after the 3 days. Worlds you joined with a world
  key come back with your words, or with your copy of the login record.

### The old website key

The key you used on our website stopped working when the server closed. **Back up**, **Bring in my Hero Key
file…** imports it once: your Passport keeps its id and a fingerprint, never the key. You don't need it for anything
else; you can delete the file after.

## What is coming

- **A phone that scans the QR code** (the PC shows it and takes its text today).
- **Only the Passport key on one PC**: today each device still holds the whole Passport (it opens friends' sealed
  messages); the device keys above are the first step.
- **The "Anyone" card** for people who aren't your friends, while your public pointer is on.
- **The game password**: your launcher makes a long random one and types it for you (it does this today).

Joining a friend by your Passport alone, without an invite, is built: their name on the Friends list shows **Join**
while they play a world open to friends ([Joining](joining.md#join-a-friend-without-an-invite)). Tested on one PC.

A note on world keys: each world sees a different key of yours. When you join a friend's world, your launcher tells
that one host, sealed, which Friends key is yours, so they can ask you to sign saves of your character. Only hosts
already on your Friends list are told.

## What we keep

Nothing. No keys, no emails, no internet addresses, no passwords. Your Passport, your devices and your recovery
setup live on your PCs and with the friends you choose. [Privacy](privacy.md) says what each record shows and to
whom, and how to delete things.

## Still being decided

- The name. "Passport" is the working name.
- How many guardians to suggest by default, and whether to ask for them on first run or later.
