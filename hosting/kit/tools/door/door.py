"""The Leyline door: a small program a server owner runs next to an existing AzerothCore, TrinityCore or CMaNGOS
server, so the server joins the Leyline network without changing its core (docs/leyline/bring-your-server.md).

It does three things:

1. **Heartbeat.** Every minute it signs a realm record with the realm key (`<state>/realm.key`, wunet.keys): the
   name, rules and tags from door.json, players and bots from the core's database, and a `door` join method (where
   the door listens and the game's login port). It writes it to `<state>/out/snapshot.json` (the
   `{"v": 1, "records": [...]}` shape every launcher reads from a mirror) and `<state>/out/<realm id>.json`, gives it to
   any launcher that asks the door (`LLD1 RECORD`), optionally pushes it to mesh nodes, and optionally puts a pointer
   on the Mainline DHT (pkarr.py).
2. **Passport logins.** A player's launcher connects to the door (protocol below) with its Passport world key and the
   answer to a challenge. The door makes (or resets) the player's game account through the core's own console
   (console.py) with a random password, signs a login agreement (`leyline-login-v1`, passport.rs's format) and sends
   the account, the password and the agreement sealed to the player's world key. The launcher countersigns; both
   keep the record. The launcher then logs the game in for the player: nobody types or sees the password.
3. **Character saves.** On request (`LLD1 SAVES`) it reads the player's characters from the core's database into
   `leyline-char-save-v1` records signed by the realm key (charsave.py), sealed to the player, for re-homing.

The protocol, one line each way, on TCP (door.json `listen`, default 0.0.0.0:8087):

    launcher -> door   LLD1 HELLO
    door -> launcher   LLD1 CHAL <32 hex: 16 random bytes> <realm public key, 64 hex>
    launcher -> door   LLD1 JOIN <base64url(JSON {"join": {v, realm, player, chal, ts}, "sig", "login"?})>
    door -> launcher   LLD1 OK <base64url(sealed JSON {v, account, password, half | login})>   or   LLD1 NO <why>
    launcher -> door   LLD1 SIGN <hex: the player's signature of the agreement>            (only after a half)
    door -> launcher   LLD1 KEPT                                                           or   LLD1 NO <why>

    launcher -> door   LLD1 RECORD                       door -> launcher   LLD1 REC <base64url(realm record)>
    launcher -> door   LLD1 SAVES <base64url(request signed with leyline-door-saves-v1)>
    door -> launcher   LLD1 SAVES <base64url(sealed JSON {"v": 1, "saves": [char-save records]})>

No TLS is needed: the challenge stops replays, the credentials travel sealed to the player's key, and the agreement
is signed by the realm key the launcher already knows from the signed realm record. Never logged: keys, passwords,
the challenge's answer; addresses only at debug level.
"""
import base64
import hashlib
import json
import logging
import os
import secrets
import socket
import socketserver
import threading
import time
import urllib.request

from wunet import keys

from . import charsave, console as consolemod, db as dbmod, pkarr, records
from .seal import seal

log = logging.getLogger("door")
MAGIC = "LLD1"
LINE_IN_MAX = 16 * 1024
PASS_CHARS = "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789"
BEAT_EVERY = 60
VERSION = "leyline-door/1"


def b64e(b: bytes) -> str:
    return base64.urlsafe_b64encode(b).decode().rstrip("=")


def b64d(s: str) -> bytes:
    return base64.urlsafe_b64decode(s + "=" * (-len(s) % 4))


def new_password() -> str:
    return "".join(secrets.choice(PASS_CHARS) for _ in range(16))


def read_json(path, default=None):
    try:
        with open(path, encoding="utf-8") as f:
            return json.load(f)
    except (OSError, ValueError):
        return default


def write_json(path, doc, mode=0o600):
    os.makedirs(os.path.dirname(os.path.abspath(path)), exist_ok=True)
    tmp = path + ".tmp"
    fd = os.open(tmp, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, mode)
    with os.fdopen(fd, "w", encoding="utf-8") as f:
        json.dump(doc, f, indent=1, sort_keys=True)
    os.replace(tmp, path)


TEMPLATE = {
    "name": "My realm",
    "tagline": "",
    "type": "PvE",
    "core": "azerothcore",
    "build": 12340,
    "tags": [],
    "rules": [],
    "region": "",
    "language": "en",
    "max_players": 0,
    "public_host": "play.example.org",
    "auth_port": 3724,
    "door_port": 8087,
    "listen": "0.0.0.0:8087",
    "auth_local": "127.0.0.1:3724",
    "signups": "open",
    "new_per_ip_hour": 5,
    "new_per_day": 200,
    "expansion": None,
    "console": {"kind": "soap", "url": "http://127.0.0.1:7878/", "user": "DOOR", "password_file": "console.pass"},
    "db": {"host": "127.0.0.1", "port": 3306, "user": "door", "password_file": "db.pass"},
    "push": [],
    "dht": False,
    "fetch": [],
}


