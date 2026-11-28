//! Playing together from anywhere, for every kind of world (docs/leyline/joining.md, docs/UNSTOPPABLE.md): the rules
//! the invites, the countersigning of friends' characters and Join by Passport share. No network here; app.rs and
//! charsave.rs call these, and p2p/linknet.rs carries the bytes.
//!
//! * **Invite ways** ([`tunnel_for_invite`], [`key_way`], [`relay_way`]): the same network first, then by the host's
//!   key from anywhere (p2p/link.rs), then the host's own address where it applies. The old relay tunnel is started
//!   only when a relay is configured ([`relay_configured`]); with none, nothing waits on it, so an invite is instant.
//! * **The world's era in the link** ([`with_era`], [`layout_of_link`]): Leyline Solo's first-era world speaks the
//!   first era's realm list, so the friend's forwarder rewrites it that way.
//! * **Reach records** ([`make_reach`], [`check_reach`]): a friend who claims a lasting login with a Passport *world
//!   key* adds, sealed inside the claim (only the host reads it), their Friends key and the Passport root's signature
//!   over `{realm, world key, root}`. It is sent only to a host who is on the friend's Friends list
//!   ([`reach_for_claim`]), so world keys still never link for anyone else. The host keeps it
//!   (`<share>/reach.json`) and so can ask that friend, over the friends' network, to countersign the host's save of
//!   their character ([`countersign_to`]).
//! * **Join by Passport** ([`make_door`], [`check_door`], [`door_link`]): while a world is shared and the host lets
//!   friends join without an invite ([`friends_join`]), the host's presence (sealed to each friend) carries a
//!   *door*: the world's id, kind and name, its knock secret and the host's device key, signed by the world's own
//!   key. A friend's Join builds the usual lasting-login link from it; the host lets them in without a ticket only
//!   when their reach record shows a Friends friend ([`vouched_with`]). Anyone else is refused.

use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::identity::{self, PeerIdentity};

pub const CTX_REACH: &str = "leyline-world-reach-v1";
pub const CTX_DOOR: &str = "leyline-world-door-v1";
/// `<share>/friends-join`: "on" or "off" (no file: on for a world shared with friends, off for a public one).
pub const FRIENDS_JOIN_FILE: &str = "friends-join";
/// `<share>/reach.json`: world key (hex) -> reach record.
pub const REACH_FILE: &str = "reach.json";
pub const REACH_MAX: usize = 512;
/// A door older than this is stale (presence is resent every few minutes while the host is online).
pub const DOOR_TTL: u64 = 6 * 3600;
/// The link part that says the world is Leyline Solo's first-era one.
pub const ERA_CLASSIC: &str = "era=classic";
/// The guest-login slot of a link that carries no one-time login (a door's): `guest_in` reads no login from it.
pub const NO_GUEST: &str = "-";
pub const DOOR_KINDS: [&str; 4] = ["single", "vanilla", "bossrush", "classic"];

// ------------------------------------------------------------------------------------------------ invite ways

/// One way in, as the invite card lists it (app.rs `InviteWay`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Way {
    pub id: &'static str,
    pub ok: bool,
    pub line: String,
}

/// A relay of ours to start the old tunnel to: none with the server features off (addresses.rs).
pub fn relay_configured() -> bool {
    !crate::addresses::dead_host(crate::realms::RELAY)
}

/// The relay tunnel for an invite: only when `configured`; then `start` once and `poll` every `step` until it is up,
/// says why not, or `tries` run out. With none configured, `none()` at once: no start, no wait.
pub fn tunnel_for_invite<T: TunnelLike>(configured: bool, start: impl FnOnce() -> T, mut poll: impl FnMut() -> T, tries: u32, step: Duration, none: impl FnOnce() -> T) -> T {
    if !configured {
        return none();
    }
    let mut t = start();
    for _ in 0..tries {
        if t.settled() {
            break;
        }
        std::thread::sleep(step);
        t = poll();
    }
    t
}

/// What [`tunnel_for_invite`] needs of a tunnel state.
pub trait TunnelLike {
    fn settled(&self) -> bool;
}

impl TunnelLike for crate::host::litenet::TunnelState {
    fn settled(&self) -> bool {
        self.connected || !self.last_error.is_empty()
    }
}

