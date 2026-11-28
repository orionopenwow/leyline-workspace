"""Cross-language vectors for doors: launcher/src-tauri/src/p2p/door-v1-vectors.json.

Made here with fixed keys, a fixed clock and a fixed ephemeral key, so the file is the same bytes every time
(`python3 -m door vectors make`). The launcher's Rust tests (door.rs `door_vectors_from_python`) read it: they check
the join signature, open the sealed answer with the player's world key, check the agreement, read the realm record
with p2p/mesh.rs, decode the DHT packet with p2p/dht.rs and read the character from the same rows with
host/charsave.rs, getting the same `who` document. `check()` runs the same cases here.
"""
import json
import os

from wunet import keys, mesh

from . import charsave, pkarr, records
from .seal import open_box, seal

PATH = os.path.normpath(os.path.join(os.path.dirname(__file__), "..", "..", "..", "..", "launcher", "src-tauri", "src",
                                     "p2p", "door-v1-vectors.json"))
ROOT_SEED = bytes([1] * 32)        # the player's Passport root (the Passport vectors' root too)
REALM_SEED = bytes([9] * 32)       # the door's realm key
EPH = bytes([5] * 32)              # the sealed answer's ephemeral key
CHAL = "00112233445566778899aabbccddeeff"
TS = 1764300000
PASSWORD = "Q7W8E9R0T1Y2U3I4"

CHAR_ROW = ["Tamsin", "4", "11", "1", "42", "1234", "98765", "3600", "2", "3", "4", "5", "0", "GABCDEFGHIJKLMNO"]
LIST_ROWS = [
    ["i", "19019", "1", "0", "0", "15", "2564 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0"],
    ["i", "6948", "1", "0", "0", "23", ""],
    ["i", "2589", "20", "0", "0", "24", ""],
    ["i", "17", "3", "-5", "0", "50", ""],
    ["i", "4500", "1", "0", "255", "2", ""],
    ["q", "783", "0", "0", "0", "0", ""],
    ["q", "783", "0", "0", "0", "0", ""],
    ["q", "7", "0", "0", "0", "0", ""],
    ["a", "33", "3", "0", "0", "0", ""],
    ["r", "69", "3100", "17", "0", "0", ""],
    ["r", "47", "-200", "16", "0", "0", ""],
    ["s", "197", "75", "150", "0", "0", ""],
    ["p", "6603", "0", "0", "0", "0", ""],
    ["p", "133", "0", "0", "0", "0", ""],
    ["h", "6", "1764000000", "0", "0", "0", ""],
    ["d", "533", "0", "1764900000", "0", "0", ""],
]


def _keys():
    rpub = keys.public_key(REALM_SEED)
    rid = keys.realm_id(rpub)
    wseed = records.world_seed(ROOT_SEED, rid)
    return rpub, rid, wseed, keys.public_key(wseed)


