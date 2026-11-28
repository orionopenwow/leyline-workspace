//! Chaos tests: "nothing breaks when any one place disappears" (docs/RESILIENCE.md, "When a place disappears").
//!
//! One machine, one process, no network: every web address goes through a fake `fetch` that knows which *places*
//! are down. The places are the website (both names), GitHub (the repo, its raw files, its API and releases),
//! Codeberg (the mirror and its Pages), the relays and community peers, and the DHT (its cached pointers and
//! lookups). The things that must keep working are the realm list, updates, friends and joins. Each test takes one
//! place away (or all the relays, or forges half of what arrives) and checks they still work, with the same code the
//! app uses (`mesh::gather_all`, `releaselog::sync`, `update::sources` / `candidates` / `verify_any`,
//! `gossip::take`, `link::plan`).
//!
//! The CI gate is named "site and relays off" (tools/github-workflows/leyline-launcher.yml runs
//! `cargo test --no-default-features --lib chaos::`); `site_and_relays_off` below is its headline test.
//! What these do NOT prove: anything between two real PCs or over the real internet (docs/smoke/).

use crate::p2p::{gossip, link, mesh};
use crate::releaselog;
use crate::update;
use ring::signature::{Ed25519KeyPair, KeyPair};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};
use std::net::SocketAddr;
use std::path::Path;

// ------------------------------------------------------------------------------------------------ the places

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Place {
    Site,
    GitHub,
    Codeberg,
    Relays,
    Mirror,
    Dht,
}

fn place_of(url: &str) -> Place {
    let host = url.split("://").nth(1).unwrap_or("").split(['/', ':', '?']).next().unwrap_or("").to_ascii_lowercase();
    match host.as_str() {
        "leylinelauncher.com" | "www.leylinelauncher.com" | "play.openvanilla.app" => Place::Site,
        "github.com" | "raw.githubusercontent.com" | "api.github.com" | "objects.githubusercontent.com" => Place::GitHub,
        h if h == "codeberg.org" || h.ends_with(".codeberg.page") => Place::Codeberg,
        h if h.starts_with("relay") || h.starts_with("peer") => Place::Relays,
        h if h.starts_with("dht-pointer") => Place::Dht,
        _ => Place::Mirror,
    }
}

/// The internet in a box: documents by address, and the places that are down.
#[derive(Default, Clone)]
struct World {
    docs: BTreeMap<String, Vec<u8>>,
    down: HashSet<Place>,
}

impl World {
    fn put(&mut self, url: &str, v: &Value) {
        self.docs.insert(url.to_string(), v.to_string().into_bytes());
    }
    fn put_bytes(&mut self, url: &str, b: Vec<u8>) {
        self.docs.insert(url.to_string(), b);
    }
    fn get(&self, url: &str) -> Result<Vec<u8>, String> {
        let base = url.split("?from=").next().unwrap_or(url);
        if self.down.contains(&place_of(url)) {
            return Err(format!("{base}: unreachable"));
        }
        self.docs.get(url).or_else(|| self.docs.get(base)).cloned().ok_or_else(|| format!("{base}: 404"))
    }
    fn json(&self, url: &str) -> Result<Value, String> {
        self.get(url).and_then(|b| serde_json::from_slice(&b).map_err(|e| e.to_string()))
    }
    fn without(&self, p: &[Place]) -> World {
        let mut w = self.clone();
        w.down.extend(p.iter().copied());
        w
    }
}

// ------------------------------------------------------------------------------------------------ signed things

