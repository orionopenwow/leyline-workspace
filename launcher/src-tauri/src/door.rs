//! Doors: servers Leyline didn't make, on the network (docs/leyline/bring-your-server.md, docs/COMMONHOLD-V1.md §9).
//!
//! A server owner runs the Leyline door (`hosting/kit/tools/door/`) next to an existing AzerothCore, TrinityCore or
//! CMaNGOS server. Its signed realm record (a mesh `realm` record with no relay endpoints) carries a **door join
//! method** in `beat.record.door`: `{"v": 1, "host", "port", "auth_port"}`. This module:
//!
//! * reads that method ([`from_record`]) and shows the realm as reachable at `host:auth_port` ([`patch_view`], called
//!   by `p2p/mesh.rs` `view`), with `connect.kind = "door"`;
//! * does the **login agreement** with the door ([`agree`]): the door's challenge, a request signed by this
//!   Passport's world key for the realm (`leyline-door-join-v1`), the account and a random password sealed to that
//!   key (identity.rs `open`), the agreement (`leyline-login-v1`, passport.rs) countersigned and kept in
//!   `passport/logins.json`. The launcher then logs the game in with them; the player never types a password;
//! * fetches the realm record from the door itself ([`fetch_record`]) and the player's character saves
//!   ([`saves_at`]: `leyline-char-save-v1` records signed by the realm key, for re-homing).
//!
//! The protocol is the door's (hosting/kit/tools/door/door.py, its head): one line each way over TCP,
//! `LLD1 HELLO` / `LLD1 CHAL <chal> <realm key>` / `LLD1 JOIN <base64url>` / `LLD1 OK <base64url box>` /
//! `LLD1 SIGN <hex>` / `LLD1 KEPT`, or `LLD1 NO <why>`. Vectors made by the Python door: `p2p/door-v1-vectors.json`.
//!
//! Never logged: keys, the password, the sealed box.

use crate::host::bossrush::{b64url, un_b64url};
use crate::identity::{self, PeerIdentity};
use crate::passport;
use serde::Serialize;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, SocketAddr, TcpStream, ToSocketAddrs};
use std::path::Path;
use std::time::Duration;

pub const MAGIC: &str = "LLD1";
pub const CTX_JOIN: &str = "leyline-door-join-v1";
pub const CTX_SAVES: &str = "leyline-door-saves-v1";
const LINE_MAX: u64 = 8 * 1024 * 1024;
pub const TIMEOUT: Duration = Duration::from_secs(20);

/// A realm's door, from its signed record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Door {
    pub realm_id: String,
    /// The realm key (hex): the door must answer with it, and it signs the agreement.
    pub key: String,
    pub host: String,
    pub port: u16,
    /// The game's login port at `host` (what the client's realm list points at).
    pub auth_port: u16,
}

impl Door {
    pub fn addr(&self) -> String {
        format!("{}:{}", self.host, self.port)
    }
    pub fn realmlist(&self) -> String {
        format!("{}:{}", self.host, self.auth_port)
    }
}

/// A host a door may name: a DNS name, or a public IPv4 / IPv6 address (never loopback, private, link-local or
/// unspecified: a record must not point a launcher at the player's own network).
pub fn host_ok(h: &str) -> bool {
    match h.parse::<IpAddr>() {
        Ok(IpAddr::V4(a)) => !(a.is_loopback() || a.is_private() || a.is_link_local() || a.is_unspecified() || a.is_broadcast() || a.is_multicast()),
        Ok(IpAddr::V6(a)) => !(a.is_loopback() || a.is_unspecified() || a.is_multicast() || (a.segments()[0] & 0xfe00) == 0xfc00 || (a.segments()[0] & 0xffc0) == 0xfe80),
        Err(_) => crate::realms::relay_ok(h) && !h.bytes().all(|b| b.is_ascii_digit() || b == b'.'),
    }
}

fn port(v: &Value) -> Option<u16> {
    v.as_u64().filter(|p| (1..=65535).contains(p)).map(|p| p as u16)
}

/// The door of a realm record (checked by `p2p/mesh.rs` `check` before it gets here), if it has one.
pub fn from_record(rec: &Value) -> Option<Door> {
    let beat = &rec["beat"];
    let d = beat["record"].get("door").filter(|d| d["v"] == 1)?;
    let host = d["host"].as_str().filter(|h| host_ok(h))?.to_string();
    Some(Door {
        realm_id: beat["realm_id"].as_str().filter(|r| identity::peer_id_ok(r))?.to_string(),
        key: beat["pubkey"].as_str().filter(|k| k.len() == 64 && k.bytes().all(|b| b.is_ascii_hexdigit()))?.to_ascii_lowercase(),
        host,
        port: port(&d["port"])?,
        auth_port: port(&d["auth_port"])?,
    })
}

