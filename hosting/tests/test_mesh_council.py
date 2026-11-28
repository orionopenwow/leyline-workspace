"""Council blocks in Python (wunet/mesh.py) follow the launcher's rules (launcher/src-tauri/src/p2p/mesh.rs
check_council_block): two of the three pinned council keys, distinct, a reason, an expiry of at most 90 days, no
staff field, at most 8 signatures listed. The shared vector launcher/src-tauri/src/p2p/council-block-vector.json is
checked by both sides (mesh.rs `the_council_vector_is_read_the_same_way_here`).

    python3 hosting/tests/test_mesh_council.py            check
    python3 hosting/tests/test_mesh_council.py --write    write the vector again (it is deterministic)
"""
import hashlib
import json
import os
import sys
import unittest

from helpers import Rig  # noqa: F401 (sets sys.path)
from wunet import keys, mesh

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
VECTOR = os.path.join(ROOT, "launcher", "src-tauri", "src", "p2p", "council-block-vector.json")
NOW = 1_764_300_000


def seed(name: str) -> bytes:
    """Test keys from a name (never real keys)."""
    return hashlib.sha256(("leyline council test key: " + name).encode()).digest()


def make_vector() -> dict:
    c1, c2, c3, out = seed("c1"), seed("c2"), seed("c3"), seed("outsider")
    council = [keys.public_key(s).hex() for s in (c1, c2, c3)]
    target = "r-" + keys.realm_id(keys.public_key(seed("realm")))
    rec = mesh.council_block_record

    def tampered():
        r = rec([c1, c2], target, "spam", NOW, NOW + 3600)
        r["block"]["reason"] = "something else"
        return r

    def with_staff():
        b = {"v": 1, "council": 1, "target": target, "reason": "spam", "ts": NOW, "expires": NOW + 3600, "staff": council[0]}
        return {"kind": "block", "block": b, "sigs": [{"key": keys.public_key(s).hex(), "sig": keys.sign_doc(s, b, mesh.CTX_COUNCIL)} for s in (c1, c2)]}

    def council_true():
        b = {"v": 1, "council": True, "target": target, "reason": "spam", "ts": NOW, "expires": NOW + 3600}
        return {"kind": "block", "block": b, "sigs": [{"key": keys.public_key(s).hex(), "sig": keys.sign_doc(s, b, mesh.CTX_COUNCIL)} for s in (c1, c2)]}

    def nine_sigs():
        r = rec([c1, c2, c3], target, "spam", NOW, NOW + 3600)
        r["sigs"] = (r["sigs"] * 3)[:9]
        return r

    def staff_ctx():
        # signed with the staff block's context, not the council's: refused
        b = {"v": 1, "council": 1, "target": target, "reason": "spam", "ts": NOW, "expires": NOW + 3600}
        return {"kind": "block", "block": b, "sigs": [{"key": keys.public_key(s).hex(), "sig": keys.sign_doc(s, b, mesh.CTX_BLOCK)} for s in (c1, c2)]}

    cases = [
        ("two of the three", rec([c1, c3], target, "spam", NOW, NOW + 3600), True),
        ("all three", rec([c1, c2, c3], target, "cheating relay", NOW - 60, NOW + 86400), True),
        ("one signature", rec([c1], target, "spam", NOW, NOW + 3600), False),
        ("the same key twice is one", rec([c1, c1], target, "spam", NOW, NOW + 3600), False),
        ("one member and an outsider", rec([c1, out], target, "spam", NOW, NOW + 3600), False),
        ("no reason", rec([c1, c2], target, "   ", NOW, NOW + 3600), False),
        ("a reason over 200 characters", rec([c1, c2], target, "x" * 201, NOW, NOW + 3600), False),
        ("expired", rec([c1, c2], target, "spam", NOW - 7200, NOW - 10), False),
        ("longer than 90 days", rec([c1, c2], target, "spam", NOW, NOW + mesh.BLOCK_MAX_TTL + 10), False),
        ("from the future", rec([c1, c2], target, "spam", NOW + mesh.SKEW + 60, NOW + 7200), False),
        ("a bad target", rec([c1, c2], "r-nope", "spam", NOW, NOW + 3600), False),
        ("changed after signing", tampered(), False),
        ("a staff field too", with_staff(), False),
        ("council is not 1", council_true(), False),
        ("nine signatures listed", nine_sigs(), False),
        ("signed in the staff context", staff_ctx(), False),
    ]
    return {"_about": "Council block records (2 of 3) and whether each is valid at `now` with these three council keys. "
                      "Test keys only. Written by hosting/tests/test_mesh_council.py --write; read by it and by "
                      "launcher/src-tauri/src/p2p/mesh.rs.",
            "now": NOW, "council": council, "target": target,
            "cases": [{"name": n, "record": r, "valid": v, "id": ("b-" + target) if v else None,
                       "rank": mesh.sig_rank(r)} for n, r, v in cases]}


