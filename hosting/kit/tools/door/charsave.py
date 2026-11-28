"""Character saves for re-homing, byte for byte the launcher's (launcher/src-tauri/src/host/charsave.rs):

* the same queries (`char_sql`, `lists_sql`), read into the same numbers (`read_char`, rows as text, so a row from
  PyMySQL and a line from `mysql -N -B` read the same);
* the same `who` document (`content`): things named `<ns>:<kind>:<entry>`, never by their game names;
* the same record: `{"kind": "char-save", "save": {v, char, seq, prev, world, made, ns, player, host, who},
  "host_sig", "player_sig"}`, Ed25519 over `leyline-char-save-v1\\n` + canonical(save). A door signs as the host with
  the realm key; the player's launcher adds `player_sig` with the Passport's world key for this realm.

Only ids and numbers leave the server: no names of items, places or quests, no game files.
AzerothCore and TrinityCore (3.3.5a character tables). CMaNGOS: not yet (its tables differ; docs say so).
"""
import hashlib
import re

from wunet import keys

from .records import CTX_SAVE, b32

NS_BY_BUILD = {12340: "stock-335a", 5875: "stock-1121", 8606: "stock-243", 15595: "stock-434"}
SAVE_MAX = 512 * 1024
_U = re.compile(r"^\+?[0-9]+$")
_I = re.compile(r"^[+-]?[0-9]+$")
NAME_RE = re.compile(r"^[A-Z][a-z]{1,11}$")


def char_id(realm_id: str, guid: int) -> str:
    d = hashlib.sha256(f"leyline-char-v1\n{realm_id}\n{guid}".encode()).digest()
    return ("c" + b32(d)[:15]).lower()


def name(ns: str, kind: str, entry: int) -> str:
    return f"{ns}:{kind}:{entry}"


def _u(s):
    s = s.strip()
    return int(s) if _U.match(s) and int(s) < 2 ** 64 else None


def _i(s):
    s = s.strip()
    return int(s) if _I.match(s) and -2 ** 63 <= int(s) < 2 ** 63 else None


def char_sql(guid: int, auth: str = "acore_auth") -> str:
    return ("SELECT c.name, c.race, c.class, c.gender, c.level, c.xp, c.money, c.totaltime, c.skin, c.face, c.hairStyle, "
            "c.hairColor, c.facialStyle, a.username "
            f"FROM characters c JOIN `{auth}`.account a ON a.id = c.account WHERE c.guid = {int(guid)} "
            "AND c.deleteInfos_Name IS NULL")


def guids_sql(auth: str = "acore_auth") -> str:
    return (f"SELECT c.guid FROM characters c JOIN `{auth}`.account a ON a.id = c.account "
            "WHERE a.username = %s AND c.deleteInfos_Name IS NULL ORDER BY c.guid")


def lists_sql(guid: int) -> str:
    g = int(guid)
    return " UNION ALL ".join([
        f"SELECT 'i', ii.itemEntry, ii.count, ii.randomPropertyId, ci.bag, ci.slot, ii.enchantments FROM character_inventory ci JOIN item_instance ii ON ii.guid = ci.item WHERE ci.guid = {g}",
        f"SELECT 'q', quest, 0, 0, 0, 0, '' FROM character_queststatus_rewarded WHERE guid = {g}",
        f"SELECT 'a', quest, status, 0, 0, 0, '' FROM character_queststatus WHERE guid = {g}",
        f"SELECT 'r', faction, standing, flags, 0, 0, '' FROM character_reputation WHERE guid = {g}",
        f"SELECT 's', skill, value, max, 0, 0, '' FROM character_skills WHERE guid = {g}",
        f"SELECT 'p', spell, 0, 0, 0, 0, '' FROM character_spell WHERE guid = {g}",
        f"SELECT 'h', achievement, date, 0, 0, 0, '' FROM character_achievement WHERE guid = {g}",
        f"SELECT 'd', i.map, i.difficulty, i.resettime, 0, 0, '' FROM character_instance ci JOIN instance i ON i.id = ci.instance WHERE ci.guid = {g} AND ci.permanent = 1",
    ])


def place(bag: int, slot: int) -> str:
    if bag != 0:
        return "bags"
    if slot <= 18:
        return "worn"
    if 19 <= slot <= 38:
        return "bags"
    if 39 <= slot <= 73:
        return "bank"
    if 86 <= slot <= 117:
        return "keys"
    return "other"


def parse_enchants(text: str):
    n = [(_u(x) or 0) for x in text.split()]
    out = []
    for i in range(12):
        if i == 1 or i * 3 >= len(n):
            continue
        if n[i * 3] != 0:
            out.append((i, n[i * 3]))
    return out


def as_text(rows):
    """Rows (tuples from a database) as the text cells the reader takes: None -> "NULL" as `mysql -B` writes it."""
    return [["NULL" if v is None else (v.decode() if isinstance(v, (bytes, bytearray)) else str(v)) for v in r] for r in rows]


