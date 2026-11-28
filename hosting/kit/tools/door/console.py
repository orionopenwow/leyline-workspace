"""The core's own console: how a door makes and keeps game accounts without touching the core's code or tables.

Three ways in, all the server owner's choice in door.json `console`:

  soap   {"kind": "soap", "url": "http://127.0.0.1:7878/", "user": "DOOR", "password_file": "soap.pass"}
         AzerothCore, TrinityCore and CMaNGOS all serve SOAP (worldserver.conf / mangosd.conf `SOAP.Enabled = 1`).
         The urn is the core's: urn:AC, urn:TC, urn:MaNGOS. The SOAP user needs GM level 3 (an admin account).
  ra     {"kind": "ra", "host": "127.0.0.1", "port": 3443, "user": "DOOR", "password_file": "ra.pass"}
         The remote console (`Ra.Enable = 1`): Username/Password prompts, then one command per line.
  memory {"kind": "memory"}: accounts in memory only, for tests and a dry run.

The commands are the same on the three cores: `account create <name> <pass>`, `account set password <name> <pass>
<pass>` and, when the realm wants an expansion flag, `account set addon <name> <n>`. Passwords are never logged.
"""
import base64
import re
import socket
import urllib.error
import urllib.request
from xml.sax.saxutils import escape

URNS = {"azerothcore": "urn:AC", "trinitycore": "urn:TC", "cmangos": "urn:MaNGOS"}
NAME = re.compile(r"^[A-Z0-9]{3,16}$")
PASS = re.compile(r"^[A-Z0-9]{8,16}$")
EXISTS = re.compile(r"already exist", re.I)
CREATED = re.compile(r"account created", re.I)
CHANGED = re.compile(r"password (was|has been) changed", re.I)
PROMPT = re.compile(rb"[A-Za-z]+>\s*$")


class ConsoleError(RuntimeError):
    pass


def _clean(user, pw):
    if not NAME.match(user or "") or not PASS.match(pw or ""):
        raise ConsoleError("That login doesn't look right.")


class Console:
    """Base: `run(command) -> reply text`; the account calls on top."""

    expansion = None

    def run(self, cmd: str) -> str:  # pragma: no cover - each kind has its own
        raise NotImplementedError

    def make_or_reset(self, user: str, pw: str) -> str:
        """'created' or 'reset': the account exists afterwards with this password."""
        _clean(user, pw)
        out = self.run(f"account create {user} {pw}")
        if EXISTS.search(out):
            r = self.run(f"account set password {user} {pw} {pw}")
            if not CHANGED.search(r):
                raise ConsoleError("The server didn't take the new password.")
            how = "reset"
        elif CREATED.search(out):
            how = "created"
        else:
            raise ConsoleError("The server didn't make the account.")
        if self.expansion is not None:
            self.run(f"account set addon {user} {int(self.expansion)}")
        return how


class Soap(Console):
    def __init__(self, url, user, password, core="azerothcore", timeout=10, expansion=None):
        self.url, self.user, self.password = url, user, password
        self.urn = URNS.get(core, "urn:AC")
        self.timeout, self.expansion = timeout, expansion

    def run(self, cmd):
        body = ('<?xml version="1.0" encoding="utf-8"?>'
                '<SOAP-ENV:Envelope xmlns:SOAP-ENV="http://schemas.xmlsoap.org/soap/envelope/" '
                f'xmlns:ns1="{self.urn}"><SOAP-ENV:Body><ns1:executeCommand><command>{escape(cmd)}</command>'
                '</ns1:executeCommand></SOAP-ENV:Body></SOAP-ENV:Envelope>').encode()
        auth = base64.b64encode(f"{self.user}:{self.password}".encode()).decode()
        req = urllib.request.Request(self.url, data=body, method="POST",
                                     headers={"Content-Type": "text/xml; charset=utf-8", "Authorization": "Basic " + auth})
        try:
            with urllib.request.urlopen(req, timeout=self.timeout) as r:
                text = r.read(65536).decode("utf-8", "replace")
        except urllib.error.HTTPError as e:
            text = e.read(65536).decode("utf-8", "replace")
            if e.code == 401:
                raise ConsoleError("The server's SOAP console refused the door's login.") from None
        except OSError as e:
            raise ConsoleError(f"The server's SOAP console didn't answer ({type(e).__name__}).") from None
        m = re.search(r"<result>(.*?)</result>", text, re.S) or re.search(r"<faultstring>(.*?)</faultstring>", text, re.S)
        if not m:
            raise ConsoleError("The server's SOAP console gave an answer the door can't read.")
        from xml.sax.saxutils import unescape
        return unescape(m.group(1))