struct Key(Ed25519KeyPair);
impl Key {
    fn new(seed: u8) -> Key {
        Key(Ed25519KeyPair::from_seed_unchecked(&[seed; 32]).unwrap())
    }
    fn pubhex(&self) -> String {
        crate::net::hex(self.0.public_key().as_ref())
    }
    fn sign(&self, ctx: &str, doc: &Value) -> String {
        crate::net::hex(self.0.sign(format!("{ctx}\n{}", crate::p2p::flags::canonical(doc)).as_bytes()).as_ref())
    }
    /// A realm's own signed listing heartbeat (the mesh's realm record).
    fn realm(&self, name: &str, now: u64) -> Value {
        let beat = json!({"v": 1, "realm_id": mesh::realm_id(self.0.public_key().as_ref()), "pubkey": self.pubhex(), "seq": now, "ts": now,
            "relay": "relay.example.org", "record": {"name": name}, "status": {"online": true, "players": 3}});
        json!({"kind": "realm", "sig": self.sign("wu-listing-heartbeat-v1", &beat), "beat": beat, "endpoints": []})
    }
}

/// The same record with its name changed after signing: what a forger hands on.
fn forged(rec: &Value, name: &str) -> Value {
    let mut f = rec.clone();
    f["beat"]["record"]["name"] = json!(name);
    f
}

fn names(m: &mesh::Merged) -> Vec<String> {
    let mut v: Vec<String> = m.realms().filter_map(|r| r["beat"]["record"]["name"].as_str().map(String::from)).collect();
    v.sort();
    v
}

const MIRROR: &str = "https://mirror.example.org/r/";
const PEER: &str = "https://peer1.example.net";

/// Everything the network publishes, at every place, when nothing is down: the realm records at each mesh mirror
/// (site, GitHub raw, Codeberg Pages) and at a community peer; a release log naming a mirror for Leyline 0.9.0 at
/// GitHub's release, its Codeberg copy and the peer; the update itself at GitHub and at that mirror.
struct Net {
    world: World,
    realms: Vec<Value>,
    log_key: String,
}

fn net(now: u64) -> Net {
    let mut w = World::default();
    let realms: Vec<Value> = (1..=3u8).map(|i| Key::new(i).realm(&format!("Realm {i}"), now)).collect();
    let snap = json!({"v": 1, "records": realms});
    for m in mesh::mirrors() {
        w.put(&m, &snap);
    }
    w.put(&mesh::snapshot_url(PEER), &snap);
    // the update: the same signed bundle at GitHub and at the mirror the release log names
    let gh_manifest = update::tests::mirror_manifest(update::DOWNLOAD_PREFIX, "0.9.0", update::tests::TEST_SIG_GOOD);
    let mirror_manifest = update::tests::mirror_manifest(MIRROR, "0.9.0", update::tests::TEST_SIG_GOOD);
    w.put_bytes(&format!("{}launcher-v0.9.0/latest.json", update::DOWNLOAD_PREFIX), gh_manifest);
    w.put_bytes(&format!("{MIRROR}launcher-v0.9.0/latest.json"), mirror_manifest.clone());
    for base in [update::DOWNLOAD_PREFIX, MIRROR] {
        w.put_bytes(&format!("{base}launcher-v0.9.0/Leyline_0.9.0_amd64.AppImage"), update::tests::bundle());
        w.put_bytes(&format!("{base}launcher-v0.9.0/Leyline_0.9.0_x64-setup.exe"), update::tests::bundle());
    }
    // the release log (signed by the release key; here the dev test key) naming the mirror and the manifest's sha256
    let seed = releaselog::tests::DEV_TEST_SEED;
    let mut log = json!({"format": 1, "key": releaselog::tests::pub_hex(seed), "entries": []});
    log = releaselog::tests::append(&log, seed, "launcher", "Leyline", "0.9.0",
        json!([{"name": "Leyline_0.9.0_x64-setup.exe", "size": update::tests::bundle().len(), "sha256": crate::net::hex(&Sha256::digest(update::tests::bundle()))},
               {"name": "latest.json", "size": mirror_manifest.len(), "sha256": crate::net::hex(&Sha256::digest(&mirror_manifest))}]),
        json!({"mirrors": [MIRROR]}));
    for u in &crate::branding::get().release_log.urls {
        w.put(u, &log);
    }
    w.put(&format!("{PEER}/api/mesh/chain"), &json!({"key": log["key"], "entries": log["entries"]}));
    Net { world: w, realms, log_key: releaselog::tests::pub_hex(seed) }
}

