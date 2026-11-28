"""The Leyline door (hosting/kit/tools/door/, docs/leyline/bring-your-server.md): an existing server joins the network
without changing its core. Fixture database rows, a fake SOAP console, a fake remote console and a fake DHT node;
cross-language vectors (the launcher's Passport vectors read here; the door's vectors read by the launcher's Rust
tests, door.rs `door_vectors_from_python`)."""
import base64
import copy
import http.server
import json
import os
import socket
import sys
import tempfile
import threading
import time
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
TOOLS = os.path.join(os.path.dirname(HERE), "kit", "tools")
if TOOLS not in sys.path:
    sys.path.insert(0, TOOLS)

from wunet import keys, mesh  # noqa: E402
from door import charsave, client, console, door as doormod, passport, pkarr, records, vectors  # noqa: E402
from door.seal import open_box, seal  # noqa: E402

ROOT = bytes([1] * 32)
OTHER = bytes([2] * 32)


def free_port():
    s = socket.socket()
    s.bind(("127.0.0.1", 0))
    p = s.getsockname()[1]
    s.close()
    return p


class FakeDb:
    """The two databases as fixture rows: accounts, characters online, one character's lists."""

    def __init__(self):
        self.auth, self.chars = "acore_auth", "acore_characters"
        self.online = (3, 20)
        self.chars_of = {}       # account -> [guid]
        self.char_rows = {}      # guid -> row tuple
        self.list_rows = {}      # guid -> [row tuple]
        self.asked = []

    def rows(self, db, sql, params=()):
        self.asked.append((db, sql.split(" ")[0]))
        if "SUM(a.username NOT LIKE" in sql:
            return [self.online]
        if sql.startswith("SELECT c.guid FROM"):
            return [(g,) for g in self.chars_of.get(params[0], [])]
        if sql.startswith("SELECT c.name"):
            g = int(sql.split("c.guid = ")[1].split(" ")[0])
            return [self.char_rows[g]] if g in self.char_rows else []
        if sql.startswith("SELECT 'i'"):
            g = int(sql.split("ci.guid = ")[1].split(" ")[0])
            return self.list_rows.get(g, [])
        raise AssertionError(sql)


def cfg(**kw):
    c = copy.deepcopy(doormod.TEMPLATE)
    c.update({"name": "Old Friends", "public_host": "play.example.org", "listen": f"127.0.0.1:{free_port()}",
              "auth_local": f"127.0.0.1:{free_port()}", "core": "azerothcore"})
    c.update(kw)
    return c


class Rig:
    def __init__(self, **kw):
        self.tmp = tempfile.TemporaryDirectory()
        self.db = kw.pop("db", None) or FakeDb()
        self.con = kw.pop("con", None) or console.Memory()
        self.t = [1764300000.0]
        self.door = doormod.Door(self.tmp.name, cfg(**kw), console=self.con, db=self.db, now=lambda: self.t[0])
        h, _, p = self.door.cfg["listen"].rpartition(":")
        self.addr = (h, int(p))
        self.srv = doormod.Server(self.door, self.addr)
        threading.Thread(target=self.srv.serve_forever, daemon=True).start()

    def join(self, root=ROOT, **kw):
        return client.join(self.addr, root, self.door.pub.hex(), now=self.t[0], **kw)

    def close(self):
        self.srv.shutdown()
        self.srv.server_close()
        self.tmp.cleanup()


class Vectors(unittest.TestCase):
    def test_python_reads_every_passport_vector_the_launcher_wrote(self):
        self.assertEqual(passport.run_vectors(), [])

    def test_a_broken_reader_fails_the_passport_vectors(self):
        with open(passport.VECTORS, encoding="utf-8") as f:
            v = json.load(f)
        for c in v["cases"]:
            if c["expect"] == "ok":
                c["expect"] = "refused"
        with tempfile.NamedTemporaryFile("w", suffix=".json", delete=False) as f:
            json.dump(v, f)
        try:
            self.assertTrue(passport.run_vectors(f.name))
        finally:
            os.unlink(f.name)

    def test_the_door_vectors_are_what_make_writes_and_all_pass(self):
        self.assertEqual(vectors.check(), [])

    def test_a_tampered_door_vector_fails(self):
        with open(vectors.PATH, encoding="utf-8") as f:
            v = json.load(f)
        v["login"]["doc"]["seq"] = 9
        v["char_save"]["record"]["save"]["who"]["money"] = 1
        with tempfile.NamedTemporaryFile("w", suffix=".json", delete=False) as f:
            json.dump(v, f)
        try:
            bad = vectors.check(f.name)
        finally:
            os.unlink(f.name)
        self.assertIn("login", bad)
        self.assertIn("char-save", bad)


