"""The Leyline docs (GET /wrath/docs, stream/docs.py over docs/leyline/*.md): every page renders, the Markdown
renderer escapes everything, unknown pages are 404s, no game-brand names, every relative link resolves, the portal
route answers, and the sign-in step ships the pages.

    python3 -I stream/tests/test_docs.py [stream/docs.py [stream/wrath_portal.py]]
"""
import html, http.client, importlib.util, os, re, shutil, subprocess, sys, tempfile, threading
from http.server import ThreadingHTTPServer

HERE = os.path.dirname(os.path.abspath(__file__))
_ARGS = sys.argv[1:]
# like every other portal suite, the portal alone as the argument works too (site review 4 Nov: it crashed)
if len(_ARGS) == 1 and os.path.basename(_ARGS[0]) == "wrath_portal.py":
    _ARGS = [os.path.join(os.path.dirname(_ARGS[0]), "docs.py"), _ARGS[0]]
DOCS_PY = os.path.abspath(_ARGS[0] if _ARGS else os.path.join(HERE, "..", "docs.py"))
PORTAL = os.path.abspath(_ARGS[1] if len(_ARGS) > 1 else os.path.join(os.path.dirname(DOCS_PY), "wrath_portal.py"))
STREAM = os.path.dirname(DOCS_PY)
ROOT = os.path.dirname(STREAM)
DOCS_DIR = os.path.join(ROOT, "docs", "leyline")

os.environ.pop("WU_DOCS_DIR", None)
spec = importlib.util.spec_from_file_location("wu_docs_test", DOCS_PY)
d = importlib.util.module_from_spec(spec); spec.loader.exec_module(d)

passed = failed = 0
def check(name, ok, extra=""):
    global passed, failed
    if ok: passed += 1; print("PASS", name)
    else: failed += 1; print("FAIL", name, extra)

BANNED = re.compile(r"(?i)world\s+of\s+warcraft|\bwow\b|warcraft|lich\s+king|blizzard")
def visible(page):
    page = (page.replace('not affiliated with or endorsed by Blizzard Entertainment', ' ') if isinstance(page, str) else page.replace(b'not affiliated with or endorsed by Blizzard Entertainment', b' '))   # the legal line is the one allowed mention (audit 12 Nov: it is in every footer now)
    return html.unescape(re.sub(r"<[^>]+>", " ", re.sub(r"<style.*?</style>", " ", page, flags=re.S)))

CSS = "/*LEYLINE-CSS*/"
names = [n for n, _ in d.PAGES]

# ---------------------------------------------------------------- 1. the page list and the files
check("the pages, in a fixed order", names == ["index", "way-forward", "network", "passport", "privacy", "getting-started", "play", "single-player", "solo", "friends", "guide-play-with-friends", "joining", "characters", "wrath-unleashed", "commands", "mods", "publishing", "themes",
                                              "hosting", "host-a-realm", "den-invite", "host-for-friends", "always-on", "join-network", "bring-your-server", "be-a-node", "run-a-relay", "launcher", "mobile", "den", "agents", "hero-key",
                                              "cross-server", "unite"], names)
on_disk = sorted(f[:-3] for f in os.listdir(DOCS_DIR) if f.endswith(".md"))
check("every page has its file in docs/leyline", all(n in on_disk for n in names), set(names) - set(on_disk))
check("every file in docs/leyline is on the page list", all(n in names for n in on_disk), set(on_disk) - set(names))
check("docs_dir finds the repo's docs/leyline", os.path.samefile(d.docs_dir(), DOCS_DIR), d.docs_dir())

# ---------------------------------------------------------------- 2. every page renders
pages = {}
for n in names:
    status, body = d.page(d.page_url(n), CSS, lambda p, t: f'<meta property="og:url" content="https://x{p}">', "WU")
    page = body.decode("utf-8")
    pages[n] = page
    check(f"{n}: 200", status == 200, status)
    check(f"{n}: one h1", page.count("<h1") == 1)
    check(f"{n}: Leyline look and docs CSS", CSS in page and ".ld-toc" in page and 'class="ly"' in page)
    check(f"{n}: table of contents lists every page", all(f'href="{d.page_url(m)}"' in page for m in names))
    check(f"{n}: current page marked", f'href="{d.page_url(n)}" aria-current="page"' in page)
    check(f"{n}: no script, no inline handlers", "<script" not in page.lower() and not re.search(r"\son[a-z]+=", page))
    check(f"{n}: link card for its own URL", f'content="https://x{d.page_url(n)}"' in page)