/// This PC's cached community peer (what `mesh::learn_peers` keeps), so the peer is one of the places asked.
fn knows_peer(app: &Path) {
    std::fs::create_dir_all(app.join("cache")).unwrap();
    std::fs::write(mesh::peers_path(app), json!({"peers": [PEER]}).to_string()).unwrap();
}

// ------------------------------------------------------------------------------------------------ the four things

/// The realm list, as the app builds it with no server of ours (`mesh::gather_all`: gossip store, mirrors, peers,
/// DHT pointers). The names it shows.
fn realm_list(app: &Path, w: &World, now: u64) -> Vec<String> {
    let fetch = |u: &str| w.json(u);
    mesh::gather_all(app, &[], &mesh::mirrors(), &fetch, now).map(|m| names(&m)).unwrap_or_default()
}

/// The update, as the app finds it: GitHub's release check (or nothing when GitHub is down), the mirrors, the release
/// log's mirrors (the log refreshed first from its addresses and peers); the download checked by the updater keys.
/// The version installed, or why not.
fn update_found(app: &Path, w: &World, log_key: &str) -> Result<String, String> {
    let fetch_json = |u: &str| w.json(u);
    let mut srcs: Vec<String> = crate::branding::get().release_log.urls.clone();
    srcs.extend(mesh::load_peers(app).iter().map(|p| format!("{p}/api/mesh/chain?from=")));
    releaselog::sync(app, log_key, &srcs, &fetch_json);
    let log = releaselog::load(app, log_key);
    let gh_up = !w.down.contains(&Place::GitHub);
    let info = update::UpdateInfo {
        current: "0.3.1".into(),
        newer: gh_up,
        latest: gh_up.then(|| "0.9.0".into()),
        manifest_url: gh_up.then(|| format!("{}launcher-v0.9.0/latest.json", update::DOWNLOAD_PREFIX)),
        ..Default::default()
    };
    let srcs = update::sources(&info, &crate::branding::get().updates.mirrors, Some(&log));
    let (cands, notes) = update::candidates(&srcs, "0.3.1", "linux-x86_64", &|u| w.get(u));
    let keys = update::updater_keys_from(&update::built_in_pubkey(), &[update::tests::TEST_PUB.to_string()]);
    let r = update::first_good(&cands, |c| {
        let a = update::asset_for(&c.manifest, "linux-x86_64").ok_or_else(|| "no download".to_string())?;
        update::verify_any(&keys, &w.get(&a.url)?, &a.signature).map(|_| c.manifest.version.clone())
    });
    r.map(|(_, v)| v).map_err(|e| format!("{e:?} {notes:?}"))
}

/// A friend's launcher, reached by key: the ways tried in order, from what this PC learned without the DHT or any
/// relay (their presence on the same network; a friend both know online). Returns the ways planned.
fn friend_ways(lan_seen: bool, dht: &dyn link::Lookup, community: Vec<[u8; 32]>) -> Vec<link::Way> {
    let target = [7u8; 32];
    let mut h = link::Hints::default();
    h.add(dht.lookup(&target));                                       // the DHT (maybe down: nothing)
    if lan_seen {
        let a: SocketAddr = "192.168.1.20:41820".parse().unwrap();   // the LAN beacon / presence
        h.add([link::Hint::Device(target), link::Hint::Ip(a)]);
    }
    h.friends = vec![[9u8; 32]];                                      // a friend both know, online
    h.community = community;
    link::plan(&target, &h, &link::LinkSettings::default()).0.into_iter().map(|s| s.way).collect()
}