class Door:
    def __init__(self, state: str, cfg: dict | None = None, console=None, db=None, now=time.time):
        self.state = state
        self.cfg = cfg if cfg is not None else read_json(os.path.join(state, "door.json"))
        if not isinstance(self.cfg, dict):
            raise SystemExit(f"{os.path.join(state, 'door.json')} is missing: run `python3 -m door init` first")
        self.secret = keys.load_or_create(self.cfg.get("realm_key") or os.path.join(state, "realm.key"))
        self.pub = keys.public_key(self.secret)
        self.rid = keys.realm_id(self.pub)
        core = self.cfg.get("core", "azerothcore")
        self.console = console or consolemod.from_config(self.cfg.get("console") or {}, core, state, self.cfg.get("expansion"))
        if db is None and self.cfg.get("db"):
            db = dbmod.Db(self.cfg["db"], core, state)
        self.db = db
        self.now = now
        self.lock = threading.Lock()
        self.logins_path = os.path.join(state, "logins.json")
        self.logins = read_json(self.logins_path, {}) or {}
        self.seq = 0
        self.record = None
        self.new_by_ip: dict[str, list[float]] = {}
        self.new_today: list[float] = []
        self.last_dht = 0.0

    # ------------------------------------------------------------------------------------------- the heartbeat
    def realm_record_doc(self) -> dict:
        c = self.cfg
        r = {"name": str(c.get("name") or "A realm")[:32], "core": c.get("core", "azerothcore"),
             "build": int(c.get("build", 12340)), "type": c.get("type", "PvE"),
             "door": {"v": 1, "host": c.get("public_host", ""), "port": int(c.get("door_port", 8087)),
                      "auth_port": int(c.get("auth_port", 3724))},
             "proto_min": 1, "proto_max": 1}
        for k, n in (("tagline", 80), ("summary", 400), ("region", 8), ("language", 8), ("discord", 120)):
            if isinstance(c.get(k), str) and c[k]:
                r[k] = c[k][:n]
        for k in ("tags", "rules"):
            if isinstance(c.get(k), list) and c[k]:
                r[k] = [str(x)[:120] for x in c[k][:20]]
        if isinstance(c.get("max_players"), int) and c["max_players"] > 0:
            r["max_players"] = c["max_players"]
        return r

    def online(self) -> bool:
        h, _, p = str(self.cfg.get("auth_local", "127.0.0.1:3724")).rpartition(":")
        try:
            with socket.create_connection((h or "127.0.0.1", int(p)), timeout=3):
                return True
        except (OSError, ValueError):
            return False

    def status(self) -> dict:
        st = {"online": self.online(), "players": None, "bots": None}
        if self.db is not None:
            try:
                st.update(dbmod.counts(self.db))
            except Exception as e:  # the database being down never stops the heartbeat
                log.debug("counts: %s", type(e).__name__)
        return st

    def beat(self, status: dict | None = None) -> dict:
        t = self.now()
        self.seq = max(self.seq + 1, int(t * 1000))
        rec = records.door_beat(self.secret, self.seq, int(t), self.realm_record_doc(),
                                status if status is not None else self.status())
        self.record = rec
        out = os.path.join(self.state, "out")
        write_json(os.path.join(out, "snapshot.json"), {"v": 1, "records": [rec]}, 0o644)
        write_json(os.path.join(out, f"{self.rid}.json"), rec, 0o644)
        return rec

    def push(self, rec: dict) -> int:
        """POST the record to the mesh nodes in door.json `push` (https only): how many took it."""
        ok = 0
        for base in self.cfg.get("push") or []:
            if not str(base).startswith("https://"):
                continue
            body = json.dumps({"records": [rec], "from": ""}).encode()
            req = urllib.request.Request(base.rstrip("/") + "/api/mesh/push", data=body, method="POST",
                                         headers={"Content-Type": "application/json", "User-Agent": VERSION})
            try:
                with urllib.request.urlopen(req, timeout=10) as r:
                    ok += r.status == 200
            except OSError as e:
                log.debug("push: %s", type(e).__name__)
        return ok

    def pointer(self, rec: dict, seq=None) -> dict:
        """The DHT pointer for this realm (pkarr.py): the door's address, the record's hash, where to fetch it."""
        c = self.cfg
        addr = f"{c.get('public_host')}:{int(c.get('door_port', 8087))}"
        fetch = ["peer"] + [f for f in (c.get("fetch") or []) if str(f).startswith("https://")][:3]
        h = hashlib.sha256(keys.canonical(rec)).hexdigest()
        return pkarr.item(self.secret, pkarr.strings(int(self.now()), [addr], h, fetch), seq)

    def tick(self):
        rec = self.beat()
        self.push(rec)
        if self.cfg.get("dht") and self.now() - self.last_dht > pkarr.REPUBLISH:
            self.last_dht = self.now()
            try:
                n = pkarr.publish(self.pointer(rec))
                log.info("DHT pointer put on %d nodes", n)
            except Exception as e:
                log.debug("dht: %s", type(e).__name__)
        return rec

    # ------------------------------------------------------------------------------------------- logins
    def save_logins(self):
        write_json(self.logins_path, self.logins)

    def admit(self, pk: str, ip: str) -> str | None:
        """None when this key may get an account now, else why not. A key that has a login here always may."""
        if pk in self.logins:
            return None
        if self.cfg.get("signups", "open") != "open":
            return "This realm isn't taking new players right now."
        t = self.now()
        self.new_today = [x for x in self.new_today if t - x < 86400]
        lst = [x for x in self.new_by_ip.get(ip, []) if t - x < 3600]
        self.new_by_ip[ip] = lst
        if len(self.new_today) >= int(self.cfg.get("new_per_day", 200)):
            return "This realm has taken all the new players it takes today. Try tomorrow."
        if len(lst) >= int(self.cfg.get("new_per_ip_hour", 5)):
            return "Too many new players from one place. Try again in an hour."
        return None

    def adopt(self, pk: str, rec) -> None:
        """A player's own copy of an agreement made here before (this door lost logins.json, the key kept)."""
        if pk in self.logins or not isinstance(rec, dict):
            return
        try:
            d = records.check_login(rec)
        except records.Bad:
            return
        if d["player"] == pk and d["realm"] == self.rid and rec.get("host") == self.pub.hex() \
                and d["account"] == records.account_for(self.rid, pk):
            self.logins[pk] = rec
            self.save_logins()

    def join(self, req: dict, chal: str, ip: str):
        """(sealed answer, half or None): the account made or reset, the agreement half (or the full record kept)."""
        pk = records.check_request(req, self.rid, chal, int(self.now()))
        with self.lock:
            self.adopt(pk, req.get("login"))
            why = self.admit(pk, ip)
            if why:
                raise records.Bad(why)
            account = records.account_for(self.rid, pk)
            pw = new_password()
            how = self.console.make_or_reset(account, pw)
            if how == "created" and pk not in self.logins:
                t = self.now()
                self.new_today.append(t)
                self.new_by_ip.setdefault(ip, []).append(t)
            kept = self.logins.get(pk)
            full = None
            if isinstance(kept, dict) and kept.get("sig_player"):
                try:
                    records.check_login(kept)
                    full = kept
                except records.Bad:
                    full = None
            if full:
                answer, half = {"v": 1, "account": account, "password": pw, "login": full}, None
            else:
                seq = (kept or {}).get("doc", {}).get("seq", 0) + 1 if isinstance(kept, dict) else 1
                half = records.login_half(self.secret, records.login_doc(pk, self.rid, account, int(self.now()), seq))
                self.logins[pk] = half
                self.save_logins()
                answer = {"v": 1, "account": account, "password": pw, "half": half}
        return seal(bytes.fromhex(pk), keys.canonical(answer)), half

    def keep_signed(self, half: dict, sig_hex: str) -> dict:
        rec = dict(half)
        rec["sig_player"] = sig_hex
        records.check_login(rec)
        with self.lock:
            self.logins[half["doc"]["player"]] = rec
            self.save_logins()
        return rec

    # ------------------------------------------------------------------------------------------- saves
    def saves_for(self, pk: str) -> list:
        """The player's characters as saves signed by the realm key (AzerothCore, TrinityCore)."""
        if self.cfg.get("core") not in ("azerothcore", "trinitycore"):
            raise records.Bad("Character saves from this server's kind aren't built yet.")
        if self.db is None:
            raise records.Bad("This door has no database to read characters from.")
        kept = self.logins.get(pk)
        if not isinstance(kept, dict) or not kept.get("sig_player"):
            raise records.Bad("Join this realm first.")
        account = kept["doc"]["account"]
        ns = self.cfg.get("ns") or charsave.NS_BY_BUILD.get(int(self.cfg.get("build", 12340)), "stock-335a")
        out = []
        for (guid,) in self.db.rows(self.db.chars, charsave.guids_sql(self.db.auth), (account,))[:50]:
            guid = int(guid)
            row = charsave.as_text(self.db.rows(self.db.chars, charsave.char_sql(guid, self.db.auth)))
            if not row:
                continue
            lists = charsave.as_text(self.db.rows(self.db.chars, charsave.lists_sql(guid)))
            st = charsave.read_char(row[0], lists, guid)
            out.append(self.save_one(st, pk, ns))
        return out

    def save_one(self, st: dict, pk: str, ns: str) -> dict:
        cid = charsave.char_id(self.rid, st["guid"])
        path = os.path.join(self.state, "saves", f"{cid}.json")
        prev = read_json(path)
        who = charsave.content(st, ns)
        if prev and prev["save"]["who"] == who and prev["save"]["player"] == pk:
            return prev
        doc = charsave.save_doc(who, prev, cid, self.rid, pk, self.pub.hex(), int(self.now()), ns)
        rec = charsave.make_record(doc, self.secret)
        write_json(path, rec)
        return rec


