//! Relays anyone can find (docs/leyline/run-a-relay.md, docs/leyline/network.md "Relays"): the cards relays sign,
//! where launchers learn them, and which ones this launcher uses. The rules only; the relay server itself and the
//! endpoint's relay list are in p2p/relaynode.rs and p2p/linknet.rs (feature `link`).
//!
//! * **A relay card** is a mesh relay record (`leyline-mesh-node-v1`, p2p/mesh.rs), signed by the relay's **own key**
//!   (`relay.key`, random, made once): never the Passport root (a public card would tie the player to an address)
//!   and never the device key (the transport's own DHT packet lives there, p2p/dht.rs). Its `link` part says where
//!   the relay listens (`helper`: an iroh relay URL), whether it is reachable from anywhere or only on its own
//!   network (`reach`), and `carry: false` (it relays iroh packets; it is not a go-between by key). The region is
//!   the player's own choice in Settings › Network, never a guess from the address. Capacity is Be a node's caps
//!   (connections at once, MB a day) and load is what it carries now. A card is good for [`CARD_TTL`] after its
//!   `ts` (the mesh's own expiry for relay records).
//! * **Discovery, with no centre and no shared key** (pkarr gives every key one signer, so there is no "index" key
//!   many relays could write): launchers learn cards from
//!   1. friends' sealed presence (the friend's own relay first: *friends' relays are preferred*);
//!   2. gossip (p2p/gossip.rs carries every mesh record a launcher holds; a running public relay puts its own card
//!      in this PC's store, so it spreads friend to friend and on the same network);
//!   3. the mirrors' `mesh/snapshot.json` (the website, the repo): those cards are old by the time anyone reads them,
//!      so a card whose time is past is still kept for [`KEEP_STALE`] as a **key to look up**;
//!   4. the DHT under each relay's own key (kind `relay`, p2p/dht.rs): the relay's current `host:port`, put again
//!      every 30 minutes while it runs. A stale card plus a fresh DHT packet is a usable relay.
//!   Every card is checked here (signature at its own time, then age); a packet only under the card's own key.
//! * **Choosing** ([`choose`]): usable relays (fresh, reachable from anywhere, not full) by cost = measured round
//!   trip (250 ms when not measured) x (1 + 2 x load), halved for a friend's relay, x 0.8 in the player's region;
//!   the player's own typed helpers always first. The best [`USE`] go in the endpoint's relay list.
//!
//! Nothing here logs a key or an address.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use super::link::{helper_ok, ALPN};
use super::mesh;
use crate::identity::{self, PeerIdentity};

const CTX_NODE: &str = "leyline-mesh-node-v1";
/// A card is good this long after its `ts` (the mesh's expiry for relay records).
pub const CARD_TTL: u64 = mesh::NODE_TTL;
/// A card past its time is kept this long as a key to look up on the DHT.
pub const KEEP_STALE: u64 = 14 * 86_400;
/// Relays remembered at most.
pub const MAX_KNOWN: usize = 64;
/// Relays put in the endpoint's list (besides the player's own typed ones).
pub const USE: usize = 2;
/// Most relays in the list in all.
pub const MAX_IN_MAP: usize = 4;
/// The relay's TCP port when free (iroh-relay's own plain-HTTP port); another one when it isn't.
pub const RELAY_PORT: u16 = 3340;
pub const KEY_FILE: &str = "relay.key";
pub const CACHE_FILE: &str = "relays.json";
/// Unmeasured round trip (ms), as p2p/mesh.rs `choose`.
pub const UNMEASURED_MS: f64 = 250.0;

// ------------------------------------------------------------------------------------------------ the relay's key

/// `<app>/relay.key`: the relay's own key (64 hex, random, made once). Not the Passport, not the device key.
pub fn key_path(app: &Path) -> PathBuf {
    app.join(KEY_FILE)
}