def read_char(char_row, list_rows, guid: int) -> dict:
    """One character from its rows (text cells), the same numbers charsave.rs `read_char` reads."""
    f = list(char_row)
    if len(f) < 14 or not NAME_RE.match(f[0]):
        raise ValueError("That character's row doesn't look right.")
    n = lambda i: _u(f[i]) or 0  # noqa: E731
    st = {"guid": guid, "account": f[13].strip(), "name": f[0], "race": n(1), "class": n(2), "female": n(3) == 1,
          "level": n(4), "xp": n(5), "money": n(6), "played": n(7), "looks": [n(8), n(9), n(10), n(11), n(12)],
          "items": [], "done": [], "active": [], "rep": [], "skills": [], "spells": [], "achievements": [], "raids": []}
    for r in list_rows:
        if len(r) < 7:
            continue
        u = lambda i: _u(r[i])  # noqa: E731
        iv = lambda i: _i(r[i])  # noqa: E731
        tag, e = r[0], u(1)
        if e is None:
            continue
        if tag == "i" and e > 0:
            st["items"].append({"entry": e, "count": max(u(2) if u(2) is not None else 1, 1),
                                "suffix": iv(3) or 0, "place": place(u(4) or 0, u(5) or 0), "enchants": parse_enchants(r[6])})
        elif tag == "q":
            st["done"].append(e)
        elif tag == "a":
            st["active"].append(e)
        elif tag == "r":
            st["rep"].append((e, iv(2) or 0, u(3) or 0))
        elif tag == "s":
            st["skills"].append((e, u(2) or 0, u(3) or 0))
        elif tag == "p":
            st["spells"].append(e)
        elif tag == "h":
            st["achievements"].append((e, u(2) or 0))
        elif tag == "d":
            st["raids"].append((e, u(2) or 0, u(3) or 0))
    st["done"] = sorted(set(st["done"]))
    st["active"].sort()
    st["spells"] = sorted(set(st["spells"]))
    for k in ("rep", "skills", "achievements", "raids"):
        st[k].sort()
    st["items"].sort(key=lambda it: (it["place"].encode(), it["entry"], it["count"]))
    return st


def content(st: dict, ns: str) -> dict:
    items = []
    for it in st["items"]:
        o = {"id": name(ns, "item", it["entry"]), "n": it["count"], "at": it["place"]}
        if it["enchants"]:
            o["ench"] = [[s, name(ns, "enchant", e)] for s, e in it["enchants"]]
        if it["suffix"] != 0:
            o["suffix"] = it["suffix"]
        items.append(o)
    return {
        "name": st["name"], "race": name(ns, "race", st["race"]), "class": name(ns, "class", st["class"]),
        "gender": "female" if st["female"] else "male", "level": st["level"], "xp": st["xp"], "money": st["money"],
        "played": st["played"], "looks": list(st["looks"]), "items": items,
        "quests": {"done": [name(ns, "quest", q) for q in st["done"]], "active": [name(ns, "quest", q) for q in st["active"]]},
        "rep": [{"id": name(ns, "faction", f), "standing": s, "flags": fl} for f, s, fl in st["rep"]],
        "skills": [{"id": name(ns, "skill", s), "value": v, "max": m} for s, v, m in st["skills"]],
        "spells": [name(ns, "spell", s) for s in st["spells"]],
        "achievements": [{"id": name(ns, "achievement", a), "date": d} for a, d in st["achievements"]],
        "raids": [{"map": name(ns, "map", m), "difficulty": d, "reset": r} for m, d, r in st["raids"]],
    }


def hash_doc(doc: dict) -> str:
    return hashlib.sha256(keys.canonical(doc)).hexdigest()


def save_doc(who: dict, prev, char: str, world: str, player: str, host: str, made: int, ns: str) -> dict:
    if prev:
        seq, ph = prev["save"]["seq"] + 1, hash_doc(prev["save"])
    else:
        seq, ph = 1, ""
    return {"v": 1, "char": char, "seq": seq, "prev": ph, "world": world, "made": int(made), "ns": ns,
            "player": player, "host": host, "who": who}


def make_record(doc: dict, host_secret: bytes | None = None, player_seed: bytes | None = None) -> dict:
    r = {"kind": "char-save", "save": doc, "host_sig": "", "player_sig": ""}
    if host_secret:
        r["host_sig"] = keys.sign_doc(host_secret, doc, CTX_SAVE)
    if player_seed:
        r["player_sig"] = keys.sign_doc(player_seed, doc, CTX_SAVE)
    return r


def check_half(rec: dict) -> None:
    """The shape and the host's signature (charsave.rs `check_half`); raises ValueError."""
    if not isinstance(rec, dict) or rec.get("kind") != "char-save" or not isinstance(rec.get("save"), dict):
        raise ValueError("not a character save")
    s = rec["save"]
    if len(keys.canonical(s)) > SAVE_MAX or s.get("v") != 1:
        raise ValueError("save size or version")
    hexok = lambda x: isinstance(x, str) and re.fullmatch(r"[0-9a-f]{64}", x)  # noqa: E731
    seq = s.get("seq")
    if not (isinstance(s.get("char"), str) and re.fullmatch(r"c[a-z2-7]{15}", s["char"])) or not isinstance(seq, int) or seq < 1:
        raise ValueError("save fields")
    if not ((seq == 1 and s.get("prev") == "") or (seq > 1 and hexok(s.get("prev")))):
        raise ValueError("save fields")
    if not (hexok(s.get("player")) and hexok(s.get("host")) and isinstance(s.get("made"), int)
            and isinstance(s.get("who"), dict) and isinstance(s.get("ns"), str) and s["ns"]):
        raise ValueError("save fields")
    if s.get("world") != keys.realm_id(bytes.fromhex(s["host"])):
        raise ValueError("the world isn't the host key's")
    if not keys.verify_doc(bytes.fromhex(s["host"]), s, CTX_SAVE, rec.get("host_sig", "")):
        raise ValueError("the host's signature doesn't match")


def check_record(rec: dict) -> None:
    check_half(rec)
    s = rec["save"]
    if not keys.verify_doc(bytes.fromhex(s["player"]), s, CTX_SAVE, rec.get("player_sig", "")):
        raise ValueError("the player's signature doesn't match")