/// A door realm in the realms.json document `p2p/mesh.rs` `view` made (no relay endpoint): live while its beat is
/// fresh and says online, reached at `host:auth_port`, joined through its door.
pub fn patch_view(rec: &Value, ep: Option<&Value>, now: u64, v: &mut Value) {
    if ep.is_some() {
        return;
    }
    let Some(d) = from_record(rec) else { return };
    let beat = &rec["beat"];
    let ts = beat["ts"].as_u64().unwrap_or(0);
    let online = beat["status"]["online"] == Value::Bool(true) && now.saturating_sub(ts) <= 180 + 300;
    v["state"] = json!(if online { "live" } else { "offline" });
    v["profile"]["address"] = json!(d.host);
    v["profile"]["port"] = json!(d.auth_port);
    v["community"]["relay"] = json!(d.host);
    v["connect"] = json!({"kind": "door", "door": d.addr(), "key": d.key});
    v["status"] = Value::Null;
    let score = v["community"]["score"].as_f64().unwrap_or(0.0);
    if online && score == 0.0 {
        let n = |k: &str| beat["status"][k].as_u64().unwrap_or(0);
        v["community"]["score"] = json!(crate::p2p::mesh::score(true, n("players"), n("bots")));
    }
}

/// What a realms.json record says about its door, for the Realms page (`realms.rs` `Realm.door`): `{door, key}`.
pub fn from_listing(r: &Value) -> Option<Value> {
    let c = r.get("connect").filter(|c| c["kind"] == "door")?;
    let addr = c["door"].as_str()?;
    let (h, p) = addr.rsplit_once(':')?;
    let key = c["key"].as_str().filter(|k| k.len() == 64 && k.bytes().all(|b| b.is_ascii_hexdigit()))?;
    (host_ok(h) && p.parse::<u16>().is_ok_and(|p| p > 0)).then(|| json!({"door": addr, "key": key.to_ascii_lowercase()}))
}

// ------------------------------------------------------------------------------------------------ the conversation

struct Line {
    r: BufReader<TcpStream>,
    w: TcpStream,
}

impl Line {
    fn open(addr: &SocketAddr, timeout: Duration) -> Result<Line, String> {
        let s = TcpStream::connect_timeout(addr, timeout).map_err(|_| "The realm's door didn't answer.".to_string())?;
        s.set_read_timeout(Some(timeout)).ok();
        s.set_write_timeout(Some(timeout)).ok();
        let w = s.try_clone().map_err(|e| e.to_string())?;
        Ok(Line { r: BufReader::new(s), w })
    }

    fn say(&mut self, parts: &[&str]) -> Result<(), String> {
        let mut l = String::from(MAGIC);
        for p in parts {
            l.push(' ');
            l.push_str(p);
        }
        l.push('\n');
        self.w.write_all(l.as_bytes()).map_err(|_| "The realm's door closed the connection.".to_string())
    }

    fn hear(&mut self) -> Result<Vec<String>, String> {
        let mut buf = String::new();
        (&mut self.r).take(LINE_MAX).read_line(&mut buf).map_err(|_| "The realm's door didn't answer in time.".to_string())?;
        let mut p = buf.trim().split(' ').map(String::from);
        if p.next().as_deref() != Some(MAGIC) {
            return Err("That isn't a Leyline door.".into());
        }
        let rest: Vec<String> = p.collect();
        if rest.first().map(String::as_str) == Some("NO") {
            let why: String = rest[1..].join(" ").chars().filter(|c| !c.is_control()).take(200).collect();
            return Err(if why.is_empty() { "The realm's door said no.".into() } else { format!("The realm said: {why}") });
        }
        Ok(rest)
    }

    /// HELLO, then the challenge from a door holding `key`.
    fn hello(&mut self, key: &str) -> Result<String, String> {
        self.say(&["HELLO"])?;
        let r = self.hear()?;
        if r.len() != 3 || r[0] != "CHAL" || r[1].len() != 32 || !r[1].bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("The realm's door didn't answer as a door.".into());
        }
        if r[2].to_ascii_lowercase() != key {
            return Err("That door belongs to another realm.".into());
        }
        Ok(r[1].clone())
    }
}

fn request(world: &PeerIdentity, realm_id: &str, chal: &str, now: u64, ctx: &str) -> Value {
    let doc = json!({"v": 1, "realm": realm_id, "player": world.public_hex(), "chal": chal, "ts": now});
    let sig = world.sign_doc(ctx, &doc);
    json!({"join": doc, "sig": sig})
}

/// What a door gave: the game login and the agreement both signed.
#[derive(Debug, Clone, PartialEq)]
pub struct Creds {
    pub account: String,
    pub password: String,
    pub login: Value,
}