/// The tunnel state for "no relay": its realm id, and why.
pub fn no_relay(realm_id: &str) -> crate::host::litenet::TunnelState {
    crate::host::litenet::TunnelState { relay: crate::realms::RELAY.into(), realm_id: realm_id.into(), last_error: crate::host::litenet::RELAY_GONE.into(), ..Default::default() }
}

/// The relay way's line.
pub fn relay_way(t: &crate::host::litenet::TunnelState) -> Way {
    if t.last_error.is_empty() && (t.connected || t.running) {
        Way { id: "relay", ok: true, line: "Leyline relay: on (works from anywhere; the relay only passes the game's connection through).".into() }
    } else if t.last_error == crate::host::litenet::RELAY_GONE {
        Way { id: "relay", ok: false, line: "Leyline relay: none (friends come in by your key from anywhere, or on the same network).".into() }
    } else {
        Way { id: "relay", ok: false, line: format!("Leyline relay: {}", t.last_error) }
    }
}

/// The way by key (p2p/link.rs `offer_world`'s answer).
pub fn key_way(offered: &Result<(), String>) -> Way {
    match offered {
        Ok(()) => Way { id: "key", ok: true, line: "From anywhere: on (your friend's launcher reaches this PC by its key; nothing of ours in between).".into() },
        Err(e) => Way { id: "key", ok: false, line: format!("From anywhere: off ({e}).") },
    }
}

/// Your Den with no relay: an old tunnel's address (`<dens>/den-lite.public`) taken out, so Den Lite's friends'
/// realm list names its own port on 127.0.0.1, which the friend's forwarder rewrites (p2p/linknet.rs `guest_start`).
pub fn forget_relay_address(den_dir: &Path) {
    if !relay_configured() {
        let _ = std::fs::remove_file(den_dir.join("den-lite.public"));
    }
}

// ------------------------------------------------------------------------------------------------ the era in a link

/// The link with the first era's mark (`classic`), or as it is.
pub fn with_era(link: &str, classic: bool) -> String {
    if classic && !classic_link(link) {
        format!("{link}~~{ERA_CLASSIC}")
    } else {
        link.to_string()
    }
}

pub fn classic_link(link: &str) -> bool {
    link.split_once('#').is_some_and(|(_, f)| f.split("~~").skip(1).any(|p| p == ERA_CLASSIC))
}

/// The realm list the friend's forwarder rewrites (host/worldshare.rs).
pub fn layout_of_link(link: &str) -> crate::host::worldshare::Layout {
    if classic_link(link) {
        crate::host::worldshare::Layout::Classic
    } else {
        crate::host::worldshare::Layout::Wrath
    }
}

// ------------------------------------------------------------------------------------------------ names

/// The host's name on an invite: the Passport's name when set, else the Friends profile's.
pub fn host_name(app: &Path, me: &PeerIdentity, now: u64) -> String {
    let p = crate::passport::State::load(app, me).name;
    let n = if p.trim().is_empty() { crate::p2p::friends::Book::load(app, me, now).0.profile.name } else { p };
    crate::host::invite::clean_name(&n)
}

/// `<share>/world-name`: the name the host gave this world (shown on invites and to friends).
pub const WORLD_NAME_FILE: &str = "world-name";

/// The world's own name: the host's, else `usual` (the kind's name).
pub fn world_name(share: &Path, usual: &str) -> String {
    let n = std::fs::read_to_string(share.join(WORLD_NAME_FILE)).map(|t| crate::host::invite::clean_name(&t)).unwrap_or_default();
    if n.is_empty() {
        usual.to_string()
    } else {
        n
    }
}

/// The name the host gave (none: ""), as an invite carries it.
pub fn given_world_name(share: &Path) -> String {
    std::fs::read_to_string(share.join(WORLD_NAME_FILE)).map(|t| crate::host::invite::clean_name(&t)).unwrap_or_default()
}

/// Name a world ("" takes the name off). The name as kept.
pub fn set_world_name(share: &Path, name: &str) -> Result<String, String> {
    let n = crate::host::invite::clean_name(name);
    std::fs::create_dir_all(share).map_err(|e| e.to_string())?;
    if n.is_empty() {
        let _ = std::fs::remove_file(share.join(WORLD_NAME_FILE));
    } else {
        std::fs::write(share.join(WORLD_NAME_FILE), format!("{n}\n")).map_err(|e| e.to_string())?;
    }
    Ok(n)
}