pub fn relay_key(app: &Path) -> Result<PeerIdentity, String> {
    let p = key_path(app);
    if let Some(seed) = std::fs::read_to_string(&p).ok().and_then(|s| identity::unhex32(s.trim())) {
        return PeerIdentity::from_seed(seed);
    }
    let mut seed = [0u8; 32];
    ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut seed).map_err(|_| "This PC has no random source.".to_string())?;
    std::fs::create_dir_all(app).map_err(|e| e.to_string())?;
    crate::settings::write_atomic(&p, identity::hex(&seed).as_bytes()).map_err(|e| format!("Could not save the relay's key: {e}"))?;
    PeerIdentity::from_seed(seed)
}

/// The relay's key when this PC has one (it ran a relay before), without making one.
pub fn relay_key_if_any(app: &Path) -> Option<[u8; 32]> {
    let seed = std::fs::read_to_string(key_path(app)).ok().and_then(|s| identity::unhex32(s.trim()))?;
    PeerIdentity::from_seed(seed).ok().map(|k| k.public_key)
}

/// The relay key's seed as a DHT signing key (p2p/dht.rs `Key`).
pub fn dht_key(app: &Path) -> Result<super::dht::Key, String> {
    let seed = std::fs::read_to_string(key_path(app)).ok().and_then(|s| identity::unhex32(s.trim())).ok_or("no relay key")?;
    super::dht::Key::from_seed(seed)
}

// ------------------------------------------------------------------------------------------------ cards

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reach {
    /// Reachable from anywhere (a port the router opened, or one the player opened by hand).
    Public,
    /// Only on its own network: friends there can use it, nobody else.
    Lan,
}

/// What a card says, checked.
#[derive(Debug, Clone, PartialEq)]
pub struct Card {
    pub key: [u8; 32],
    pub url: Option<String>,
    pub region: String,
    pub reach: Reach,
    pub cap: u64,
    pub load: u64,
    pub day_mb: u64,
    pub ts: u64,
    /// A go-between by key (the older friends' card, p2p/link.rs `relay_card`), not only an iroh relay.
    pub carry: bool,
}

/// What this relay is now, for its card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Now {
    pub url: String,
    pub region: String,
    pub reach: Reach,
    /// Connections at once now, and the most allowed (Be a node's cap).
    pub live: u64,
    pub max_live: u64,
    /// MB a day allowed (Be a node's cap), and used today.
    pub day_mb: u64,
    pub today_mb: u64,
}

pub fn region_ok(r: &str) -> bool {
    r.is_empty() || crate::realms::REGIONS.contains(&r)
}

/// The relay's signed card (a mesh relay record), signed by the relay's own key.
pub fn make_card(relay: &PeerIdentity, n: &Now, now: u64) -> Value {
    let host = format!("{}.link.invalid", relay.peer_id.to_ascii_lowercase());
    let region = if region_ok(&n.region) { n.region.as_str() } else { "" };
    let mut link = json!({"v": 1, "alpn": String::from_utf8_lossy(ALPN), "reach": n.reach, "carry": false, "expires": now + CARD_TTL});
    if helper_ok(&n.url) {
        link["helper"] = json!(n.url);
    }
    let node = json!({"v": 1, "pubkey": relay.public_hex(), "host": host, "http": format!("http://{host}"), "seq": now * 1000, "ts": now,
        "region": region, "volunteer": true, "seed": false, "ws": false, "mesh": true,
        "caps": {"realms": 0, "streams": n.max_live, "kbps": 0, "day_mb": n.day_mb},
        "load": {"realms": 0, "streams": n.live.min(n.max_live), "today_mb": n.today_mb}, "link": link});
    json!({"kind": "relay", "sig": relay.sign_doc(CTX_NODE, &node), "node": node})
}