class Sealing(unittest.TestCase):
    def test_round_trip_and_only_the_key_holder_opens(self):
        pk = keys.public_key(ROOT)
        box = seal(pk, b"hello")
        self.assertEqual(open_box(ROOT, pk, box), b"hello")
        with self.assertRaises(Exception):
            open_box(OTHER, keys.public_key(OTHER), box)
        bad = bytearray(box)
        bad[40] ^= 1
        with self.assertRaises(Exception):
            open_box(ROOT, pk, bytes(bad))


class FakeSoap(http.server.BaseHTTPRequestHandler):
    accounts = {}
    seen = []

    def log_message(self, *a):
        pass

    def do_POST(self):
        body = self.rfile.read(int(self.headers["Content-Length"])).decode()
        auth = self.headers.get("Authorization", "")
        if auth != "Basic " + base64.b64encode(b"DOOR:s3cret").decode():
            self.send_response(401)
            self.end_headers()
            return
        cmd = body.split("<command>")[1].split("</command>")[0]
        FakeSoap.seen.append(cmd.split(" ")[:3])
        out = console.Memory.run(self.server.mem, cmd)
        x = (f'<?xml version="1.0"?><SOAP-ENV:Envelope><SOAP-ENV:Body><ns1:executeCommandResponse>'
             f'<result>{out}</result></ns1:executeCommandResponse></SOAP-ENV:Body></SOAP-ENV:Envelope>')
        self.send_response(200)
        self.send_header("Content-Type", "text/xml")
        self.end_headers()
        self.wfile.write(x.encode())


def soap_server():
    srv = http.server.ThreadingHTTPServer(("127.0.0.1", 0), FakeSoap)
    srv.mem = console.Memory()
    threading.Thread(target=srv.serve_forever, daemon=True).start()
    return srv


class Consoles(unittest.TestCase):
    def test_soap_makes_then_resets_and_takes_an_expansion(self):
        srv = soap_server()
        try:
            s = console.Soap(f"http://127.0.0.1:{srv.server_port}/", "DOOR", "s3cret", "trinitycore", expansion=2)
            self.assertEqual(s.make_or_reset("GABCDEFGHIJKLMNO", "PASSWORD1234ABCD"), "created")
            self.assertEqual(srv.mem.accounts["GABCDEFGHIJKLMNO"], "PASSWORD1234ABCD")
            self.assertEqual(s.make_or_reset("GABCDEFGHIJKLMNO", "NEWPASS9NEWPASS9"), "reset")
            self.assertEqual(srv.mem.accounts["GABCDEFGHIJKLMNO"], "NEWPASS9NEWPASS9")
            self.assertIn(["account", "set", "addon"], FakeSoap.seen)
            self.assertEqual(s.urn, "urn:TC")
            bad = console.Soap(f"http://127.0.0.1:{srv.server_port}/", "DOOR", "wrong")
            with self.assertRaises(console.ConsoleError) as e:
                bad.make_or_reset("GABCDEFGHIJKLMNP", "PASSWORD1234ABCD")
            self.assertNotIn("wrong", str(e.exception))
        finally:
            srv.shutdown()

    def test_soap_refuses_odd_names_before_asking(self):
        s = console.Soap("http://127.0.0.1:1/", "DOOR", "x")
        for u, p in (("bad name", "PASSWORD1234ABCD"), ("GOOD", "short"), ("G;drop", "PASSWORD1234ABCD")):
            with self.assertRaises(console.ConsoleError):
                s.make_or_reset(u, p)

    def test_the_remote_console(self):
        mem = console.Memory()
        ls = socket.socket()
        ls.bind(("127.0.0.1", 0))
        ls.listen(4)
        port = ls.getsockname()[1]

        def serve():
            while True:
                try:
                    c, _ = ls.accept()
                except OSError:
                    return
                with c:
                    f = c.makefile("rb")
                    c.sendall(b"Authentication Required\r\nUsername: ")
                    u = f.readline().strip()
                    c.sendall(b"Password: ")
                    p = f.readline().strip()
                    if (u, p) != (b"DOOR", b"pw"):
                        c.sendall(b"Wrong pass.\r\n")
                        continue
                    c.sendall(b"Welcome\r\nAC>")
                    cmd = f.readline().decode().strip()
                    c.sendall(mem.run(cmd).encode() + b"\r\nAC>")
        threading.Thread(target=serve, daemon=True).start()
        try:
            ra = console.Ra("127.0.0.1", port, "DOOR", "pw")
            self.assertEqual(ra.make_or_reset("GABCDEFGHIJKLMNO", "PASSWORD1234ABCD"), "created")
            self.assertEqual(ra.make_or_reset("GABCDEFGHIJKLMNO", "PASSWORD1234ABCE"), "reset")
            with self.assertRaises(console.ConsoleError):
                console.Ra("127.0.0.1", port, "DOOR", "nope").run("server info")
        finally:
            ls.close()


