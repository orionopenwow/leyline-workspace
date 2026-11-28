# Unstoppable Leyline: the plan after the server

**Status (2026-11-28, branch `feat-swarm2`):** a plan, with phase 1 (the Passport), phase 2's connections and
players' relays (section 3), worlds in three clicks and listing (section 4), phase 4's saves, visits and moves (section
5), the resilience gate (section 6) and doors (section 6b) built and tested on one PC; every two-PC gate test is still
to do. The swarm 2 merge is summed up in section 1b. Section 1 lists what is built. Written from the
owner's grand plan of 27 Nov 2026, the day after the only server (Hetzner) was shut down ([SERVERLESS.md](SERVERLESS.md),
[STATIC-SITE.md](STATIC-SITE.md)). Player pages: `docs/leyline/way-forward.md`, `passport.md`, `joining.md`,
`characters.md`, `guide-play-with-friends.md`.

**The goal:** Leyline needs no server of ours for anything. Not to log in, not to find friends or worlds, not to
keep characters, not to ship releases. The test (phase 5's gate): our site and our relays are off for a week and
nothing a player does breaks.

**Rules that hold throughout:** we never keep keys, emails, IP addresses or passwords. We never ship, host or share
game files. Every record is signed and every source is optional. Player pages say **Works today** or **Coming** in
a status line at the top, and never name the game, its maker or a client version in prose.

## 1. What is built today

| Part | Where | State |
|---|---|---|
| Peer key and peer id (Ed25519 in `peer.key`; id = base32(sha256(pk))[:16]) | `launcher/src-tauri/src/identity.rs` | on; Settings › Your Leyline network key saves and brings it back |
| Friend codes, signed friendships and revocations, profile cards, sealed messages | `p2p/friends.rs`, `p2p/friendnet.rs`, [LEYLINE-FRIENDS.md](LEYLINE-FRIENDS.md) | on; the relay mailbox went with the server, so off-LAN delivery needs a shared direct address |
| Friends keeping characters on a host's world (lasting login `G` + 15 from realm id and peer id) | `host/worldfriends.rs` | on |
| LAN joins (LAN finding, forwarder to the engine's 127.0.0.1 ports, realm-list rewrite) | `host/worldshare.rs` | on |
| One-click single player and the original world | `host/oneclick.rs`, `host/engine.rs`, [SINGLE-PLAYER-ONE-CLICK.md](SINGLE-PLAYER-ONE-CLICK.md) | on |
| Your Den with "Your own address" (port forward) | `host/denways.rs`, [DEN-INVITE.md](DEN-INVITE.md) | on |
| Mesh record format (`leyline-mesh-*-v1`), merge rules, blocks | `p2p/mesh.rs`, [LEYLINE-MESH.md](LEYLINE-MESH.md), [COMMONHOLD-V1.md](COMMONHOLD-V1.md) | built, on by default (no relay of ours needed) |
| Record sources with no centre: held records, static mirrors, cached peers, gossip, DHT pointers | `p2p/mesh.rs`, `p2p/gossip.rs`, `p2p/dht.rs` | built, on; tested in process and on a local test DHT only |
| Council blocks (2 of 3) and a player's own block list | `p2p/mesh.rs`, branding.json `council_keys` | built; no council keys named yet |
| Signed release log and file sharing over BitTorrent | `p2p/share.rs`, `p2p/torrent.rs`, [P2P-AND-TORRENT.md](P2P-AND-TORRENT.md) | built, off |
| Be a node | `p2p/node.rs`, `host/network.rs`, [BE-A-NODE.md](BE-A-NODE.md) | built, off |
| The Passport: recovery phrase, device records, world keys, login agreement, guardians, second device, Hero Key alias | `launcher/src-tauri/src/passport.rs`, `ui/passport.js`, [passport.md](leyline/passport.md) | on; tested in the launcher, not yet on two PCs |
| Privacy: optional passphrase on `peer.key` (Argon2id + ChaCha20-Poly1305), device-key signing of day-to-day records (`verify_owned`), card visibility per field, pairing QR, recovery words taken out of bug reports | `vault.rs`, `identity.rs` `sign_owned`, `passport.rs` `verify_owned`/`public_record`, `p2p/friends.rs` `Vis`, `pairqr.rs`, [privacy.md](leyline/privacy.md) | built (branch `feat-privacy`); tested in the launcher, not yet on two PCs |
| NAT type check (classifies only) | `p2p/nat.rs` | built |
| Connections by key: same network, direct, hole punching (with a helper), a mutual friend, community relays; sealed messages kept by a shared friend | `p2p/link.rs` (rules), `p2p/linknet.rs` (iroh, feature `link` in `app`) | on for friends; tested in one process only (section 3) |
| Character saves (`leyline-char-save-v1`, host + player signed, hash-chained), sealed backups on friends, witnesses (`leyline-char-witness-v1`), re-home between local worlds | `host/charsave.rs`, ui/characters.js, [leyline/characters.md](leyline/characters.md) | built; tested against fixture rows, not yet on a live world |
| Worlds in three clicks: Host › template › Start, the prepared database copied, Boss Rush's maps copied, background readiness, step timings | `host/quickworld.rs`, `host/engine.rs` (`Step::Copy`, `begin_prepare`), `ui/worlds.js` | built (branch `feat-worlds`); Windows proof and phase 0 numbers to come |
| One-click invite links (`leyline://join/lw1.…`, `https://leylinelauncher.com/j/#lw1.…`, signed by the peer key) | `host/invite.rs`, `deeplink.rs`, `ui/solo.js` `offerInvite`, `tools/site-static/build.py` `join_page` | built; joins through the same network today, far away needs phase 2 |
| Doors: an existing server on the network with no change to its core (signed heartbeat with a `door` join method, Passport logins made through the server's own SOAP or remote console, sealed passwords, character saves signed by the realm key, DHT pointer), and the launcher's Join through a door | `hosting/kit/tools/door/`, `door.rs`, [leyline/bring-your-server.md](leyline/bring-your-server.md) | built (branch `feat-doors`); tested with fixture rows and fake consoles, and launcher to Python door end to end on one PC; never next to a live server |

## 1b. Swarm 2 merge (`feat-swarm2`, 28 Nov 2026)

Seven branches merged on main `e4b22e9`: resilience, relays, listing, coop, visits, privacy, doors. Every part is
**built and tested on one PC** (in one process, 127.0.0.1, fixture rows, fake consoles or a memory DHT); nothing has
been run between two PCs or two homes (docs/smoke/unstoppable-owner-tests.md).

- **One claim path** (`host/worldfriends.rs` `admit_as(.., open)`): an invite ticket, a listed world's public code
  (`worldlist::public_code`) or a Friends friend vouched by their reach record where the host allows it
  (`coop::vouched`) all come in the same way; visitors' logins and device-key signing ride on it unchanged.
- **The relay node keeps the blind mailbox** (`RelayNode::mailbox`, mounted by `linknet::node_tick` while Carry
  players runs, emptied when it stops): one switch serves both (`p2p::linknet::tests::with_no_shared_friend_online_…`).
- **Device-key signing everywhere a Passport signs day to day**: link relay cards in presence and coop reach records
  now go through `identity::sign_owned` / `passport::verify_owned` too; root-signed ones still check
  (`p2p::link::tests::a_relay_card_is_signed_by_the_device_key_and_old_root_signed_ones_still_check`,
  `host::coop::tests::a_reach_record_ties_…`, `host::worldfriends::tests::a_reach_record_rides_in_the_claim_…` which
  also checks the device-signed claim still fits the line). Presence (doors, relay cards), mesh gossip and visit
  messages were already inside device-signed friend messages.
- **Gaps closed:** the world card's "Friends can join without an invite" switch and "Name this world"
  (`ui/worldopts.js`, `worldlist.browser.test.cjs` x2); a door found from its DHT pointer alone or asked again when
  its record goes stale (`door::to_ask` / `ask_doors`, called by `mesh::gather_all`;
  `door::tests::a_door_is_found_from_its_dht_pointer_alone_and_a_stale_record_is_asked_again`); listed worlds send
  their closing record when Leyline exits (`worldlist::Ticker::on_exit`, `app.rs` `listing_close_all`, best effort;
  `p2p::worldlist::tests::the_refresh_timer`). Skipped: CMaNGOS character export from doors.

Everything below is to build.

## 2. The Passport (phase 1)

Log in with no server. **Built** (`passport.rs`, `ui/passport.js`; vectors `p2p/passport-v1-vectors.json`). What was
built differs from the plan below in these places:

- **Phrase**: new roots come from 12 words: seed = HKDF-SHA256(salt `leyline-passport-root-v1`, the 128 bits, info
  `root`) (not BIP-39's PBKDF2 seed + SLIP-0010; nothing else needs to read our phrase). A `peer.key` made before the
  Passport keeps its key; its phrase is 24 words that are the seed itself. No rotation for old keys, so peer ids,
  friendships and lasting logins are untouched.
- **Devices**: every device holds the root today (the phrase or the second-device exchange gives it). Each also has
  its own Ed25519 device key (`passport/device.key`) with a root-signed `leyline-passport-device-v1` record;
  `device_secret_seed` and `verify_device_for` are for endpoints bound to the device key. Day-to-day records (cards,
  friendship halves, revocations, messages, beacons) are signed by the device key with a nameless copy of its record
  (`dev`, `dev_a`/`dev_b`; `identity::sign_owned`, `passport::verify_owned`); root-signed records stay valid. Since the swarm 2 merge, relay cards in presence and reach
  records are device-signed too. The root
  still opens sealed messages, proves the mailbox, signs the DHT pointer and derives world keys (a relay's iroh card
  is signed by the relay's own key), so
  it stays on every device for now. A pre-device-key launcher can't check device signatures (ship together).
  Revocations reach only this player's own PCs (not friends) today. Revocation
  (`leyline-passport-device-revoke-v1`) beats records with a lower or equal seq. Device records are merged at pairing,
  not synced afterwards.
- **World keys**: `PeerIdentity::derive("leyline-world-key-v1", realm id)`. New joins send a v2 claim with the world
  key (`host/worldfriends.rs`); a world joined before (`friend-worlds.json` `key` 0/1) keeps the root key and its
  login.
- **Login agreement** (`leyline-login-v1`): `{player, realm, account, created, seq}` signed by the world key and the
  world's realm key (`<share>/state/realm.key`), made in the claim handshake (`LLC1 OK <login> <half>`,
  `LLC1 SIGN`, `LLC1 KEPT`); host keeps `<share>/logins.json`, player `passport/logins.json`; a claim may carry the
  player's copy, and a host that lost `friends.json` makes the login again from it.
- **Guardians**: `leyline-passport-guardians-v1` (2 to 5 keys, root-signed), sent to each guardian with the friend
  roster. Recovery is a `leyline-passport-rotate-v1` record approved by 2 listed guardians (no Shamir shares), in force
  72 hours after the newest approval unless the old root signs a `leyline-passport-veto-v1`. Friends' launchers hold
  it until then, then countersign a new friendship with the new key; hosts move a root-key login to the new key.
  Codes are pasted (`LR1-` request, `LG1-` answer), so no network is needed between the new PC and the guardians.
  World-key logins come back with the phrase or the player's login record, not with guardians alone.
- **Second device**: commit-then-reveal X25519 over the friends' listener (`friendnet.rs` passes lines with a `pair`
  field to `passport::pair_serve`), 6-digit comparison code shown on the new PC and typed on the old one (not
  SPAKE2). No network: a file sealed with 6 random BIP-39 words (PBKDF2-HMAC-SHA256, 200,000 rounds).
- **Hero Key**: `leyline-passport-herokey-v1` keeps the key's id and a hash, never the key.

The plan as written:

- **Root key** = today's peer key. Peer id unchanged, so existing friendships and lasting logins carry over.
- **Device keys**: one per PC or phone, each with a `device` record signed by the root key. Revocable from any
  other device. Day-to-day signing uses the device key; the root key signs only device and recovery changes.
- **World keys**: one per world, derived from the root key and the world's realm id (HKDF, context
  `leyline-world-key-v1`), so two hosts can't link the same player. The account name stays derived from the world
  key, as `host/worldfriends.rs` `name_for` already does from the peer id.
- **Profile card**: today's `leyline-profile-v1`, signed by the root (or a device) key.
- **Recovery phrase**: 12 words (BIP-39 wordlist, 128 bits) that regenerate the root seed. Shown once.
- **Guardians**: 2 to 5 friends. Any 2 co-sign a `recovery` record that moves the Passport to a new root key. A
  waiting period during which any existing device can veto. Shares are sealed to each guardian.
- **Second device**: QR code or a 6-digit code (a short authenticated exchange, SPAKE2 or similar, over LAN or the
  join path), ending in a signed `device` record.
- **Login agreement**: the friend's launcher and the host's launcher sign one `login` record (Passport, world, account
  name, time); both keep a copy. The game password is random, made by the player's launcher, typed by the launcher,
  never shown. This replaces the one-time invite logins.
- **Hero Key**: optional legacy. A one-time import binds an old Hero Key to the Passport with a signed record; nothing
  needs it after that.

## 3. Connections with no relay of ours (phase 2)

Dial by Passport key. The stock game client still talks to 127.0.0.1; a local forwarder on each side carries it
(the `worldshare.rs` shape, with the address rewrite).

Order of attempts, first that works wins:

1. **Same network**: the LAN finding and forwarder already in `host/worldshare.rs`.
2. **Direct**: IPv6, or a port opened by UPnP or NAT-PMP with the player's OK.
3. **Hole punching**: QUIC with simultaneous open. Reported rates: iroh about 90% direct in production
   (https://pinggy.io/blog/iroh_1_0_dial_keys_not_ips/); a study of 4.4M attempts about 70%
   (https://arxiv.org/html/2510.27500v1).
4. **A mutual friend as relay**: opt-in, sealed end to end, capped.
5. **Community relays**: pass encrypted bytes only (the Be a node kit, retargeted).

Friend requests and messages go direct, or wait sealed with a shared friend or in a community relay's blind mailbox
(today's `mailbox.py` design, run by anyone).

### Co-op from anywhere (feat-coop, 28 Nov 2026)

Works today (built, automated tests on one PC; nothing between two homes yet):
- **Your Den and Leyline Solo invites by key**: Den Lite's friends' listeners and Leyline Solo's login front are
  offered by the host's device key, same network first, then by key; "Your own address" stays. Leyline Solo links
  carry `era=classic` so the friend's forwarder rewrites the first era's realm list
  (`p2p::linknet::tests::a_den_and_a_leyline_solo_invite_reach_the_host_by_key_through_127_0_0_1`,
  `host::coop::tests::the_era_rides_in_the_link`).
- **No relay wait**: with no relay configured the old tunnel is never started (`host::coop::tests::an_invite_never_waits_on_a_relay_that_isnt_there`).
- **Countersigning for Passport world-key friends**: reach records (`host/coop.rs`) in the sealed claim; the host
  asks that friend by Friends key and clears `pending.json` on a valid world-key signature
  (`host::charsave::tests::a_world_key_friend_is_asked_by_their_friends_key_and_their_signature_clears_pending`,
  `host::worldfriends::tests::a_reach_record_rides_in_the_claim_…`).
- **World names on invites** (`wn`, only when the host named the world; `host::invite::tests::an_invite_shows_the_worlds_own_name_and_the_hosts`).
- **Join by Passport, no invite**: a signed door in presence; refused for anyone not a Friends friend
  (`p2p::friends::tests::a_friends_presence_carries_the_door_…`, `host::coop::tests::friends_join_without_an_invite_…`,
  `friends.browser.test.cjs` "Join by Passport: …").
- **Blind mailbox on community relays** (`p2p/mailbox.rs`, kept by the Carry-players relay node and mounted as the
  `mailbox` service while it runs; `p2p::mailbox::tests::*`, `p2p::linknet::tests::with_no_shared_friend_online_…`).
- **Host switches on the world card** (swarm 2 merge): "Friends can join without an invite" and "Name this world"
  (`ui/worldopts.js`; `worldlist.browser.test.cjs` "a running world: Friends can join without an invite …").

Not built: the Den has no door (its guest logins are one per invite).

### What is built (27 Nov 2026)

- **Transport:** iroh 1.5 (MIT OR Apache-2.0; parts derived from tailscale under BSD-3), `presets::Minimal`: no
  relays or DNS of iroh's maker. Relays (hole-punch helpers) come only from signed relay cards or Settings ›
  Network; address lookup from friends' sealed presence, the LAN beacon, invite links and the Mainline DHT
  (`iroh-mainline-address-lookup`, which publishes only the helper URL, never addresses). `link::Lookup` is the
  boundary for the DHT pointers of `p2p/dht.rs` (`link::dht_lookup` = `link::DhtLookup` over `dht::lookup`: a
  Passport's or listed realm's devices and signed addresses; device keys from it are still checked at connect time).
- **Keys:** the QUIC key is this PC's **Passport device key** (`passport::DeviceKey`: `passport/device.key`, random,
  made once; a launcher from before the Passport makes it and its root-signed device record on first run). Every
  stream starts with both sides' Passport device records (`leyline-passport-device-v1`, signed by the root,
  checked with `passport::verify_device_for`, including this Passport's own revocations), so the peer key and peer id
  are unchanged, a removed device can't connect as its Passport, and a wrong device key from any hint is refused.
- **Go-betweens:** a mutual friend (Settings › Network › Help friends connect: on by default, 1 GB a day, 4 at once)
  or a community relay (Be a node plus "Carry sealed connections for other players", within Be a node's caps).
  A second seal end to end (`leyline-link-seal-v1`: X25519 with both peer keys signing the transcript, then
  ChaCha20-Poly1305 frames) means the go-between sees only sealed bytes and can't stand in for either side.
- **Relay card (go-between):** a `leyline-mesh-node-v1` record with host `<peer id>.link.invalid` and a `link` part;
  passed to friends in presence.
- **Be a node › Carry players is a real relay (28 Nov, `feat-relays`):** iroh's own relay server (`iroh-relay`
  1.5.0, feature `server`, MIT OR Apache-2.0) runs inside the launcher (`p2p/relaynode.rs`): plain HTTP on TCP 3340
  (or a free port), no TLS, no QUIC address discovery. Caps are Be a node's: players at once at the door, and the
  relay's bytes count into Be a node's daily MB (it rests at the cap). The router opens the TCP port (n0
  `portmapper` 0.20.2, MIT OR Apache-2.0) only with "Allow my router to open a port"; or the player types a port
  opened by hand; else the card says `reach: lan` and the page says plainly it can relay only for friends on its
  network. Its card (`p2p/relays.rs`) is signed by the relay's **own random key** (`relay.key`; never the
  Passport, never the device key), with the URL, the player's region setting (never geo-IP), caps, load and an
  expiry (30 min, the mesh's relay TTL). Discovery with no shared key (pkarr allows one signer per key, so there is
  no DHT "index"): friends' presence, gossip (a public card goes in the gossip store), the mirrors'
  `mesh/snapshot.json` (old cards kept 14 days as keys to look up), and the DHT under each relay's own key (kind
  `relay`: its current `host:port`). Choice: cost = round trip (HTTP `/ping`) x (1 + 2 x load), x0.5 a friend's,
  x0.8 same region; typed helpers first, then the best 2 in iroh's RelayMap, refreshed every minute as cards
  arrive. Settings › Network: Carry players (switch + cap + "carried N joins this week"), router port, Publish my
  Passport pointer, region, Advanced (ways per friend, relays known, a hand-opened port, Copy my relay card).
- **Wired in:** Invite a friend (single player, the original world) puts `~~key=` and `~~dev=` in the link and
  offers the world's two ports behind a knock from the invite's secret; Join tries the key after the same network
  and the host's own address, before the old relay, with a forwarder on 127.0.0.1 and the realm list rewrite
  (`AuthRewriter`). Friend requests, presence and messages try the key after the same network and a shared direct
  address; other messages wait with a shared friend (sealed, 7 days, 32 per person, 64 per sender, 256 in all).
- **Flags:** none from the site. On for friends by default; Settings › Network turns parts off. Port mapping is off
  until the player turns it on.
- **Tested** (`cargo test --features link p2p::link`): the order of ways, caps and refusals, the seal (including
  a go-between standing in), two launchers by key, three with a friend passing 100 KB both ways, a community relay,
  a held message delivered when the friend is back, a guest game reaching a world through 127.0.0.1 with the realm
  list rewritten, a device key that isn't the friend's refused. All on 127.0.0.1 in one process.
- **Tested (relays):** `cargo test --features link p2p::relays p2p::relaynode p2p::linknet p2p::node`: card
  sign/verify/expiry, the relay key, discovery merge (friends, gossip, mirrors, DHT refresh), choice, the door's
  caps, relayed bytes in the day's cap; `a_players_relay_brings_two_launchers_together_with_no_address_known` (two
  launchers that know only each other's device key and relay URL connect through the embedded relay, which counts
  both joins and carries bytes), `the_relay_turns_launchers_away_over_its_cap`; `network.browser.test.cjs` (every
  switch). All on 127.0.0.1 in one process.
- **Not tested:** two PCs on different home networks (the phase 2 gate, for the owner; test 6 is the relay one),
  hole punching through a player's relay across real NATs, port mapping (TCP for the relay, UDP for the endpoint), the DHT lookup and relay packets on the real DHT, IPv6,
  Leyline Solo (first-era) invites (not wired), Den invites (still the old relay or the
  host's own address).

Invite links carry the host's Passport key and world id, never an address, and open the launcher on Join
(`leyline://join/lw1.…`, built: `host/invite.rs`). The one place phase 2 plugs in is `host/invite.rs` `dial_by_key`
(the forwarder's local address for a host key and world); today it returns nothing and the same-network hint is used.

## 4. Worlds in three clicks (phase 3)

Host › template › Start, under a minute on a PC that has played before. Templates cover single player, the original
world and Your Den first. The invite link opens the friend's launcher on Join. Phase 0's timings are the baseline.

**Built (branch `feat-worlds`, 27 Nov 2026), not yet proven on Windows:**

- **The click path** (`ui/worlds.js`, the side menu's **Host** while Leyline has no server): a tile per template
  (Your own world, The original world, Your Den, which opens its own page), a Start card with the defaults in one list
  (private, levelling ×2, no roaming bots, dungeon helpers; changed later on the world's card), one **Start**, then
  **World running** with Play, Invite a friend and Stop. Playwright: at most 3 clicks from Home to World running
  (`launcher/tests/worlds.browser.test.cjs`).
- **The prepared database** (`host/quickworld.rs`): after the first `dbimport` on a PC, MySQL is stopped and its data
  folder copied to `<app>/engine-cache/base-<engine sha>/` with its root password, before any template's own SQL,
  login or realm row. A later world of any template plans `Copy` instead of `Database` + `Fill`: the copy, then its
  template SQL. One per engine; never over a world's saves; never without 2 GB to spare; an engine update fills from
  scratch. What this saves is the fill (the slowest step); the world server's first start (bots made) is unchanged.
- **Maps read once**: Single player and the original world already shared one read; Boss Rush now copies its raid maps
  from that read instead of running the map reader again.
- **Background readiness** (`engine.rs` `begin_prepare`, setting `world_get_ready`, on by default): once a game folder
  is known, the engine is fetched and the maps read on their own progress line, the map reader at below-normal
  priority. A Start pressed meanwhile waits for it and goes on with what's left.
- **Timings**: each step's seconds in the world's `logs/setup.log` and in `<app>/world-timings.log`
  (`<unix> <world> <step> <secs>`, plus `total-fresh`, `total-prepared`, `total-start` or `total-prepare`). The table
  to fill is [smoke/worlds-three-clicks.md](smoke/worlds-three-clicks.md).
- **Invite links** (`host/invite.rs`): `lw1.<base64url doc>.<base64url Ed25519 sig>`, signed by the peer key over
  `leyline-world-invite-v1`; the doc carries the host key, the world's realm id, the template, the host's name, the
  world's invite secret, a one-time code (the 7-day ticket login), an optional same-network hint (private addresses
  only) and the expiry. Opening it checks all of that and shows "Join <name>'s world?"; Join turns it into the link
  `join_invite` already takes, so the lasting-login handshake (`host/worldfriends.rs`) is unchanged. The site's `/j/`
  page reads the invite from the fragment only (never sent to the site), opens `leyline://join/<invite>`, and offers
  Get Leyline. Playwright: 1 click from the invite to joining.

**List this world (branch `feat-listing`, 28 Nov 2026), built and tested on one PC:**

- **The switch** (`ui/worldlist.js` on the World running card; `world_set_listed`, `world_listed_get`,
  `world_listing_details`): off by default, kept per world in `<app>/listed-worlds.json` with the world's public join
  code, its tags and the player's region (`p2p/worldlist.rs` `Saved`).
- **The record**: a mesh realm heartbeat (`kind: realm`, `wu-listing-heartbeat-v1`) signed by the world's realm key:
  name, template and rules, players and bots, the launcher's version (data only), region, tags, `since`, and
  `record.join = {by: "key", peer, device, code}`. No endpoint, no address. Put in this PC's record store (gossip to
  friends and the same network) and as the realm key's DHT pointer (`dht::publish_realm`, the record's hash in it),
  every 5 minutes while the world runs (`worldlist::Ticker`, one thread, `listing_loop_start`). Stop or unlist: a
  signed closing record (higher `seq`, `status.closing`, no join block) replaces it, the DHT pointer is withdrawn, the
  code closes and is made anew next time. Leyline exiting sends the closing record too (best effort, swarm 2 merge).
- **The public code** opens the same two doors as an invite's secret, for that world only: the connection's knock
  (`linknet.rs` precheck → `worldlist::public_knock_ok`) and the lasting-login claim (`worldfriends.rs`
  `handle_full` → `admit_as(.., public)`), so a stranger's launcher makes the same lasting login an invite gives.
- **The Realms page**: `mesh::view` marks a key-joined world live without a relay and carries its verified
  heartbeat; `realms::fetch_all` fills `RealmList.listed` (`worldlist::from_doc`: expired, closing and blocked ones
  out) in a fair order (players, time listed, freshness, measured round trip when known; no field for money or picks).
  A card each in the Community tab ("Hosted by players"); **Join** (`listed_world_join`) builds an invite-shaped link
  from the record and goes through `join_invite`; **Report** (`listed_world_report`) is the player's own block plus,
  optionally, a `leyline-mesh-report-v1` record signed by their key, kept in `<app>/mesh-reports.json` to send the
  council. `leyline://realm/<id>` lights a listed world's card.
- **The site**: `site/mesh-records.json` (hand-kept: hosts send the record from **Copy the listing for the website**)
  is checked and merged into `/mesh/snapshot.json`, and `/wrath/leyline/realms` shows "Worlds players host" with
  **Join in Leyline** (`leyline://realm/<id>`). Realm records live 15 minutes, so the snapshot's copies only help a
  launcher find a world; whether it is up comes from gossip and the DHT.
- **Tests**: Rust `p2p::worldlist::tests` (10: record contents and signature, closing replaces the live record, the
  refresh timer, the choice kept across a restart, the public code, the join link, fair order and expired records,
  paid/featured fields changing nothing, the mesh list carrying listed worlds, signed reports) and
  `host::worldfriends::tests::a_listed_worlds_public_code_makes_a_lasting_login_without_an_invite` (over a real
  127.0.0.1 claim); Playwright `launcher/tests/worldlist.browser.test.cjs` (5: the switch, a failed listing, cards,
  Join, Report, the deep link); site `test_build.py`
  `test_listed_worlds_reach_the_snapshot_and_the_realms_page`.
- **Not done / not proven:** a stranger joining from another PC and network by the key (the owner's two-PC test);
  reach beyond friends, the same network and the website (records hop by gossip every 15 minutes and live 15, so a
  listing reaches friends of friends at best until community nodes serve the list); a round trip measured to a
  key-joined world (the field is there, nothing fills it yet); closing Leyline sends no closing record (the listing
  runs out in 15 minutes).

**Not done:** the Windows run (the copy of a real MySQL data folder, the first start on it, the low-priority reader);
phase 0's numbers; far-away joins (phase 2); a Your Den template that starts in place (its tile opens the Your Den
page); the world's name in the invite comes from the Friends profile name, not a per-world name.

## 5. Characters that survive any server (phase 4)

**Built (`host/charsave.rs`, 27 Nov), tested with fixture database rows only:**

- **Save record** `{"kind":"char-save","save":{v, char, seq, prev, world, made, ns, player, host, who}, "host_sig",
  "player_sig"}`. `prev` = sha256(canonical(previous `save`)); `world` must be the id of `host`; both signatures over
  `leyline-char-save-v1\n` + canonical(`save`). `who` names things as `<ns>:<kind>:<entry>` with `ns` = `stock-335a`
  for the Built-in engine (`stock-335a:item:19019`, `:quest:`, `:spell:`, `:faction:`, `:skill:`, `:achievement:`,
  `:enchant:`, `:map:`, `:race:`, `:class:`). Proposed here; not yet in COMMONHOLD-V1.md, no conformance vectors yet.
- **Char id** = `c` + base32(sha256(`leyline-char-v1\n<realm id>\n<row>`))[:15], made at the first save, kept on re-home.
- **When**: engine.rs `stop` (before the database goes down), every 30 min while a world runs, "Back up now". Last 20
  per character in `<app data>/characters/<char id>/`. Unchanged characters aren't saved again.
- **Friends' characters on a host's world**: the host signs (`pending.json`), sends it (`cosign`), the friend checks,
  signs and keeps it, and answers (`cosigned`).
- **Sealed backups**: deflate + `identity::seal` to the player's own key, base32, in parts of 5 000 characters over
  friendnet sealed messages of the new kind `chars` (ops `keep`, `ask`, `back`, `witness`, `cosign`, `cosigned`).
  Holders keep the newest per owner and character, 20 MB in all, oldest first out. Default 3 holders (setting).
  Delivery is friendnet's: same network or a shared direct address (no relay mailbox since the server went).
- **Witness** `{"kind":"char-witness","witness":{v, char, seq, hash, player, made},"sig"}`, newest per (player,
  char), 2 000 kept. `judge` says newest, ahead, stale or fork.
- **Re-home** between local worlds (Single player and the original world): customs (level cap; unknown items and items
  above the level to a vault list; gold 0; raid lockouts, active quests and talents stay; spells and non-profession
  skills dropped when the level is lowered), then one SQL transaction with both worlds stopped, after a back-up:
  `characters`, `item_instance` + `mail` / `mail_items` (items by mail, 12 a letter), rewarded quests, reputation,
  skills, spells, achievements. A taken name gets a free variant and the game's rename-at-login flag.
- **Visits and moving onto a friend's world** (`host/visits.rs`, 28 Nov), tested with fixture rows and two launchers
  in one process over a fake transport with charsave's `FriendLink` trait:
  - Records (canonical JSON, Ed25519 over `<ctx>\n` + canonical(doc)): `char-away` (`leyline-char-away-v1`: the newest
    save's hash and seq, home, `to` = id of `host`, `visitor` = the player's world key for `to`, tier; signed by the
    home world key and the visitor key), `char-checkpoint` (`leyline-char-checkpoint-v1`: n, prev, `who`; host-signed;
    0 = arrival after customs, pointing at the away doc), `char-visit` (`leyline-char-visit-v1`: start = hash of
    checkpoint 0, prev/n = last checkpoint, end `who`, `changes` under the tier; host-signed), `char-moved`
    (`leyline-char-moved-v1`: player, mover, host signatures). The home save after a visit carries `visit` = the hash
    of what it applied. Vectors: `p2p/characters-v1-vectors.json` (also covers `char-save`).
  - Tiers: Story (achievements), Adventure (+ level/XP, finished quests, standing, skills, spells), Full (+ items, at
    most 12 stacks a visit, known to the home world and usable at the level, the rest to the vault). Gold never.
  - Away lock: the home row's account is set aside (`deleteInfos_Account`, account 0) and the index marks it away: no
    home saves, no visit/move/bring. Visiting rows are made on the visitor's world-key friend login, their items
    bound; deleted at the end (Go home, Send home, or the world stopping). Home reviews the record: only what the
    checkpoints and the record's own start/end show, the tier, and its caps; a record hiding signed checkpoints is
    refused whole. Lost connection: the last checkpoint held, items to the vault. A closed visit takes nothing more.
  - Move: the old home's saves past the move are refused (`home_ok`); a save by the new world key follows the chain
    when a `char-moved` links the keys (`moved_links`, also written by the local "Bring" now (bring itself runs only on a real world, so this part is untested there), for saves
    after a local re-home under Passport world keys).
  - Tests: `host::visits::tests::*` (10: records, vectors, round trip, lost connection, cheating host, dupe attempt,
    refused visit, move); `visits.browser.test.cjs` (7).
  - **Not run:** between two real PCs, against a real world database, or over the real friends' network.
    A character whose home world is gone keeps what came home beside its saves; folding it into the next re-home is
    not built.
- **Not built:** the Passport's keys (today: the peer key and each world's
  realm key, behind the `Keys` trait), a transport beyond friendnet (behind the `FriendLink` trait), checking saves
  against witnesses held by others before a re-home, and a run against a real world database.

Plan:

- **Signed saves**: on leaving a world, host and player both sign a `save` record (character data hash, previous
  save hash, world id, time): a hash chain. The full save lives on the player's PC and the host's.
- **Sealed backups**: the newest save, sealed to the player, on 3 friends.
- **Witnesses**: launchers that keep only save hashes, so a rollback or a forked chain shows.
- **Re-home**: a new world accepts a character from its chain, under its own rules.
- **Visits**: play on a friend's world for a while; the home chain is untouched.
- **Economy rules**: gold never travels; no cross-world trading; items the new world doesn't know go to a vault.

## 6. A network with no centre (phase 5)

Signed records from six sources, merged by the same rules (newest valid `seq`, expiry, blocks):

1. other launchers (gossip): **built** over the friends' channel (`p2p/gossip.rs`), the new transport next;
2. the Mainline DHT, via pkarr packets keyed by the publisher's key: **built** (`p2p/dht.rs`, resolving on by
   default; pointers under realm and Passport keys, never the device key). A listed world publishes its pointer
   while it runs (**List this world**, section 4);