import json as _json
_hp = _json.load(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "hostpack.json")))["download"]
for n in ("hosting", "always-on", "join-network"):
    check(f"{n}: the Host pack link is the pack the launcher installs (stream/hostpack.json), not the old host-kit zip",
          _hp in pages[n] and "host-kit/WrathUnleashed-host-kit.zip" not in pages[n])
check("always-on: the curl line saves the zip it unzips", "-o host-pack.zip" in pages["always-on"] and "unzip host-pack.zip" in pages["always-on"])
status, body = d.page("/wrath/docs")
check("/wrath/docs is the overview", status == 200 and b"What&#x27;s live and what&#x27;s planned" in body)

# ---------------------------------------------------------------- 3. content the owner asked for
idx = visible(pages["index"])
check("index: aims and a live/planned table", "The aims" in idx and "Live" in idx and "Planned" in idx
      and pages["index"].count("<table") == 1)
check("mods: the full field table and permissions", all(f"<code>{f}</code>" in pages["mods"] for f in
      ("id", "name", "version", "author", "licence", "kind", "wu", "description", "permissions", "screenshots",
       "links", "commands", "chat", "gossip", "spawns", "events", "db", "timers")))
import json
cats = [c["id"] for c in json.load(open(os.path.join(ROOT, "mods", "categories.json")))["categories"]]
check("mods: the category field and every category in categories.json", "<code>category</code>" in pages["mods"]
      and len(cats) == 13 and all(f"<td><code>{c}</code></td>" in pages["mods"] for c in cats), cats)
check("mods/publishing: no stale 'categories.json does not exist' note",
      "no such file" not in pages["mods"] and "does not exist" not in visible(pages["mods"]))
check("publishing: the category pages and one submit path (the Workshop's form), no 'coming soon'",
      "/wrath/mods/c/" in pages["publishing"] and "/wrath/mods/submit" in pages["publishing"]
      and "coming soon" not in visible(pages["publishing"]) and "review queue" in visible(pages["publishing"]))
net_page = visible(pages["network"])
check("network: the player explainer, ten lines and a diagram, never game files",
      "How the Leyline network works" in net_page and pages["network"].count("<li>") >= 10 and "<pre" in pages["network"]
      and all(s in net_page for s in ("relay", "Invite links", "Claimed", "Official", "Dens", "never ship")))
check("network: no client version numbers", not re.search(r"\b(1\.12|2\.4\.3|3\.3\.5)", net_page))
check("hosting: a realm leaves the list after 6 hours, needs up front",
      "leaves the list 6 hours" in visible(pages["hosting"]) and "Your PC must stay on" in visible(pages["hosting"])
      and "24 hours after the last" not in visible(pages["hosting"]))
check("index: relay live, claims built, launcher released", "no release yet" not in idx
      and "the temporary" not in idx and "runs the 3.3.5a game" not in idx)
gs = visible(pages["getting-started"])
check("getting-started: bring your own files, where they are, browser or client, level 1 or 80, the launcher, the Discord, fixes",
      all(s in gs for s in ("We never download", "Where your files usually are", "Browser or your own client", "Level 1 or boost to 80",
                            "Find your game files", "Discord", "Common fixes")), gs[:200])
check("launcher: Getting a build links the site's download page; Verify your download with certutil and shasum",
      'href="/wrath/download"' in pages["launcher"] and 'id="verify-your-download"' in pages["launcher"]
      and "certutil -hashfile Leyline.exe SHA256" in pages["launcher"] and "shasum -a 256" in pages["launcher"])
check("getting-started: one path, Start here first (/wrath/start), then the longer guide; Your Den in plain steps",
      pages["getting-started"].index('href="/wrath/start"') < pages["getting-started"].index("<h2")
      and 'id="your-den"' in pages["getting-started"] and all(c in gs for c in (".den place chair", ".den save mine", ".den grow", "Invite friends")))
