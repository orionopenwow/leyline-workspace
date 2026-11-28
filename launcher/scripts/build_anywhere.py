"""Build and sign the Leyline launcher on any PC (Windows, macOS, Linux), without GitHub (docs/BUILD-ANYWHERE.md).

    python3 launcher/scripts/build_anywhere.py --key PATH/TO/spare.key --out leyline-release [--version 0.4.2]
    python3 launcher/scripts/build_anywhere.py --check --key PATH/TO/spare.key     (only the checks, no build)

What it does, in order:
  1. checks this PC has what the build needs (node + npm, cargo) and that the key's public half (the `.pub` file
     `tauri signer generate` writes beside it, or --pubkey) is one the installed launchers trust: tauri.conf.json's
     updater key or one of launcher/branding.json `updates.backup_pubkeys`. A key they don't trust is refused here,
     because every launcher would refuse the update anyway;
  2. stamps the version (release_version.py stamp) when --version is given;
  3. builds with the updater files on (`tauri build --config updater.conf.json -- --locked`, the same as CI), the key
     handed to the build in the environment only (never on the command line, never printed; the password is asked
     for unless TAURI_SIGNING_PRIVATE_KEY_PASSWORD is set);
  4. copies this platform's files into OUT/launcher-v<version>/ and writes OUT/latest.json (merged with what is
     already there, so building on a Windows PC, a Mac and a Linux PC into the same folder gives one manifest for all
     three) and OUT/SHA256SUMS.txt.

OUT is laid out like every Leyline mirror (update.rs `sources`, tools/release-mirror): put the whole folder at any
plain https address listed in launcher/branding.json `updates.mirrors`, or one the signed release log names, and every
launcher finds it. docs/BUILD-ANYWHERE.md says where. Standard library only. Exit codes: 0 ok, 1 refused, 2 usage.
"""
from __future__ import annotations

import argparse
import base64
import getpass
import hashlib
import json
import os
import platform
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
LAUNCHER = ROOT / "launcher"
CONF = LAUNCHER / "src-tauri" / "tauri.conf.json"
BRANDING = LAUNCHER / "branding.json"
TAG_PREFIX = "launcher-v"
MANIFEST = "latest.json"


class Refused(Exception):
    pass


# ------------------------------------------------------------------------------------------------ the checks
def trusted_pubkeys(conf: dict, branding: dict) -> list[str]:
    """The updater public keys the installed launchers accept (update.rs updater_keys_from): the built-in one, then
    the spares, each once."""
    out = []
    for k in [((conf.get("plugins") or {}).get("updater") or {}).get("pubkey", "")] + list((branding.get("updates") or {}).get("backup_pubkeys") or []):
        k = (k or "").strip()
        if k and k not in out:
            out.append(k)
    return out


def pubkey_text(path: Path) -> str:
    """The base64 public key as tauri.conf.json holds it, from a `.pub` file (base64 already, or the two-line
    minisign text)."""
    raw = path.read_text(encoding="utf-8").strip()
    if raw.startswith("untrusted comment:"):
        return base64.b64encode((raw + "\n").encode()).decode()
    return raw


def same_key(a: str, b: str) -> bool:
    """Two base64 minisign public keys are the same key (the comment line may differ)."""
    def body(k):
        try:
            lines = base64.b64decode(k).decode("utf-8", "replace").strip().splitlines()
        except (ValueError, UnicodeDecodeError):
            return None
        return lines[-1].strip() if lines else None
    x, y = body(a), body(b)
    return x is not None and x == y


def check_key(pub: str, trusted: list[str]) -> int:
    """The index of `pub` among the trusted keys (0 = the built-in key), or Refused."""
    for i, t in enumerate(trusted):
        if same_key(pub, t):
            return i
    raise Refused("this key's public half is not one the launchers trust: add it to launcher/branding.json "
                  "updates.backup_pubkeys and ship that first (docs/KEYS.md), or use a key that is listed")