class Ra(Console):
    def __init__(self, host, port, user, password, timeout=10, expansion=None):
        self.host, self.port, self.user, self.password = host, int(port), user, password
        self.timeout, self.expansion = timeout, expansion

    @staticmethod
    def _until(s, pat, limit=65536):
        buf = b""
        while not pat(buf):
            b = s.recv(4096)
            if not b:
                raise ConsoleError("The server's remote console closed the connection.")
            buf += b
            if len(buf) > limit:
                raise ConsoleError("The server's remote console said too much.")
        return buf

    def run(self, cmd):
        try:
            with socket.create_connection((self.host, self.port), timeout=self.timeout) as s:
                self._until(s, lambda b: b"username" in b.lower())
                s.sendall(self.user.encode() + b"\r\n")
                self._until(s, lambda b: b"password" in b.lower())
                s.sendall(self.password.encode() + b"\r\n")
                hello = self._until(s, lambda b: PROMPT.search(b) or b"denied" in b.lower() or b"wrong" in b.lower())
                if not PROMPT.search(hello):
                    raise ConsoleError("The server's remote console refused the door's login.")
                s.sendall(cmd.encode() + b"\r\n")
                out = self._until(s, lambda b: PROMPT.search(b))
                return PROMPT.sub(b"", out).decode("utf-8", "replace").strip()
        except OSError as e:
            raise ConsoleError(f"The server's remote console didn't answer ({type(e).__name__}).") from None


class Memory(Console):
    """Accounts in memory: tests and dry runs."""

    def __init__(self, expansion=None):
        self.accounts, self.log, self.expansion = {}, [], expansion

    def run(self, cmd):
        self.log.append(cmd.split(" ")[:3])   # never the password
        p = cmd.split(" ")
        if p[:2] == ["account", "create"]:
            if p[2] in self.accounts:
                return "Account with this name already exist!"
            self.accounts[p[2]] = p[3]
            return f"Account created: {p[2]}"
        if p[:3] == ["account", "set", "password"]:
            if p[3] not in self.accounts:
                return "Account not exist"
            self.accounts[p[3]] = p[4]
            return "The password was changed"
        if p[:3] == ["account", "set", "addon"]:
            return "ok"
        return "There is no such command"


def read_secret(cfg: dict, base: str) -> str:
    import os
    if cfg.get("password_file"):
        path = cfg["password_file"]
        path = path if os.path.isabs(path) else os.path.join(base, path)
        with open(path, encoding="utf-8") as f:
            return f.read().strip()
    return os.environ.get("LEYLINE_DOOR_CONSOLE_PASSWORD", "")


def from_config(cfg: dict, core: str, base: str, expansion=None) -> Console:
    kind = (cfg or {}).get("kind", "soap")
    if kind == "memory":
        return Memory(expansion)
    if kind == "soap":
        return Soap(cfg.get("url", "http://127.0.0.1:7878/"), cfg.get("user", ""), read_secret(cfg, base), core,
                    expansion=expansion)
    if kind == "ra":
        return Ra(cfg.get("host", "127.0.0.1"), cfg.get("port", 3443), cfg.get("user", ""), read_secret(cfg, base),
                  expansion=expansion)
    raise ConsoleError(f"console kind {kind!r}: use soap, ra or memory")
