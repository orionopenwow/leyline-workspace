# Characters that survive

**Status, 27 Nov 2026:** keeping your character on a friend's world **works today**. Signed saves of the characters
on your own PC, sealed backups on friends, fingerprints (witnesses) and moving a character between the worlds on your
PC **work today** in the launcher's tests; they haven't been tried on a real world yet, so treat them as new. Visits to
a friend's world and moving a character onto a friend's world are **built and pass the launcher's tests** (two
launchers in one test, made-up database rows); they still need a real test between two PCs, so they are new too.

A world lives on someone's PC. PCs get turned off, sold and reinstalled. This page is about keeping your character
when that happens.

## What works today

- **On your own PC.** Single player, the original world and Your Den keep your characters on your PC. They are
  saved as you play, backed up once a day and before every engine update. See [Single player](single-player.md).
- **On a friend's world.** When a friend invites you, your launcher proves it's you with its own key. Your
  character stays on their world, and next time you press **Join again**. See [Friends](friends.md).
- **On a new PC.** Bring back your saved key (**Settings**, **Your Leyline network key**, **Bring back my key…**)
  and your characters on friends' worlds are still yours.
- **If you lost your key.** The host can invite you again and use **Give their characters to…** on your old row in
  their friends list.

### Signed saves

When a world on your PC stops, every 30 minutes while it runs, and when you press **Back up now** on the
**Characters** page, the launcher writes down each of your characters: level, race, class, items, finished quests,
standing, skills, spells, achievements and raid lockouts. Only numbers and ids go in, never game files. Each save is
signed twice: by the world's key and by your key. Each save points to the one before it, so the line of saves can't
be changed or quietly rolled back. The last 20 saves of each character stay on your PC. If nothing changed, no new
save is made.

When a friend's character is on your world, your launcher signs its save first and sends it to that friend, whose
launcher checks it and signs it too. Both of you keep the same save.

### Sealed backups on friends

After a save, your launcher seals the newest one so only your key can open it and sends it to 3 friends (the ones you
played with most lately). They can't open it. Each friend's launcher keeps at most 20 MB of other people's copies,
newest first. On a new PC, bring back your key and press **Get my characters back from friends** on the
**Characters** page: your friends' launchers send the copies back. You can turn off keeping friends' copies.

Copies travel the same way friends' messages do, so today they reach a friend on your network, or one whose address
you share.

### Witnesses

Every friend also gets a short signed fingerprint of your newest save. If someone shows an old or changed save, the
fingerprints show it.

### Moving to another world on your PC

On the **Characters** page, press **Bring to another world** under a character, pick the world, then
**See what comes**. You see what comes along, what goes to your vault and what stays behind. Press **Bring** to move it.

- **Your character and level come with you**, up to the new world's highest level (60 in the original world).
- **Items come by in-game mail**, where the new world has them and your level can use them.
- **Items the new world doesn't know go to your vault.** They wait there in case they come back to a world that knows
  them.
- **Gold never travels.** You start with none in the new world.
- **No trading between worlds.** Items can't be sent from one world to another, only with the character.
- **Raid lockouts and quests in progress stay behind.** You pick talents again. If your level is lowered, spells are
  learned again for the new level and profession recipes stay behind.
- **Both worlds must be stopped**, and the new world is backed up first. If anything goes wrong, nothing is written.

### Visits to a friend's world

On the **Characters** page, press **Visit a friend's world** under a character. Your launcher asks your friends which
of their worlds take visitors; pick one, read what its visits bring home, and press **Go**.

- **Your friend decides what comes home.** Each world that takes visitors picks one of three:
  - **Story**: only achievements come home.
  - **Adventure**: levels, XP, finished quests, standing, skills and new spells come home.
  - **Full**: all of that, and up to 12 items a visit, if your home world has them and your level can use them.
- **Gold never comes home**, and nothing can be traded from one world to another: the things you bring are bound to
  you on your friend's world.
- **Your character waits at home, set aside**, while it visits: you can't play it there, back it up, bring it
  elsewhere or send it on another visit until it is back. So there are never two of it.
- **While you play there**, your friend's world signs a checkpoint every few minutes when something changed.
- **Go home**: press it on the line that says where your character is. Your friend's world signs what happened and
  sends it back, and the visiting character leaves their world. If their world stops, it does the same by itself.
- **What came home**: you see each thing that came back. Untick what you don't want and press **Bring it home**. Your
  own world keeps its own rules (its highest level, items it has). Anything your friend's world claims that the visit
  itself doesn't show is refused.
- **If your friend's world doesn't answer**, press **Bring home what was saved**: what its signed checkpoints prove
  comes home, and items wait in your vault, because nobody can be sure they came back.
- You must have joined your friend's world once (with their invite), so your character goes on your own login there.

### Moving to a friend's world for good

Tick **Move there for good** in the same panel; only worlds that take newcomers are listed. Your friend's world checks
your signed save, makes your character under its own rules (as **Bring to another world** does), and signs that it
took it. Your old home keeps a note that it moved: it can't be played or saved there any more, and its saves go on
from your friend's world.

### Friends' characters on your worlds

Under **Friends' characters on your worlds** on the **Characters** page, each of your worlds has **Accept visitors'
characters**, what visitors take home (Story, Adventure or Full), and **Friends can move a character here for good**.
The visitors on your world now are listed there, each with **Send home**. Your world must be running for a visit to
start.

## What still needs a real test

Visits and moves have only run between two launchers inside one test, on made-up database rows. Until two people try
them on two PCs, treat them as new: the messages go the way friends' messages do (the same network, a shared address,
or connections by key), and a world's own database has never been written by them yet.

## Friends' characters on your world

When you host, your friends' characters on your world are saved by your launcher and signed by your world, then
sent to that friend to sign as well. A friend who joined with their Passport is reached through the Friends list:
when they join, their launcher tells your world (sealed, only if you are on their Friends list) which friend they
are. Until they sign, your half of the save waits on your PC. Built and tested on one PC.

## What we keep

Nothing. Saves live on your PC, on the host's PC and, sealed, on the friends you pick.

## Still being decided

- Whether sealed backups on friends are on by default (today: on, 3 friends).
- How a world says which characters it accepts from elsewhere (today: the three tiers and the newcomers switch above).
- Whether what came home to a character whose home world is gone (kept with its saves today) should be added when it
  next moves to a world (not built).