def tools_missing(which=shutil.which) -> list[str]:
    need = {"node": "Node.js 20 or newer (https://nodejs.org)", "npm": "npm (comes with Node.js)",
            "cargo": "Rust (https://rustup.rs)"}
    return [f"{k}: {v}" for k, v in need.items() if not which(k)]


# ------------------------------------------------------------------------------------------------ the files
def platform_of(name: str) -> list[str]:
    """The platform keys (update.rs PLATFORM_KEYS) an updater file serves; [] for anything else."""
    n = name.lower()
    if n.endswith("-setup.exe"):
        return ["windows-x86_64"]
    if n.endswith(".appimage"):
        return ["linux-x86_64"]
    if n.endswith(".app.tar.gz"):
        return ["darwin-x86_64", "darwin-aarch64"] if "universal" in n else (["darwin-aarch64"] if "aarch64" in n else ["darwin-x86_64"])
    return []


def find_artifacts(bundle_dir: Path) -> list[tuple[Path, Path]]:
    """(file, its .sig) for every updater file the build made."""
    out = []
    for p in sorted(bundle_dir.rglob("*")):
        if p.is_file() and platform_of(p.name):
            sig = p.with_name(p.name + ".sig")
            if sig.is_file():
                out.append((p, sig))
    return out


def merge_manifest(old: dict | None, version: str, files: list[tuple[str, str]], base_url: str, notes: str, date: str) -> dict:
    """latest.json for `version`: each (file name, signature text) at `<base_url><tag>/<name>`, on top of `old` when
    it is for the same version (other platforms built on other PCs are kept); a different version starts over."""
    m = old if (old and old.get("version") == version) else {"version": version, "notes": notes, "pub_date": date, "platforms": {}}
    m.setdefault("platforms", {})
    tag = f"{TAG_PREFIX}{version}"
    for name, sig in files:
        for key in platform_of(name):
            m["platforms"][key] = {"signature": sig.strip(), "url": f"{base_url}{tag}/{name}"}
    return m


def sha256sums(folder: Path) -> str:
    lines = []
    for p in sorted(folder.rglob("*")):
        if p.is_file() and p.name != "SHA256SUMS.txt":
            lines.append(f"{hashlib.sha256(p.read_bytes()).hexdigest()}  {p.relative_to(folder).as_posix()}")
    return "\n".join(lines) + "\n"


def place(out: Path, version: str, artifacts: list[tuple[Path, Path]], base_url: str, date: str) -> dict:
    """Copy the files into OUT/launcher-v<version>/ and write latest.json and SHA256SUMS.txt. Returns the manifest."""
    d = out / f"{TAG_PREFIX}{version}"
    d.mkdir(parents=True, exist_ok=True)
    pairs = []
    for f, sig in artifacts:
        shutil.copyfile(f, d / f.name)
        shutil.copyfile(sig, d / sig.name)
        pairs.append((f.name, sig.read_text(encoding="utf-8")))
    mp = out / MANIFEST
    old = json.loads(mp.read_text(encoding="utf-8")) if mp.is_file() else None
    m = merge_manifest(old, version, pairs, base_url, f"Leyline {version}", date)
    text = json.dumps(m, indent=2) + "\n"
    mp.write_text(text, encoding="utf-8")
    (d / MANIFEST).write_text(text, encoding="utf-8")   # the release log's layout: <mirror>launcher-v<v>/latest.json
    (out / "SHA256SUMS.txt").write_text(sha256sums(out), encoding="utf-8")
    return m