// ------------------------------------------------------------------------------------------------ reach records

fn hex64(v: Option<&Value>) -> Option<String> {
    v.and_then(Value::as_str).filter(|s| identity::unhex32(s).is_some()).map(str::to_ascii_lowercase)
}

/// The friend's side: their Friends key and the root's signature over this world's world key.
pub fn make_reach(root: &PeerIdentity, realm_id: &str) -> Value {
    let wk = crate::passport::world_identity(root, realm_id);
    let doc = json!({"v": 1, "realm": realm_id, "world": wk.public_hex(), "root": root.public_hex()});
    // signed by this PC's Passport device key when it has one (identity.rs `sign_owned`); root-signed ones still check
    let (sig, dev) = root.sign_owned(CTX_REACH, &doc);
    let mut rec = json!({"doc": doc, "sig": sig});
    if let Some(d) = dev {
        rec["dev"] = d;
    }
    rec
}

/// A reach record for `realm_id` and the world key `world_pk`: the Friends key (hex) it names.
pub fn check_reach(rec: &Value, realm_id: &str, world_pk: &str) -> Result<String, String> {
    let d = rec.get("doc").filter(|d| d["v"] == 1).ok_or("no reach record")?;
    if d.as_object().is_some_and(|o| o.len() != 4) {
        return Err("reach record".into());
    }
    let root = hex64(d.get("root")).ok_or("root")?;
    if d["realm"].as_str() != Some(realm_id) || hex64(d.get("world")).as_deref() != Some(world_pk.to_ascii_lowercase().as_str()) {
        return Err("another world's or another key's reach record".into());
    }
    if root == world_pk.to_ascii_lowercase() {
        return Err("a world key isn't a Friends key".into());
    }
    if !crate::passport::verify_owned(&root, d, CTX_REACH, rec["sig"].as_str().unwrap_or(""), rec.get("dev")) {
        return Err("the reach record's signature".into());
    }
    Ok(root)
}

/// The friend's side, for a claim: a reach record only for a host on this player's Friends list (the invite's
/// `key=`), so a world key is tied to the Friends key for that host alone.
pub fn reach_for_claim(app: &Path, root: &PeerIdentity, realm_id: &str, host: Option<[u8; 32]>, now: u64) -> Option<Value> {
    let h = host?;
    let (book, _) = crate::p2p::friends::Book::load(app, root, now);
    book.is_friend(root, &identity::peer_id(&h)).then(|| make_reach(root, realm_id))
}

fn reach_path(share: &Path) -> PathBuf {
    share.join(REACH_FILE)
}

fn reach_book(share: &Path) -> serde_json::Map<String, Value> {
    std::fs::read_to_string(reach_path(share)).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()).and_then(|v| v.as_object().cloned()).unwrap_or_default()
}

/// The host keeps a friend's reach record (checked) under their world key.
pub fn keep_reach(share: &Path, realm_id: &str, world_pk: &str, rec: &Value) -> Result<(), String> {
    check_reach(rec, realm_id, world_pk)?;
    let mut b = reach_book(share);
    if b.get(&world_pk.to_ascii_lowercase()) == Some(rec) {
        return Ok(());
    }
    if b.len() >= REACH_MAX && !b.contains_key(&world_pk.to_ascii_lowercase()) {
        return Err("too many friends' records on this world".into());
    }
    b.insert(world_pk.to_ascii_lowercase(), rec.clone());
    std::fs::create_dir_all(share).map_err(|e| e.to_string())?;
    crate::settings::write_atomic(&reach_path(share), serde_json::to_string_pretty(&Value::Object(b)).map_err(|e| e.to_string())?.as_bytes()).map_err(|e| e.to_string())
}

/// The Friends key behind a friend's world key on this world, from the record kept (re-checked).
pub fn reach_root(share: &Path, realm_id: &str, world_pk: &str) -> Option<String> {
    let b = reach_book(share);
    b.get(&world_pk.to_ascii_lowercase()).and_then(|r| check_reach(r, realm_id, world_pk).ok())
}

