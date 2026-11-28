"""python3 -m door <command> --state <folder>    (run from hosting/kit/tools; docs/leyline/bring-your-server.md)

  init     make the realm key and a door.json to fill in (prints the realm id, never the key)
  check    read door.json, ask the core's console and database once, say what works
  beat     sign one heartbeat and write out/snapshot.json (prints its path)
  run      the door: answer launchers, heartbeat every minute
  vectors  make | check: launcher/src-tauri/src/p2p/door-v1-vectors.json (fixed keys: same bytes every time)
"""
import argparse
import json
import logging
import os
import sys

from wunet import keys

from . import door as doormod


def main(argv=None):
    ap = argparse.ArgumentParser(prog="python3 -m door")
    ap.add_argument("command", choices=["init", "check", "beat", "run", "vectors"])
    ap.add_argument("what", nargs="?", default="check")
    ap.add_argument("--state", default="door-state")
    ap.add_argument("--name")
    ap.add_argument("--core", choices=["azerothcore", "trinitycore", "cmangos"])
    ap.add_argument("--host", help="the public name players reach the server at")
    ap.add_argument("--dry-run", action="store_true", help="accounts in memory only (nothing reaches the core)")
    ap.add_argument("-v", "--verbose", action="store_true")
    a = ap.parse_args(argv)
    logging.basicConfig(level=logging.DEBUG if a.verbose else logging.INFO, format="%(asctime)s door %(message)s")

    if a.command == "vectors":
        from . import vectors
        if a.what == "make":
            vectors.write()
            print(vectors.PATH)
            return 0
        bad = vectors.check()
        print("door vectors: " + ("all pass" if not bad else "FAIL " + ", ".join(bad)))
        return 1 if bad else 0

    path = os.path.join(a.state, "door.json")
    if a.command == "init":
        os.makedirs(a.state, exist_ok=True)
        cfg = doormod.read_json(path) or dict(doormod.TEMPLATE)
        if a.name:
            cfg["name"] = a.name
        if a.core:
            cfg["core"] = a.core
            cfg["console"]["url"] = "http://127.0.0.1:7878/"
        if a.host:
            cfg["public_host"] = a.host
        doormod.write_json(path, cfg)
        sec = keys.load_or_create(cfg.get("realm_key") or os.path.join(a.state, "realm.key"))
        print(f"realm id {keys.realm_id(keys.public_key(sec))}")
        print(f"now fill in {path} (name, public_host, console, db), then: python3 -m door check --state {a.state}")
        return 0

    console = None
    if a.dry_run:
        from .console import Memory
        console = Memory()
    d = doormod.Door(a.state, console=console)
    if a.command == "beat":
        d.beat()
        print(os.path.join(a.state, "out", "snapshot.json"))
        return 0
    if a.command == "check":
        ok = True
        print(f"realm id {d.rid}")
        print(f"game login port reachable: {'yes' if d.online() else 'NO'}")
        try:
            out = d.console.run("server info")
            print("console: answers" + ("" if out else " (empty reply)"))
        except Exception as e:
            ok = False
            print(f"console: NO ({e})")
        if d.db is not None:
            try:
                from .db import counts
                print("database: players {players}, bots {bots}".format(**counts(d.db)))
            except Exception as e:
                ok = False
                print(f"database: NO ({type(e).__name__})")
        else:
            print("database: none set (no player counts, no character saves)")
        rec = d.beat()
        print(f"heartbeat: {json.dumps(rec['beat']['record']['door'])}")
        return 0 if ok else 1
    doormod.serve(d)
    return 0


if __name__ == "__main__":
    sys.exit(main())