check("getting-started: versions only where needed (once, for the official realm)", len(re.findall(r"\b(1\.12|2\.4\.3|3\.3\.5)", gs)) <= 1)
check("play: the launcher sets the realm, not a hand-edited file first", "Leyline launcher" in visible(pages["play"])
      and visible(pages["play"]).find("PLAY") < visible(pages["play"]).find("realmlist.wtf"))
check("mods: the Pings walkthrough", "Walkthrough: the Pings mod" in pages["mods"] and "realm/pings.lua" in pages["mods"])
spec_md = open(os.path.join(ROOT, "mods", "SPEC.md"), encoding="utf-8").read()
for rule in ("CAN_JOIN_LFG", "10 MB a file, 50 MB a package, 2000 files", "## Interface: 30300", "CREATE TABLE IF NOT EXISTS",
             "string.dump", "RegisterPacketEvent", "WUModCatalog"):
    check(f"mods matches SPEC.md: {rule}", rule in spec_md and html.escape(rule) in pages["mods"])
sp = visible(pages["single-player"])
check("single-player: one click, Quick start, Characters on this PC and online, a friend; never ships the game; no client version numbers",
      all(w in sp for w in ("Play the original world (level 60) with companions", "Quick start", "On this PC", "Online", "Invite a friend",
                            "never downloads, ships or uploads the game"))
      and not re.search(r"\b(1\.12|2\.4\.3|3\.3\.5)", sp))
check("den-invite: the guide's three ways, what the friend needs, what never travels; the same text as docs/DEN-INVITE.md",
      all(w in visible(pages["den-invite"]) for w in ("Same network", "Your own address", "The Leyline relay", "Hero Key", "game files"))
      and open(os.path.join(DOCS_DIR, "den-invite.md"), encoding="utf-8").read() == open(os.path.join(ROOT, "docs", "DEN-INVITE.md"), encoding="utf-8").read())
check("unite: marked as a proposal", "This page is a proposal" in visible(pages["unite"]))
check("hero-key: unverified parts marked to confirm", "To confirm" in visible(pages["hero-key"])
      and "herokey_v2.py" in pages["hero-key"] and "passport.py" in pages["hero-key"])
check("launcher: Tauri, the decisions", all(s in visible(pages["launcher"]) for s in
      ("Tauri", "every mod is allowed", "no review queue", "no code signing")))
cs = visible(pages["cross-server"])
check("cross-server: never touch others, the three open layers, how to list",
      all(s in cs for s in ("We never touch other servers' clients", "The mod format", "The realm record and listing schema",
                            "The relay protocol", "How another server can list on Leyline")))
cmd = pages["commands"]
for c in (".wu", ".bug", ".stuck", ".recruit", ".buddy", ".build", ".go", ".armory", "/leyline", "/builder", "/ping", "/wheel"):
    check(f"commands: {c}", f"<code>{c}" in cmd)
host = visible(pages["hosting"])
check("hosting: leyline host, relay, presets, house rules, GM account, private and public",
      all(s in host for s in ("leyline host", "The relay", "Presets", "House rules", "The GM account", "Private and public")))
ag = visible(pages["agents"])
check("agents: the three tiers in plain words, off until turned on", all(s in ag for s in ("Allow agents", "Approve", "Deny", "Never",
      "2 minutes", "Add for me", "keeps a copy")) and not re.search(r"\b(1\.12|2\.4\.3|3\.3\.5)", ag))
aon = visible(pages["always-on"])
check("always-on: a new realm in one command, link a server you run, never game files from us",
      all(s in aon for s in ("leyline host --ruleset vanillaplus --public --always-on", "leyline link", "Link my server.bat",
                             "WrongPass.MaxCount = 0", "We never send game files", "Vanilla+", "True Vanilla")))
check("always-on: no client version numbers", not re.search(r"\b(1\.12|2\.4\.3|3\.3\.5)", aon.replace("cmangos-1.12.1", "")))
check("hosting links the always-on guide", 'href="/wrath/docs/always-on"' in pages["hosting"])
# the Host page's guide names every template and every setting the launcher's catalog has (launcher/ui/hostflow-catalog.js)
_js = open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "launcher", "ui", "hostflow-catalog.js"), encoding="utf-8").read()
_cat = _json.loads(_js[_js.index("{", _js.index("LeylineHostCatalog =")):_js.rindex("}") + 1])
har = visible(pages["host-a-realm"])
check("host-a-realm: every template from the launcher's catalog", all(t["name"] in har for t in _cat["templates"]),
      [t["name"] for t in _cat["templates"] if t["name"] not in har])