3. static mirrors: the site (`/mesh/snapshot.json`, **built**), the repo's raw file (**built**), a Codeberg copy
   (**built, waiting for the owner**: `tools/github-workflows/codeberg-mirror.yml` copies the repo, the release log
   and the site when the repo has `CODEBERG_TOKEN`; green and skipped without it; docs/RESILIENCE.md step 6). Never
   run against real Codeberg yet;
4. community relays and nodes (cached peers' `/api/mesh/snapshot`, as before);
5. the LAN: **built** (gossip to launchers on the same network);
6. friends: **built** (gossip).

Realm records live 15 minutes, so mirrors rebuilt with the site carry mostly blocks and long-lived records; live
realms come from gossip and peers. Updates already come from GitHub, our mirrors and the release log's mirrors,
the updater key deciding; friends now pass on the release log's newest entries too.

**Blocks** need 2 of a 3-person council's signatures: the launcher (`p2p/mesh.rs`) and the Python relays and tools
(`wunet/mesh.py`) apply the same rules, checked by one shared vector (`p2p/council-block-vector.json`;
`mesh::tests::the_council_vector_is_read_the_same_way_here`, `hosting/tests/test_mesh_council.py`). No council keys
are named yet, so none is valid today. **Spare signing keys** are held by trusted people, so a lost key or a lost
owner doesn't end the project ([KEYS.md](KEYS.md)): a release signed with a spare updater key installs
(`update::tests::a_release_signed_with_a_spare_key_installs_and_an_unknown_key_never_does`), and any PC can build
and sign one ([BUILD-ANYWHERE.md](BUILD-ANYWHERE.md), `launcher/scripts/test_build_anywhere.py`). No spare is listed
yet (TODO(owner)). **Sharing Leyline's own files** no longer waits for a site switch: on with Be a node, asked once
otherwise, capped, only the chain's files (`p2p::share::tests::sharing_is_on_with_be_a_node_asked_once_otherwise_and_the_site_cant_switch_it`,
`node.browser.test.cjs` "Help share …"). A **fork kit** ([FORKING.md](FORKING.md)) lets anyone start their own
copy with their own keys.

