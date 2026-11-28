# Commonhold v1: the Leyline network protocol (v1 draft)

**Status:** v1 draft, 28 Nov 2026 (started 12 Nov). It writes down **every signed record the launcher uses today**,
byte for byte, so that someone else can write a relay, a host, a door or a launcher that works with ours. Where
this text and the code disagree, the conformance vectors (§15) decide, then this text is fixed. Records marked
**draft** (visits, away, checkpoints, moves) are new and may still change.

Code it describes: `hosting/kit/tools/wunet/mesh.py`, `launcher/src-tauri/src/p2p/mesh.rs`, `hosting/relay/wurelay/`
(mesh, relays), `launcher/src-tauri/src/passport.rs` (the Passport), `host/charsave.rs` (characters), `p2p/link.rs`
(connections), `host/invite.rs` (invites), `p2p/dht.rs` (pointers), `door.rs` and `hosting/kit/tools/door/` (doors:
servers that run software of their own). A second, independent reader of the Passport, login and character records
is in Python (`hosting/kit/tools/door/passport.py`, `records.py`, `charsave.py`).

Sources: [LEYLINE-MESH.md](LEYLINE-MESH.md) (records, gossip, relays), [LEYLINE-FRIENDS.md](LEYLINE-FRIENDS.md)
(peer ids, friends, sealed boxes, mailbox), the WULY header in `realm/custom/lua_scripts/ov_leyline.lua` (the
in-game list), and the conformance kit (`hosting/kit/tools/wunet/commonhold.py`).

The hard lines hold for every implementation: **the network never carries game data or a game client**, only
signed facts (who is up, where to connect) and open content that passed the checker. Nothing in the protocol takes
or passes payments.

---

## 1. Words

| Word | Meaning |
|---|---|
| **key** | an Ed25519 key pair. Public keys travel as 64 lower-case hex characters. |
| **id** | `base32(sha256(public key))`, lower case, first 16 characters (`a-z`, `2-7`). Realm ids, node ids and peer ids are all made this way. An id is always **recomputed from the key**, never trusted from the wire. |
| **peer id** | the id of a launcher's own key (friends, mailbox, abuse contact). |
| **relay** (full node) | a server that tunnels realms, holds every record and gossips. |
| **host** | a realm's agent: dials one relay outbound, signs a heartbeat every 60 s. |
| **light client** | a launcher: pulls snapshots from several relays and checks every record itself. |
| **door** | a program beside a game server that runs software of its own: signs the realm's heartbeat and makes Passport logins through the server's console (§10.2). |
| **root key / world key / device key** | a player's Passport keys (§9): the root (its id is the peer id), one key per world derived from it, one key per PC. |

## 2. Signing

A signature is Ed25519 over the bytes `context + "\n" + canonical(document)`, sent as hex.

**Canonical JSON:** object keys sorted by code point, no whitespace, `","` and `":"` as separators, UTF-8, non-ASCII
characters written as themselves (not `\u` escapes). Signed documents hold only objects, arrays, strings, integers,
booleans and null: **no floating-point numbers**.

The context names the record kind and its version, so a signature for one kind is never accepted as another:

| Context | Signed by | Document |
|---|---|---|
| `wu-listing-heartbeat-v1` | the realm key | the heartbeat (`beat`) |
| `leyline-mesh-endpoint-v1` | the relay's node key | an endpoint attestation (`att`) |
| `leyline-mesh-node-v1` | the relay's node key | the relay record (`node`) |
| `leyline-mesh-block-v1` | a pinned staff key | a block (`block`) |
| `leyline-mesh-info-v1` | the relay's node key or the realm key | the capability document (`info`) |
| `leyline-mesh-council-block-v1` | 2 of 3 pinned council keys | a council block (`block`, §11) |
| `leyline-profile-v1`, `leyline-friendship-v1`, `leyline-friend-revoke-v1`, `leyline-friend-msg-v1`, `leyline-friend-beacon-v1`, `leyline-mailbox-fetch-v1` | see LEYLINE-FRIENDS.md | friends and mailbox (§9.6) |
| `leyline-passport-device-v1`, `-device-revoke-v1`, `-guardians-v1`, `-rotate-v1`, `-veto-v1`, `-herokey-v1` | the Passport root, or 2 guardians | the Passport (§9) |
| `leyline-login-v1` | the player's world key **and** the realm key | a login agreement (§10) |
| `leyline-door-join-v1`, `leyline-door-saves-v1` | the player's world key | a request to a door (§10.2) |
| `leyline-char-save-v1`, `leyline-char-witness-v1` | host and player / the player | character saves and witnesses (§12) |
| `leyline-char-away-v1`, `leyline-char-checkpoint-v1`, `leyline-char-visit-v1`, `leyline-char-moved-v1` | world and player keys (see UNSTOPPABLE.md §5) | visits and moves; vectors in `p2p/characters-v1-vectors.json` (draft, §12) |
| `leyline-world-invite-v1` | the host's root key | an invite `lw1` (§13) |
| `leyline-link-seal-v1` | both peers (raw transcript, not JSON) | the second seal of a connection (§14) |
| BEP 44 `3:seqi<seq>e1:v<len>:<value>` | the realm or Passport key | a DHT pointer (§11.2) |

Every context ends in `-v<n>`. A signature is checked against the exact context listed; a valid signature under any
other context is a refusal.

## 3. Records

Every record is one JSON object `{"kind": ..., <document>: {...}, "sig": "<hex>"}`, at most **6 000 bytes** in
canonical form. Each document carries `"v": 1`.

| Kind | Document | Id | Version (higher wins) | Lives |
|---|---|---|---|---|
| `realm` | `beat` + `endpoints` | `r-<realm id>` | `beat.seq` | 15 min after `beat.ts` |
| `relay` | `node` | `n-<node id>` | `node.seq` | 30 min after `node.ts` |
| `block` | `block` | `b-<target>` | `block.ts` | until `block.expires`, at most 90 days |
| `info` | `info` | `i-<id of its key>` | `info.seq` | 24 h after `info.ts` |

A record more than **300 s in the future** is refused. Field lists for `realm`, `relay` and `block` are in
LEYLINE-MESH.md §3 and the header of `wunet/mesh.py`. The rules a reader must apply:

* **Realm:** `beat.realm_id` must equal the id of `beat.pubkey`; `beat.record.name` is a non-empty string; the
  signature covers the whole beat.
* **Endpoint** (inside a realm record): signed by a relay node key; `att.realm_id` is the realm's id; `att.relay` is a
  host the realm itself named in `beat.relay` or `beat.relays`; ports 1 to 65535; at most 15 minutes old. **A bad
  endpoint is dropped; the realm record stays.** At most 8 endpoints, the newest per node.
* **Relay:** `node.host` is a DNS name (never an IP literal); `node.http` is `http(s)://<that host>[:port]`.
  `"seed"` is never believed from the record.