/// The agreement with the door at `addr` for the Passport `root` (its world key for the realm signs). `kept`: this
/// player's copy of an earlier agreement there (a door that lost its list takes it back).
pub fn agree_at(addr: &SocketAddr, door: &Door, root: &PeerIdentity, kept: Option<&Value>, now: u64, timeout: Duration) -> Result<Creds, String> {
    let world = passport::world_identity(root, &door.realm_id);
    let account = crate::host::worldfriends::name_for(&door.realm_id, &world.peer_id);
    let mut l = Line::open(addr, timeout)?;
    let chal = l.hello(&door.key)?;
    let mut req = request(&world, &door.realm_id, &chal, now, CTX_JOIN);
    if let Some(k) = kept {
        req["login"] = k.clone();
    }
    l.say(&["JOIN", &b64url(identity::canonical(&req).as_bytes())])?;
    let r = l.hear()?;
    if r.len() != 2 || r[0] != "OK" {
        return Err("The realm's door didn't answer as a door.".into());
    }
    let plain = world.open(&un_b64url(&r[1]).ok_or("The realm's door sent something unreadable.")?)?;
    let a: Value = serde_json::from_slice(&plain).map_err(|_| "The realm's door sent something unreadable.")?;
    if a["v"] != 1 || a["account"].as_str() != Some(account.as_str()) {
        return Err("The realm's door gave a login that isn't this Passport's.".into());
    }
    let password = a["password"].as_str().filter(|p| crate::host::worldfriends::pass_ok(p)).ok_or("The realm's door gave a password the game won't take.")?.to_string();
    let mine = |rec: &Value| -> Result<(), String> {
        let n = passport::check_login(rec)?;
        if n.player != world.public_hex() || n.host != door.key || n.account != account || n.realm != door.realm_id {
            return Err("The realm's login record isn't for this Passport and this realm.".into());
        }
        Ok(())
    };
    if a.get("login").is_some_and(|x| !x.is_null()) {
        mine(&a["login"])?;
        return Ok(Creds { account, password, login: a["login"].clone() });
    }
    let half = a.get("half").ok_or("The realm's door sent no login record.")?;
    if half["host"].as_str().map(str::to_ascii_lowercase).as_deref() != Some(door.key.as_str()) {
        return Err("The realm's login record is signed by another key.".into());
    }
    let rec = passport::login_countersign(&world, half, &door.realm_id, &account)?;
    mine(&rec)?;
    l.say(&["SIGN", rec["sig_player"].as_str().unwrap_or("")])?;
    if l.hear()? != ["KEPT"] {
        return Err("The realm's door didn't keep the login record.".into());
    }
    Ok(Creds { account, password, login: rec })
}

fn resolve(door: &Door) -> Result<SocketAddr, String> {
    door.addr().to_socket_addrs().map_err(|_| "The realm's door has a name this PC can't find.".to_string())?
        .next().ok_or_else(|| "The realm's door has a name this PC can't find.".to_string())
}

/// Join a door realm with this PC's Passport: the agreement made (or brought back) and kept in
/// `passport/logins.json`. The game login to sign in with.
pub fn agree(app: &Path, door: &Door) -> Result<Creds, String> {
    let root = identity::load_or_create(app)?;
    let kept = passport::player_login(app, &door.realm_id);
    let c = agree_at(&resolve(door)?, door, &root, kept.as_ref(), crate::p2p::mesh::now_secs(), TIMEOUT)?;
    if kept.as_ref() != Some(&c.login) {
        passport::keep_player_login(app, &c.login)?;
    }
    Ok(c)
}

/// The door's own signed realm record (a launcher that found the door by a DHT pointer `a=` asks it).
pub fn fetch_record(addr: &SocketAddr, now: u64) -> Result<Value, String> {
    fetch_record_within(addr, now, TIMEOUT)
}

/// [`fetch_record`] within `timeout` (finding doors in the background: a door that doesn't answer soon is skipped).
pub fn fetch_record_within(addr: &SocketAddr, now: u64, timeout: Duration) -> Result<Value, String> {
    let mut l = Line::open(addr, timeout)?;
    l.say(&["RECORD"])?;
    let r = l.hear()?;
    if r.len() != 2 || r[0] != "REC" {
        return Err("The realm's door didn't answer as a door.".into());
    }
    let rec: Value = serde_json::from_slice(&un_b64url(&r[1]).ok_or("unreadable")?).map_err(|_| "unreadable".to_string())?;
    let (_, _, rec) = crate::p2p::mesh::check(&rec, now, &[])?;
    Ok(rec)
}

/// A door to ask for its own record: where (`host:port`), the realm key it must be signed by, and the record's
/// sha256 when a DHT pointer named it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ask {
    pub addr: String,
    pub key: String,
    pub sha256: Option<String>,
}

/// At most this many doors asked in one round.
pub const ASK_MAX: usize = 8;
/// A held door record older than this is asked again at its door.
pub const STALE_AFTER: u64 = 10 * 60;

