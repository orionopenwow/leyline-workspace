"""A second, independent reader of the Passport's records (docs/COMMONHOLD-V1.md §9), so a door, another launcher
or a test can check them without the Leyline launcher: the same rules as launcher/src-tauri/src/passport.rs, run
against its vectors (launcher/src-tauri/src/p2p/passport-v1-vectors.json) by hosting/tests/test_door.py.

`check(context, record)` returns a small dict of what the record says, or raises records.Bad.
"""
import hashlib
import json
import os

from wunet import keys

from .records import HEX64, Bad, check_login

CTX_DEVICE = "leyline-passport-device-v1"
CTX_DEVICE_REVOKE = "leyline-passport-device-revoke-v1"
CTX_GUARDIANS = "leyline-passport-guardians-v1"
CTX_ROTATE = "leyline-passport-rotate-v1"
CTX_VETO = "leyline-passport-veto-v1"
CTX_HEROKEY = "leyline-passport-herokey-v1"
CTX_LOGIN = "leyline-login-v1"
GUARDIANS_MIN, GUARDIANS_MAX, GUARDIANS_NEEDED = 2, 5, 2
GUARDIAN_WAIT = 3 * 86400
VECTORS = os.path.join(os.path.dirname(__file__), "..", "..", "..", "..", "launcher", "src-tauri", "src", "p2p",
                       "passport-v1-vectors.json")


def _hex64(v):
    return isinstance(v, str) and bool(HEX64.match(v))


def _uint(v):
    return isinstance(v, int) and not isinstance(v, bool) and v >= 0


def _doc(rec, what):
    d = rec.get("doc") if isinstance(rec, dict) else None
    if not isinstance(d, dict) or d.get("v") != 1:
        raise Bad(f"no {what}")
    return d


def _sig(pk_hex, doc, ctx, sig):
    if not keys.verify_doc(bytes.fromhex(pk_hex), doc, ctx, sig if isinstance(sig, str) else ""):
        raise Bad("signature")


def check_device(rec):
    d = _doc(rec, "device record")
    if not (_hex64(d.get("root")) and _hex64(d.get("device"))):
        raise Bad("keys")
    if not isinstance(d.get("name"), str) or len(d["name"]) > 32 or not _uint(d.get("created")) or not _uint(d.get("seq")):
        raise Bad("fields")
    _sig(d["root"], d, CTX_DEVICE, rec.get("sig"))
    return {"root": d["root"], "device": d["device"], "seq": d["seq"]}


def check_device_revoke(rec):
    d = _doc(rec, "revocation")
    if not (_hex64(d.get("root")) and _hex64(d.get("device")) and _uint(d.get("created")) and _uint(d.get("seq"))):
        raise Bad("fields")
    _sig(d["root"], d, CTX_DEVICE_REVOKE, rec.get("sig"))
    return {"root": d["root"], "device": d["device"], "seq": d["seq"]}


def check_guardians(rec):
    d = _doc(rec, "guardians list")
    g = d.get("guardians")
    if not _hex64(d.get("root")) or not isinstance(g, list) or not all(_hex64(k) for k in g):
        raise Bad("keys")
    if not (GUARDIANS_MIN <= len(g) <= GUARDIANS_MAX) or any(a >= b for a, b in zip(g, g[1:])) or d["root"] in g:
        raise Bad("guardians list shape")
    if d.get("needed") != GUARDIANS_NEEDED or not _uint(d.get("created")) or not _uint(d.get("seq")):
        raise Bad("fields")
    _sig(d["root"], d, CTX_GUARDIANS, rec.get("sig"))
    return {"root": d["root"], "guardians": g, "seq": d["seq"]}


def rotation_id(rec):
    return hashlib.sha256(keys.canonical(rec["doc"])).hexdigest()[:32]


def check_rotation(rec):
    d = _doc(rec, "rotation")
    old, new = d.get("old"), d.get("new")
    if not (_hex64(old) and _hex64(new)) or old == new:
        raise Bad("keys")
    if d.get("kind") == "self":
        if not _uint(d.get("created")):
            raise Bad("created")
        _sig(old, d, CTX_ROTATE, rec.get("sig"))
        return {"old": old, "new": new, "kind": "self", "effective": d["created"], "id": rotation_id(rec)}
    if d.get("kind") != "guardians":
        raise Bad("kind")
    g = check_guardians(rec.get("guardians"))
    if g["root"] != old:
        raise Bad("another Passport's guardians")
    ok = {}
    for a in (rec.get("approvals") or [])[:GUARDIANS_MAX]:
        if not isinstance(a, dict) or not _hex64(a.get("guardian")) or not _uint(a.get("ts")):
            continue
        k = a["guardian"]
        if k not in g["guardians"] or k in ok:
            continue
        ap = {"v": 1, "kind": "guardians", "old": old, "new": new, "ts": a["ts"]}
        if keys.verify_doc(bytes.fromhex(k), ap, CTX_ROTATE, a.get("sig") or ""):
            ok[k] = a["ts"]
    if len(ok) < GUARDIANS_NEEDED:
        raise Bad(f"needs {GUARDIANS_NEEDED} guardians, has {len(ok)}")
    return {"old": old, "new": new, "kind": "guardians", "effective": max(ok.values()) + GUARDIAN_WAIT,
            "id": rotation_id(rec)}


def check_veto(rec):
    d = _doc(rec, "veto")
    r = d.get("rotation")
    if not _hex64(d.get("root")) or not (isinstance(r, str) and len(r) == 32) or not _uint(d.get("created")):
        raise Bad("fields")
    _sig(d["root"], d, CTX_VETO, rec.get("sig"))
    return {"root": d["root"], "rotation": r}


def check_herokey(rec):
    d = _doc(rec, "alias")
    i = d.get("id")
    if not _hex64(d.get("root")) or not (isinstance(i, str) and len(i) == 10 and i.isalnum()) or not _hex64(d.get("hash")):
        raise Bad("fields")
    _sig(d["root"], d, CTX_HEROKEY, rec.get("sig"))
    return {"root": d["root"], "id": i}


CHECKS = {CTX_DEVICE: check_device, CTX_DEVICE_REVOKE: check_device_revoke, CTX_GUARDIANS: check_guardians,
          CTX_ROTATE: check_rotation, CTX_VETO: check_veto, CTX_HEROKEY: check_herokey, CTX_LOGIN: check_login}


def check(context, rec):
    f = CHECKS.get(context)
    if f is None:
        raise Bad("ignored: unknown context")
    return f(rec)


def run_vectors(path=VECTORS):
    """Every case of the launcher's Passport vectors: the names of the ones this reader gets wrong ([] = all pass)."""
    with open(path, encoding="utf-8") as f:
        v = json.load(f)
    wrong = []
    for c in v["cases"]:
        try:
            got = check(c["context"], c["record"])
            res = "ok"
            if "effective" in c and got.get("effective") != c["effective"]:
                res = "wrong effective"
        except Bad:
            res = "refused"
        if res != c["expect"]:
            wrong.append(c["name"])
    return wrong