class Logins(unittest.TestCase):
    def setUp(self):
        self.r = Rig()

    def tearDown(self):
        self.r.close()

    def test_a_player_joins_and_both_keep_the_agreement(self):
        c = self.r.join()
        rid = self.r.door.rid
        wpk = keys.public_key(records.world_seed(ROOT, rid)).hex()
        self.assertEqual(c["account"], records.account_for(rid, wpk))
        self.assertTrue(c["account"].startswith("G") and len(c["account"]) == 16)
        self.assertEqual(self.r.con.accounts[c["account"]], c["password"])
        d = records.check_login(c["login"])
        self.assertEqual((d["player"], d["realm"], d["seq"]), (wpk, rid, 1))
        kept = doormod.read_json(os.path.join(self.r.tmp.name, "logins.json"))
        self.assertEqual(kept[wpk], c["login"], "the door keeps the same record, both signatures")
        # the password is never in the door's files or console log
        with open(os.path.join(self.r.tmp.name, "logins.json"), encoding="utf-8") as f:
            files = f.read()
        self.assertNotIn(c["password"], files)
        self.assertNotIn(c["password"], json.dumps(self.r.con.log))

    def test_coming_back_gets_a_fresh_password_and_the_same_login(self):
        a = self.r.join()
        b = self.r.join()
        self.assertEqual(a["account"], b["account"])
        self.assertNotEqual(a["password"], b["password"])
        self.assertEqual(self.r.con.accounts[a["account"]], b["password"])
        self.assertEqual(a["login"], b["login"], "the agreement made once is handed back")

    def test_another_passport_gets_another_account_and_worlds_never_link(self):
        a, b = self.r.join(), self.r.join(OTHER)
        self.assertNotEqual(a["account"], b["account"])
        self.assertNotEqual(a["login"]["doc"]["player"], keys.public_key(ROOT).hex(), "the world key, never the root")

    def test_closed_signups_still_let_known_players_in(self):
        self.r.join()
        self.r.door.cfg["signups"] = "closed"
        self.r.join()
        with self.assertRaises(client.DoorRefused) as e:
            self.r.join(OTHER)
        self.assertIn("new players", str(e.exception))

    def test_new_players_from_one_place_are_capped(self):
        self.r.door.cfg["new_per_ip_hour"] = 2
        self.r.join(bytes([11] * 32))
        self.r.join(bytes([12] * 32))
        with self.assertRaises(client.DoorRefused):
            self.r.join(bytes([13] * 32))
        self.r.join(bytes([11] * 32))   # a known key is never capped
        self.r.t[0] += 3601
        self.r.join(bytes([13] * 32))

    def test_a_door_for_another_realm_is_not_believed(self):
        with self.assertRaises(client.DoorRefused):
            client.join(self.r.addr, ROOT, keys.public_key(bytes([42] * 32)).hex(), now=self.r.t[0])

    def test_an_old_or_moved_request_is_refused(self):
        rid = self.r.door.rid
        seed = records.world_seed(ROOT, rid)
        req = records.request(seed, rid, "ab" * 16, int(self.r.t[0]))
        with self.assertRaises(records.Bad):
            self.r.door.join(req, "cd" * 16, "127.0.0.1")
        req = records.request(seed, "aaaaaaaaaaaaaaaa", "ab" * 16, int(self.r.t[0]))
        with self.assertRaises(records.Bad):
            self.r.door.join(req, "ab" * 16, "127.0.0.1")
        req = records.request(seed, rid, "ab" * 16, int(self.r.t[0]) - 3600)
        with self.assertRaises(records.Bad):
            self.r.door.join(req, "ab" * 16, "127.0.0.1")
        saves_req = records.request(seed, rid, "ab" * 16, int(self.r.t[0]), records.CTX_SAVES)
        with self.assertRaises(records.Bad):
            self.r.door.join(saves_req, "ab" * 16, "127.0.0.1")

    def test_a_door_that_lost_its_logins_takes_the_players_copy(self):
        a = self.r.join()
        os.unlink(os.path.join(self.r.tmp.name, "logins.json"))
        self.r.door.logins = {}
        self.r.door.cfg["signups"] = "closed"
        b = self.r.join(login=a["login"])
        self.assertEqual(b["login"], a["login"])
        # a copy for another key is not taken
        self.r.door.logins = {}
        with self.assertRaises(client.DoorRefused):
            self.r.join(OTHER, login=a["login"])

    def test_a_console_failure_says_so_plainly(self):
        class Down(console.Console):
            def run(self, cmd):
                raise console.ConsoleError("down")
        self.r.door.console = Down()
        with self.assertRaises(client.DoorRefused) as e:
            self.r.join()
        self.assertIn("couldn't make your account", str(e.exception))

    def test_through_a_soap_console_end_to_end(self):
        srv = soap_server()
        tmp = os.path.join(self.r.tmp.name, "console.pass")
        with open(tmp, "w") as f:
            f.write("s3cret\n")
        try:
            self.r.door.console = console.from_config(
                {"kind": "soap", "url": f"http://127.0.0.1:{srv.server_port}/", "user": "DOOR", "password_file": "console.pass"},
                "azerothcore", self.r.tmp.name)
            c = self.r.join()
            self.assertEqual(srv.mem.accounts[c["account"]], c["password"])
        finally:
            srv.shutdown()