* **Block:** valid only when `block.staff` is one of the reader's pinned staff keys. While it lasts, the target's
  records (and the target's `info`) are dropped and refused.
* **Info:** see §4.

### Merge rules

For one id: verify fully, or refuse. A blocked target is refused. A lower version is ignored. At an equal version:
identical bytes merge their endpoints (realm records only); different bytes (the key holder equivocating) keep the
record with the **smaller sha256 of its `sig` string**, so every node keeps the same one. A newer realm beat keeps
the old record's endpoints that are still fresh and still named by the new beat.

## 4. The capability document (`info`)

Each relay and each host may publish one. It is a **claim**, not proof: a reader treats it as what the signer says
about itself (a later probe record will check reachability; not in v1).

```json
{"kind": "info", "sig": "<hex>", "info": {
  "v": 1, "pubkey": "<hex>", "role": "relay", "seq": 1762900000000, "ts": 1762900000,
  "proto_min": 1, "proto_max": 1,
  "software": "wurelay", "version": "2026.11",
  "supported": ["listing", "mailbox", "mesh", "ws-bridge"],
  "limits": {"realms": 25, "streams": 512, "kbps": 256, "record_bytes": 6000, "push_per_min": 120},
  "admin": "<peer id>", "rules_url": "https://relay.example.org/rules",
  "region": "eu", "languages": ["en", "de"], "restricted": []}}
```

| Field | Rule |
|---|---|
| `role` | `relay` or `host` |
| `proto_min`, `proto_max` | integers 1 to 65535, `proto_min <= proto_max`: the protocol levels the signer speaks (§5) |
| `software`, `version` | free text, at most 40 and 32 characters |
| `supported` | at most 32 capability ids, each `[a-z0-9][a-z0-9.-]{0,31}` (§4.1). Unknown ids are kept and ignored. |
| `limits` | at most 16 entries, names `[a-z][a-z0-9_]{0,23}`, non-negative integers |
| `admin` | `""` or a peer id: where abuse reports go (a sealed message through the friends mailbox) |
| `rules_url` | `""` or an `https://` address, at most 200 characters |
| `region` | `""` or one of `na-east na-west sa eu africa me asia oce` |
| `languages` | at most 8 tags like `en`, `pt-BR` |
| `restricted` | at most 8 ids: `invite` (invite only), `herokey` (Hero Key sign-in required) |

**Where to get it:** a relay serves its own at `GET /.well-known/leyline` and `GET /api/mesh/info`
(`{"info": <record>, "proto": [min, max]}`), and gossips it like any record. A host sends its own beside a heartbeat
(`POST /api/listing/heartbeat {"beat", "sig", "info"}`) on its first beat and hourly; the relay passes it on only
when its key is the beat's key and its role is `host`. Relays re-sign theirs with every relay record (each 5 minutes).

### 4.1 Capability ids

| Id | Means |
|---|---|
| `mesh` | holds records and gossips (`/api/mesh/*`) |
| `listing` | takes heartbeats and serves `/api/listing/realms.json` |
| `ws-bridge` | the browser bridge `wss://<relay>/ws/<realm>/auth` and `/world` |
| `mailbox` | the friends mailbox `/api/mailbox/<peer id>` |
| `chain` | a copy of the signed release log, `/api/mesh/chain` |
| `node-registry` | the community node registry, `/api/nodes.json` |
| `direct` | the realm (or relay) offers direct connections |
| `herokey` | the realm takes Hero Key sign-in |
| `door` | the realm is joined through a door (§10.2); its heartbeat carries `record.door` |
| `den-v1`, `wuly-v2`, `sealed-relay` | reserved: Your Den sharing, the in-game list v2, the end-to-end sealed path (designed, not built) |

New ids are added by a proposal (§16); an id is never reused for a different meaning.

## 5. Versions: the tolerant reader

1. **Unknown fields are kept.** A reader never strips a field it doesn't know, inside a signed document or beside
   it, and passes the record on exactly as received. (The signature covers the signed document; unsigned fields beside
   it are kept too, within the 6 000-byte cap.)
2. **Unknown kinds are ignored, not refused.** A record whose `kind` a reader doesn't know is not stored and not
   forwarded, and not held against the sender. The same for a known kind whose document `v` is higher than the reader
   knows. (Implementations answer "ignored", counted apart from "refused".)
3. **`proto_min` / `proto_max`.** The protocol level of this document is **1**. A capability document says which
   levels its signer speaks; a realm may put the same pair in `beat.record`. A missing or malformed pair reads as
   `1..1`. A launcher does not **show** a realm it shares no level with, but every node still keeps and gossips it.
4. **Contexts are versioned** (`-v1`). A breaking change to a document is a new context and a new `v`; both are
   served side by side until the old one is retired.
5. **The in-game list (WULY)** follows the same rule: a `V:<n>` line gives the version, and a window ignores every line
   it doesn't know. A line letter is never reused.

## 6. HTTP surface of a relay

| Path | Answer |
|---|---|
| `GET /.well-known/leyline`, `GET /api/mesh/info` | the relay's capability document |
| `GET /api/mesh/node` | `{"node": <relay record>, "epoch"}` |
| `GET /api/mesh/snapshot` | every record it holds (`Cache-Control: max-age=30`) |
| `GET /api/mesh/records?since=<cursor>&epoch=<e>` / `?buckets=0a,ff` | what changed since a cursor / the records in some buckets |
| `GET /api/mesh/summary` | 256 bucket hashes (bucket = first byte of sha256(id)) |
| `POST /api/mesh/push` | `{"records": [...], "from": "<https base>"}`: at most 200 records, 120 a minute per address, 14 KB |
| `GET /api/mesh/realms.json` | the realm list built from verified records only |
| `GET /api/mesh/chain?from=<n>` | the signed release log |

Gossip timing, relay choice (cost = rtt × (1 + 2 × load)) and fallbacks are in LEYLINE-MESH.md §4 and §5.

## 9. The Passport

A player's identity with no server. One **root key** (Ed25519; its id is the player's **peer id**). New roots come
from 12 words: seed = HKDF-SHA256(salt `leyline-passport-root-v1`, ikm = the 128 bits of entropy, info `root`), one
32-byte output block; a root made before the phrase existed is written as 24 words that are the seed itself.
**HKDF** here is always: PRK = HMAC-SHA256(salt, ikm), OKM = HMAC-SHA256(PRK, info || 0x01).