check("host-a-realm: every setting from the launcher's catalog", all(s["label"] in har for s in _cat["settings"]),
      [s["label"] for s in _cat["settings"] if s["label"] not in har])
check("host-a-realm: the server software, the relay, Private and Public, Ask Claude, nodes, backups, troubleshooting",
      all(w in har for w in ("AzerothCore", "Docker", "realm image", "relay", "Private", "Public", "Ask Claude", "Copy the prompt",
                              "Be a node", "Backups", "When something", "open no ports")))
check("hosting links the Host page guide", 'href="/wrath/docs/host-a-realm"' in pages["hosting"])
check("publishing: package, submit a link, the mods step", all(s in visible(pages["publishing"]) for s in
      ("Package your mod", "Submit a link", "The mods step")))

# ---------------------------------------------------------------- 4. escaping
evil = ('# Title <img src=x onerror=alert(1)>\n\n<script>alert(1)</script> **<b>bold</b>** `<i>code</i>`\n\n'
        '[click](javascript:alert(1)) [q](https://ok.example/"onmouseover=alert(1)) [p](mods.md#x"y) '
        '[d](data:text/html,hi) [e](//evil.example/) [ok](https://ok.example/a?b=1&c=2)\n\n'
        '| a | b |\n|---|---|\n| <svg onload=1> | `x\\|y` |\n\n- <iframe>\n\n> <style>x</style>\n\n```\n</code><script>\n```\n')
out, heads = d.render_markdown(evil)
check("escaping: no raw tags from the text", not re.search(r"<(script|img|iframe|svg|style|b|i)[\s>]", out), out)
check("escaping: tags shown as text", "&lt;script&gt;" in out and "&lt;img src=x onerror=alert(1)&gt;" in out
      and "&lt;svg onload=1&gt;" in out and "&lt;/code&gt;&lt;script&gt;" in out)
check("escaping: no javascript:, data: or protocol-relative links",
      "javascript:" not in out.split("click")[0] and 'href="javascript' not in out and 'href="data:' not in out
      and 'href="//' not in out)
check("escaping: an unsafe link keeps only its text", ">click<" not in out and "click" in out)
check("escaping: a quote can't break out of href", 'onmouseover=alert(1)"' not in out and '"onmouseover' not in out)
check("escaping: a safe https link, & escaped", 'href="https://ok.example/a?b=1&amp;c=2" rel="noopener noreferrer"' in out)
check("escaping: escaped pipe in a table cell", "<code>x|y</code>" in out)
check("headings get ids", heads and heads[0][1] == "title-img-srcx-onerroralert1", heads)
tmp = tempfile.mkdtemp(prefix="wu-docs-")
try:
    for n in names:
        shutil.copy(os.path.join(DOCS_DIR, n + ".md"), tmp)
    with open(os.path.join(tmp, "play.md"), "w") as f:
        f.write("# Play\n\n<script>alert('x')</script>\n\n<a href=\"https://x\" onclick=\"y\">raw</a>\n")
    with open(os.path.join(tmp, "secret.md"), "w") as f:
        f.write("# Secret\n")
    os.environ["WU_DOCS_DIR"] = tmp
    st, b = d.page("/wrath/docs/play", CSS)
    check("a file's raw HTML is escaped on the page", st == 200 and b"<script>alert" not in b and b"&lt;script&gt;" in b
          and b"&lt;a href=" in b and b'onclick="y"' not in b)
    st, b = d.page("/wrath/docs/secret", CSS)
    check("a file that isn't on the page list is never served", st == 404 and b"Secret" not in b.split(b"<article")[1])
    os.remove(os.path.join(tmp, "launcher.md"))
    st, _ = d.page("/wrath/docs/launcher", CSS)
    check("a listed page whose file is missing is a 404", st == 404)
    with open(os.path.join(tmp, "unite.md"), "w") as f:
        f.write("# Big\n" + "x" * (d.MAX_BYTES + 10))
    st, _ = d.page("/wrath/docs/unite", CSS)
    check("an oversized file is not served", st == 404)
finally:
    os.environ.pop("WU_DOCS_DIR", None)
    shutil.rmtree(tmp, ignore_errors=True)