class Heartbeat(unittest.TestCase):
    def setUp(self):
        self.r = Rig(tags=["blizzlike"], rules=["Be kind"], region="eu", max_players=100)

    def tearDown(self):
        self.r.close()

    def test_the_beat_is_a_signed_realm_record_any_launcher_reads(self):
        rec = self.r.door.beat()
        rid, ver = mesh.check(copy.deepcopy(rec), self.r.t[0])
        self.assertEqual(rid, "r-" + self.r.door.rid)
        b = rec["beat"]
        self.assertEqual(b["status"], {"online": False, "players": 3, "bots": 20})
        self.assertEqual(b["record"]["door"], {"v": 1, "host": "play.example.org", "port": 8087, "auth_port": 3724})
        self.assertEqual((b["record"]["tags"], b["record"]["region"], b["record"]["max_players"]), (["blizzlike"], "eu", 100))
        snap = doormod.read_json(os.path.join(self.r.tmp.name, "out", "snapshot.json"))
        self.assertEqual(snap, {"v": 1, "records": [rec]})
        forged = copy.deepcopy(rec)
        forged["beat"]["status"]["players"] = 999
        with self.assertRaises(mesh.Bad):
            mesh.check(forged, self.r.t[0])
        self.r.t[0] += 5
        self.assertGreater(self.r.door.beat()["beat"]["seq"], b["seq"])

    def test_the_game_port_decides_online(self):
        h, _, p = self.r.door.cfg["auth_local"].rpartition(":")
        ls = socket.socket()
        ls.bind((h, int(p)))
        ls.listen(1)
        try:
            self.assertTrue(self.r.door.beat()["beat"]["status"]["online"])
        finally:
            ls.close()

    def test_a_launcher_asks_the_door_for_the_record(self):
        rec = self.r.door.beat()
        self.assertEqual(client.record(self.r.addr), rec)

    def test_a_database_that_is_down_never_stops_the_beat(self):
        class Down(FakeDb):
            def rows(self, *a, **k):
                raise OSError("down")
        self.r.door.db = Down()
        st = self.r.door.beat()["beat"]["status"]
        self.assertEqual((st["players"], st["bots"]), (None, None))

    def test_the_dht_pointer_on_a_fake_node(self):
        rec = self.r.door.beat()
        stored = {}
        ns = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        ns.bind(("127.0.0.1", 0))
        node_id = b"\x01" * 20

        def node():
            while True:
                try:
                    data, a = ns.recvfrom(4096)
                except OSError:
                    return
                m = pkarr.bdecode(data)
                q, args = m[b"q"], m[b"a"]
                if q == b"get":
                    r = {"id": node_id, "token": b"tok", "nodes": b""}
                elif q == b"put" and args[b"token"] == b"tok":
                    it = {"k": args[b"k"], "seq": args[b"seq"], "v": args[b"v"], "sig": args[b"sig"]}
                    if not pkarr.verify(it):
                        continue
                    stored["it"] = it
                    r = {"id": node_id}
                else:
                    continue
                ns.sendto(pkarr.bencode({"t": m[b"t"], "y": "r", "r": r}), a)
        threading.Thread(target=node, daemon=True).start()
        try:
            it = self.r.door.pointer(rec)
            self.assertEqual(pkarr.publish(it, routers=[ns.getsockname()], wait=0.5), 1)
            got = stored["it"]
            self.assertEqual(got["k"], self.r.door.pub)
            texts = pkarr.decode_texts(got["v"], self.r.door.pub)
            self.assertIn("a=play.example.org:8087", texts)
            self.assertIn("k=realm", texts)
            self.assertIn("h=" + vectors.keys_hash(rec), texts)
            self.assertIn("f=peer", texts)
        finally:
            ns.close()