# ------------------------------------------------------------------------------------------------ the TCP server
class _Handler(socketserver.StreamRequestHandler):
    timeout = 20

    def say(self, *parts):
        self.wfile.write((" ".join([MAGIC, *parts]) + "\n").encode())

    def line(self):
        raw = self.rfile.readline(LINE_IN_MAX + 1)
        if not raw or len(raw) > LINE_IN_MAX or not raw.endswith(b"\n"):
            return None
        p = raw.decode("ascii", "replace").strip().split(" ")
        return p[1:] if p and p[0] == MAGIC else None

    def handle(self):
        door: Door = self.server.door
        ip = self.client_address[0]
        try:
            first = self.line()
            if first == ["RECORD"]:
                rec = door.record or door.beat()
                return self.say("REC", b64e(keys.canonical(rec)))
            if first != ["HELLO"]:
                return
            chal = secrets.token_hex(16)
            self.say("CHAL", chal, door.pub.hex())
            nxt = self.line()
            if not nxt or len(nxt) != 2 or nxt[0] not in ("JOIN", "SAVES"):
                return self.say("NO", "unknown")
            try:
                req = json.loads(b64d(nxt[1]))
            except (ValueError, TypeError):
                return self.say("NO", "unreadable")
            if nxt[0] == "SAVES":
                pk = records.check_request(req, door.rid, chal, int(door.now()), records.CTX_SAVES)
                sv = door.saves_for(pk)
                return self.say("SAVES", b64e(seal(bytes.fromhex(pk), keys.canonical({"v": 1, "saves": sv}))))
            box, half = door.join(req, chal, ip)
            self.say("OK", b64e(box))
            if half is None:
                return
            s = self.line()
            if not s or len(s) != 2 or s[0] != "SIGN":
                return
            door.keep_signed(half, s[1])
            self.say("KEPT")
        except records.Bad as e:
            self.say("NO", str(e).replace("\n", " ")[:200])
        except consolemod.ConsoleError as e:
            log.warning("console: %s", e)
            self.say("NO", "The server couldn't make your account just now. Try again soon.")
        except (OSError, ValueError) as e:
            log.debug("connection: %s", type(e).__name__)


class Server(socketserver.ThreadingTCPServer):
    daemon_threads = True
    allow_reuse_address = True

    def __init__(self, door: Door, addr):
        self.door = door
        self.slots = threading.BoundedSemaphore(32)
        super().__init__(addr, _Handler)

    def process_request(self, request, client_address):
        if not self.slots.acquire(blocking=False):
            request.close()
            return
        super().process_request(request, client_address)

    def process_request_thread(self, request, client_address):
        try:
            super().process_request_thread(request, client_address)
        finally:
            self.slots.release()


def serve(door: Door, stop: threading.Event | None = None):
    h, _, p = str(door.cfg.get("listen", "0.0.0.0:8087")).rpartition(":")
    srv = Server(door, (h or "0.0.0.0", int(p)))
    threading.Thread(target=srv.serve_forever, daemon=True).start()
    log.info("door for realm %s listening on port %s", door.rid, p)
    stop = stop or threading.Event()
    try:
        while not stop.is_set():
            try:
                door.tick()
            except Exception as e:
                log.warning("heartbeat: %s", type(e).__name__)
            stop.wait(BEAT_EVERY)
    finally:
        srv.shutdown()
        srv.server_close()