/// Whom to ask to countersign a save for the player key `player_pk` on this world: that key itself when it is a
/// friend's Friends key (older logins), else the Friends key its reach record names, when that one is a friend now.
pub fn countersign_to(share: &Path, realm_id: &str, player_pk: &str, friends: &[String]) -> Option<String> {
    let k = player_pk.to_ascii_lowercase();
    if friends.iter().any(|f| f.eq_ignore_ascii_case(&k)) {
        return Some(k);
    }
    reach_root(share, realm_id, &k).filter(|r| friends.iter().any(|f| f.eq_ignore_ascii_case(r)))
}

/// Friends may join this world without an invite: the host's setting, else on unless the world is public.
pub fn friends_join(share: &Path, public: bool) -> bool {
    match std::fs::read_to_string(share.join(FRIENDS_JOIN_FILE)).map(|t| t.trim().to_ascii_lowercase()) {
        Ok(t) if t == "on" => true,
        Ok(t) if t == "off" => false,
        _ => !public,
    }
}

pub fn set_friends_join(share: &Path, on: bool) -> Result<(), String> {
    std::fs::create_dir_all(share).map_err(|e| e.to_string())?;
    std::fs::write(share.join(FRIENDS_JOIN_FILE), if on { "on\n" } else { "off\n" }).map_err(|e| e.to_string())
}

/// The host's side of a claim with no ticket: let in when this world lets friends join without an invite and the
/// claim's reach record (for its own key) names someone `is_friend` says is a Friends friend.
pub fn vouched_with(share: &Path, realm_id: &str, claim_key: &str, reach: Option<&Value>, public: bool, is_friend: &dyn Fn(&str) -> bool) -> bool {
    friends_join(share, public) && reach.and_then(|r| check_reach(r, realm_id, claim_key).ok()).is_some_and(|root| is_friend(&root))
}

/// [`vouched_with`] against the running friends list (none running: no one is vouched for).
pub fn vouched(share: &Path, realm_id: &str, claim_key: &str, reach: Option<&Value>) -> bool {
    let Some(h) = crate::p2p::friendnet::current() else { return false };
    let is_friend = |root: &str| identity::unhex32(root).is_some_and(|k| h.book.lock().map(|b| b.is_friend(&h.me, &identity::peer_id(&k))).unwrap_or(false));
    vouched_with(share, realm_id, claim_key, reach, false, &is_friend)
}

// ------------------------------------------------------------------------------------------------ the door

/// A door, checked.
#[derive(Clone, PartialEq, Eq)]
pub struct Door {
    pub realm: String,
    pub kind: String,
    pub name: String,
    pub secret: String,
    pub device: String,
    pub ts: u64,
}

impl std::fmt::Debug for Door {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Door").field("realm", &self.realm).field("kind", &self.kind).field("name", &self.name).finish_non_exhaustive()
    }
}

fn secret_ok(s: &str) -> bool {
    (16..=40).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
}

/// The host's side: "my world is open to friends", signed by the world's own key (`realm_key`, whose peer id is the
/// world's id). Sealed to each friend inside presence; never on a card or a list.
pub fn make_door(realm_key: &PeerIdentity, kind: &str, name: &str, secret: &str, device_hex: &str, now: u64) -> Result<Value, String> {
    if !DOOR_KINDS.contains(&kind) || !secret_ok(secret) || identity::unhex32(device_hex).is_none() {
        return Err("That world can't be opened to friends.".into());
    }
    let doc = json!({"v": 1, "rk": realm_key.public_hex(), "w": realm_key.peer_id, "k": kind, "n": crate::host::invite::clean_name(name),
        "s": secret, "d": device_hex.to_ascii_lowercase(), "ts": now});
    Ok(json!({"doc": doc, "sig": realm_key.sign_doc(CTX_DOOR, &doc)}))
}