/// A join from an invite: the link carries the host's keys, so nothing is looked up on the site or a relay.
fn join_ways(invite: &str, lan: Option<SocketAddr>) -> Result<Vec<link::Way>, String> {
    let host = link::key_in(invite).ok_or("no host key in the invite")?;
    let dev = link::device_in(invite).ok_or("no device key in the invite")?;
    let mut h = link::Hints::default();
    h.add([link::Hint::Device(dev)]);
    if let Some(a) = lan {
        h.add([link::Hint::Ip(a)]);
    }
    h.finder = true; // it can look the device up itself (DHT, or the transport's own lookup)
    Ok(link::plan(&host, &h, &link::LinkSettings::default()).0.into_iter().map(|s| s.way).collect())
}

fn invite() -> String {
    link::with_key("https://leylinelauncher.com/join/abc#k", &"11".repeat(32), &"22".repeat(32))
}

// ------------------------------------------------------------------------------------------------ the tests

/// The headline gate: the website and every relay off at once. The realm list comes from GitHub's raw copy and
/// Codeberg Pages, the update from GitHub, friends and joins on the same network or direct.
#[test]
fn site_and_relays_off() {
    let now = mesh::now_secs();
    let app = tempfile::tempdir().unwrap();
    knows_peer(app.path());
    let n = net(now);
    let w = n.world.without(&[Place::Site, Place::Relays]);
    assert_eq!(realm_list(app.path(), &w, now), ["Realm 1", "Realm 2", "Realm 3"], "realm list");
    assert_eq!(update_found(app.path(), &w, &n.log_key).as_deref(), Ok("0.9.0"), "updates");
    let ways = friend_ways(true, &link::NoLookup, vec![]);
    assert_eq!(ways.first(), Some(&link::Way::SameNetwork), "friends: {ways:?}");
    assert!(!ways.contains(&link::Way::Community), "no relay is needed");
    let j = join_ways(&invite(), Some("192.168.1.30:41820".parse().unwrap())).unwrap();
    assert_eq!(&j[..2], &[link::Way::SameNetwork, link::Way::Direct], "joins: {j:?}");
}

/// (a) The website unreachable: realm list from the other mirrors and peers; updates from GitHub.
#[test]
fn the_site_unreachable() {
    let now = mesh::now_secs();
    let app = tempfile::tempdir().unwrap();
    knows_peer(app.path());
    let n = net(now);
    let w = n.world.without(&[Place::Site]);
    assert_eq!(realm_list(app.path(), &w, now).len(), 3);
    assert_eq!(update_found(app.path(), &w, &n.log_key).as_deref(), Ok("0.9.0"));
    assert!(join_ways(&invite(), None).unwrap().contains(&link::Way::Direct), "an invite needs no site");
}

/// (b) GitHub unreachable: the signed release log comes from its Codeberg copy or a peer, and names a mirror that
/// serves the update; the realm list from the site, Codeberg and peers.
#[test]
fn github_unreachable() {
    let now = mesh::now_secs();
    let n = net(now);
    let w = n.world.without(&[Place::GitHub, Place::Site]);
    // the log from Codeberg (no peer known, the site down too)
    let app = tempfile::tempdir().unwrap();
    assert_eq!(update_found(app.path(), &w, &n.log_key).as_deref(), Ok("0.9.0"), "from the Codeberg copy");
    assert_eq!(realm_list(app.path(), &w, now).len(), 3);
    // Codeberg down too: a peer hands the log on
    let w = w.without(&[Place::Codeberg, Place::Site]);
    let app = tempfile::tempdir().unwrap();
    knows_peer(app.path());
    assert_eq!(update_found(app.path(), &w, &n.log_key).as_deref(), Ok("0.9.0"), "from a peer");
    // and a friend's gossip hands on the log's tail with no web place at all
    let friend = tempfile::tempdir().unwrap();
    knows_peer(friend.path());
    let full = n.world.clone();
    update_found(friend.path(), &full, &n.log_key).unwrap();
    let tail = gossip::chain_tail(&releaselog::load(friend.path(), &n.log_key), 4000).unwrap();
    let me = tempfile::tempdir().unwrap();
    assert!(gossip::take_chain(me.path(), &n.log_key, &tail), "the tail from a friend");
    assert_eq!(releaselog::load(me.path(), &n.log_key).len(), 1);
}