# ---------------------------------------------------------------- 5. unknown pages are 404
for p in ("/wrath/docs/nope", "/wrath/docs/index.md", "/wrath/docs/INDEX", "/wrath/docs/../wrath_portal",
          "/wrath/docs/mods/extra", "/wrath/docs/%2e%2e", "/wrath/docs/", "/wrath/docs/hosting.md", "/wrath/docs/" + "a" * 500):
    st, b = d.page(p, CSS)
    check(f"404: {p[:40]}", st == 404 and b"Not found" in b)
check("match: only /wrath/docs and below", d.match("/wrath/docs") and d.match("/wrath/docs/mods")
      and not d.match("/wrath/docsx") and not d.match("/wrath"))

# ---------------------------------------------------------------- 6. no banned words
for n in names:
    src = open(os.path.join(DOCS_DIR, n + ".md"), encoding="utf-8").read()
    hits = BANNED.findall(src) + BANNED.findall(visible(pages[n]))
    check(f"{n}: no game-brand names", not hits, hits)
hits = BANNED.findall(open(DOCS_PY, encoding="utf-8").read())
check("docs.py: no game-brand names", not hits, hits)

# ---------------------------------------------------------------- 7. every relative link resolves
heads_of = {n: {h[1] for h in d.load(n)[1]} for n in names}
LOCAL_OK = ("/wrath", "/wrath/realms", "/wrath/mods", "/wrath/modes", "/wrath/armory", "/wrath/leyline", "/wrath/docs", "/wrath/start", "/wrath/download", "/wrath/mobile", "/wrath/solo",
            "/wrath/leaderboards", "/wrath/survivors", "/wrath/key")
for n in names:
    src = open(os.path.join(DOCS_DIR, n + ".md"), encoding="utf-8").read()
    bad = []
    for url in d.links_in(src):
        if url.startswith("https://"):
            if d.resolve(url) is None: bad.append(url)
            continue
        if url.startswith("/"):
            if d.resolve(url) is None or url.split("#")[0].split("?")[0] not in LOCAL_OK: bad.append(url)
            continue
        if url.startswith("#"):
            if url[1:] not in heads_of[n]: bad.append(url)
            continue
        m = re.match(r"^([a-z0-9-]+)\.md(?:#([a-z0-9-]+))?$", url)
        if not m or m.group(1) not in heads_of or (m.group(2) and m.group(2) not in heads_of[m.group(1)]):
            bad.append(url)
    check(f"{n}: every link resolves", not bad, bad)
    rendered = re.findall(r'href="(/wrath/docs[^"]*)"', pages[n])
    broken = []
    for h in rendered:
        path, _, anchor = h.partition("#")
        target = "index" if path == "/wrath/docs" else path[len("/wrath/docs/"):]
        if target not in heads_of or (anchor and anchor not in heads_of[target]):
            broken.append(h)
    check(f"{n}: every rendered docs href points at a page and heading", not broken, broken)
    links_md = len([u for u in d.links_in(d.gated(src))])   # what the site shows: switched-off blocks dropped
    links_html = len(re.findall(r"<a href=", pages[n].split("<article", 1)[1]))
    check(f"{n}: no link dropped", links_html >= links_md, (links_md, links_html))

# ---------------------------------------------------------------- 8. the portal route
os.environ.update(SOAP_USER="WUSOAP", SOAP_PASS="x", AC_SOAP_URL="http://127.0.0.1:9/", PORTAL_URL="http://127.0.0.1:9",
                  WU_STREAM="0", STREAM_HOST="wrath.example", WU_RELAY_LISTING="http://127.0.0.1:9/api/listing/realms.json")
pspec = importlib.util.spec_from_file_location("wp_docs", PORTAL)
wp = importlib.util.module_from_spec(pspec); pspec.loader.exec_module(wp)
check("portal: docs.py loaded", wp.docs is not None)
srv = ThreadingHTTPServer(("127.0.0.1", 0), wp.PageHandler)
threading.Thread(target=srv.serve_forever, daemon=True).start()
def get(path):
    c = http.client.HTTPConnection("127.0.0.1", srv.server_address[1], timeout=10)
    c.request("GET", path)
    r = c.getresponse()
    return r.status, r.read(), dict(r.getheaders())