/// A door from a friend's presence: the world key's signature, the world id is that key's, the fields, fresh.
pub fn check_door(v: &Value, now: u64) -> Result<Door, String> {
    let d = v.get("doc").filter(|d| d["v"] == 1).ok_or("no door")?;
    let o = d.as_object().ok_or("door")?;
    if o.keys().any(|k| !["v", "rk", "w", "k", "n", "s", "d", "ts"].contains(&k.as_str())) {
        return Err("door".into());
    }
    let rk = hex64(d.get("rk")).ok_or("door key")?;
    let s = |k: &str| d.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    if s("w") != identity::peer_id(&identity::unhex32(&rk).unwrap_or_default()) {
        return Err("a door for another world".into());
    }
    if !DOOR_KINDS.contains(&s("k").as_str()) || !secret_ok(&s("s")) || hex64(d.get("d")).is_none() || crate::host::invite::clean_name(&s("n")) != s("n") {
        return Err("door".into());
    }
    let ts = d.get("ts").and_then(Value::as_u64).ok_or("door")?;
    if now.saturating_sub(ts) > DOOR_TTL || ts > now + 600 {
        return Err("an old door".into());
    }
    if !identity::verify_doc(&rk, d, CTX_DOOR, v["sig"].as_str().unwrap_or("")) {
        return Err("the door's signature".into());
    }
    Ok(Door { realm: s("w"), kind: s("k"), name: s("n"), secret: s("s"), device: s("d"), ts })
}

/// What the Friends page may know of a door: the world's kind and name (never its secret).
pub fn door_view(v: &Value, now: u64) -> Option<Value> {
    if v.is_null() {
        return None;
    }
    check_door(v, now).ok().map(|d| json!({"kind": d.kind, "name": d.name}))
}

/// The link `join_invite` joins with for a door: the world's id and secret, no one-time login, the mark that the
/// world answers claims, its era, and the host's key and device key for the way from anywhere.
pub fn door_link(d: &Door, host_pk_hex: &str) -> String {
    let base = format!("{}~~{NO_GUEST}", crate::host::litenet::invite_link(crate::realms::RELAY, &d.realm, &d.secret, None));
    let l = with_era(&crate::host::worldfriends::with_mark(&base), d.kind == "classic");
    crate::p2p::link::with_key(&l, host_pk_hex, &d.device)
}

