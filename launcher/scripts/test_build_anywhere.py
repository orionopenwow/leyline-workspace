"""build_anywhere.py: a build on any PC is refused unless its key is one the launchers trust, and the folder it fills
is laid out the way update.rs reads a mirror (latest.json on top, the files under launcher-v<version>/), merging the
platforms built on different PCs. No build runs here.

    python3 launcher/scripts/test_build_anywhere.py
"""
import base64
import json
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import build_anywhere as ba  # noqa: E402

ROOT = Path(__file__).resolve().parents[2]


def minisign_pub(body: str, comment: str = "minisign public key: 0102030405060708") -> str:
    return base64.b64encode(f"untrusted comment: {comment}\n{body}\n".encode()).decode()


MAIN = minisign_pub("RWQBAgMEBQYHCAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA")
SPARE = minisign_pub("RWQBAgMEBQYHCAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAB")
STRANGER = minisign_pub("RWQBAgMEBQYHCAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAC")


class BuildAnywhere(unittest.TestCase):
    def test_only_a_trusted_key_builds(self):
        conf = {"plugins": {"updater": {"pubkey": MAIN}}}
        branding = {"updates": {"backup_pubkeys": [SPARE, SPARE]}}
        trusted = ba.trusted_pubkeys(conf, branding)
        self.assertEqual(trusted, [MAIN, SPARE], "the built-in key, then each spare once")
        self.assertEqual(ba.check_key(MAIN, trusted), 0)
        self.assertEqual(ba.check_key(SPARE, trusted), 1)
        # the same key with another comment line is the same key
        self.assertEqual(ba.check_key(minisign_pub(base64.b64decode(SPARE).decode().splitlines()[1], "another comment"), trusted), 1)
        with self.assertRaises(ba.Refused):
            ba.check_key(STRANGER, trusted)
        with self.assertRaises(ba.Refused):
            ba.check_key("not base64 at all!", trusted)

    def test_the_shipped_files_say_which_keys_are_trusted(self):
        conf = json.loads((ROOT / "launcher/src-tauri/tauri.conf.json").read_text(encoding="utf-8"))
        branding = json.loads((ROOT / "launcher/branding.json").read_text(encoding="utf-8"))
        trusted = ba.trusted_pubkeys(conf, branding)
        self.assertEqual(trusted[0], conf["plugins"]["updater"]["pubkey"])
        self.assertEqual(len(trusted), 1 + len(set(branding["updates"]["backup_pubkeys"]) - {trusted[0]}))

    def test_a_pub_file_in_either_form(self):
        with tempfile.TemporaryDirectory() as d:
            p = Path(d) / "spare.key.pub"
            p.write_text(SPARE + "\n", encoding="utf-8")
            self.assertTrue(ba.same_key(ba.pubkey_text(p), SPARE))
            p.write_text(base64.b64decode(SPARE).decode(), encoding="utf-8")
            self.assertTrue(ba.same_key(ba.pubkey_text(p), SPARE))

    def test_platforms_of_the_updater_files(self):
        self.assertEqual(ba.platform_of("Leyline_0.4.2_x64-setup.exe"), ["windows-x86_64"])
        self.assertEqual(ba.platform_of("Leyline_0.4.2_amd64.AppImage"), ["linux-x86_64"])
        self.assertEqual(ba.platform_of("Leyline_universal.app.tar.gz"), ["darwin-x86_64", "darwin-aarch64"])
        self.assertEqual(ba.platform_of("Leyline_aarch64.app.tar.gz"), ["darwin-aarch64"])
        for other in ("Leyline_0.4.2_x64_en-US.msi", "Leyline.dmg", "x.sig", "latest.json"):
            self.assertEqual(ba.platform_of(other), [], other)

    def test_three_pcs_fill_one_mirror_folder_as_update_rs_reads_it(self):
        base = "https://m.example.org/leyline/"
        with tempfile.TemporaryDirectory() as d:
            out, bundles = Path(d) / "out", Path(d) / "bundle"
            for sub, name in (("nsis", "Leyline_0.4.2_x64-setup.exe"), ("appimage", "Leyline_0.4.2_amd64.AppImage"),
                              ("macos", "Leyline_universal.app.tar.gz")):
                (bundles / sub).mkdir(parents=True)
                (bundles / sub / name).write_bytes(b"build " + name.encode())
                (bundles / sub / (name + ".sig")).write_text("c2lnbmF0dXJl" * 20, encoding="utf-8")
            (bundles / "nsis" / "unsigned-setup.exe").write_bytes(b"no sig: never listed")
            arts = ba.find_artifacts(bundles)
            self.assertEqual(len(arts), 3)
            # "three PCs": one platform at a time into the same folder
            for a in arts:
                m = ba.place(out, "0.4.2", [a], base, "2026-11-28T00:00:00Z")
            self.assertEqual(sorted(m["platforms"]), ["darwin-aarch64", "darwin-x86_64", "linux-x86_64", "windows-x86_64"])
            for k, v in m["platforms"].items():
                self.assertTrue(v["url"].startswith(base + "launcher-v0.4.2/"), k)   # update.rs parse_manifest_from
                self.assertTrue((out / v["url"][len(base):]).is_file(), k)
            self.assertEqual(json.loads((out / "launcher-v0.4.2" / "latest.json").read_text()), m, "the release log's layout too")
            sums = (out / "SHA256SUMS.txt").read_text()
            self.assertIn("launcher-v0.4.2/Leyline_0.4.2_x64-setup.exe", sums)
            self.assertNotIn("unsigned", sums)
            # a newer version starts a new manifest (never mixes versions)
            m2 = ba.place(out, "0.4.3", [arts[0]], base, "2026-11-29T00:00:00Z")
            self.assertEqual(m2["version"], "0.4.3")
            self.assertEqual(len(m2["platforms"]), len(ba.platform_of(arts[0][0].name)))

    def test_check_only_refuses_without_the_key_files(self):
        with tempfile.TemporaryDirectory() as d:
            self.assertEqual(ba.main(["--check", "--key", str(Path(d) / "missing.key")]), 1)
            k = Path(d) / "s.key"
            k.write_text("secret stays here", encoding="utf-8")
            (Path(d) / "s.key.pub").write_text(STRANGER, encoding="utf-8")
            self.assertEqual(ba.main(["--check", "--key", str(k)]), 1, "a key the launchers don't trust")


if __name__ == "__main__":
    unittest.main()