class Saves(unittest.TestCase):
    def setUp(self):
        self.r = Rig()

    def tearDown(self):
        self.r.close()

    def fill(self, account):
        self.r.db.chars_of[account] = [77]
        self.r.db.char_rows[77] = tuple(vectors.CHAR_ROW[:-1]) + (account,)
        self.r.db.list_rows[77] = [tuple(x) for x in vectors.LIST_ROWS]

    def test_a_player_gets_their_characters_signed_by_the_realm(self):
        c = self.r.join()
        self.fill(c["account"])
        sv = client.saves(self.r.addr, ROOT, self.r.door.pub.hex(), now=self.r.t[0])
        self.assertEqual(len(sv), 1)
        rec = sv[0]
        charsave.check_half(rec)
        s = rec["save"]
        self.assertEqual((s["seq"], s["prev"], s["world"], s["player"]), (1, "", self.r.door.rid, c["login"]["doc"]["player"]))
        self.assertEqual(s["char"], charsave.char_id(self.r.door.rid, 77))
        self.assertEqual(s["who"]["items"][0]["id"], "stock-335a:item:2589")
        # the player countersigns with the world key: a whole save
        rec["player_sig"] = keys.sign_doc(records.world_seed(ROOT, self.r.door.rid), s, records.CTX_SAVE)
        charsave.check_record(rec)
        # unchanged: the same save again; changed: the next in the chain
        self.assertEqual(client.saves(self.r.addr, ROOT, self.r.door.pub.hex(), now=self.r.t[0])[0]["save"], s)
        self.r.db.char_rows[77] = tuple(vectors.CHAR_ROW[:4]) + ("43",) + tuple(vectors.CHAR_ROW[5:-1]) + (c["account"],)
        s2 = client.saves(self.r.addr, ROOT, self.r.door.pub.hex(), now=self.r.t[0])[0]["save"]
        self.assertEqual((s2["seq"], s2["prev"], s2["who"]["level"]), (2, charsave.hash_doc(s), 43))

    def test_saves_need_a_login_first_and_a_known_core(self):
        with self.assertRaises(client.DoorRefused):
            client.saves(self.r.addr, ROOT, self.r.door.pub.hex(), now=self.r.t[0])
        self.r.join()
        self.r.door.cfg["core"] = "cmangos"
        with self.assertRaises(client.DoorRefused) as e:
            client.saves(self.r.addr, ROOT, self.r.door.pub.hex(), now=self.r.t[0])
        self.assertIn("aren't built yet", str(e.exception))

    def test_only_ids_and_numbers_leave_the_server(self):
        st = charsave.read_char(vectors.CHAR_ROW, vectors.LIST_ROWS, 77)
        w = charsave.content(st, "stock-335a")
        text = json.dumps(w)
        for k in ("items", "spells", "quests"):
            self.assertIn(k, w)
        self.assertNotIn("GABCDEFGHIJKLMNO", text, "never the login")
        self.assertEqual(w["quests"]["done"], ["stock-335a:quest:7", "stock-335a:quest:783"], "sorted, once each")


class Cli(unittest.TestCase):
    def test_init_then_a_dry_run_beat(self):
        from door.__main__ import main
        with tempfile.TemporaryDirectory() as d:
            self.assertEqual(main(["init", "--state", d, "--name", "My Old Server", "--host", "game.example.net"]), 0)
            c = doormod.read_json(os.path.join(d, "door.json"))
            self.assertEqual((c["name"], c["public_host"]), ("My Old Server", "game.example.net"))
            self.assertEqual(oct(os.stat(os.path.join(d, "realm.key")).st_mode & 0o777), "0o600")
            c["db"] = None
            doormod.write_json(os.path.join(d, "door.json"), c)
            self.assertEqual(main(["beat", "--state", d, "--dry-run"]), 0)
            snap = doormod.read_json(os.path.join(d, "out", "snapshot.json"))
            mesh.check(snap["records"][0], time.time())


if __name__ == "__main__":
    unittest.main()