// ------------------------------------------------------------------------------------------------ tests

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    fn key(n: u8) -> PeerIdentity {
        PeerIdentity::from_seed([n; 32]).unwrap()
    }

    #[derive(Clone, Default)]
    struct T {
        connected: bool,
        err: String,
    }
    impl TunnelLike for T {
        fn settled(&self) -> bool {
            self.connected || !self.err.is_empty()
        }
    }

    #[test]
    fn an_invite_never_waits_on_a_relay_that_isnt_there() {
        // no relay configured: nothing started, nothing polled, back at once
        let started = std::cell::Cell::new(false);
        let t0 = Instant::now();
        let t = tunnel_for_invite(false, || { started.set(true); T::default() }, || panic!("polled"), 40, Duration::from_millis(200), || T { err: "none".into(), ..Default::default() });
        assert!(t0.elapsed() < Duration::from_millis(50), "{:?}", t0.elapsed());
        assert!(!started.get() && t.err == "none");
        // a relay that refuses: back at its first answer
        let t0 = Instant::now();
        let mut n = 0;
        let t = tunnel_for_invite(true, T::default, || { n += 1; T { err: if n >= 2 { "refused".into() } else { String::new() }, ..Default::default() } }, 40, Duration::from_millis(10), T::default);
        assert_eq!((t.err.as_str(), n), ("refused", 2));
        assert!(t0.elapsed() < Duration::from_millis(200));
        // one that never answers: bounded by tries x step, never more
        let t0 = Instant::now();
        let t = tunnel_for_invite(true, T::default, T::default, 5, Duration::from_millis(10), T::default);
        assert!(!t.settled());
        let e = t0.elapsed();
        assert!(e >= Duration::from_millis(50) && e < Duration::from_millis(400), "{e:?}");
        // already up: no wait
        let t0 = Instant::now();
        assert!(tunnel_for_invite(true, || T { connected: true, ..Default::default() }, || panic!("polled"), 40, Duration::from_millis(200), T::default).connected);
        assert!(t0.elapsed() < Duration::from_millis(50));
        // this build: no relay of ours, so the invite skips it; the line says so plainly
        assert!(!relay_configured());
        let w = relay_way(&no_relay("abcdefghijk2345a"));
        assert!(!w.ok && w.line.contains("by your key"), "{}", w.line);
        assert!(key_way(&Ok(())).ok && !key_way(&Err("x".into())).ok);
    }

    #[test]
    fn a_world_keeps_the_name_its_host_gave_it() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(world_name(d.path(), "Single player"), "Single player");
        assert_eq!(given_world_name(d.path()), "");
        assert_eq!(set_world_name(d.path(), "  Greenvale<b> ").unwrap(), "Greenvaleb");
        assert_eq!(world_name(d.path(), "Single player"), "Greenvaleb");
        assert_eq!(given_world_name(d.path()), "Greenvaleb");
        set_world_name(d.path(), "").unwrap();
        assert_eq!(world_name(d.path(), "Single player"), "Single player");
    }

    #[test]
    fn the_era_rides_in_the_link() {
        let l = crate::host::litenet::invite_link("relay.example.org", "abcdefghijk2345a", "ABCDEFGHJKLMNPQRSTUVWXYZ", Some(("GABC12345", "PASS1234WORD")));
        assert_eq!(layout_of_link(&l), crate::host::worldshare::Layout::Wrath);
        let c = with_era(&l, true);
        assert!(classic_link(&c) && with_era(&c, true) == c);
        assert_eq!(layout_of_link(&c), crate::host::worldshare::Layout::Classic);
        assert_eq!(crate::host::litenet::guest_in(&c), Some(("GABC12345".into(), "PASS1234WORD".into())), "the login still reads");
        assert!(crate::realms::parse_invite(&c).is_some());
        assert_eq!(with_era(&l, false), l);
    }

    #[test]
    fn a_reach_record_ties_a_world_key_to_a_friends_key_for_one_world() {
        let f = key(3);
        let realm = identity::peer_id(&key(30).public_key);
        let wk = crate::passport::world_identity(&f, &realm).public_hex();
        let r = make_reach(&f, &realm);
        assert_eq!(check_reach(&r, &realm, &wk).unwrap(), f.public_hex());
        // another world, another key, a changed field, someone else's signature: refused
        assert!(check_reach(&r, "abcdefghijk2345a", &wk).is_err());
        assert!(check_reach(&r, &realm, &key(4).public_hex()).is_err());
        let mut x = r.clone();
        x["doc"]["root"] = json!(key(4).public_hex());
        assert!(check_reach(&x, &realm, &wk).is_err(), "a root can't be swapped in");
        let mut y = r.clone();
        y["doc"]["extra"] = json!(1);
        assert!(check_reach(&y, &realm, &wk).is_err());
        // signed by the friend's device key (passport.rs `verify_owned`), and not by another Passport's device
        let dk = key(203);
        let fd = key(3).with_device([203; 32], crate::passport::make_device(&f, &dk.public_hex(), "Desk", 1_700_000_000, 1_700_000_000)).unwrap();
        let rd = make_reach(&fd, &realm);
        assert!(rd.get("dev").is_some());
        assert_eq!(check_reach(&rd, &realm, &wk).unwrap(), f.public_hex());
        let mut forged = rd.clone();
        forged["dev"] = crate::passport::make_device(&key(4), &dk.public_hex(), "Desk", 1_700_000_000, 1_700_000_000);
        assert!(check_reach(&forged, &realm, &wk).is_err());
        // kept by the host, and whom to ask to countersign
        let d = tempfile::tempdir().unwrap();
        keep_reach(d.path(), &realm, &wk, &r).unwrap();
        assert!(keep_reach(d.path(), &realm, &key(5).public_hex(), &r).is_err(), "kept only under its own key");
        assert_eq!(reach_root(d.path(), &realm, &wk), Some(f.public_hex()));
        let friends = vec![f.public_hex(), key(9).public_hex()];
        assert_eq!(countersign_to(d.path(), &realm, &wk, &friends), Some(f.public_hex()), "the world key's friend");
        assert_eq!(countersign_to(d.path(), &realm, &key(9).public_hex(), &friends), Some(key(9).public_hex()), "an older login: its own key");
        assert_eq!(countersign_to(d.path(), &realm, &wk, &[key(9).public_hex()]), None, "not a friend any more: not asked");
        assert_eq!(countersign_to(d.path(), &realm, &key(6).public_hex(), &friends), None, "no record");
    }

    #[test]
    fn friends_join_without_an_invite_only_when_the_host_allows_and_they_are_friends() {
        let d = tempfile::tempdir().unwrap();
        let f = key(3);
        let realm = identity::peer_id(&key(30).public_key);
        let wk = crate::passport::world_identity(&f, &realm).public_hex();
        let r = make_reach(&f, &realm);
        let fr = f.public_hex();
        let is_friend = move |k: &str| k == fr;
        // default: on for a world shared with friends, off for a public one
        assert!(friends_join(d.path(), false) && !friends_join(d.path(), true));
        assert!(vouched_with(d.path(), &realm, &wk, Some(&r), false, &is_friend));
        assert!(!vouched_with(d.path(), &realm, &wk, Some(&r), true, &is_friend), "public: an invite is needed");
        // a stranger, no record, a record for another key: refused
        let s = key(8);
        let swk = crate::passport::world_identity(&s, &realm).public_hex();
        assert!(!vouched_with(d.path(), &realm, &swk, Some(&make_reach(&s, &realm)), false, &is_friend), "not a friend");
        assert!(!vouched_with(d.path(), &realm, &wk, None, false, &is_friend));
        assert!(!vouched_with(d.path(), &realm, &swk, Some(&r), false, &is_friend), "a friend's record on someone else's claim");
        // the host turns it off: refused; on again for a public world: allowed
        set_friends_join(d.path(), false).unwrap();
        assert!(!vouched_with(d.path(), &realm, &wk, Some(&r), false, &is_friend));
        set_friends_join(d.path(), true).unwrap();
        assert!(vouched_with(d.path(), &realm, &wk, Some(&r), true, &is_friend));
        // nothing running here: nobody is vouched for
        assert!(!vouched(d.path(), &realm, &wk, Some(&r)));
    }

    #[test]
    fn a_door_opens_to_the_usual_join_link_and_nothing_else() {
        let rk = key(30);
        let dev = identity::hex(&[9u8; 32]);
        let v = make_door(&rk, "single", "Bo's world", "ABCDEFGHJKLMNPQRSTUVWXYZ", &dev, 1_000).unwrap();
        let d = check_door(&v, 1_100).unwrap();
        assert_eq!((d.realm.as_str(), d.kind.as_str(), d.name.as_str()), (rk.peer_id.as_str(), "single", "Bo's world"));
        assert!(!format!("{d:?}").contains("ABCDEFGH"), "never the secret in logs");
        let shown = door_view(&v, 1_100).unwrap();
        assert_eq!(shown, json!({"kind": "single", "name": "Bo's world"}));
        assert!(!shown.to_string().contains("ABCDEFGH"));
        // the link: the world's id and secret, no one-time login, the claim mark, the host's keys
        let host = key(1);
        let l = door_link(&d, &host.public_hex());
        let (_, rid, secret) = crate::realms::parse_invite(&l).unwrap();
        assert_eq!((rid.as_str(), secret.as_str()), (rk.peer_id.as_str(), "ABCDEFGHJKLMNPQRSTUVWXYZ"));
        assert_eq!(crate::host::litenet::guest_in(&l), None);
        assert!(crate::host::worldfriends::marked(&l));
        assert_eq!(crate::p2p::link::key_in(&l), Some(host.public_key));
        assert_eq!(crate::p2p::link::device_in(&l), Some([9u8; 32]));
        assert_eq!(layout_of_link(&l), crate::host::worldshare::Layout::Wrath);
        let c = check_door(&make_door(&rk, "classic", "First", "ABCDEFGHJKLMNPQRSTUVWXYZ", &dev, 1_000).unwrap(), 1_000).unwrap();
        assert_eq!(layout_of_link(&door_link(&c, &host.public_hex())), crate::host::worldshare::Layout::Classic);
        // forged, another world's id, old, or a bad field: refused
        let mut x = v.clone();
        x["doc"]["s"] = json!("ZZZZZZZZZZZZZZZZZZZZZZZZ");
        assert!(check_door(&x, 1_100).is_err());
        let mut y = v.clone();
        y["doc"]["w"] = json!("abcdefghijk2345a");
        assert!(check_door(&y, 1_100).is_err());
        assert!(check_door(&v, 1_000 + DOOR_TTL + 1).is_err());
        assert!(door_view(&Value::Null, 1).is_none() && door_view(&json!({"doc": 1}), 1).is_none());
        assert!(make_door(&rk, "den", "x", "ABCDEFGHJKLMNPQRSTUVWXYZ", &dev, 1).is_err());
        assert!(make_door(&rk, "single", "x", "short", &dev, 1).is_err());
    }
}