/// Which doors to ask, so a launcher finds a door realm with **no mirror and no gossip**: from a realm's DHT pointer
/// alone (`f=peer` and the door at `a=host:port`, p2p/dht.rs; hosting/kit/tools/door `dht`), or from a door record it
/// holds whose beat went stale (asked at `record.door` `host:port`). A pointer whose `h=` matches a fresh record held
/// is skipped.
pub fn to_ask(pointers: &[([u8; 32], crate::p2p::dht::Hints)], held: &[Value], now: u64) -> Vec<Ask> {
    let mut out: Vec<Ask> = Vec::new();
    let fresh = |r: &Value| now.saturating_sub(r["beat"]["ts"].as_u64().unwrap_or(0)) <= STALE_AFTER;
    for (key, h) in pointers {
        let key = identity::hex(key);
        if !h.fetch.iter().any(|f| f == "peer") {
            continue;
        }
        let have = held.iter().any(|r| r["beat"]["pubkey"].as_str() == Some(key.as_str()) && fresh(r)
            && h.record_sha256.as_ref().map_or(true, |x| *x == crate::p2p::dht::record_hash(r)));
        if have {
            continue;
        }
        for a in h.addrs.iter().filter(|a| crate::p2p::dht::addr_ok(a)).take(2) {
            out.push(Ask { addr: a.clone(), key: key.clone(), sha256: h.record_sha256.clone() });
        }
    }
    for r in held.iter().filter(|r| !fresh(r)) {
        if let Some(d) = from_record(r) {
            if !out.iter().any(|a| a.key == d.key) {
                out.push(Ask { addr: d.addr(), key: d.key, sha256: None });
            }
        }
    }
    out.truncate(ASK_MAX);
    out
}

/// Ask each door at once (`fetch`: `host:port` to the door's record, checked by the mesh rules) and keep the records
/// signed by the key that was expected (and, when a pointer named one, with its hash), one per realm.
pub fn ask_doors(asks: &[Ask], fetch: &(dyn Fn(&str) -> Result<Value, String> + Sync)) -> Vec<Value> {
    let got: Vec<Option<Value>> = std::thread::scope(|sc| {
        let hs: Vec<_> = asks.iter().map(|a| sc.spawn(move || fetch(&a.addr).ok())).collect();
        hs.into_iter().map(|h| h.join().ok().flatten()).collect()
    });
    let mut out: Vec<Value> = Vec::new();
    for (a, r) in asks.iter().zip(got) {
        let Some(r) = r else { continue };
        let key_ok = r["beat"]["pubkey"].as_str().is_some_and(|k| k.eq_ignore_ascii_case(&a.key));
        let hash_ok = a.sha256.as_ref().map_or(true, |x| *x == crate::p2p::dht::record_hash(&r));
        if key_ok && hash_ok && from_record(&r).is_some() && !out.iter().any(|o| o["beat"]["pubkey"] == r["beat"]["pubkey"]) {
            out.push(r);
        }
    }
    out
}

/// The real fetch for [`ask_doors`]: the address resolved (a public one only: `host_ok`), then `LLD1 RECORD`.
pub fn fetch_at(addr: &str) -> Result<Value, String> {
    let (host, _) = addr.rsplit_once(':').ok_or("address")?;
    if !host_ok(host.trim_start_matches('[').trim_end_matches(']')) {
        return Err("not a public address".into());
    }
    let sa = addr.to_socket_addrs().map_err(|_| "unknown host".to_string())?.next().ok_or("unknown host")?;
    fetch_record_within(&sa, crate::p2p::mesh::now_secs(), Duration::from_secs(4))
}

