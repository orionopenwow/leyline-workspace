"""The realm's pointer on the public Mainline DHT, the same packet the launcher writes and reads
(launcher/src-tauri/src/p2p/dht.rs): a pkarr signed packet (BEP 44 mutable item, no salt, seq = microseconds) whose
value is a DNS reply of TXT records named `_leyline.<z-base-32 key>`: `v=1`, `k=realm`, `t=<unix time>`,
`a=<host:port>` (the door, up to 8), `h=<sha256 of the full signed realm record>`, `f=peer|https://...` (up to 4).

Standard library only. `publish()` is a small BEP 44 client: it walks the DHT towards sha1(key) from the usual
routers, collects write tokens from the closest nodes that answer and puts the item on up to 8 of them. It answers
no one's queries. Republish every 30 minutes (DHT nodes forget items after about two hours).
"""
import hashlib
import os
import socket
import time

from wunet import keys

NAME = "_leyline"
Z32 = "ybndrfg8ejkmcpqxot1uwisza345h769"
MAX_PACKET = 1000
TTL = 300
ROUTERS = [("router.bittorrent.com", 6881), ("dht.transmissionbt.com", 6881), ("router.utorrent.com", 6881),
           ("dht.libtorrent.org", 25401)]
REPUBLISH = 30 * 60


def z32(data: bytes) -> str:
    out, buf, bits = [], 0, 0
    for b in data:
        buf = (buf << 8) | b
        bits += 8
        while bits >= 5:
            out.append(Z32[(buf >> (bits - 5)) & 31])
            bits -= 5
    if bits:
        out.append(Z32[(buf << (5 - bits)) & 31])
    return "".join(out)


def strings(ts: int, addrs, record_sha256=None, fetch=(), kind="realm"):
    v = ["v=1", f"k={kind}", f"t={int(ts)}"]
    v += [f"a={a}" for a in addrs]
    if record_sha256:
        v.append(f"h={record_sha256}")
    v += [f"f={f}" for f in fetch]
    return v


def encode(pub: bytes, texts) -> bytes:
    """The DNS reply (dht.rs `encode`): the first name written out, the others pointing at it."""
    p = bytearray([0, 0, 0x84, 0, 0, 0]) + len(texts).to_bytes(2, "big") + bytes(4)
    for i, s in enumerate(texts):
        b = s.encode()
        if len(b) > 255:
            raise ValueError("a hint is too long")
        if i == 0:
            for label in (NAME, z32(pub)):
                p.append(len(label))
                p += label.encode()
            p.append(0)
        else:
            p += bytes([0xC0, 12])
        p += (16).to_bytes(2, "big") + (1).to_bytes(2, "big") + TTL.to_bytes(4, "big") + (len(b) + 1).to_bytes(2, "big")
        p.append(len(b))
        p += b
    if len(p) > MAX_PACKET:
        raise ValueError(f"the packet is {len(p)} bytes (at most {MAX_PACKET})")
    return bytes(p)


def decode_texts(p: bytes, pub: bytes):
    """The TXT strings under `_leyline.<key>` (enough for tests; the launcher's reader is dht.rs `decode`)."""
    want = f"{NAME}.{z32(pub)}"

    def name(i):
        labels, end, jumps = [], None, 0
        while True:
            n = p[i]
            if n == 0:
                return ".".join(labels), (end if end is not None else i + 1)
            if n & 0xC0 == 0xC0:
                to = ((n & 0x3F) << 8) | p[i + 1]
                end = i + 2 if end is None else end
                jumps += 1
                if jumps > 8 or to >= i:
                    raise ValueError("loop")
                i = to
                continue
            labels.append(p[i + 1:i + 1 + n].decode().lower())
            i += 1 + n

    qd, an = int.from_bytes(p[4:6], "big"), int.from_bytes(p[6:8], "big")
    i = 12
    for _ in range(qd):
        i = name(i)[1] + 4
    out = []
    for _ in range(min(an, 64)):
        nm, j = name(i)
        ty, rdlen = int.from_bytes(p[j:j + 2], "big"), int.from_bytes(p[j + 8:j + 10], "big")
        rd = p[j + 10:j + 10 + rdlen]
        i = j + 10 + rdlen
        if ty != 16 or nm != want:
            continue
        k = 0
        while k < len(rd):
            n = rd[k]
            out.append(rd[k + 1:k + 1 + n].decode())
            k += 1 + n
    return out


def signable(seq: int, value: bytes) -> bytes:
    return f"3:seqi{seq}e1:v{len(value)}:".encode() + value


def item(secret: bytes, texts, seq: int | None = None) -> dict:
    pub = keys.public_key(secret)
    v = encode(pub, texts)
    seq = int(time.time() * 1_000_000) if seq is None else int(seq)
    return {"k": pub, "seq": seq, "v": v, "sig": keys.sign(secret, signable(seq, v))}