/// (c) The DHT unreachable: the realm list from mirrors and friends' gossip; a friend found by their presence.
#[test]
fn the_dht_unreachable() {
    let now = mesh::now_secs();
    let n = net(now);
    // every web place down but one mirror, and the DHT gives nothing
    let w = n.world.without(&[Place::Dht, Place::Site, Place::GitHub, Place::Relays]);
    let app = tempfile::tempdir().unwrap();
    assert_eq!(realm_list(app.path(), &w, now).len(), 3, "Codeberg's copy alone");
    // nothing on the web at all: a friend's gossip
    let none = n.world.without(&[Place::Dht, Place::Site, Place::GitHub, Place::Relays, Place::Codeberg, Place::Mirror]);
    let (friend, me) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut m = mesh::Merged::new();
    for r in &n.realms {
        m.offer(r, now, &[]);
    }
    gossip::save_store(friend.path(), &m);
    let body = gossip::body(friend.path(), now);
    gossip::take(me.path(), "friend-c", &body, now).unwrap();
    assert_eq!(realm_list(me.path(), &none, now).len(), 3, "from the gossip store");
    let ways = friend_ways(true, &link::NoLookup, vec![]);
    assert_eq!(ways[0], link::Way::SameNetwork);
    assert!(ways.contains(&link::Way::Friend), "a friend both know: {ways:?}");
}

/// (d) Every relay gone: no community relay, no hole-punch helper, no seed. Friends and joins go same network,
/// direct, or through a friend both know; the realm list and updates come from the mirrors.
#[test]
fn every_relay_gone() {
    let now = mesh::now_secs();
    let n = net(now);
    let app = tempfile::tempdir().unwrap();
    knows_peer(app.path());
    let w = n.world.without(&[Place::Relays]);
    assert_eq!(realm_list(app.path(), &w, now).len(), 3);
    assert_eq!(update_found(app.path(), &w, &n.log_key).as_deref(), Ok("0.9.0"));
    let ways = friend_ways(true, &link::NoLookup, vec![]);
    assert_eq!(ways, [link::Way::SameNetwork, link::Way::Friend], "no relay way at all: {ways:?}");
    assert_eq!(join_ways(&invite(), None).unwrap(), [link::Way::Direct], "a join from an invite goes direct");
    assert!(mesh::seeds().is_empty(), "no seed relay of ours is asked");
}