try:
    st, b, h = get("/wrath/docs")
    check("portal: GET /wrath/docs 200 in the Leyline look", st == 200 and b"ld-toc" in b and b"leyline-bg.webp" in b, st)
    check("portal: no scripts allowed on the page", "script-src 'none'" in h.get("Content-Security-Policy", ""))
    p = b.decode()
    nav = re.search(r'<nav class="ly-nav" id="ly-site-nav".*?</nav>', p, re.S)
    check("portal: the shared site nav, once, and no nav of the docs' own",
          nav and p.count('<nav class="ly-nav"') == 1 and 'class="grp"' not in p)
    check("portal: Docs in the shared nav, marked current", nav and re.search(
          r'<a href="/wrath/docs" class="on" aria-current="page">Docs</a>', nav.group(0)), nav and nav.group(0)[:300])
    check("portal: the shared footer and the skip link", '<footer class="ly-foot">' in p and 'id="main"' in p
          and 'href="#main"' in p)
    check("portal: the docs' table of contents kept", 'aria-label="Documentation"' in p)
    st, b, _ = get("/wrath/realms")
    check("portal: Docs is in the nav on the other pages too", b'<a href="/wrath/docs">Docs</a>' in b)
    st, b, _ = get("/wrath/docs/hosting/")
    check("portal: GET /wrath/docs/hosting/ 200", st == 200 and b"leyline host" in b, st)
    st, b, _ = get("/wrath/docs/cross-server?x=1")
    check("portal: a query string is ignored", st == 200, st)
    st, _, _ = get("/wrath/docs/nope")
    check("portal: unknown page 404", st == 404, st)
    st, _, _ = get("/wrath/docs/..%2fwrath_portal.py")
    check("portal: path tricks 404", st == 404, st)
    # the hub's front door on: the docs in the hub's frame (side menu, Docs marked, its tokens), no old bar
    os.environ["WU_HUB_FRONT"] = "1"
    st, b, h = get("/wrath/docs/hosting")
    p = b.decode()
    check("portal, hub frame: the docs page in the hub's side menu with Docs marked, no old nav or footer",
          st == 200 and '<header class="hb-top">' in p and '<a class="hb-ni on" href="/wrath/docs" aria-current="page"' in p
          and 'class="ly-nav"' not in p and 'class="ly-foot"' not in p and 'class="hb-foot"' in p, st)
    check("portal, hub frame: the contents, the page and the docs' hub tokens (no painted art)",
          'aria-label="Documentation"' in p and '<article class="ld-doc">' in p and d.DOCS_HUB_CSS in p
          and "leyline-bg.webp" not in p and "leyline host" in p)
    check("portal, hub frame: still no script", "<script" not in p and "script-src 'none'" in h.get("Content-Security-Policy", ""))
    check("portal, hub frame: no game-brand names", not BANNED.search(visible(p)))
    st, b, h = get("/wrath/docs/search?q=friend+code")
    p = b.decode()
    check("portal, search: 200 in the hub frame, its script allowed by nonce, may fetch this site only",
          st == 200 and "/wrath/docs/friends" in p and re.search(r"script-src 'nonce-[^']+'", h.get("Content-Security-Policy", ""))
          and "connect-src 'self'" in h.get("Content-Security-Policy", "") and p.count("<script") == 1, (st, h.get("Content-Security-Policy")))
    st, b, h = get("/wrath/docs/search.json")
    check("portal, search.json: JSON, public, short cache", st == 200 and h.get("Content-Type", "").startswith("application/json")
          and "max-age" in h.get("Cache-Control", "") and b'"sections"' in b, (st, h.get("Content-Type")))
    os.environ["WU_HUB_FRONT"] = "0"
finally:
    srv.shutdown()

# ---------------------------------------------------------------- 8a. groups, the phone toggle, switches, search (audit 12 Nov)
grouped = [n for _g, ns in d.GROUPS for n in ns]
check("groups: every page in exactly one group", sorted(grouped) == sorted(names) and len(grouped) == len(set(grouped)),
      set(names) ^ set(grouped))
pg = pages["play"]
check("groups: the contents show the group names in order", [m for m in re.findall(r'<span class="ld-gh">([^<]+)</span>', pg)]
      == [g for g, _ in d.GROUPS])