/// A card's contents when its signature checks (at the card's own time, p2p/mesh.rs `check`) and it is not older
/// than `max_age` (nor from the future). `max_age` = [`CARD_TTL`] for "usable now", [`KEEP_STALE`] for "a key to
/// look up".
pub fn read_card(rec: &Value, now: u64, max_age: u64) -> Option<Card> {
    let n = rec.get("node")?;
    let ts = n.get("ts")?.as_u64()?;
    if ts > now + mesh::SKEW || now.saturating_sub(ts) > max_age {
        return None;
    }
    mesh::check(rec, ts, mesh::STAFF_KEYS).ok()?;
    let l = &n["link"];
    if l["v"].as_u64() != Some(1) || l["alpn"].as_str() != Some(std::str::from_utf8(ALPN).ok()?) {
        return None;
    }
    let reach = match l["reach"].as_str() {
        Some("lan") => Reach::Lan,
        _ => Reach::Public,
    };
    let region = n["region"].as_str().filter(|r| region_ok(r)).unwrap_or("").to_string();
    Some(Card {
        key: identity::unhex32(n["pubkey"].as_str()?)?,
        url: l["helper"].as_str().filter(|h| helper_ok(h)).map(String::from),
        region,
        reach,
        cap: n["caps"]["streams"].as_u64().unwrap_or(0),
        load: n["load"]["streams"].as_u64().unwrap_or(0),
        day_mb: n["caps"]["day_mb"].as_u64().unwrap_or(0),
        ts,
        carry: l["carry"].as_bool() != Some(false),
    })
}

// ------------------------------------------------------------------------------------------------ what's known

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Friend,
    Gossip,
    Mirror,
    Dht,
}

/// One relay this launcher knows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Known {
    pub key: String,
    pub url: String,
    pub region: String,
    pub reach: Reach,
    pub cap: u64,
    pub load: u64,
    /// The newest card's `ts`.
    pub ts: u64,
    /// Usable until (the card's time + [`CARD_TTL`], or a fresh DHT packet's time + dht::MAX_AGE).
    pub until: u64,
    /// Came from a friend's presence at least once.
    pub friend: bool,
    pub from: Source,
    /// Round trip measured last (ms).
    pub rtt_ms: Option<f64>,
    /// The newest signed card itself (passed on again with gossip).
    pub card: Value,
}

impl Default for Known {
    fn default() -> Self {
        Known { key: String::new(), url: String::new(), region: String::new(), reach: Reach::Public, cap: 0, load: 0, ts: 0, until: 0,
                friend: false, from: Source::Gossip, rtt_ms: None, card: Value::Null }
    }
}

impl Known {
    pub fn usable(&self, now: u64) -> bool {
        now <= self.until && !self.url.is_empty() && self.reach == Reach::Public && !(self.cap > 0 && self.load >= self.cap)
    }
}

/// Every relay this launcher knows (`cache/relays.json`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Directory {
    pub relays: Vec<Known>,
}

pub fn cache_path(app: &Path) -> PathBuf {
    app.join("cache").join(CACHE_FILE)
}