# ------------------------------------------------------------------------------------------------ the build
def build(key_path: Path, password: str | None, run=subprocess.run) -> Path:
    env = dict(os.environ)
    env["TAURI_SIGNING_PRIVATE_KEY"] = key_path.read_text(encoding="utf-8").strip()
    if password is not None:
        env["TAURI_SIGNING_PRIVATE_KEY_PASSWORD"] = password
    (LAUNCHER / "updater.conf.json").write_text('{"bundle":{"createUpdaterArtifacts":true}}\n', encoding="utf-8")
    npx = "npx.cmd" if os.name == "nt" else "npx"
    npm = "npm.cmd" if os.name == "nt" else "npm"
    args = ["--bundles", "app"] if platform.system() == "Darwin" else []
    if run([npm, "ci", "--no-audit", "--no-fund"], cwd=LAUNCHER).returncode != 0:
        raise Refused("npm ci failed (see above)")
    r = run([npx, "tauri", "build", *args, "--config", "updater.conf.json", "--", "--locked"], cwd=LAUNCHER, env=env)
    if r.returncode != 0:
        raise Refused("the build failed (see above)")
    target = Path(os.environ.get("CARGO_TARGET_DIR") or (LAUNCHER / "src-tauri" / "target"))
    return target / "release" / "bundle"


def main(argv=None) -> int:
    ap = argparse.ArgumentParser(description="Build and sign the Leyline launcher on this PC (docs/BUILD-ANYWHERE.md).")
    ap.add_argument("--key", required=True, help="the updater signing key file (a spare: docs/KEYS.md)")
    ap.add_argument("--pubkey", help="its public half (default: the key path + .pub)")
    ap.add_argument("--out", default="leyline-release", help="the mirror folder to fill (default: leyline-release)")
    ap.add_argument("--version", help="stamp this version first (X.Y.Z)")
    ap.add_argument("--base-url", default="", help="the https folder OUT will be served from (ends with /); default: "
                    "the first of branding.json updates.mirrors")
    ap.add_argument("--check", action="store_true", help="only the checks, no build")
    o = ap.parse_args(argv)
    try:
        conf = json.loads(CONF.read_text(encoding="utf-8"))
        branding = json.loads(BRANDING.read_text(encoding="utf-8"))
        key = Path(o.key)
        pub = Path(o.pubkey) if o.pubkey else key.with_name(key.name + ".pub")
        if not key.is_file():
            raise Refused(f"no key file at {key}")
        if not pub.is_file():
            raise Refused(f"no public key file at {pub} (pass --pubkey)")
        which = check_key(pubkey_text(pub), trusted_pubkeys(conf, branding))
        print("Key: " + ("the main updater key." if which == 0 else f"spare key {which} (branding.json updates.backup_pubkeys)."))
        missing = tools_missing()
        if missing:
            raise Refused("this PC still needs: " + "; ".join(missing))
        base = o.base_url or next(iter((branding.get("updates") or {}).get("mirrors") or []), "")
        if not (base.startswith("https://") and base.endswith("/")):
            raise Refused("--base-url must be an https folder ending in /")
        if o.check:
            print("Ready to build.")
            return 0
        if o.version:
            if subprocess.run([sys.executable, str(LAUNCHER / "scripts" / "release_version.py"), "stamp", o.version]).returncode != 0:
                raise Refused("could not stamp the version")
        version = json.loads(CONF.read_text(encoding="utf-8"))["version"]
        password = os.environ.get("TAURI_SIGNING_PRIVATE_KEY_PASSWORD")
        if password is None:
            password = getpass.getpass("The key's password (empty if none): ")
        arts = find_artifacts(build(key, password))
        if not arts:
            raise Refused("the build made no signed updater files")
        import datetime
        date = datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
        m = place(Path(o.out), version, arts, base, date)
    except (Refused, OSError, ValueError, KeyError) as e:
        print(f"build_anywhere: {e}", file=sys.stderr)
        return 1
    print(f"Done: {o.out}/ holds Leyline {version} for {', '.join(sorted(m['platforms']))}.")
    print("Next: put the whole folder at " + base + " (docs/BUILD-ANYWHERE.md, 'Where the files go').")
    return 0


if __name__ == "__main__":
    sys.exit(main())
