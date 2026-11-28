"""The signed records a door makes and reads, byte for byte the launcher's (docs/COMMONHOLD-V1.md):

* the login agreement `leyline-login-v1` (launcher/src-tauri/src/passport.rs `login_doc`, `login_half`,
  `check_login`): `{"doc": {v, player, realm, account, created, seq}, "host", "sig_host", "sig_player"}`;
* the door join request `leyline-door-join-v1` (launcher/src-tauri/src/door.rs): `{"join": {v, realm, player, chal,
  ts}, "sig"}`, signed by the player's world key; the saves request `leyline-door-saves-v1` has the same shape;
* the realm heartbeat (`wu-listing-heartbeat-v1`, wunet/mesh.py) with a `door` join method in `record`;
* the character save `leyline-char-save-v1` (launcher/src-tauri/src/host/charsave.rs `content`, `save_doc`).

All signatures: Ed25519 over `context + "\\n" + canonical(document)` (wunet.keys.canonical).
"""
import base64
import hashlib
import hmac
import re

from wunet import keys

CTX_LOGIN = "leyline-login-v1"
CTX_JOIN = "leyline-door-join-v1"
CTX_SAVES = "leyline-door-saves-v1"
CTX_SAVE = "leyline-char-save-v1"
WORLD_SALT = "leyline-world-key-v1"
HEX64 = re.compile(r"^[0-9a-f]{64}$")
RID = re.compile(r"^[a-z2-7]{16}$")
ACCOUNT = re.compile(r"^[A-Z0-9]{1,32}$")
LASTING = re.compile(r"^G[A-Z2-7]{15}$")
CHAL = re.compile(r"^[0-9a-f]{32}$")
JOIN_SKEW = 300


class Bad(ValueError):
    pass


def b32(b: bytes) -> str:
    return base64.b32encode(b).decode().rstrip("=")


def hkdf32(salt: bytes, ikm: bytes, info: bytes) -> bytes:
    """HKDF-SHA256 with one output block (passport.rs `hkdf32`)."""
    prk = hmac.new(salt, ikm, hashlib.sha256).digest()
    return hmac.new(prk, info + b"\x01", hashlib.sha256).digest()


def world_seed(root_seed: bytes, realm_id: str) -> bytes:
    """The Passport's world key for one world (passport.rs `world_identity`)."""
    return hkdf32(WORLD_SALT.encode(), root_seed, realm_id.encode())


def peer_id(public: bytes) -> str:
    return keys.realm_id(public)


def account_for(realm_id: str, player_public_hex: str) -> str:
    """The player's login on this world: `G` + 15 base32 (host/worldfriends.rs `name_for`, from the world key's
    peer id), the same on every join with that key and different on every world."""
    pid = peer_id(bytes.fromhex(player_public_hex))
    d = hashlib.sha256(f"leyline-world-friend-v1\n{realm_id}\n{pid}".encode()).digest()
    return "G" + b32(d)[:15]


# ------------------------------------------------------------------------------------------------ login agreements
def login_doc(player_pk: str, realm_id: str, account: str, created: int, seq: int) -> dict:
    return {"v": 1, "player": player_pk, "realm": realm_id, "account": account, "created": int(created), "seq": int(seq)}


def login_half(realm_secret: bytes, doc: dict) -> dict:
    return {"doc": doc, "host": keys.public_key(realm_secret).hex(), "sig_host": keys.sign_doc(realm_secret, doc, CTX_LOGIN)}


def countersign(player_seed: bytes, half: dict) -> dict:
    rec = dict(half)
    rec["sig_player"] = keys.sign_doc(player_seed, half["doc"], CTX_LOGIN)
    check_login(rec)
    return rec


def _int(v, lo=0):
    return isinstance(v, int) and not isinstance(v, bool) and v >= lo