def verify(it: dict) -> bool:
    return keys.verify(it["k"], signable(it["seq"], it["v"]), it["sig"])


# ------------------------------------------------------------------------------------------------ bencode
def bencode(x) -> bytes:
    if isinstance(x, bool):
        raise TypeError("no booleans in bencode")
    if isinstance(x, int):
        return b"i%de" % x
    if isinstance(x, str):
        x = x.encode()
    if isinstance(x, (bytes, bytearray)):
        return b"%d:" % len(x) + bytes(x)
    if isinstance(x, list):
        return b"l" + b"".join(bencode(i) for i in x) + b"e"
    if isinstance(x, dict):
        items = sorted(((k.encode() if isinstance(k, str) else k), v) for k, v in x.items())
        return b"d" + b"".join(bencode(k) + bencode(v) for k, v in items) + b"e"
    raise TypeError(type(x))


def bdecode(b: bytes):
    def dec(i):
        c = b[i:i + 1]
        if c == b"i":
            j = b.index(b"e", i)
            return int(b[i + 1:j]), j + 1
        if c == b"l":
            out, i = [], i + 1
            while b[i:i + 1] != b"e":
                v, i = dec(i)
                out.append(v)
            return out, i + 1
        if c == b"d":
            out, i = {}, i + 1
            while b[i:i + 1] != b"e":
                k, i = dec(i)
                v, i = dec(i)
                out[k] = v
            return out, i + 1
        j = b.index(b":", i)
        n = int(b[i:j])
        return b[j + 1:j + 1 + n], j + 1 + n
    v, end = dec(0)
    if end != len(b):
        raise ValueError("trailing bytes")
    return v


# ------------------------------------------------------------------------------------------------ BEP 44 put
def _nodes(blob: bytes):
    out = []
    for i in range(0, len(blob) - len(blob) % 26, 26):
        nid, ip, port = blob[i:i + 20], socket.inet_ntoa(blob[i + 20:i + 24]), int.from_bytes(blob[i + 24:i + 26], "big")
        if port:
            out.append((nid, (ip, port)))
    return out


def publish(it: dict, routers=None, rounds: int = 6, wait: float = 1.5, want: int = 8) -> int:
    """Put a signed item on the DHT: the number of nodes that took it (0: none answered)."""
    target = hashlib.sha1(it["k"]).digest()
    me = os.urandom(20)
    s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    s.settimeout(0.2)
    try:
        dist = lambda nid: int.from_bytes(nid, "big") ^ int.from_bytes(target, "big")  # noqa: E731
        known, asked, tokens = {}, set(), {}
        queue = []
        for h, p in (routers or ROUTERS):
            try:
                queue.append(socket.gethostbyname(h) + ":" + str(p))
            except OSError:
                continue
        addrs = [(q.rsplit(":", 1)[0], int(q.rsplit(":", 1)[1])) for q in queue]
        tid = 0
        for _ in range(rounds):
            batch = [a for a in addrs if a not in asked][:8]
            if not batch:
                break
            for a in batch:
                asked.add(a)
                tid += 1
                q = {"t": tid.to_bytes(2, "big"), "y": "q", "q": "get", "a": {"id": me, "target": target}}
                try:
                    s.sendto(bencode(q), a)
                except OSError:
                    continue
            end = time.time() + wait
            while time.time() < end:
                try:
                    data, a = s.recvfrom(4096)
                    m = bdecode(data)
                except (OSError, ValueError, IndexError):
                    continue
                r = m.get(b"r") if isinstance(m, dict) else None
                if not isinstance(r, dict):
                    continue
                if isinstance(r.get(b"token"), bytes) and isinstance(r.get(b"id"), bytes):
                    tokens[a] = (r[b"id"], r[b"token"])
                for nid, na in _nodes(r.get(b"nodes", b"") if isinstance(r.get(b"nodes"), bytes) else b""):
                    known[na] = nid
            addrs = sorted((a for a in known if a not in asked), key=lambda a: dist(known[a]))
        best = sorted(tokens.items(), key=lambda kv: dist(kv[1][0]))[:want]
        took, puts = 0, set()
        for a, (_, token) in best:
            tid += 1
            puts.add(tid.to_bytes(2, "big"))
            q = {"t": tid.to_bytes(2, "big"), "y": "q", "q": "put",
                 "a": {"id": me, "token": token, "k": it["k"], "seq": it["seq"], "sig": it["sig"], "v": it["v"]}}
            try:
                s.sendto(bencode(q), a)
            except OSError:
                continue
        end = time.time() + wait
        while time.time() < end and took < len(best):
            try:
                data, _ = s.recvfrom(4096)
                m = bdecode(data)
            except (OSError, ValueError, IndexError):
                continue
            if isinstance(m, dict) and m.get(b"y") == b"r" and m.get(b"t") in puts:
                puts.discard(m[b"t"])
                took += 1
        return took
    finally:
        s.close()
