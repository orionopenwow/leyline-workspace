"""Sealed boxes, byte for byte the launcher's (launcher/src-tauri/src/identity.rs `seal` / `open`).

A box sealed to an Ed25519 public key: `ephemeral X25519 public (32) || ChaCha20-Poly1305(plain) || tag (16)`.
The recipient's X25519 public key is the Ed25519 key converted (u = (1 + y) / (1 - y) mod p); its X25519 secret is
sha512(seed)[:32] (clamped). Key = HKDF-SHA256(salt = ephemeral || recipient X25519 public, ikm = shared secret,
info "leyline-friends-seal-v1"), 32 bytes. Nonce 12 zero bytes (every key is fresh), aad = the recipient's X25519
public key. Nothing in a box says who sealed it: the sender signs inside.

Needs the `cryptography` package (the host tools image has it).
"""
import hashlib
import os

from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric.x25519 import X25519PrivateKey, X25519PublicKey
from cryptography.hazmat.primitives.ciphers.aead import ChaCha20Poly1305
from cryptography.hazmat.primitives.kdf.hkdf import HKDF

SEAL_INFO = b"leyline-friends-seal-v1"
_P = 2 ** 255 - 19


def ed_to_x_public(ed: bytes) -> bytes:
    if len(ed) != 32:
        raise ValueError("an Ed25519 public key is 32 bytes")
    y = int.from_bytes(ed, "little") & ((1 << 255) - 1)
    den = (1 - y) % _P
    if den == 0:
        raise ValueError("That key can't be written to.")
    u = (1 + y) * pow(den, _P - 2, _P) % _P
    return u.to_bytes(32, "little")


def x_secret(seed: bytes) -> bytes:
    return hashlib.sha512(seed).digest()[:32]


def _raw(pub: X25519PublicKey) -> bytes:
    return pub.public_bytes(serialization.Encoding.Raw, serialization.PublicFormat.Raw)


def _key(shared: bytes, eph: bytes, tx: bytes) -> ChaCha20Poly1305:
    k = HKDF(algorithm=hashes.SHA256(), length=32, salt=eph + tx, info=SEAL_INFO).derive(shared)
    return ChaCha20Poly1305(k)


def seal(to_ed_public: bytes, plain: bytes, eph_secret: bytes | None = None) -> bytes:
    """Seal `plain` to the holder of an Ed25519 public key. `eph_secret` only for fixed test vectors."""
    tx = ed_to_x_public(to_ed_public)
    e = X25519PrivateKey.from_private_bytes(eph_secret or os.urandom(32))
    eph = _raw(e.public_key())
    shared = e.exchange(X25519PublicKey.from_public_bytes(tx))
    if shared == bytes(32):
        raise ValueError("That key can't be written to.")
    return eph + _key(shared, eph, tx).encrypt(bytes(12), plain, tx)


def open_box(seed: bytes, ed_public: bytes, sealed: bytes) -> bytes:
    """Open a box sealed to the Ed25519 key whose 32-byte seed is `seed`."""
    if len(sealed) < 48:
        raise ValueError("too short")
    mine = ed_to_x_public(ed_public)
    eph = sealed[:32]
    shared = X25519PrivateKey.from_private_bytes(x_secret(seed)).exchange(X25519PublicKey.from_public_bytes(eph))
    if shared == bytes(32):
        raise ValueError("bad box")
    return _key(shared, eph, mine).decrypt(bytes(12), sealed[32:], mine)