impl Directory {
    pub fn load(app: &Path) -> Directory {
        std::fs::metadata(cache_path(app)).ok().filter(|m| m.len() <= 4 << 20).and_then(|_| std::fs::read(cache_path(app)).ok())
            .and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    pub fn save(&self, app: &Path) {
        let _ = std::fs::create_dir_all(app.join("cache"));
        if let Ok(b) = serde_json::to_vec(self) {
            let _ = crate::settings::write_atomic(&cache_path(app), &b);
        }
    }

    fn find(&mut self, key: &str) -> Option<&mut Known> {
        self.relays.iter_mut().find(|k| k.key == key)
    }

    /// Take one card (checked here, any source). A newer card replaces an older one; "a friend's" stays once set; a
    /// card for a relay this PC runs itself (`mine`) is left out. Returns true when something changed.
    pub fn offer(&mut self, rec: &Value, from: Source, now: u64, mine: Option<&[u8; 32]>) -> bool {
        let Some(c) = read_card(rec, now, KEEP_STALE) else { return false };
        if c.carry || mine == Some(&c.key) {
            return false;   // a go-between card (friends' presence, linknet.rs) or our own: not an iroh relay to use
        }
        let key = identity::hex(&c.key);
        let friend = from == Source::Friend;
        if let Some(k) = self.find(&key) {
            let mut changed = friend && !k.friend;
            k.friend |= friend;
            if c.ts > k.ts {
                let rtt = k.rtt_ms;
                let keep_friend = k.friend;
                *k = Known::from_card(&c, rec, from, keep_friend);
                k.rtt_ms = rtt;
                changed = true;
            }
            return changed;
        }
        self.relays.push(Known::from_card(&c, rec, from, friend));
        self.trim(now);
        true
    }

    /// A relay's DHT packet (kind `relay`, under the relay's own key, already checked by p2p/dht.rs): its current
    /// `host:port`. The scheme stays the card's. Returns true when it changed.
    pub fn refresh(&mut self, key: &[u8; 32], h: &super::dht::Hints, now: u64) -> bool {
        if h.kind != "relay" || h.ts > now + mesh::SKEW || now.saturating_sub(h.ts) > super::dht::MAX_AGE {
            return false;
        }
        let Some(k) = self.find(&identity::hex(key)) else { return false };
        let Some(addr) = h.addrs.first() else { return false };
        let scheme = if k.url.starts_with("https://") { "https" } else { "http" };
        let url = format!("{scheme}://{addr}");
        if !helper_ok(&url) {
            return false;
        }
        let until = h.ts + super::dht::MAX_AGE;
        let changed = k.url != url || k.until < until;
        k.url = url;
        k.until = k.until.max(until);
        k.reach = Reach::Public;
        if changed {
            k.from = Source::Dht;
        }
        changed
    }

    /// Keys of relays whose card has run out: look them up on the DHT.
    pub fn to_look_up(&self, now: u64) -> Vec<[u8; 32]> {
        self.relays.iter().filter(|k| now > k.until).filter_map(|k| identity::unhex32(&k.key)).take(16).collect()
    }

    /// Drop what is past [`KEEP_STALE`]; keep at most [`MAX_KNOWN`] (friends' first, then the newest).
    pub fn trim(&mut self, now: u64) {
        self.relays.retain(|k| now.saturating_sub(k.ts) <= KEEP_STALE || now <= k.until);
        self.relays.sort_by(|a, b| b.friend.cmp(&a.friend).then(b.ts.cmp(&a.ts)));
        self.relays.truncate(MAX_KNOWN);
    }

    pub fn set_rtt(&mut self, rtt: &HashMap<String, f64>) {
        for k in &mut self.relays {
            if let Some(r) = rtt.get(&k.url) {
                k.rtt_ms = Some(*r);
            }
        }
    }

    /// The usable relays' URLs to measure.
    pub fn urls(&self, now: u64) -> Vec<String> {
        self.relays.iter().filter(|k| k.usable(now)).map(|k| k.url.clone()).collect()
    }
}

impl Known {
    fn from_card(c: &Card, rec: &Value, from: Source, friend: bool) -> Known {
        Known {
            key: identity::hex(&c.key),
            url: c.url.clone().unwrap_or_default(),
            region: c.region.clone(),
            reach: c.reach,
            cap: c.cap,
            load: c.load,
            ts: c.ts,
            until: c.ts + CARD_TTL,
            friend,
            from,
            rtt_ms: None,
            card: rec.clone(),
        }
    }
}

// ------------------------------------------------------------------------------------------------ choosing

/// A relay's cost (lower is better): round trip x (1 + 2 x load), halved for a friend's, x 0.8 in my region.
pub fn cost(k: &Known, my_region: &str) -> f64 {
    let lf = if k.cap > 0 { (k.load as f64 / k.cap as f64).min(1.0) } else { 0.5 };
    let mut c = k.rtt_ms.unwrap_or(UNMEASURED_MS) * (1.0 + 2.0 * lf);
    if k.friend {
        c *= 0.5;
    }
    if !my_region.is_empty() && k.region == my_region {
        c *= 0.8;
    }
    c
}

/// The relay URLs for the endpoint's list: the player's own typed helpers first, then the best [`USE`] usable
/// relays by [`cost`]; at most [`MAX_IN_MAP`], no repeats.
pub fn choose(d: &Directory, typed: &[String], my_region: &str, now: u64) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for t in typed.iter().filter(|t| helper_ok(t)) {
        if !out.contains(t) {
            out.push(t.clone());
        }
    }
    let mut c: Vec<&Known> = d.relays.iter().filter(|k| k.usable(now)).collect();
    c.sort_by(|a, b| cost(a, my_region).total_cmp(&cost(b, my_region)).then(a.key.cmp(&b.key)));
    for k in c.into_iter().take(USE) {
        if !out.contains(&k.url) {
            out.push(k.url.clone());
        }
    }
    out.truncate(MAX_IN_MAP);
    out
}