def make() -> dict:
    rpub, rid, wseed, wpub = _keys()
    join = records.request(wseed, rid, CHAL, TS)
    tampered = json.loads(json.dumps(join))
    tampered["join"]["chal"] = "ff" * 16
    saves_req = records.request(wseed, rid, CHAL, TS, records.CTX_SAVES)
    account = records.account_for(rid, wpub.hex())
    half = records.login_half(REALM_SEED, records.login_doc(wpub.hex(), rid, account, TS, 1))
    answer = {"v": 1, "account": account, "password": PASSWORD, "half": half}
    box = seal(wpub, keys.canonical(answer), EPH)
    login = records.countersign(wseed, half)
    realm = records.door_beat(REALM_SEED, TS * 1000, TS, {
        "name": "Door Realm", "core": "trinitycore", "build": 12340, "type": "PvE", "tags": ["blizzlike"],
        "door": {"v": 1, "host": "play.example.org", "port": 8087, "auth_port": 3724}, "proto_min": 1, "proto_max": 1},
        {"online": True, "players": 12, "bots": 40})
    texts = pkarr.strings(TS, ["play.example.org:8087"], keys_hash(realm), ["peer", "https://example.org/leyline/snapshot.json"])
    it = pkarr.item(REALM_SEED, texts, TS * 1_000_000)
    st = charsave.read_char(CHAR_ROW, LIST_ROWS, 77)
    cid = charsave.char_id(rid, 77)
    save = charsave.make_record(charsave.save_doc(charsave.content(st, "stock-335a"), None, cid, rid, wpub.hex(),
                                                  rpub.hex(), TS, "stock-335a"), REALM_SEED)
    return {
        "format": "leyline-door-v1-vectors",
        "about": "Made by `python3 -m door vectors make` (hosting/kit/tools/door/vectors.py). Seeds are 32 bytes of the "
                 "byte shown; the player's world key is the Passport's for the realm's id; the sealed answer is "
                 "identity.rs's box with the ephemeral X25519 secret shown.",
        "keys": {"root_seed_byte": 1, "realm_seed_byte": 9, "eph_seed_byte": 5, "realm_public": rpub.hex(),
                 "realm_id": rid, "world_public": wpub.hex(), "account": account},
        "join": {"context": records.CTX_JOIN, "chal": CHAL, "ts": TS, "request": join, "tampered": tampered,
                 "saves_context": records.CTX_SAVES, "saves_request": saves_req},
        "answer": {"sealed_hex": box.hex(), "plain": answer},
        "login": login,
        "realm": {"now": TS + 30, "record": realm, "door": ["play.example.org", 8087, 3724]},
        "pkarr": {"seq": it["seq"], "packet_hex": it["v"].hex(), "sig_hex": it["sig"].hex(), "texts": texts},
        "char_save": {"guid": 77, "char_row": CHAR_ROW, "list_rows": LIST_ROWS, "record": save},
    }


def keys_hash(rec) -> str:
    import hashlib
    return hashlib.sha256(keys.canonical(rec)).hexdigest()


def write(path=PATH):
    with open(path, "w", encoding="utf-8") as f:
        json.dump(make(), f, indent=1, sort_keys=True, ensure_ascii=False)
        f.write("\n")


def check(path=PATH) -> list:
    """The names of the cases this code gets wrong ([] = all pass)."""
    with open(path, encoding="utf-8") as f:
        v = json.load(f)
    bad = []
    rpub, rid, wseed, wpub = _keys()
    j = v["join"]

    def case(name, fn):
        try:
            if not fn():
                bad.append(name)
        except Exception:
            bad.append(name)

    case("join", lambda: records.check_request(j["request"], rid, j["chal"], j["ts"]) == wpub.hex())

    def tampered():
        try:
            records.check_request(j["tampered"], rid, j["tampered"]["join"]["chal"], j["ts"])
            return False
        except records.Bad:
            return True
    case("join-tampered", tampered)
    case("saves-request", lambda: records.check_request(j["saves_request"], rid, j["chal"], j["ts"], records.CTX_SAVES) == wpub.hex())
    case("saves-not-a-join", lambda: _refused(lambda: records.check_request(j["saves_request"], rid, j["chal"], j["ts"])))
    case("answer", lambda: json.loads(open_box(wseed, wpub, bytes.fromhex(v["answer"]["sealed_hex"]))) == v["answer"]["plain"])
    case("login", lambda: records.check_login(v["login"])["account"] == v["keys"]["account"])

    def realm():
        rec = json.loads(json.dumps(v["realm"]["record"]))
        mesh.check(rec, v["realm"]["now"])
        return list(records.door_of(rec["beat"]["record"])) == v["realm"]["door"][:2]
    case("realm", realm)

    def pk():
        it = {"k": rpub, "seq": v["pkarr"]["seq"], "v": bytes.fromhex(v["pkarr"]["packet_hex"]),
              "sig": bytes.fromhex(v["pkarr"]["sig_hex"])}
        return pkarr.verify(it) and pkarr.decode_texts(it["v"], rpub) == v["pkarr"]["texts"]
    case("pkarr", pk)

    def cs():
        c = v["char_save"]
        charsave.check_half(c["record"])
        st = charsave.read_char(c["char_row"], c["list_rows"], c["guid"])
        return charsave.content(st, "stock-335a") == c["record"]["save"]["who"]
    case("char-save", cs)
    if json.loads(json.dumps(make())) != v:
        bad.append("file is not what make() writes")
    return bad


def _refused(fn):
    try:
        fn()
        return False
    except records.Bad:
        return True