check("phone: the contents fold behind All docs (a checkbox and its label, no script), the current page named",
      '<input type="checkbox" id="ld-toc-t" class="ld-toc-t"><label for="ld-toc-t" class="ld-toc-b"><span>All docs</span> <b>Play</b></label>' in pg
      and ".ld-toc-t:checked~.ld-toc-in{display:block}" in d.DOCS_HUB_CSS and ".ld-toc-in{display:none" in d.DOCS_HUB_CSS
      and ".ld-toc-in{display:none" in d.DOCS_CSS)
check("search box on every page: a plain GET form to /wrath/docs/search", all(
      '<form class="ld-find" role="search" action="/wrath/docs/search" method="get">' in pages[n] for n in names))
os.environ["SINGLE_PLAYER_PUBLIC"] = "0"
gt = "a\n<!-- if single_player -->\nSP row\n<!-- end if -->\n<!-- if not single_player -->\nnot yet\n<!-- end if -->\nb\n"
check("switches: a block shows only while its switch is on (markers never shown)", d.gated(gt) == "a\nnot yet\nb\n", d.gated(gt))
os.environ["SINGLE_PLAYER_PUBLIC"] = "1"
check("switches: on", d.gated(gt) == "a\nSP row\nb\n", d.gated(gt))
on_page = d.page("/wrath/docs")[1].decode()
os.environ["SINGLE_PLAYER_PUBLIC"] = "0"
off_page = d.page("/wrath/docs")[1].decode()
check("overview: the Single player row only with SINGLE_PLAYER_PUBLIC=1 (the site_pages switch)",
      'Single player: your own world' in on_page and 'Single player: your own world' not in off_page and "<!--" not in off_page)
check("overview: Friends built (not planned), Leyline Solo, Boss Rush, leaderboards, phone, agents rows",
      all(w in off_page for w in ("Friends: friend codes", "Leyline Solo: the first-era game", "Boss Rush (instant boss fights",
                                  "Leaderboards for Boss Rush and Duels", "Leyline on your phone", "Agents: your own AI assistant"))
      and "Friends across realms" not in off_page)
check("overview: a new player starts at Getting started", '<li>New player: <a href="/wrath/docs/getting-started">Getting started</a>' in off_page)
os.environ["WU_LEYLINE_DIR"] = tempfile.mkdtemp(prefix="wu-docs-flags-")   # no flags.json: every flag off (the default)
bn = d.page("/wrath/docs/be-a-node")[1].decode()
check("be a node: says Not open yet while the be_a_node flag is off", "Not open yet." in bn and "Built, not open yet" in d.page("/wrath/docs")[1].decode())
check("hero key: What is a Hero Key? and Lost your key?", 'id="what-is-a-hero-key"' in pages["hero-key"] and 'id="lost-your-key"' in pages["hero-key"]
      and "Make a new key" in pages["hero-key"])
check("friends: its own page, with the fixes", ">Friends</h1>" in pages["friends"] and 'id="when-something-goes-wrong"' in pages["friends"])
check("no old name in the docs prose (cross-server's status format, single player's button)",
      not re.search(r"(?i)openvanilla|open vanilla", visible(pages["cross-server"]) + visible(pages["single-player"])))
idx = d.search_index()
check("search index: every page's sections, with title, group, heading, anchor, text", {e["p"] for e in idx} == set(names)
      and all(set(e) == {"p", "t", "g", "h", "a", "x"} for e in idx) and len(idx) > 100, len(idx))
hits = d.search("lost key")
check("search: 'lost key' finds Hero Key's Lost your key? first", hits and hits[0]["url"] == "/wrath/docs/hero-key#lost-your-key", hits[:2])
hits = d.search("friend code")
check("search: 'friend code' finds the Friends page", hits and hits[0]["url"].startswith("/wrath/docs/friends"), hits[:2])
check("search: nothing for nonsense, nothing for an empty query", d.search("zzqqxx") == [] and d.search("") == [] and d.search("  ") == [])
sp = d.page("/wrath/docs/search", query={"q": ["lost <b>key"]})[1].decode()
check("search page without script: the results drawn on the server, the query escaped, marked",
      "<h1>Search the docs</h1>" in sp and 'href="/wrath/docs/hero-key#lost-your-key"' in sp and "<mark>" in sp
      and "&lt;b&gt;" in sp and "<b>key" not in sp.split("<article", 1)[1].split("ld-hits")[0] and "<script" not in sp)