def check_login(rec, half_only=False) -> dict:
    """The record's doc when both signatures hold (passport.rs `check_login`); raises Bad."""
    if not isinstance(rec, dict) or not isinstance(rec.get("doc"), dict) or rec["doc"].get("v") != 1:
        raise Bad("no login record")
    d = rec["doc"]
    if not (isinstance(d.get("player"), str) and HEX64.match(d["player"])):
        raise Bad("player")
    host = rec.get("host")
    if not (isinstance(host, str) and HEX64.match(host)):
        raise Bad("host")
    if not (isinstance(d.get("realm"), str) and RID.match(d["realm"])):
        raise Bad("realm")
    if not (isinstance(d.get("account"), str) and ACCOUNT.match(d["account"])):
        raise Bad("account")
    if not _int(d.get("created")) or not _int(d.get("seq"), 1):
        raise Bad("created/seq")
    if peer_id(bytes.fromhex(host)) != d["realm"]:
        raise Bad("signed by another world's key")
    if not keys.verify_doc(bytes.fromhex(host), d, CTX_LOGIN, rec.get("sig_host", "")):
        raise Bad("the world's signature")
    if not half_only and not keys.verify_doc(bytes.fromhex(d["player"]), d, CTX_LOGIN, rec.get("sig_player", "")):
        raise Bad("the player's signature")
    return d


# ------------------------------------------------------------------------------------------------ door requests
def request(player_seed: bytes, realm_id: str, chal: str, ts: int, context: str = CTX_JOIN) -> dict:
    """A join (or saves) request: what the player's launcher sends after the door's challenge."""
    doc = {"v": 1, "realm": realm_id, "player": keys.public_key(player_seed).hex(), "chal": chal, "ts": int(ts)}
    return {"join": doc, "sig": keys.sign_doc(player_seed, doc, context)}


def check_request(req, realm_id: str, chal: str, now: int, context: str = CTX_JOIN) -> str:
    """The player's world key (hex) of a request made for this world and this challenge, signed by that key, within
    JOIN_SKEW of now. Raises Bad."""
    if not isinstance(req, dict) or not isinstance(req.get("join"), dict):
        raise Bad("not a request")
    d = req["join"]
    if d.get("v") != 1:
        raise Bad("a newer kind of request")
    pk = d.get("player")
    if not (isinstance(pk, str) and HEX64.match(pk)):
        raise Bad("player")
    if d.get("realm") != realm_id:
        raise Bad("this request is for another world")
    if not (isinstance(d.get("chal"), str) and CHAL.match(d["chal"]) and hmac.compare_digest(d["chal"], chal)):
        raise Bad("this request answers another challenge")
    if not _int(d.get("ts")) or abs(int(now) - d["ts"]) > JOIN_SKEW:
        raise Bad("the request's time is off (check the PC's clock)")
    if not keys.verify_doc(bytes.fromhex(pk), d, context, req.get("sig", "")):
        raise Bad("the player's signature")
    return pk


# ------------------------------------------------------------------------------------------------ the heartbeat
def door_beat(realm_secret: bytes, seq: int, ts: int, record: dict, status: dict) -> dict:
    """A realm record (wunet/mesh.py kind `realm`, no relay endpoints) for a realm reached through its door."""
    pub = keys.public_key(realm_secret)
    beat = {"v": 1, "realm_id": keys.realm_id(pub), "pubkey": pub.hex(), "seq": int(seq), "ts": int(ts),
            "record": record, "status": status}
    return {"kind": "realm", "beat": beat, "sig": keys.sign_doc(realm_secret, beat, keys.CTX_HEARTBEAT), "endpoints": []}


def door_of(record: dict):
    """(host, port) of a realm record's door join method, or None."""
    d = (record or {}).get("door")
    if not isinstance(d, dict) or d.get("v") != 1:
        return None
    h, p = d.get("host"), d.get("port")
    if not isinstance(h, str) or not _int(p, 1) or p > 65535:
        return None
    return h, p