/// What Settings › Network › Advanced lists (no key, no address: the region, from where, how loaded, round trip).
pub fn summary(d: &Directory, chosen: &[String], now: u64) -> Vec<Value> {
    d.relays.iter().map(|k| json!({
        "name": format!("Relay {}", identity::peer_id(&identity::unhex32(&k.key).unwrap_or_default()).chars().take(4).collect::<String>().to_ascii_uppercase()),
        "region": k.region, "friend": k.friend, "from": k.from, "usable": k.usable(now), "in_use": chosen.contains(&k.url),
        "load": k.load, "cap": k.cap, "rtt_ms": k.rtt_ms.map(|r| r.round() as u64),
    })).collect()
}

// ------------------------------------------------------------------------------------------------ sources

/// Cards from a mesh record list (a mirror's `mesh/snapshot.json`, the gossip store): every `relay` record that is a
/// relay card, however old (up to [`KEEP_STALE`]).
pub fn take_list(d: &mut Directory, doc: &Value, from: Source, now: u64, mine: Option<&[u8; 32]>) -> usize {
    doc.get("records").and_then(Value::as_array).into_iter().flatten().take(mesh::MAX_RECORDS.min(5000))
        .filter(|r| r["kind"] == "relay").filter(|r| d.offer(r, from, now, mine)).count()
}

/// Cards in friends' presence (`link.relays`): the friend's own relay.
pub fn take_presence(d: &mut Directory, link_part: &Value, now: u64, mine: Option<&[u8; 32]>) -> usize {
    link_part.get("relays").and_then(Value::as_array).into_iter().flatten().take(4).filter(|r| d.offer(r, Source::Friend, now, mine)).count()
}

