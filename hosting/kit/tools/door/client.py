"""The player's side of a door, in Python: what any launcher does to log in through a door (door.py's protocol).
The Leyline launcher's own is launcher/src-tauri/src/door.rs; this one is for tests, tools and other launchers.

    creds = join(("play.example.org", 8087), root_seed, realm_pubkey_hex)
    creds["account"], creds["password"], creds["login"]   # the login agreement, both signatures
"""
import json
import socket
import time

from wunet import keys

from . import records
from .door import MAGIC, b64d, b64e
from .seal import open_box


class DoorRefused(RuntimeError):
    pass


def _lines(sock):
    f = sock.makefile("rb")

    def read():
        raw = f.readline(8 * 1024 * 1024)
        p = raw.decode("ascii", "replace").strip().split(" ")
        if not p or p[0] != MAGIC:
            raise DoorRefused("That isn't a Leyline door.")
        if p[1:2] == ["NO"]:
            raise DoorRefused(" ".join(p[2:]) or "The door said no.")
        return p[1:]
    return read


def _send(sock, *parts):
    sock.sendall((" ".join([MAGIC, *parts]) + "\n").encode())


def _hello(sock, realm_pub_hex):
    read = _lines(sock)
    _send(sock, "HELLO")
    r = read()
    if len(r) != 3 or r[0] != "CHAL":
        raise DoorRefused("The door didn't answer as a door.")
    if r[2] != realm_pub_hex:
        raise DoorRefused("That door belongs to another realm.")
    return read, r[1]


def join(addr, root_seed: bytes, realm_pub_hex: str, login=None, now=None, timeout=20) -> dict:
    rid = keys.realm_id(bytes.fromhex(realm_pub_hex))
    seed = records.world_seed(root_seed, rid)
    pk = keys.public_key(seed)
    with socket.create_connection(addr, timeout=timeout) as s:
        read, chal = _hello(s, realm_pub_hex)
        req = records.request(seed, rid, chal, int(now or time.time()))
        if login:
            req["login"] = login
        _send(s, "JOIN", b64e(keys.canonical(req)))
        r = read()
        if len(r) != 2 or r[0] != "OK":
            raise DoorRefused("The door didn't answer as a door.")
        a = json.loads(open_box(seed, pk, b64d(r[1])))
        acc = records.account_for(rid, pk.hex())
        if a.get("account") != acc:
            raise DoorRefused("The door gave another account than this key's.")
        if a.get("login"):
            d = records.check_login(a["login"])
            if d["player"] != pk.hex() or a["login"]["host"] != realm_pub_hex or d["account"] != acc:
                raise DoorRefused("The door's login record isn't for this key and this realm.")
            return {"account": acc, "password": a["password"], "login": a["login"]}
        half = a.get("half") or {}
        d = records.check_login(half, half_only=True)
        if d["player"] != pk.hex() or half.get("host") != realm_pub_hex or d["account"] != acc or d["realm"] != rid:
            raise DoorRefused("The door's login record isn't for this key and this realm.")
        rec = records.countersign(seed, half)
        _send(s, "SIGN", rec["sig_player"])
        if read() != ["KEPT"]:
            raise DoorRefused("The door didn't keep the login record.")
        return {"account": acc, "password": a["password"], "login": rec}


def saves(addr, root_seed: bytes, realm_pub_hex: str, now=None, timeout=20) -> list:
    rid = keys.realm_id(bytes.fromhex(realm_pub_hex))
    seed = records.world_seed(root_seed, rid)
    with socket.create_connection(addr, timeout=timeout) as s:
        read, chal = _hello(s, realm_pub_hex)
        req = records.request(seed, rid, chal, int(now or time.time()), records.CTX_SAVES)
        _send(s, "SAVES", b64e(keys.canonical(req)))
        r = read()
        if len(r) != 2 or r[0] != "SAVES":
            raise DoorRefused("The door didn't answer as a door.")
        return json.loads(open_box(seed, keys.public_key(seed), b64d(r[1])))["saves"]


def record(addr, timeout=10) -> dict:
    with socket.create_connection(addr, timeout=timeout) as s:
        read = _lines(s)
        _send(s, "RECORD")
        r = read()
        if len(r) != 2 or r[0] != "REC":
            raise DoorRefused("The door didn't answer as a door.")
        return json.loads(b64d(r[1]))