sp2 = d.page("/wrath/docs/search", query={"q": ["port"]}, nonce="abc")[1].decode()
check("search page with a nonce: its one script, under the nonce, building results with textContent only",
      sp2.count("<script") == 1 and '<script nonce="abc">' in sp2 and "innerHTML" not in d.SEARCH_JS
      and "/wrath/docs/search.json" in d.SEARCH_JS)
import json as _j
sj = _j.loads(d.page("/wrath/docs/search.json")[1])
check("search.json: the same index", sj.get("format") == 1 and len(sj.get("sections", [])) == len(idx))

# ---------------------------------------------------------------- 8b. no game version in a sentence
# Owner rule: no client version numbers in prose; a guide that must name the game writes {{v:3.3.5a}}, shown as the
# version chip. The same rule as the release audit's (tools/audit/common.py VERSION, tools/audit/web.py visible_lines):
# sentences of five words or more, outside code and outside the chip.
VERSION = re.compile(r"\b(?:3\.3\.5a?|1\.12(?:\.[0-9])?|2\.4\.3|[0-9]\.[0-9]{1,2}\.[0-9][a-z]?|12340|5875|8606|15595|18414)\b")
def sentences(page):
    t = re.sub(r"(?is)<(script|style|code|pre|kbd|textarea|svg)\b.*?</\1>", " ", page)
    t = re.sub(r'(?is)<(span|b|small|em|i|sup)\b[^>]*class="[^"]*\b(?:chip|ver|version|badge|tag|pill)\b[^"]*"[^>]*>.*?</\1>', " ", t)
    t = re.sub(r"(?i)<br\s*/?>|</(?:p|li|h[1-6]|div|td|th|dt|dd|section|article|header|footer|figcaption|label|button|a)>", "\n", t)
    t = html.unescape(re.sub(r"<[^>]+>", " ", t))
    return [re.sub(r"\s+", " ", x).strip() for x in t.split("\n") if x.strip()]
chip = d.inline("needs {{v:3.3.5a (12340)}} and {{v:<b>}}")
check("{{v:...}} is the version chip, escaped, and nothing else is", chip.startswith('needs <span class="ver" title="Game version">3.3.5a (12340)</span>')
      and "<b>" not in chip, chip)
in_prose = []
for n in names:
    st, body = d.page("/wrath/docs" + ("" if n == "index" else "/" + n))
    in_prose += [f"{n}: {l[:90]}" for l in sentences(body.decode()) if len(l.split()) >= 5 and VERSION.search(l)]
check("no game version or build number in a guide sentence (only in the chip or in code)", not in_prose, in_prose[:5])
check("the guides that name the game use the chip", sum(open(os.path.join(DOCS_DIR, f + ".md"), encoding="utf-8").read().count("{{v:") for f in names) >= 20)

# ---------------------------------------------------------------- 9. shipped with the sign-in step
fl = open(os.path.join(STREAM, "fastloop.sh"), encoding="utf-8").read()
check("fastloop.sh: installs docs.py and docs/leyline, backs them up",
      'install -m 644 docs.py "$WU/portal/docs.py"' in fl and 'docs/leyline/*.md "$WU/portal/docs/leyline/"' in fl
      and '"$BK/docs.py"' in fl and 'cp -a "$BK/docs" "$WU/portal/docs"' in fl)
check("fastloop.sh: checks /wrath/docs", "/wrath/docs" in fl)
check("fastloop.sh: bash syntax", subprocess.run(["bash", "-n", os.path.join(STREAM, "fastloop.sh")]).returncode == 0)
bat = open(os.path.join(STREAM, "Update sign-in and warm-up.bat"), encoding="utf-8").read()
check("sign-in bat: packs docs.py and the pages", "%DOCS%" in bat and "-C .. docs/leyline" in bat
      and re.search(r"\$\(ls [^)]*\bdocs\.py\b[^)]*2>/dev/null\)", bat) is not None)
check("docs.py: finds the pages beside itself on the server", 'os.path.join(HERE, "docs", "leyline")' in open(DOCS_PY).read())

print(f"\n{passed}/{passed + failed} passed")
sys.exit(1 if failed else 0)