/// Round trip to one relay URL: a plain HTTP `GET /ping` (iroh-relay answers it), connect to answer, at most
/// `timeout`. None when it doesn't answer.
pub fn ping(url: &str, timeout: std::time::Duration) -> Option<f64> {
    use std::io::{Read, Write};
    use std::net::{TcpStream, ToSocketAddrs};
    let (https, rest) = match url.strip_prefix("https://") {
        Some(r) => (true, r),
        None => (false, url.strip_prefix("http://")?),
    };
    let hostport = rest.split('/').next()?;
    let (host, port) = match hostport.rsplit_once(':') {
        Some((h, p)) if !h.ends_with(']') || h.starts_with('[') => (h, p.parse::<u16>().ok()?),
        _ => (hostport, if https { 443 } else { 80 }),
    };
    let addr = (host.trim_matches(['[', ']']), port).to_socket_addrs().ok()?.next()?;
    let t = std::time::Instant::now();
    let mut s = TcpStream::connect_timeout(&addr, timeout).ok()?;
    if https {
        return Some(t.elapsed().as_secs_f64() * 1000.0);   // a TLS relay: the connect is the round trip
    }
    s.set_read_timeout(Some(timeout)).ok()?;
    s.write_all(format!("GET /ping HTTP/1.1\r\nHost: {hostport}\r\nConnection: close\r\n\r\n").as_bytes()).ok()?;
    let mut b = [0u8; 12];
    s.read_exact(&mut b).ok()?;
    (&b[..9] == b"HTTP/1.1 " && b[9] == b'2').then(|| t.elapsed().as_secs_f64() * 1000.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::p2p::dht;

    fn rk(n: u8) -> PeerIdentity {
        PeerIdentity::from_seed([n; 32]).unwrap()
    }

    fn now_of(url: &str, reach: Reach, live: u64) -> Now {
        Now { url: url.into(), region: "eu".into(), reach, live, max_live: 20, day_mb: 2048, today_mb: 3 }
    }

    const T: u64 = 1_790_000_000;

    #[test]
    fn cards_sign_verify_and_expire() {
        let r = rk(1);
        let c = make_card(&r, &now_of("http://203.0.113.9:3340", Reach::Public, 2), T);
        // the mesh's own check takes it (a relay record), and so does the website's snapshot check (same fields)
        assert!(mesh::check(&c, T, mesh::STAFF_KEYS).is_ok());
        let got = read_card(&c, T + 60, CARD_TTL).unwrap();
        assert_eq!((got.key, got.url.as_deref(), got.region.as_str(), got.reach, got.cap, got.load, got.day_mb, got.carry),
                   (r.public_key, Some("http://203.0.113.9:3340"), "eu", Reach::Public, 20, 2, 2048, false));
        assert_eq!(c["node"]["link"]["expires"], json!(T + CARD_TTL));
        // expired for use, still a key to look up; too old or from the future: nothing
        assert!(read_card(&c, T + CARD_TTL + 1, CARD_TTL).is_none());
        assert!(read_card(&c, T + CARD_TTL + 1, KEEP_STALE).is_some());
        assert!(read_card(&c, T + KEEP_STALE + 1, KEEP_STALE).is_none());
        assert!(read_card(&c, T - 3600, KEEP_STALE).is_none());
        // any change breaks the signature
        for (path, v) in [("helper", json!("http://198.51.100.1:3340")), ("reach", json!("public"))] {
            let mut t = make_card(&r, &now_of("http://203.0.113.9:3340", Reach::Lan, 2), T);
            t["node"]["link"][path] = v;
            assert!(read_card(&t, T, CARD_TTL).is_none(), "{path}");
        }
        let mut t = c.clone();
        t["node"]["load"]["streams"] = json!(0);
        assert!(read_card(&t, T, CARD_TTL).is_none());
        // a region not on the list is left out, never sent; a bad URL is left out
        let odd = make_card(&r, &Now { region: "mars".into(), url: "not a url".into(), ..now_of("", Reach::Public, 0) }, T);
        let got = read_card(&odd, T, CARD_TTL).unwrap();
        assert_eq!((got.region.as_str(), got.url), ("", None));
        // the card names the relay's key, never anything else of the player's
        let s = c.to_string();
        assert!(s.contains(&r.public_hex()) && !s.contains("passport"));
    }

    #[test]
    fn the_relay_key_is_its_own_and_kept() {
        let d = tempfile::tempdir().unwrap();
        let a = relay_key(d.path()).unwrap();
        let b = relay_key(d.path()).unwrap();
        assert_eq!(a.public_key, b.public_key, "made once, kept");
        let root = crate::identity::load_or_create(d.path()).unwrap();
        assert_ne!(a.public_key, root.public_key, "not the Passport");
        assert_eq!(dht_key(d.path()).unwrap().public, a.public_key);
    }

    #[test]
    fn discovery_merges_friends_gossip_mirrors_and_the_dht() {
        let (a, b, me) = (rk(1), rk(2), rk(9));
        let mut d = Directory::default();
        let a1 = make_card(&a, &now_of("http://203.0.113.1:3340", Reach::Public, 1), T);
        let b1 = make_card(&b, &now_of("http://203.0.113.2:3340", Reach::Public, 1), T - 7 * 86_400);   // a week old: from a mirror
        let mine = make_card(&me, &now_of("http://203.0.113.3:3340", Reach::Public, 0), T);
        let go_between = crate::p2p::link::relay_card(&a, (0, 4), 0, None, T);   // a friend's go-between card, not an iroh relay
        let snapshot = json!({"v": 1, "records": [b1, mine, go_between, {"kind": "realm"}, a1.clone()]});
        assert_eq!(take_list(&mut d, &snapshot, Source::Mirror, T, Some(&me.public_key)), 2, "a and b; never our own, never a go-between");
        // the same card again changes nothing; from a friend it becomes a friend's relay
        assert!(!d.offer(&a1, Source::Gossip, T, None));
        assert_eq!(take_presence(&mut d, &json!({"relays": [a1]}), T, None), 1);
        let ka = d.relays.iter().find(|k| k.key == a.public_hex()).unwrap().clone();
        assert!(ka.friend && ka.usable(T));
        // a newer card replaces the older one and keeps "friend" and the measured round trip
        d.set_rtt(&HashMap::from([("http://203.0.113.1:3340".to_string(), 30.0)]));
        let a2 = make_card(&a, &now_of("http://203.0.113.11:3340", Reach::Public, 5), T + 600);
        assert!(d.offer(&a2, Source::Gossip, T + 600, None));
        let ka = d.relays.iter().find(|k| k.key == a.public_hex()).unwrap();
        assert_eq!((ka.url.as_str(), ka.load, ka.friend, ka.rtt_ms), ("http://203.0.113.11:3340", 5, true, Some(30.0)));
        // an older one never goes back
        let a0 = make_card(&a, &now_of("http://203.0.113.99:3340", Reach::Public, 0), T - 600);
        assert!(!d.offer(&a0, Source::Gossip, T + 600, None));
        // b's card ran out: its key is looked up on the DHT, and a fresh packet under b's key makes it usable again
        assert_eq!(d.to_look_up(T), vec![b.public_key]);
        let kb = d.relays.iter().find(|k| k.key == b.public_hex()).unwrap();
        assert!(!kb.usable(T));
        let board = MemBoard::default();
        let dir = tempfile::tempdir().unwrap();
        let key = dht::Key::from_seed([2; 32]).unwrap();
        let h = dht::Hints { kind: "relay".into(), ts: T, endpoints: vec![], addrs: vec!["198.51.100.20:3340".into()], record_sha256: None, fetch: vec![] };
        dht::publish_with(&board, &key, &h, 1).unwrap();
        let got = dht::resolve_with(&board, dir.path(), &b.public_key, T).unwrap();
        assert!(d.refresh(&b.public_key, &got, T));
        let kb = d.relays.iter().find(|k| k.key == b.public_hex()).unwrap();
        assert_eq!((kb.url.as_str(), kb.from, kb.usable(T)), ("http://198.51.100.20:3340", Source::Dht, true));
        // a packet of another kind, too old, or for a relay nobody named, does nothing
        assert!(!d.refresh(&b.public_key, &dht::Hints { kind: "passport".into(), ..got.clone() }, T));
        assert!(!d.refresh(&b.public_key, &dht::Hints { ts: T - dht::MAX_AGE - 1, ..got.clone() }, T));
        assert!(!d.refresh(&[7; 32], &got, T));
        // kept across launches
        d.save(dir.path());
        assert_eq!(Directory::load(dir.path()), d);
        // a relay only on its own network is known but never used from here
        let lan = make_card(&rk(3), &now_of("http://192.168.1.5:3340", Reach::Lan, 0), T);
        assert!(d.offer(&lan, Source::Friend, T, None));
        assert!(!d.relays.iter().find(|k| k.key == rk(3).public_hex()).unwrap().usable(T));
        // old ones fall away; never more than MAX_KNOWN
        d.trim(T + KEEP_STALE + CARD_TTL + 1);
        assert!(d.relays.is_empty());
        for i in 0..(MAX_KNOWN + 10) {
            let k = PeerIdentity::from_seed([(i % 250) as u8 + 1, (i / 250) as u8 + 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 3]).unwrap();
            d.offer(&make_card(&k, &now_of("http://203.0.113.5:3340", Reach::Public, 0), T), Source::Gossip, T, None);
        }
        assert_eq!(d.relays.len(), MAX_KNOWN);
    }

    #[test]
    fn choosing_by_round_trip_load_friends_and_region() {
        let k = |key: &str, rtt: Option<f64>, load: u64, friend: bool, region: &str| Known {
            key: key.repeat(64), url: format!("http://{key}.example.net:3340"), region: region.into(), cap: 10, load, ts: T, until: T + CARD_TTL,
            friend, rtt_ms: rtt, ..Known::default() };
        let mut d = Directory { relays: vec![
            k("a", Some(40.0), 0, false, ""),        // 40
            k("b", Some(20.0), 5, false, ""),        // 20 * 2 = 40 (ties: the key)
            k("c", Some(70.0), 0, true, ""),         // 35: a friend's
            k("d", Some(10.0), 10, false, ""),       // full: never
            k("e", None, 0, false, "eu"),            // 250 * 0.8 = 200
        ] };
        assert_eq!(choose(&d, &[], "", T), vec!["http://c.example.net:3340", "http://a.example.net:3340"]);
        // my region helps; typed helpers come first and count apart
        d.relays[4].rtt_ms = Some(40.0);   // 40 * 0.8 = 32
        assert_eq!(choose(&d, &["https://mine.example.org".into(), "bad url".into()], "eu", T),
                   vec!["https://mine.example.org", "http://e.example.net:3340", "http://c.example.net:3340"]);
        // expired cards aren't used
        assert_eq!(choose(&d, &[], "", T + CARD_TTL + 1), Vec::<String>::new());
        // what Advanced shows: no key, no address
        let s = serde_json::to_string(&summary(&d, &choose(&d, &[], "", T), T)).unwrap();
        assert!(!s.contains("example.net") && !s.contains(&"a".repeat(64)) && s.contains("\"in_use\":true"));
    }

    #[test]
    fn network_settings_keep_the_region_and_a_typed_port_clean() {
        use crate::p2p::link::{clean, LinkSettings};
        let d = LinkSettings::default();
        assert!(d.region.is_empty() && d.relay_address.is_empty() && !d.router_port && !d.public_pointer && !d.community_relay, "all off until chosen");
        let s = clean(LinkSettings { region: "eu".into(), relay_address: " Relay.Example.org:3340 ".into(), ..d.clone() });
        assert_eq!((s.region.as_str(), s.relay_address.as_str()), ("eu", "relay.example.org:3340"));
        let s = clean(LinkSettings { region: "mars".into(), relay_address: "no port".into(), ..d });
        assert_eq!((s.region.as_str(), s.relay_address.as_str()), ("", ""));
        // an iroh relay's own card is never taken as a go-between by key (link.rs `check_relay_card`)
        let c = make_card(&rk(1), &now_of("http://203.0.113.9:3340", Reach::Public, 0), T);
        assert!(crate::p2p::link::check_relay_card(&c, T).is_none());
        assert!(crate::p2p::link::check_relay_card(&crate::p2p::link::relay_card(&rk(1), (0, 4), 0, None, T), T).is_some());
    }

    #[test]
    fn ping_measures_an_http_relay() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        std::thread::spawn(move || {
            use std::io::{Read, Write};
            let (mut s, _) = l.accept().unwrap();
            let mut b = [0u8; 256];
            let _ = s.read(&mut b);
            let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n");
        });
        assert!(ping(&format!("http://127.0.0.1:{port}"), std::time::Duration::from_secs(2)).is_some());
        assert!(ping("http://127.0.0.1:1", std::time::Duration::from_millis(300)).is_none());
        assert!(ping("ftp://x", std::time::Duration::from_millis(300)).is_none());
    }

    #[derive(Default)]
    struct MemBoard(std::sync::Mutex<HashMap<[u8; 32], mainline::MutableItem>>);
    impl dht::Board for MemBoard {
        fn put(&self, item: mainline::MutableItem) -> Result<(), String> {
            self.0.lock().unwrap().insert(*item.key(), item);
            Ok(())
        }
        fn get(&self, key: &[u8; 32]) -> Option<mainline::MutableItem> {
            self.0.lock().unwrap().get(key).cloned()
        }
    }
}