/// This player's characters on the door's realm, as saves signed by the realm key (the player countersigns with
/// the world key to keep them: host/charsave.rs).
pub fn saves_at(addr: &SocketAddr, door: &Door, root: &PeerIdentity, now: u64) -> Result<Vec<Value>, String> {
    let world = passport::world_identity(root, &door.realm_id);
    let mut l = Line::open(addr, TIMEOUT)?;
    let chal = l.hello(&door.key)?;
    l.say(&["SAVES", &b64url(identity::canonical(&request(&world, &door.realm_id, &chal, now, CTX_SAVES)).as_bytes())])?;
    let r = l.hear()?;
    if r.len() != 2 || r[0] != "SAVES" {
        return Err("The realm's door didn't answer as a door.".into());
    }
    let v: Value = serde_json::from_slice(&world.open(&un_b64url(&r[1]).ok_or("unreadable")?)?).map_err(|_| "unreadable".to_string())?;
    let mut out = Vec::new();
    for s in v["saves"].as_array().into_iter().flatten().take(50) {
        crate::host::charsave::check_half(s)?;
        if s["save"]["player"].as_str() != Some(world.public_hex().as_str()) || s["save"]["host"].as_str() != Some(door.key.as_str()) {
            return Err("A save from the door isn't this player's on this realm.".into());
        }
        out.push(s.clone());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    const VECTORS: &str = include_str!("p2p/door-v1-vectors.json");

    fn id(b: u8) -> PeerIdentity {
        PeerIdentity::from_seed([b; 32]).unwrap()
    }

    #[test]
    fn door_vectors_from_python() {
        let v: Value = serde_json::from_str(VECTORS).unwrap();
        assert_eq!(v["format"], "leyline-door-v1-vectors");
        let realm = id(9);
        let rid = realm.peer_id.clone();
        assert_eq!(v["keys"]["realm_id"], rid.as_str());
        let world = passport::world_identity(&id(1), &rid);
        assert_eq!(v["keys"]["world_public"], world.public_hex().as_str());
        // the join request: the world key's signature, under the join context only
        let j = &v["join"];
        let req = &j["request"];
        assert_eq!(req["join"]["player"], world.public_hex().as_str());
        assert_eq!(*req, request(&world, &rid, j["chal"].as_str().unwrap(), j["ts"].as_u64().unwrap(), CTX_JOIN), "Ed25519 is deterministic: the same bytes");
        assert!(identity::verify_doc(&world.public_hex(), &req["join"], CTX_JOIN, req["sig"].as_str().unwrap()));
        assert!(!identity::verify_doc(&world.public_hex(), &j["tampered"]["join"], CTX_JOIN, j["tampered"]["sig"].as_str().unwrap()));
        let sr = &j["saves_request"];
        assert!(identity::verify_doc(&world.public_hex(), &sr["join"], CTX_SAVES, sr["sig"].as_str().unwrap()));
        assert!(!identity::verify_doc(&world.public_hex(), &sr["join"], CTX_JOIN, sr["sig"].as_str().unwrap()));
        // the sealed answer opens with the world key and its half countersigns into the vector's whole record
        let plain = world.open(&unhex(v["answer"]["sealed_hex"].as_str().unwrap())).unwrap();
        let a: Value = serde_json::from_slice(&plain).unwrap();
        assert_eq!(a, v["answer"]["plain"]);
        assert_eq!(identity::canonical(&a).as_bytes(), &plain[..], "the same canonical bytes");
        let account = crate::host::worldfriends::name_for(&rid, &world.peer_id);
        assert_eq!(a["account"], account.as_str());
        let rec = passport::login_countersign(&world, &a["half"], &rid, &account).unwrap();
        assert_eq!(rec, v["login"]);
        passport::check_login(&v["login"]).unwrap();
        // the realm record: read by the mesh, its door found, shown as live at host:auth_port
        let now = v["realm"]["now"].as_u64().unwrap();
        let (mid, _, checked) = crate::p2p::mesh::check(&v["realm"]["record"], now, &[]).unwrap();
        assert_eq!(mid, format!("r-{rid}"));
        let d = from_record(&checked).unwrap();
        assert_eq!((d.host.as_str(), d.port, d.auth_port, d.key.as_str()), ("play.example.org", 8087, 3724, realm.public_hex().as_str()));
        let mut view = crate::p2p::mesh::view(&checked, None, now);
        assert_eq!((view["state"].as_str(), view["profile"]["address"].as_str(), view["profile"]["port"].as_u64()), (Some("live"), Some("play.example.org"), Some(3724)));
        assert_eq!(view["connect"]["kind"], "door");
        let realms = crate::realms::parse_community(&json!({"realms": [view.clone()]}));
        assert_eq!(realms.len(), 1);
        assert_eq!((realms[0].address.as_deref(), realms[0].state.as_str()), (Some("play.example.org:3724"), "live"));
        assert_eq!(realms[0].door, Some(json!({"door": "play.example.org:8087", "key": realm.public_hex()})));
        view["connect"]["door"] = json!("10.0.0.5:8087");
        assert_eq!(from_listing(&view), None, "never a private address");
        // the DHT pointer: the same packet dht.rs reads
        let p = &v["pkarr"];
        let it = mainline::MutableItem::new_signed_unchecked(realm.public_key, unhex(p["sig_hex"].as_str().unwrap()).try_into().unwrap(),
            &unhex(p["packet_hex"].as_str().unwrap()), p["seq"].as_i64().unwrap(), None);
        let h = crate::p2p::dht::verify(&it, &realm.public_key).unwrap();
        assert_eq!((h.kind.as_str(), h.addrs.clone(), h.fetch.len()), ("realm", vec!["play.example.org:8087".to_string()], 2));
        assert_eq!(h.record_sha256.as_deref(), Some(crate::p2p::dht::record_hash(&v["realm"]["record"]).as_str()));
        // the character save: the realm key signed it, and the same rows read here make the same `who`
        let c = &v["char_save"];
        crate::host::charsave::check_half(&c["record"]).unwrap();
        let row = c["char_row"].as_array().unwrap().iter().map(|x| x.as_str().unwrap()).collect::<Vec<_>>().join("\t");
        let lists = c["list_rows"].as_array().unwrap().iter().map(|r| r.as_array().unwrap().iter().map(|x| x.as_str().unwrap()).collect::<Vec<_>>().join("\t")).collect::<Vec<_>>().join("\n");
        let q = |sql: &str| -> Result<String, String> { Ok(if sql.starts_with("SELECT c.name") { row.clone() } else { lists.clone() }) };
        let st = crate::host::charsave::read_char(&q, c["guid"].as_u64().unwrap()).unwrap();
        assert_eq!(crate::host::charsave::content(&st), c["record"]["save"]["who"]);
        assert_eq!(c["record"]["save"]["char"], crate::host::charsave::char_id(&rid, 77).as_str());
    }

    fn unhex(s: &str) -> Vec<u8> {
        (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
    }

    /// A door in a thread, the Python door's answers: `full` hands back a kept agreement, `account` overrides.
    fn fake_door(realm: PeerIdentity, mode: &'static str) -> (SocketAddr, std::thread::JoinHandle<Option<Value>>) {
        let ls = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = ls.local_addr().unwrap();
        let h = std::thread::spawn(move || {
            let (s, _) = ls.accept().unwrap();
            let mut l = Line { r: BufReader::new(s.try_clone().unwrap()), w: s };
            let mut line = String::new();
            l.r.read_line(&mut line).unwrap();
            let chal = "0123456789abcdef0123456789abcdef";
            let key = if mode == "other-key" { id(77).public_hex() } else { realm.public_hex() };
            l.say(&["CHAL", chal, &key]).unwrap();
            line.clear();
            l.r.read_line(&mut line).unwrap();
            let p: Vec<&str> = line.trim().split(' ').collect();
            let req: Value = serde_json::from_slice(&un_b64url(p[2]).unwrap()).unwrap();
            let pk = req["join"]["player"].as_str().unwrap().to_string();
            if !identity::verify_doc(&pk, &req["join"], CTX_JOIN, req["sig"].as_str().unwrap()) || req["join"]["chal"] != chal {
                l.say(&["NO", "bad", "request"]).unwrap();
                return None;
            }
            let pid = identity::peer_id(&identity::unhex32(&pk).unwrap());
            let account = if mode == "wrong-account" { "GAAAAAAAAAAAAAAA".to_string() } else { crate::host::worldfriends::name_for(&realm.peer_id, &pid) };
            let half = passport::login_half(&realm, &passport::login_doc(&pk, &realm.peer_id, &account, 1000, 1));
            let mut a = json!({"v": 1, "account": account, "password": "ABCDEFGH12345678"});
            if mode == "full" {
                a["login"] = req["login"].clone();
            } else {
                a["half"] = half.clone();
            }
            let boxed = identity::seal(&identity::unhex32(&pk).unwrap(), identity::canonical(&a).as_bytes()).unwrap();
            l.say(&["OK", &b64url(&boxed)]).unwrap();
            if mode == "full" {
                return None;
            }
            line.clear();
            if l.r.read_line(&mut line).unwrap_or(0) == 0 {
                return None;
            }
            let p: Vec<&str> = line.trim().split(' ').collect();
            let mut rec = half;
            rec["sig_player"] = json!(p[2]);
            passport::check_login(&rec).ok()?;
            l.say(&["KEPT"]).unwrap();
            Some(rec)
        });
        (addr, h)
    }

    fn door_for(realm: &PeerIdentity) -> Door {
        Door { realm_id: realm.peer_id.clone(), key: realm.public_hex(), host: "play.example.org".into(), port: 8087, auth_port: 3724 }
    }

    #[test]
    fn a_player_joins_through_a_door_and_both_keep_the_agreement() {
        let (realm, root) = (id(9), id(1));
        let (addr, h) = fake_door(realm.duplicate(), "half");
        let c = agree_at(&addr, &door_for(&realm), &root, None, 2000, TIMEOUT).unwrap();
        let kept = h.join().unwrap().expect("the door kept it");
        assert_eq!(kept, c.login, "both keep the same record");
        let world = passport::world_identity(&root, &realm.peer_id);
        assert_eq!(c.account, crate::host::worldfriends::name_for(&realm.peer_id, &world.peer_id));
        assert_eq!(c.password, "ABCDEFGH12345678");
        let n = passport::check_login(&c.login).unwrap();
        assert_eq!((n.player, n.host), (world.public_hex(), realm.public_hex()), "the world key, never the root");
        // next time the door hands the kept record back
        let (addr, h) = fake_door(realm.duplicate(), "full");
        let c2 = agree_at(&addr, &door_for(&realm), &root, Some(&c.login), 3000, TIMEOUT).unwrap();
        h.join().unwrap();
        assert_eq!(c2.login, c.login);
        // and the player keeps it in passport/logins.json
        let d = tempfile::tempdir().unwrap();
        passport::keep_player_login(d.path(), &c.login).unwrap();
        assert_eq!(passport::player_login(d.path(), &realm.peer_id), Some(c.login));
    }

    #[test]
    fn a_door_with_another_key_or_another_account_is_refused() {
        let (realm, root) = (id(9), id(1));
        let (addr, h) = fake_door(realm.duplicate(), "other-key");
        let e = agree_at(&addr, &door_for(&realm), &root, None, 2000, TIMEOUT).unwrap_err();
        assert!(e.contains("another realm"), "{e}");
        drop(h);
        let (addr, h) = fake_door(realm.duplicate(), "wrong-account");
        let e = agree_at(&addr, &door_for(&realm), &root, None, 2000, TIMEOUT).unwrap_err();
        assert!(e.contains("isn't this Passport's"), "{e}");
        assert!(h.join().unwrap().is_none(), "nothing signed for a wrong account");
    }

    #[test]
    fn a_door_must_name_a_public_host() {
        for h in ["play.example.org", "203.0.113.5", "2001:db8::1"] {
            assert!(host_ok(h), "{h}");
        }
        for h in ["127.0.0.1", "10.0.0.5", "192.168.1.2", "169.254.1.1", "0.0.0.0", "localhost", "::1", "fe80::1", "fd00::1", "1.2.3", ""] {
            assert!(!host_ok(h), "{h}");
        }
        let rec = |host: &str| json!({"beat": {"realm_id": "aaaaaaaaaaaaaaaa", "pubkey": "ab".repeat(32), "record": {"door": {"v": 1, "host": host, "port": 8087, "auth_port": 3724}}}});
        assert!(from_record(&rec("play.example.org")).is_some());
        assert!(from_record(&rec("192.168.1.2")).is_none());
        let mut newer = rec("play.example.org");
        newer["beat"]["record"]["door"]["v"] = json!(2);
        assert!(from_record(&newer).is_none(), "a newer door method is left to a newer launcher");
    }

    /// The real Python door (hosting/kit/tools/door) with accounts in memory, joined by this launcher's code: the
    /// whole protocol across the two languages. Skipped where python3 or its `cryptography` package is missing.
    /// A door realm record signed by `realm` at `ts`, its door at `host:port`.
    fn door_record(realm: &PeerIdentity, host: &str, port: u16, ts: u64) -> Value {
        let beat = json!({"v": 1, "pubkey": realm.public_hex(), "realm_id": realm.peer_id, "seq": ts * 1000, "ts": ts,
            "record": {"name": "Door realm", "door": {"v": 1, "host": host, "port": port, "auth_port": 3724}},
            "status": {"online": true, "players": 2, "bots": 0}});
        json!({"kind": "realm", "sig": realm.sign_doc("wu-listing-heartbeat-v1", &beat), "beat": beat, "endpoints": []})
    }

    /// A door that answers `LLD1 RECORD` with `rec`, `n` times.
    fn record_door(rec: Value, n: usize) -> SocketAddr {
        let ls = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = ls.local_addr().unwrap();
        std::thread::spawn(move || {
            for _ in 0..n {
                let Ok((s, _)) = ls.accept() else { return };
                let mut l = Line { r: BufReader::new(s.try_clone().unwrap()), w: s };
                let mut line = String::new();
                l.r.read_line(&mut line).unwrap();
                assert_eq!(line.trim(), "LLD1 RECORD");
                l.say(&["REC", &b64url(identity::canonical(&rec).as_bytes())]).unwrap();
            }
        });
        addr
    }

    #[test]
    fn a_door_is_found_from_its_dht_pointer_alone_and_a_stale_record_is_asked_again() {
        use crate::p2p::{dht::Hints, mesh};
        let now = mesh::now_secs();
        let realm = id(41);
        let rec = door_record(&realm, "play.example.org", 8087, now);
        let local = record_door(rec.clone(), 2);
        // the DHT pointer the door puts up: f=peer, a= the door, h= its record
        let ptr = Hints { kind: "realm".into(), ts: now, endpoints: vec![], addrs: vec!["play.example.org:8087".into()],
                          record_sha256: Some(crate::p2p::dht::record_hash(&rec)), fetch: vec!["peer".into()] };
        let asks = to_ask(&[(realm.public_key, ptr.clone())], &[], now);
        assert_eq!(asks, vec![Ask { addr: "play.example.org:8087".into(), key: realm.public_hex(), sha256: ptr.record_sha256.clone() }]);
        // no mirror, no gossip: the record comes from the door itself and lands in the realm list, live, as a door
        let fetch = |a: &str| if a == "play.example.org:8087" { fetch_record(&local, mesh::now_secs()) } else { Err("no".into()) };
        let mut m = mesh::Merged::new();
        assert_eq!(mesh::doors_into(&mut m, &[(realm.public_key, ptr.clone())], now, &fetch), 1);
        let (_, held) = m.recs.get(&format!("r-{}", realm.peer_id)).expect("the door's realm is known");
        assert_eq!(from_record(held).unwrap().addr(), "play.example.org:8087");
        let mut v = json!({"community": {}, "profile": {}});
        patch_view(held, None, now, &mut v);
        assert_eq!(v["state"], "live");
        assert_eq!(v["connect"]["kind"], "door");
        // once held and fresh, the pointer isn't asked again
        assert!(to_ask(&[(realm.public_key, ptr.clone())], &[held.clone()], now).is_empty());
        // a held record gone stale is asked again at its own door
        let later = now + STALE_AFTER + 1;
        assert_eq!(to_ask(&[], &[held.clone()], later), vec![Ask { addr: "play.example.org:8087".into(), key: realm.public_hex(), sha256: None }]);
        // a door answering with another realm's record, or one not matching the pointer's hash, is not taken
        let other = door_record(&id(42), "play.example.org", 8087, now);
        let wrong = |_: &str| Ok(other.clone());
        assert!(ask_doors(&to_ask(&[(realm.public_key, ptr.clone())], &[], now), &wrong).is_empty());
        let newer = door_record(&realm, "play.example.org", 8087, now + 1);
        let changed = |_: &str| Ok(newer.clone());
        assert!(ask_doors(&to_ask(&[(realm.public_key, ptr.clone())], &[], now), &changed).is_empty(), "not the record the pointer named");
        // a pointer that doesn't say f=peer isn't a door's
        let https_only = Hints { fetch: vec!["https://mirror.example.org/mesh/snapshot.json".into()], ..ptr };
        assert!(to_ask(&[(realm.public_key, https_only)], &[], now).is_empty());
        // the real fetch never dials a private address a record or pointer names
        assert!(fetch_at("192.168.1.5:8087").unwrap_err().contains("public"));
        assert!(fetch_at("127.0.0.1:8087").unwrap_err().contains("public"));
    }

    #[test]
    fn the_python_door_end_to_end() {
        let tools = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../hosting/kit/tools");
        let ok = std::process::Command::new("python3").args(["-c", "import cryptography"]).status().is_ok_and(|s| s.success());
        if !ok || !tools.join("door").is_dir() {
            eprintln!("skipped: no python3 with cryptography");
            return;
        }
        let d = tempfile::tempdir().unwrap();
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let cfg = json!({"name": "Rust meets Python", "core": "azerothcore", "build": 12340, "public_host": "play.example.org",
                         "auth_port": 3724, "door_port": port, "listen": format!("127.0.0.1:{port}"), "auth_local": "127.0.0.1:1",
                         "signups": "open", "console": {"kind": "memory"}, "db": null, "push": [], "dht": false});
        std::fs::write(d.path().join("door.json"), cfg.to_string()).unwrap();
        let mut child = std::process::Command::new("python3").args(["-m", "door", "run", "--state"]).arg(d.path())
            .current_dir(&tools).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().unwrap();
        let addr: SocketAddr = format!("127.0.0.1:{port}").parse().unwrap();
        let mut rec = Err(String::new());
        for _ in 0..100 {
            rec = fetch_record(&addr, crate::p2p::mesh::now_secs());
            if rec.is_ok() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let result = (|| -> Result<(), String> {
            let rec = rec?;
            let door = from_record(&rec).ok_or("no door in the record")?;
            assert_eq!(door.port, port);
            let root = id(1);
            let c = agree_at(&addr, &door, &root, None, crate::p2p::mesh::now_secs(), TIMEOUT)?;
            let n = passport::check_login(&c.login)?;
            assert_eq!(n.host, door.key);
            let c2 = agree_at(&addr, &door, &root, Some(&c.login), crate::p2p::mesh::now_secs(), TIMEOUT)?;
            assert_eq!(c2.login, c.login, "the Python door kept what this launcher signed");
            assert_ne!(c2.password, c.password, "a fresh password each join");
            let kept: Value = serde_json::from_str(&std::fs::read_to_string(d.path().join("logins.json")).unwrap()).unwrap();
            assert_eq!(kept[n.player.as_str()], c.login);
            let e = saves_at(&addr, &door, &root, crate::p2p::mesh::now_secs()).unwrap_err();
            assert!(e.contains("no database"), "{e}");
            Ok(())
        })();
        let _ = child.kill();
        let _ = child.wait();
        result.unwrap();
    }
}