## 6b. Open doors (phase 6)

**Built (branch `feat-doors`, 28 Nov 2026):**

- **The door** (`hosting/kit/tools/door/`, Python 3, stdlib + `cryptography` + `pymysql`): `python3 -m door init |
  check | beat | run`. Every minute a realm record signed by the realm key (wunet.keys), with `record.door = {v, host,
  port, auth_port}`, players and bots from the core's database (the agent's RNDBOT rule), written to
  `out/snapshot.json` (`{"v": 1, "records": [...]}`), served to launchers (`LLD1 RECORD`), optionally pushed to mesh
  nodes and put on the Mainline DHT as a pkarr pointer (`a=` the door, `h=`, `f=peer`; a small stdlib BEP 44 client).
- **Passport logins at a door:** `LLD1` line protocol: challenge, a request signed by the player's world key
  (`leyline-door-join-v1`), the account (`G` + 15, worldfriends `name_for`) made or reset through the core's console
  (`account create` / `account set password`, SOAP urn:AC / urn:TC / urn:MaNGOS, or the remote console) with a random
  password, sealed to the world key (identity.rs's box), the `leyline-login-v1` agreement countersigned and kept on
  both sides. Limits per address and per day; `signups: closed` takes known keys only; a door that lost its list takes
  the player's copy back.
- **Character saves** for re-homing (`LLD1 SAVES`): charsave.rs's queries, numbers and `who` document, signed by the
  realm key as host (AzerothCore and TrinityCore; CMaNGOS not yet).
- **Launcher** (`door.rs`): reads the door method, shows the realm live at `host:auth_port` (mesh `view`), Realms
  page Play calls `door_join` (agreement, then the game signed in by the hybrid login, or the login shown to type).
- **Spec:** COMMONHOLD-V1.md is now a v1 draft of every record the launcher uses, with the vector files listed; a
  second reader in Python passes the Passport vectors.
- **Found by its DHT pointer alone** (swarm 2 merge): `mesh::gather_all` asks doors named by a cached realm pointer
  (`f=peer`, `a=` the door, `h=` its record) or whose held record went stale (`door::to_ask`, `ask_doors`,
  `fetch_at`: public addresses only, 4 s each, 8 at most), keeping only records under the expected key and hash.
- **Tested:** `hosting/tests/test_door.py` (27), `door::tests` (6 with the DHT-pointer test, incl. the Python door's vectors and the real
  Python door joined by the Rust client), `launcher/tests/door.browser.test.cjs` (2).
- **Not tested / not built:** a run next to a live AzerothCore, TrinityCore or CMaNGOS server (the gate); the DHT
  pointer on the real DHT; CMaNGOS character saves (skipped in the swarm 2 merge); re-homing a door save into another world (the save is made
  and checked, the move isn't wired); another launcher
  reading our records (the Python door is the second implementation so far).

## 7. Record types

All Ed25519 over `context + "\n" + canonical JSON` (sorted keys, no spaces), as today.

| Record | Signed by | Status |
|---|---|---|
| `leyline-profile-v1` (Passport card) | root or device key | built |
| `leyline-friendship-v1`, `leyline-friend-revoke-v1`, `leyline-friend-msg-v1`, `leyline-friend-beacon-v1` | both friends / the sender (root or device key) | built |
| `leyline-mesh-node-v1`, `-endpoint-v1`, `-info-v1` (relays, realms) | node / realm key | built, off |
| `leyline-mesh-block-v1` (blocks) | today one pinned staff key; becomes 2 of 3 council keys | built, off; to change |
| Release log entries (releases) | release key | built, off |
| `leyline-passport-device-v1`, `-device-revoke-v1`, `-guardians-v1`, `-rotate-v1`, `-veto-v1`, `-herokey-v1` | root key / 2 guardians | built (`passport.rs`, vectors `p2p/passport-v1-vectors.json`) |
| `leyline-login-v1` (world key, realm, account, seq) | player's world key and host's realm key | built |
| `leyline-char-save-v1` (hash-chained) | player and host (a door: the realm key) | built |
| `leyline-char-witness-v1` | the player | built |
| `leyline-world-invite-v1` (`lw1`, key and world, no address) | host | built |
| `leyline-door-join-v1`, `leyline-door-saves-v1`; realm heartbeat `record.door` | player's world key; realm key | built (vectors `p2p/door-v1-vectors.json`) |
| `leyline-char-away-v1`, `-checkpoint-v1`, `-visit-v1`, `-moved-v1` (visits and moves, chained to the saves) | world and player keys | built (draft, vectors `p2p/characters-v1-vectors.json`) |
| `wu-listing-heartbeat-v1` with `record.join` (a world listed from the launcher) | the world's realm key | built (`p2p/worldlist.rs`) |
| `leyline-mesh-report-v1` (a player's report for the council) | the player's peer key | built, kept locally to send |

The names of the new contexts are fixed when each phase starts; each gets test vectors beside
`p2p/mesh-vector.json`.

## 8. Build order and gates

| Phase | Work | Gate |
|---|---|---|
| 0 | Measure: fresh-PC timings, a two-PC friends test, screenshots | Numbers written down in `docs/smoke/` |
| 1 | Passport | Log in, add a device, recover with the phrase and with 2 guardians, all with no network but the two PCs |
| 2 | Connections | Two PCs on different home networks join with no relay of ours; each fallback forced in turn |
| 3 | Three-click worlds | Host › template › Start under a minute on a played PC |
| 4 | Characters that survive | Host PC wiped; character re-homed to another world from the chain and a friend's backup |
| 5 | Network with no centre | Our site and relays off for a week; nothing breaks |
| 6 | Open doors (built on one PC, section 6b) | AzerothCore, TrinityCore and CMaNGOS adapters; Commonhold spec v1; another launcher reads our records |
| 7 | Final review pass (Claude Fable) | Every page, record and claim checked |

### Chaos tests (run before each gate from phase 2 on)

**Automated (one process, fake web; CI step "site and relays off", `launcher/src-tauri/src/chaos.rs`):** realm list,
updates, friends and joins with the site unreachable, GitHub unreachable, the DHT unreachable, every relay gone, and
half of what arrives forged (all refused), plus a control with every place gone. Tests: `chaos::site_and_relays_off`,
`the_site_unreachable`, `github_unreachable`, `the_dht_unreachable`, `every_relay_gone`,
`half_the_records_forged_are_all_refused`, `with_every_place_gone_nothing_is_made_up`. These prove the fallbacks in
the code, not the real internet: the list below still needs real PCs.

- Our site down; GitHub down; DNS for our name gone.
- No community relays at all; one hostile community relay (drops, delays, replays, forges).
- A guardian offline; a guardian hostile; a lost root key with only the phrase.
- A host PC wiped mid-session; a host rolling a save back.
- A forged block with one council signature; a stale release record.
- Two PCs behind symmetric NAT (hole punch fails; fallbacks must carry it).

## 9. Decisions still open

| Decision | Options | Notes |
|---|---|---|
| Hole punching | decided 27 Nov 2026: iroh, configured with no relays of its maker | Helpers are community-run iroh relays named in signed relay cards: since 28 Nov any launcher with Be a node › Carry players runs one; the owner's PC is meant to be the first (owner test 6) |
| Passport naming | "Passport" or another word | Player-facing; also the record names |
| Hero Key retirement | one-time import window, then read-only, then gone | Date to set |
| Guardians | default count; asked at first run or later | 2 of N fixed |
| Backups default | sealed backups on friends on or off by default | Storage on friends' PCs |
| Spare key holders | who holds spare signing keys | Trusted people, named by the owner |
| Block council | the three people; terms; how one is replaced | Replaces the single staff key |
| Legal read | a lawyer's read of characters moving between worlds and community relays | Before phase 4 and 5 ship |
| Codeberg mirror | set up and keep in sync with the repo | One of the static mirrors |

## 10. Player docs

Each phase updates `docs/leyline/way-forward.md` (the phase table and "What works today") and the page for its part.
The static site keeps the server note (`tools/site-static/build.py` `DOCS_NOTE_WORDS`) for pages that still describe
what closed.