class Council(unittest.TestCase):
    def setUp(self):
        with open(VECTOR, encoding="utf-8") as f:
            self.v = json.load(f)

    def test_the_vector_is_what_the_rules_make(self):
        self.assertEqual(self.v, json.loads(json.dumps(make_vector())), "run with --write after changing the cases")

    def test_each_case_as_the_launcher_reads_it(self):
        for c in self.v["cases"]:
            rec = json.loads(json.dumps(c["record"]))
            try:
                rid, ver = mesh.check(rec, self.v["now"], staff_keys=(), council=self.v["council"])
                got = (True, rid)
            except mesh.Bad as e:
                got = (False, None)
                why = str(e)
            self.assertEqual(got, (c["valid"], c["id"]), c["name"] + ("" if got[0] else f" ({why})"))

    def test_no_council_pinned_means_no_council_block(self):
        ok = self.v["cases"][0]
        with self.assertRaises(mesh.Bad):
            mesh.check(json.loads(json.dumps(ok["record"])), self.v["now"], staff_keys=(), council=())
        # this repo pins none yet (branding.json council_keys is empty: TODO(owner)), so by default none is valid
        if not mesh.council_keys():
            with self.assertRaises(mesh.Bad):
                mesh.check(json.loads(json.dumps(ok["record"])), self.v["now"])

    def test_a_council_block_drops_the_target_and_refuses_it_after(self):
        good = self.v["cases"][0]["record"]
        st = mesh.Store(staff_keys=(), council=self.v["council"])
        self.assertEqual(st.offer(good, self.v["now"]), (True, "ok"))
        self.assertTrue(st.blocked(self.v["target"]))
        self.assertEqual(st.offer(good, self.v["now"]), (False, "same"), "the same council block twice")
        forged = self.v["cases"][3]["record"]
        self.assertEqual(st.offer(forged, self.v["now"])[0], False)
        # half the council blocks forged: only the real one counts
        st2 = mesh.Store(staff_keys=(), council=self.v["council"])
        verdicts = [st2.offer(c["record"], self.v["now"])[0] for c in self.v["cases"] if not c["valid"]]
        self.assertEqual(verdicts, [False] * len(verdicts))
        self.assertEqual(st2.stats["accepted"], 0)

    def test_the_tie_break_uses_the_signatures(self):
        a = self.v["cases"][0]["record"]
        self.assertNotEqual(mesh.sig_rank(a), mesh.sig_rank({"sig": ""}), "a council block ranks by its sigs")
        for c in self.v["cases"]:
            self.assertEqual(mesh.sig_rank(c["record"]), c["rank"], c["name"])


if __name__ == "__main__":
    if "--write" in sys.argv:
        with open(VECTOR, "w", encoding="utf-8") as f:
            f.write(json.dumps(make_vector(), indent=1, sort_keys=True) + "\n")
        print("wrote", VECTOR)
    else:
        unittest.main()