/// (e) Half of everything forged: each source mixes real records with changed ones, a forged release log (another
/// key) and a forged update (another key's signature) sit beside the real ones. Every forgery is refused, every real
/// one is kept.
#[test]
fn half_the_records_forged_are_all_refused() {
    let now = mesh::now_secs();
    let mut n = net(now);
    let fakes: Vec<Value> = n.realms.iter().map(|r| forged(r, "Free Gold Here")).collect();
    let impostor = Key::new(99);
    let mut stolen = Key::new(1).realm("Realm 1", now);   // a real realm's record, re-signed by someone else
    stolen["sig"] = json!(impostor.sign("wu-listing-heartbeat-v1", &stolen["beat"]));
    let mut mixed: Vec<Value> = n.realms.clone();
    mixed.extend(fakes);
    mixed.push(stolen);
    for m in mesh::mirrors() {
        n.world.put(&m, &json!({"v": 1, "records": mixed}));
    }
    let app = tempfile::tempdir().unwrap();
    let fetch = |u: &str| n.world.json(u);
    let m = mesh::gather_all(app.path(), &[], &mesh::mirrors(), &fetch, now).unwrap();
    assert_eq!(names(&m), ["Realm 1", "Realm 2", "Realm 3"]);
    assert!(m.refused >= 4, "every forgery counted as refused: {}", m.refused);
    // gossip: the same mix from a "friend"
    let me = tempfile::tempdir().unwrap();
    let t = gossip::take(me.path(), "friend-e", &json!({"recs": mixed}), now).unwrap();
    assert_eq!((t.new, t.refused), (3, 4));
    // a release log signed by another key at one address, the real one at another: only the real one is kept
    let other = b"some-one-else-who-has-no-the-key";
    let fake_log = releaselog::tests::launcher_chain(other, &["9.9.9", "9.9.10"], "https://evil.example.com/r/");
    let urls = crate::branding::get().release_log.urls.clone();
    n.world.put(&urls[0], &fake_log);
    let mut tampered = n.world.json(&urls[1]).unwrap();
    tampered["entries"][0]["entry"] = json!(tampered["entries"][0]["entry"].as_str().unwrap().replace("0.9.0", "9.0.0"));
    n.world.put(&urls[1], &tampered);
    let app = tempfile::tempdir().unwrap();
    assert_eq!(update_found(app.path(), &n.world, &n.log_key).as_deref(), Ok("0.9.0"), "the real log and the real update");
    assert_eq!(releaselog::load(app.path(), &n.log_key).len(), 1);
    // an update signed by another key, at GitHub and the mirror: never installed
    let bad = update::tests::mirror_manifest(MIRROR, "0.9.0", update::tests::TEST_SIG_BAD);
    n.world.put_bytes(&format!("{MIRROR}launcher-v0.9.0/latest.json"), bad.clone());
    n.world.put_bytes(&format!("{}launcher-v0.9.0/latest.json", update::DOWNLOAD_PREFIX),
        update::tests::mirror_manifest(update::DOWNLOAD_PREFIX, "0.9.0", update::tests::TEST_SIG_BAD));
    let app = tempfile::tempdir().unwrap();
    assert!(update_found(app.path(), &n.world, &n.log_key).is_err(), "a forged update is refused everywhere");
    // a forged council block (one real member, one outsider) blocks nothing
    let (c1, c2, c3, out) = (Key::new(31), Key::new(32), Key::new(33), Key::new(34));
    let council = vec![c1.pubhex(), c2.pubhex(), c3.pubhex()];
    let target = format!("r-{}", n.realms[0]["beat"]["realm_id"].as_str().unwrap());
    let b = json!({"v": 1, "council": 1, "target": target, "reason": "spam", "ts": now, "expires": now + 3600});
    let block = json!({"kind": "block", "block": b, "sigs": [{"key": c1.pubhex(), "sig": c1.sign("leyline-mesh-council-block-v1", &b)},
                                                           {"key": out.pubhex(), "sig": out.sign("leyline-mesh-council-block-v1", &b)}]});
    let mut mm = mesh::Merged { council, ..Default::default() };
    for r in &n.realms {
        mm.offer(r, now, &[]);
    }
    assert!(!mm.offer(&block, now, &[]));
    assert_eq!(mm.realms().count(), 3, "the forged block hid nothing");
    let _ = (c2, c3);
}

/// The control: with every place gone and nothing held, nothing is made up (so the tests above prove the fallbacks,
/// not the fake web).
#[test]
fn with_every_place_gone_nothing_is_made_up() {
    let now = mesh::now_secs();
    let n = net(now);
    let all = [Place::Site, Place::GitHub, Place::Codeberg, Place::Relays, Place::Mirror, Place::Dht];
    let w = n.world.without(&all);
    let app = tempfile::tempdir().unwrap();
    knows_peer(app.path());
    assert!(realm_list(app.path(), &w, now).is_empty());
    assert!(update_found(app.path(), &w, &n.log_key).is_err());
    let ways = friend_ways(false, &link::NoLookup, vec![]);
    assert_eq!(ways, [link::Way::Friend], "only a friend both know is left: {ways:?}");
    // and each place really is asked: with only the mirror the log names, the update still comes
    let only_mirror = n.world.without(&[Place::Site, Place::Codeberg, Place::Relays, Place::Dht]);
    let app = tempfile::tempdir().unwrap();
    assert_eq!(update_found(app.path(), &only_mirror, &n.log_key).as_deref(), Ok("0.9.0"));
}