All Passport records are `{"doc": {...}, "sig": "<hex>"}` (rotation adds fields beside `doc`). `doc.v` is 1.

### 9.1 World keys

`world seed = HKDF-SHA256(salt "leyline-world-key-v1", ikm = root seed, info = the world's realm id)`. A world (a
realm, a friend's world, a door) only ever sees this key, so two worlds can't link one player. A world gives the
player the login **`G` + the first 15 characters of base32(sha256("leyline-world-friend-v1\n" + realm id + "\n" +
peer id of the world key))** (upper-case RFC 4648 alphabet, no padding): the same on every join, different on every
world.

### 9.2 Device and revocation

| Context | `doc` | Rules |
|---|---|---|
| `leyline-passport-device-v1` | `{v, root, device, name, created, seq}` | `root`, `device` 64 hex; `name` at most 32 characters; signed by `root` |
| `leyline-passport-device-revoke-v1` | `{v, root, device, created, seq}` | signed by `root`; beats any device record for that `device` with a lower or equal `seq` |

The device key is also the connection key (§14); every connection starts with both sides' device records.

### 9.3 Guardians, rotation, veto

| Context | Shape | Rules |
|---|---|---|
| `leyline-passport-guardians-v1` | `doc` `{v, root, guardians: [hex, ...], needed: 2, created, seq}` | 2 to 5 keys, sorted ascending, no duplicates, never the root; signed by the root |
| `leyline-passport-rotate-v1` (self) | `doc` `{v, kind: "self", old, new, created}` | signed by `old`; in force at `created` |
| `leyline-passport-rotate-v1` (guardians) | `{"doc": {v, kind: "guardians", old, new}, "guardians": <guardians record of old>, "approvals": [{guardian, ts, sig}]}` | each approval signs `{v:1, kind:"guardians", old, new, ts}` under the same context; 2 distinct listed guardians needed; in force **72 hours** (259 200 s) after the newest approval |
| `leyline-passport-veto-v1` | `doc` `{v, root, rotation, created}` | `rotation` = first 32 hex of sha256(canonical(rotation `doc`)); signed by the old root; stops that rotation for good |
| `leyline-passport-herokey-v1` | `doc` `{v, root, id, hash, created}` | an old website key's 10-character id and sha256(context + "\n" + key); never the key |

Friends' launchers hold a guardians rotation until it is in force, then accept the new root for existing
friendships. Hosts move a root-key login to the new key.

### 9.4 Friends (summary; full text in LEYLINE-FRIENDS.md)

Profile card `{card: {v, pubkey, peer_id, name, status, worlds, seq, ts, exp, mailbox?}, sig}` (`leyline-profile-v1`,
2 KB, `exp - ts` at most 30 days); friendship `{v, a, b, ts}` with `a < b`, signed by both (`sig_a`, `sig_b`);
revocation `{v, friendship, by, ts}`; message `{msg: {v, kind, from, to, ts, nonce, body}, sig}`; LAN beacon
`leyline-friend-beacon-v1`. Sealed boxes: §10.3.

## 10. Login agreements and doors

### 10.1 The login agreement (`leyline-login-v1`)

```json
{"doc": {"v": 1, "player": "<world key hex>", "realm": "<realm id>", "account": "<login>", "created": 1764200000, "seq": 1},
 "host": "<realm key hex>", "sig_host": "<hex>", "sig_player": "<hex>"}
```

Both signatures are over the same `doc`. A reader checks: `account` is 1 to 32 of `A-Z0-9`; `seq` ≥ 1; the id of
`host` equals `realm`; both signatures hold. The host signs first (the **half**: `doc`, `host`, `sig_host`), the
player countersigns; both keep the whole record (player: one per realm; host: one per world key). A newer `seq`
replaces an older one; the same `seq` with other bytes is refused as a replay. A host that lost its list rebuilds a
login from the player's copy, only for its own key and that player's key.

### 10.2 Doors: servers that run software of their own

A **door** is a small program beside an existing game server. It signs the server's realm record and makes Passport
logins through the server's own admin console, so the server's code is never changed.

**The door join method** is a part of the realm heartbeat's `record` (§3):
`"door": {"v": 1, "host": "<DNS name or public IP>", "port": <door port>, "auth_port": <the game's login port>}`.
A door realm record has no relay endpoints and needs none: it is shown live while its beat is fresh (at most 480 s
old) and says `online`. Readers refuse a door host that is loopback, private, link-local or unspecified. A `door`
part with a higher `v` is left to newer readers (the realm is still kept and gossiped).

**The protocol** is one ASCII line each way over TCP, each starting `LLD1`:

| Step | Line |
|---|---|
| launcher | `LLD1 HELLO` |
| door | `LLD1 CHAL <32 hex: 16 fresh random bytes> <realm key, 64 hex>` (the launcher refuses a key other than the record's) |
| launcher | `LLD1 JOIN <base64url, no padding, of canonical {"join": {v:1, realm, player, chal, ts}, "sig", "login"?}>` |
| door | `LLD1 OK <base64url of a sealed box>` or `LLD1 NO <why>` |
| launcher (after a half) | `LLD1 SIGN <hex: the player's signature of the agreement doc>` |
| door | `LLD1 KEPT` |

`sig` is the world key's over `leyline-door-join-v1`; `ts` within 300 s of the door's clock; `chal` the one just
sent. `login` (optional, unsigned) is the player's copy of an earlier agreement, for a door that lost its list. The
sealed box (§10.3, to the world key) holds canonical `{"v": 1, "account", "password", "half"}` for a first join or
`{"v": 1, "account", "password", "login"}` when the door already holds the whole record. `account` is §9.1's login;
`password` is 8 to 16 of `A-Z0-9`, new on every join, set by the door through the server's console. The launcher
checks the half (realm key, realm, its key, the account) before it signs.

Other requests on the same port: `LLD1 RECORD` → `LLD1 REC <base64url of the realm record>`; and after HELLO/CHAL,
`LLD1 SAVES <base64url of a request signed under leyline-door-saves-v1>` → `LLD1 SAVES <base64url of a box holding
{"v": 1, "saves": [char-save records]}>` (§12; only for a player with a whole agreement).

No TLS is needed: the challenge stops replays, credentials travel sealed, and the agreement is signed by the key the
reader already holds from the signed realm record. A door limits new accounts (per address per hour, per day) and
may take known keys only.

### 10.3 Sealed boxes

`seal(to, plain)` = `E || ChaCha20-Poly1305(key, nonce = 12 zero bytes, aad = X, plain)` where `E` is a fresh X25519
public key, `X` is the recipient's Ed25519 key converted to X25519 (u = (1 + y) / (1 − y) mod 2^255 − 19), the shared
secret is X25519(e, X), and key = HKDF-SHA256(salt = E || X, ikm = shared, info `leyline-friends-seal-v1`). The
recipient's X25519 secret is the first 32 bytes of SHA-512(its Ed25519 seed). A box names no sender.

## 11. Blocks and pointers

### 11.1 Council blocks

`{"kind": "block", "block": {"v": 1, "council": 1, "target": "r-<id>" | "n-<id>", "reason", "ts", "expires"},
"sigs": [{"key", "sig"}, ...]}`: each signature over `leyline-mesh-council-block-v1`; valid with **2** signatures
from distinct keys among the 3 the reader pins; a reason of 1 to 200 characters; at most 90 days; no `staff` field.
The single-staff-key block of §3 stays readable.

### 11.2 DHT pointers

A realm (under its realm key) or a Passport (under its root, never a device key) may put one BEP 44 mutable item on
the Mainline DHT: no salt, `seq` in microseconds, signature over `3:seqi<seq>e1:v<len>:<value>`. The value (at most
1 000 bytes) is a DNS reply (flags 0x8400, no questions) of TXT records, the first named `_leyline.<z-base-32 key>`
and the rest pointing at it (0xC00C), class 1, TTL 300, one string each: `v=1`, `k=realm|passport`, `t=<unix>`,
`e=<endpoint key hex>` (≤ 4), `a=<host:port>` (≤ 8), `h=<sha256 of the canonical full record>`, `f=peer|https://…`
(≤ 4). Unknown strings are skipped. A door publishes `a=<door host:port>`, `h=` and `f=peer` (ask the door,
`LLD1 RECORD`) plus any https mirror of its snapshot.

### 11.3 Snapshots

A static mirror serves `{"v": 1, "records": [...]}`. A door writes its own as `out/snapshot.json`.

## 12. Characters

**Save** (`leyline-char-save-v1`):
`{"kind": "char-save", "save": {v, char, seq, prev, world, made, ns, player, host, who}, "host_sig", "player_sig"}`.
`char` = `c` + the first 15 of lower-case base32(sha256("leyline-char-v1\n" + realm id + "\n" + row number)), made once
and kept when the character moves. `prev` = "" for `seq` 1, else sha256 hex of canonical(previous `save`). `world`
= the id of `host`. `player` = the player's world key for that realm. `who` names everything as
`<ns>:<kind>:<entry>` (kinds: item, quest, spell, faction, skill, achievement, enchant, map, race, class), never by a
name from game data: `{name, race, class, gender, level, xp, money, played, looks[5], items: [{id, n, at, ench?,
suffix?}], quests: {done, active}, rep: [{id, standing, flags}], skills: [{id, value, max}], spells, achievements:
[{id, date}], raids: [{map, difficulty, reset}]}`, lists sorted. At most 512 KB canonical. A host's half has
`player_sig` "" until the player signs. A door signs as host with the realm key.

**Witness** (`leyline-char-witness-v1`): `{"kind": "char-witness", "witness": {v, char, seq, hash, player, made},
"sig"}`, at most 1 KB; `hash` = sha256 of canonical(`save`). Judged newest / ahead / stale / fork.

**Visits, away and checkpoints (draft):** `away`, `checkpoint`, `visit` and `moved` records, signed under
`leyline-char-away-v1`, `-checkpoint-v1`, `-visit-v1`, `-moved-v1` and hash-chained to the save chain
(`host/charsave.rs`, `host/visit.rs`). Byte-exact examples: `launcher/src-tauri/src/p2p/characters-v1-vectors.json`.

## 13. Invites (`lw1`)

`lw1.<base64url canonical doc>.<base64url 64-byte signature>`, signed by the host's root key under
`leyline-world-invite-v1`, at most 900 characters: `{v: 1, pk, w: realm id, k: single|vanilla|bossrush, n: name,
s: invite secret, c: "USER.PASS" one-time code, l?: private same-network ip:port, d?: device key hex, x: expiry}`.
Never a public address. Carried as `leyline://join/<invite>` or after `#` on a web page.

## 14. Connections

**Relay card:** a `relay` record (§3) whose `node.host` is `<peer id>.link.invalid` and `node.http`
`http://<that host>`, with `node.link = {"v": 1, "alpn": "leyline/link/1", "helper"?: <hole-punch helper URL>}`.
**Second seal** (`leyline-link-seal-v1`): both sides send fresh X25519 keys; transcript t = sha256(context, e_dialer,
e_answerer, pk_dialer, pk_answerer); each signs `context + "\n" + role + t` with its device key; frames are
ChaCha20-Poly1305, at most 16 KB plain each. A go-between sees only sealed bytes.

## 15. Conformance

* **Vectors:** `launcher/src-tauri/src/p2p/commonhold-v1-vectors.json`, made by
  `python3 -m wunet.commonhold make` (from `hosting/kit/tools`). Fixed test keys and a fixed clock, so the file is
  the same bytes every time. It packages the original cross-language vector (`p2p/mesh-vector.json`, 29 Oct) and adds:
  valid realm, relay and info records; tampered; tampered endpoint; a stolen id; expired; from the future; wrong
  relay; unknown fields kept; unknown kinds and newer versions ignored; a bad `proto_min`/`proto_max`; blocks only
  from a pinned key; and merge cases (equivocation in both orders, endpoint merge, newer wins, a block dropping a realm).
* **What passing means:** for every `check` case, the same result (`ok` with the same id, version, number of good
  endpoints and the listed fields still present; `refused`; or `ignored`); for every `merge` case, the same record
  left under each id.
* **Runners:** `python3 -m wunet.commonhold check` (Python) and the `commonhold_vectors` test in `p2p/mesh.rs` (Rust).
  Both run in CI.
* **Every vector file** (all in `launcher/src-tauri/src/p2p/`):

  | File | Covers | Made by | Read by |
  |---|---|---|---|
  | `mesh-vector.json` | the first realm record (29 Oct) | Python | Rust, Python |
  | `commonhold-v1-vectors.json` | §3 to §5: realm, relay, info, blocks, merge | `python3 -m wunet.commonhold make` | `p2p::mesh` `commonhold_vectors`, `wunet.commonhold check` |
  | `passport-v1-vectors.json` | §9, §10.1: device, revocation, guardians, rotation (2 and 1 guardians), login, tampered login, phrase | `passport::tests` (Rust) | `passport::tests::conformance_vectors_match_the_file`; Python `door/passport.py` `run_vectors` (hosting/tests/test_door.py) |
  | `door-v1-vectors.json` | §10.2, §10.3, §11.2, §12: join and saves requests, a sealed answer (fixed ephemeral key), the agreement, a door realm record, a DHT packet, a character save with the database rows it was read from | `python3 -m door vectors make` | `door::tests::door_vectors_from_python` (Rust), `python3 -m door vectors check` |

  Not yet in a vector file: council blocks (tested in `p2p::mesh`), witnesses, invites, relay cards and the second
  seal (tested in their Rust modules only). The visit records have their own file, `p2p/characters-v1-vectors.json`.
* **Another implementation:** the Python door (`hosting/kit/tools/door/`) is a second reader and writer of §9, §10,
  §11.2 and §12, and talks to the launcher's own code end to end (`door::tests::the_python_door_end_to_end`).
* **A live node:** `python3 -m wunet.commonhold probe https://relay.example.org` checks its capability document,
  that its relay record uses the same key, and every record in its snapshot.

## 16. Changing this spec

Changes go through a **Leyline Proposal** (an issue with the proposal template): the problem, the change, the new
context or capability id, and new vectors. A proposal that would carry game data, take payments, or put the game's or
its maker's names in front of players is closed at triage. A change lands when both runners pass the new vectors.
`TODO(owner)`: who approves proposals, and where they are filed.

## 17. Not in v1

Probe records (verified liveness), presence-proofed player counts, subscribable block lists, the sealed path,
multi-relay agents. They are designed in LEYLINE-MESH.md and the network plan; each will arrive as a new
kind (ignored by v1 readers until then).

## 18. Owner decisions this draft waits on

* **Staff keys:** none is pinned yet (`STAFF_KEYS` in `wunet/mesh.py` and `p2p/mesh.rs`), so no block is valid
  anywhere. Making and pinning them, with an offline backup, is the owner's.
* **Our relay's abuse contact:** `RELAY_ADMIN_PEER` is empty until the owner names a peer id for it.
* **Publishing:** whether this document joins the public Leyline repo (it is not in `tools/leyline-repo/export.py`
  ALLOW yet) and under which licence.
