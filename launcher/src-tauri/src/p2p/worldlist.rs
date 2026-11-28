//! "List this world": a host lists a running world on the Leyline network with one switch, and players find it on
//! the Realms page and join it by the host's key. No server of ours (docs/leyline/host-for-friends.md, "List your
//! world"; docs/UNSTOPPABLE.md).
//!
//! **The host's side.**
//! * The choice is kept per world in `<app>/listed-worlds.json` (`Saved`): listed or not, the world's public join
//!   code, its tags, and the player's own region (one per PC). Off by default.
//! * While a listed world runs, its launcher signs a realm heartbeat under the world's own realm key
//!   (`<share>/state/realm.key`, the key its invites and claims already use) in the mesh's format (p2p/mesh.rs:
//!   `kind: realm`, context `wu-listing-heartbeat-v1`): name, template and rules, players and bots online, the
//!   launcher's version as a data field, region, tags, `since` (when the world started being listed), and how to
//!   join: `record.join = {by: "key", peer, device, code}` (the host's peer key and this PC's connection key, the
//!   iroh endpoint id, and the public join code). No address, ever. It is put in this PC's record store (so friends
//!   and launchers on the same network get it by gossip, p2p/gossip.rs) and as a pointer on the DHT
//!   (`dht::publish_realm`, the record's hash in it), and put again every [`REFRESH`] seconds (records live 15
//!   minutes, `mesh::REALM_TTL`). [`Ticker`] decides when.
//! * When the world stops or is unlisted: a signed **closing** record (`status.online: false, closing: true`, no join
//!   block, a higher `seq`) replaces the live one wherever it travels, the DHT pointer is withdrawn, and the public
//!   code stops working at once (it is forgotten here and a new one is made the next time the world is listed).
//! * The public code opens the same doors an invite's secret does, for this world only: the connection's knock
//!   (p2p/linknet.rs `precheck` asks [`public_knock_ok`]) and the lasting-login claim (host/worldfriends.rs
//!   `handle_full` asks [`public_code`]), so a stranger's launcher makes its lasting login the way an invited
//!   friend's does, with no invite.
//!
//! **The player's side.**
//! * The mesh's realm list (`mesh::realms_doc`) carries the verified heartbeat of every key-joined world; [`from_doc`]
//!   / [`listed_of`] turn them into [`Listed`] cards (expired and closing ones left out, the player's own blocks too),
//!   in a fair order ([`order`]): players online, how long it has been listed, how fresh the heartbeat is and the
//!   measured round trip when there is one. Never paid, never picked by us: there is no field for either.
//! * Join builds an invite-shaped link from the record ([`join_link`]: `#<code>~~-~~lf1~~key=..~~dev=..`) and goes the
//!   usual way (`join_invite`: by key, then the lasting-login claim).
//! * Report: this player's own block (`mesh::set_local_block`), and optionally a report record signed by the player's
//!   key for the council ([`report_record`]), kept in `<app>/mesh-reports.json` to send them. Council blocks are the
//!   mesh's own (two of three keys).

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use super::mesh::{self, Merged};

/// A listed world's heartbeat is put again this often (seconds) while it runs.
pub const REFRESH: u64 = 5 * 60;
pub const FILE: &str = "listed-worlds.json";
pub const REPORTS_FILE: &str = "mesh-reports.json";
const CTX_HEARTBEAT: &str = "wu-listing-heartbeat-v1";
pub const CTX_REPORT: &str = "leyline-mesh-report-v1";
/// The tags a host may put on a listed world (realms.rs TAGS).
pub const TAGS: &[&str] = crate::realms::TAGS;
pub const REASONS: &[&str] = &["rude", "cheat", "gamedata", "spam", "broken", "other"];
const MAX_LISTED: usize = 500;

fn now() -> u64 {
    mesh::now_secs()
}

// ------------------------------------------------------------------------------------------------ the saved choice

/// One world's listing choice.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WorldListing {
    pub listed: bool,
    /// The public join code (26 base32 letters, upper case), made when the world is listed; empty when it isn't.
    pub code: String,
    pub tags: Vec<String>,
    /// When it was listed (the heartbeat's `since`).
    pub since: u64,
}

/// `<app>/listed-worlds.json`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    pub v: u32,
    /// The player's own region (realms.rs REGIONS), or empty.
    pub region: String,
    /// By world word (host/engine.rs Kind::word).
    pub worlds: BTreeMap<String, WorldListing>,
}

static FILE_LOCK: Mutex<()> = Mutex::new(());

pub fn path(app: &Path) -> PathBuf {
    app.join(FILE)
}

pub fn load(app: &Path) -> Saved {
    let mut s: Saved = std::fs::read(path(app)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    s.region = clean_region(&s.region);
    for w in s.worlds.values_mut() {
        w.tags = clean_tags(&w.tags);
        if !code_ok(&w.code) {
            w.code.clear();
        }
    }
    s
}

pub fn save(app: &Path, s: &Saved) -> Result<(), String> {
    let mut s = s.clone();
    s.v = 1;
    let t = serde_json::to_string_pretty(&s).map_err(|e| e.to_string())?;
    crate::settings::write_atomic(&path(app), t.as_bytes()).map_err(|e| e.to_string())
}

pub fn clean_region(r: &str) -> String {
    if crate::realms::REGIONS.contains(&r) { r.to_string() } else { String::new() }
}

pub fn clean_tags(t: &[String]) -> Vec<String> {
    TAGS.iter().filter(|x| t.iter().any(|y| y == *x)).map(|x| x.to_string()).collect()
}

/// A public join code: what an invite's secret looks like (realms.rs parse_invite: 16 to 40 of A-Z, 2-7).
pub fn code_ok(c: &str) -> bool {
    c.len() == 26 && c.bytes().all(|b| b.is_ascii_uppercase() || (b'2'..=b'7').contains(&b))
}

pub fn new_code() -> Result<String, String> {
    Ok(crate::identity::random_b32(16)?.to_ascii_uppercase())
}

/// Turn a world's listing on or off and keep it. On: a public code is made if there is none. Off: the code is
/// forgotten (the next listing gets a new one). The world's listing as it is now.
pub fn set_listed(app: &Path, kind: &str, listed: bool, t: u64) -> Result<WorldListing, String> {
    let _g = FILE_LOCK.lock().map_err(|_| "busy")?;
    let mut s = load(app);
    let w = s.worlds.entry(kind.to_string()).or_default();
    w.listed = listed;
    if listed {
        if !code_ok(&w.code) {
            w.code = new_code()?;
        }
        if w.since == 0 {
            w.since = t;
        }
    } else {
        w.code.clear();
        w.since = 0;
    }
    let out = w.clone();
    save(app, &s)?;
    Ok(out)
}

/// The player's region and a world's tags.
pub fn set_details(app: &Path, kind: Option<&str>, region: Option<&str>, tags: Option<&[String]>) -> Result<Saved, String> {
    let _g = FILE_LOCK.lock().map_err(|_| "busy")?;
    let mut s = load(app);
    if let Some(r) = region {
        if !r.is_empty() && clean_region(r).is_empty() {
            return Err("That isn't one of the regions.".into());
        }
        s.region = clean_region(r);
    }
    if let (Some(k), Some(t)) = (kind, tags) {
        s.worlds.entry(k.to_string()).or_default().tags = clean_tags(t);
    }
    save(app, &s)?;
    Ok(s)
}

// ------------------------------------------------------------------------------------------------ the public code

static PUBLIC: Mutex<BTreeMap<String, String>> = Mutex::new(BTreeMap::new());

/// While a world is listed its public code opens its door (`code` None: closed).
pub fn set_public(realm_id: &str, code: Option<&str>) {
    let mut g = PUBLIC.lock().unwrap_or_else(|e| e.into_inner());
    match code.filter(|c| code_ok(c)) {
        Some(c) => {
            g.insert(realm_id.to_string(), c.to_string());
        }
        None => {
            g.remove(realm_id);
        }
    }
}

/// The public code of a world listed from this PC now (host/worldfriends.rs: a claim made with it is let in).
pub fn public_code(realm_id: &str) -> Option<String> {
    PUBLIC.lock().unwrap_or_else(|e| e.into_inner()).get(realm_id).cloned()
}

/// A knock for `world:<realm id>:login|world` made with the world's public code (p2p/linknet.rs precheck).
pub fn public_knock_ok(svc: &str, knock: &str) -> bool {
    let mut p = svc.split(':');
    let (Some("world"), Some(rid)) = (p.next(), p.next()) else { return false };
    public_code(rid).is_some_and(|c| super::link::same(&super::link::knock(rid, &c), knock))
}

// ------------------------------------------------------------------------------------------------ the heartbeat

/// What a listed world's heartbeat says.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Facts {
    pub name: String,
    /// The template's word (host/engine.rs Kind::word: single, vanilla, bossrush).
    pub template: String,
    /// The rules in a word or two ("Levelling speed ×2").
    pub ruleset: String,
    pub players: u64,
    pub bots: u64,
    pub max_players: u64,
    /// The launcher's version (a data field only: nothing reads it as a rule).
    pub version: String,
    pub region: String,
    pub tags: Vec<String>,
    /// The host's peer key (the connection's identity) and this PC's connection key, 64 hex each.
    pub peer: String,
    pub device: String,
    pub code: String,
    pub since: u64,
    /// The client build the world takes (12340: the Wrath client).
    pub build: u64,
}

fn text(s: &str, n: usize) -> String {
    s.chars().filter(|c| !c.is_control()).take(n).collect::<String>().trim().to_string()
}

fn hex64(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// The signed realm record (mesh format) for a listed world; `closing`: the last one, saying it is gone.
pub fn heartbeat(realm_seed: [u8; 32], seq: u64, ts: u64, f: &Facts, closing: bool) -> Result<Value, String> {
    let me = crate::identity::PeerIdentity::from_seed(realm_seed)?;
    let rid = mesh::realm_id(&me.public_key);
    let name = Some(text(&f.name, 32)).filter(|n| !n.is_empty()).unwrap_or_else(|| "A Leyline world".into());
    let mut record = json!({
        "name": name, "type": "PvE", "hosted_by": "player", "template": text(&f.template, 16), "ruleset": text(&f.ruleset, 40),
        "version": text(&f.version, 16), "build": f.build, "core": "azerothcore", "tags": clean_tags(&f.tags),
        "max_players": f.max_players.min(10_000),
    });
    let region = clean_region(&f.region);
    if !region.is_empty() {
        record["region"] = json!(region);
    }
    if !closing {
        if !(hex64(&f.peer) && hex64(&f.device) && code_ok(&f.code)) {
            return Err("Listing a world needs this PC's connections on (Settings › Network).".into());
        }
        record["join"] = json!({"by": "key", "peer": f.peer, "device": f.device, "code": f.code});
    }
    let status = if closing {
        json!({"online": false, "closing": true, "players": 0, "bots": 0})
    } else {
        json!({"online": true, "players": f.players.min(100_000), "bots": f.bots.min(100_000), "since": f.since})
    };
    let beat = json!({"v": 1, "realm_id": rid, "pubkey": me.public_hex(), "seq": seq, "ts": ts, "record": record, "status": status});
    Ok(json!({"kind": "realm", "sig": me.sign_doc(CTX_HEARTBEAT, &beat), "beat": beat, "endpoints": []}))
}

/// A heartbeat's `seq`: milliseconds, always more than the last one from this PC.
pub fn next_seq(last: u64, now_ms: u64) -> u64 {
    now_ms.max(last + 1)
}

// ------------------------------------------------------------------------------------------------ when to put it

/// What the refresh loop does for one world.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Publish(String),
    Withdraw(String),
}

/// When each listed world's heartbeat is put (pure: the loop and the tests give it the time and what runs).
#[derive(Debug, Clone, Default)]
pub struct Ticker {
    /// world word -> when its heartbeat was last put
    pub put: BTreeMap<String, u64>,
}

impl Ticker {
    /// `listed`: the worlds listed now; `running`: whether a world runs. A listed, running world is put when it
    /// never was or [`REFRESH`] has passed; a world that was put and now isn't listed or doesn't run is withdrawn.
    pub fn tick(&mut self, now: u64, listed: &[String], running: &dyn Fn(&str) -> bool) -> Vec<Action> {
        let mut out = Vec::new();
        for k in listed {
            if running(k) {
                if self.put.get(k).map_or(true, |t| now.saturating_sub(*t) >= REFRESH) {
                    out.push(Action::Publish(k.clone()));
                }
            } else if self.put.contains_key(k) {
                out.push(Action::Withdraw(k.clone()));
            }
        }
        let gone: Vec<String> = self.put.keys().filter(|k| !listed.contains(k)).cloned().collect();
        out.extend(gone.into_iter().map(Action::Withdraw));
        out
    }

    /// Leyline is exiting: every world whose heartbeat was put is withdrawn (its signed closing record), so it
    /// leaves other players' Realms pages now, not when its last heartbeat runs out. Best effort (app.rs
    /// `listing_close_all` waits a moment, no longer).
    pub fn on_exit(&self) -> Vec<Action> {
        self.put.keys().cloned().map(Action::Withdraw).collect()
    }

    pub fn done(&mut self, a: &Action, now: u64) {
        match a {
            Action::Publish(k) => {
                self.put.insert(k.clone(), now);
            }
            Action::Withdraw(k) => {
                self.put.remove(k);
            }
        }
    }
}

/// Put a record where it travels: this PC's record store (gossip to friends and the same network) and the DHT
/// pointer under the realm key (`listed` false: withdrawn). True when the store took it.
pub fn spread(app: &Path, realm_seed: [u8; 32], rec: &Value, device: Option<&str>, listed: bool) -> bool {
    let t = now();
    let mut m = super::gossip::load_store(app, t);
    let took = m.offer(rec, t, mesh::STAFF_KEYS);
    if took {
        super::gossip::save_store(app, &m);
    }
    if let Ok(key) = super::dht::Key::from_seed(realm_seed) {
        let eps: Vec<String> = device.filter(|d| hex64(d)).map(String::from).into_iter().collect();
        let on = listed && !eps.is_empty();
        let _ = super::dht::publish_realm(app, key, on, eps, Vec::new(), on.then_some(rec), vec!["peer".into()]);
    }
    took
}

// ------------------------------------------------------------------------------------------------ the player's side

/// A listed world as the Realms page shows it.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Listed {
    pub realm_id: String,
    pub name: String,
    pub template: String,
    pub ruleset: String,
    pub version: String,
    pub region: Option<String>,
    pub tags: Vec<String>,
    pub players: u64,
    pub bots: u64,
    pub max_players: Option<u64>,
    /// Seconds since it was listed (its heartbeat's `since`), and since its newest heartbeat.
    pub uptime: u64,
    pub age: u64,
    pub rtt_ms: Option<u64>,
    /// Always true: a player hosts it (the card says "Hosted by a player").
    pub hosted_by_player: bool,
    /// What Join takes (`join_invite`): an invite-shaped link with the host's keys and the public code.
    pub link: String,
    pub score: f64,
}

/// The join block of a verified heartbeat: (peer, device, code).
pub fn join_of(beat: &Value) -> Option<(String, String, String)> {
    let j = beat.get("record")?.get("join")?;
    if j.get("by").and_then(Value::as_str) != Some("key") {
        return None;
    }
    let s = |k: &str| j.get(k).and_then(Value::as_str).map(String::from);
    let (p, d, c) = (s("peer")?, s("device")?, s("code")?);
    (hex64(&p) && hex64(&d) && code_ok(&c)).then_some((p, d, c))
}

/// The link Join takes: the relay part is only a placeholder `parse_invite` needs (no relay is asked: the key way
/// comes first, and a public world has no relay way).
pub fn join_link(realm_id: &str, peer: &str, device: &str, code: &str) -> String {
    format!("https://{}/join/{realm_id}#{code}~~-~~{}~~key={peer}~~dev={device}", crate::realms::RELAY, crate::host::worldfriends::LINK_MARK)
}

/// A verified heartbeat (`beat`) as a card, or None: not key-joined, closing or offline, expired at `now`.
pub fn listed_of(beat: &Value, now: u64, rtt: &HashMap<String, u64>) -> Option<Listed> {
    let rid = beat.get("realm_id")?.as_str()?.to_string();
    let (peer, device, code) = join_of(beat)?;
    let st = beat.get("status")?;
    if st.get("online") != Some(&Value::Bool(true)) || st.get("closing") == Some(&Value::Bool(true)) {
        return None;
    }
    let ts = beat.get("ts")?.as_u64()?;
    if ts > now + mesh::SKEW || now.saturating_sub(ts) > mesh::REALM_TTL {
        return None;
    }
    if !mesh::speaks(beat.get("record")?) {
        return None;
    }
    let r = &beat["record"];
    let t = |k: &str, n: usize| text(r.get(k).and_then(Value::as_str).unwrap_or(""), n);
    let n = |v: &Value, k: &str| v.get(k).and_then(Value::as_u64).filter(|x| *x < 1_000_000);
    let since = n(st, "since").unwrap_or(ts).min(ts);
    let tags: Vec<String> = r.get("tags").and_then(Value::as_array).map(|a| a.iter().take(20).filter_map(Value::as_str).map(String::from).collect()).unwrap_or_default();
    let mut l = Listed {
        name: Some(t("name", 32)).filter(|x| !x.is_empty()).unwrap_or_else(|| rid.clone()),
        template: t("template", 16),
        ruleset: t("ruleset", 40),
        version: t("version", 16),
        region: Some(clean_region(&t("region", 16))).filter(|x| !x.is_empty()),
        tags: clean_tags(&tags),
        players: n(st, "players").unwrap_or(0),
        bots: n(st, "bots").unwrap_or(0),
        max_players: n(r, "max_players").filter(|x| (1..=10_000).contains(x)),
        uptime: ts.saturating_sub(since),
        age: now.saturating_sub(ts),
        rtt_ms: rtt.get(&rid).copied(),
        hosted_by_player: true,
        link: join_link(&rid, &peer, &device, &code),
        score: 0.0,
        realm_id: rid,
    };
    l.score = score(&l);
    Some(l)
}

/// The fair score: players online (most), how long it has been listed, how fresh its heartbeat is, and a measured
/// round trip when there is one. Nothing else can move a world up: no money, no pick of ours.
pub fn score(l: &Listed) -> f64 {
    let players = (8.0 * (l.players as f64).sqrt()).min(40.0);
    let uptime = (l.uptime as f64 / 3600.0).min(24.0) / 24.0 * 10.0;
    let fresh = (1.0 - l.age as f64 / mesh::REALM_TTL as f64).clamp(0.0, 1.0) * 10.0;
    let rtt = l.rtt_ms.map_or(0.0, |r| (r as f64 / 50.0).min(10.0));
    ((players + uptime + fresh - rtt) * 10.0).round() / 10.0
}

/// Higher score first; ties by name, then realm id (stable, and nobody can buy a place).
pub fn order(v: &mut [Listed]) {
    v.sort_by(|a, b| b.score.total_cmp(&a.score).then(a.name.to_lowercase().cmp(&b.name.to_lowercase())).then(a.realm_id.cmp(&b.realm_id)));
}

/// The listed worlds among verified records, less what this player blocked, in order.
pub fn from_merged(m: &Merged, blocked: &HashSet<String>, now: u64, rtt: &HashMap<String, u64>) -> Vec<Listed> {
    let mut v: Vec<Listed> = m.recs.iter().filter(|(k, _)| k.starts_with("r-") && !blocked.contains(k.as_str()))
        .filter_map(|(_, (_, r))| listed_of(&r["beat"], now, rtt)).take(MAX_LISTED).collect();
    order(&mut v);
    v
}

/// The listed worlds in a mesh realms document (`mesh::realms_doc` puts each key-joined world's verified heartbeat
/// in its view as `beat`), in order.
pub fn from_doc(doc: &Value, blocked: &HashSet<String>, now: u64, rtt: &HashMap<String, u64>) -> Vec<Listed> {
    let mut v: Vec<Listed> = doc.get("realms").and_then(Value::as_array).into_iter().flatten()
        .filter_map(|r| r.get("beat"))
        .filter(|b| b.get("realm_id").and_then(Value::as_str).is_some_and(|rid| !blocked.contains(&format!("r-{rid}"))))
        .filter_map(|b| listed_of(b, now, rtt)).take(MAX_LISTED).collect();
    order(&mut v);
    v
}

static LAST: Mutex<Vec<Listed>> = Mutex::new(Vec::new());

/// The listed worlds the Realms page last showed (Join and `leyline://realm/<id>` find a world here).
pub fn remember(v: &[Listed]) {
    *LAST.lock().unwrap_or_else(|e| e.into_inner()) = v.to_vec();
}

pub fn find(realm_id: &str) -> Option<Listed> {
    LAST.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|l| l.realm_id == realm_id).cloned()
}

// ------------------------------------------------------------------------------------------------ reports

/// A report for the council, signed by the player's own key: `{"kind": "report", "report": {...}, "sig"}`. The
/// council decides; a block needs two of its three keys (p2p/mesh.rs).
pub fn report_record(me: &crate::identity::PeerIdentity, realm_id: &str, reason: &str, t: u64) -> Result<Value, String> {
    if !crate::realms::realm_id_ok(realm_id) {
        return Err("That isn't a world's id.".into());
    }
    if !REASONS.contains(&reason) {
        return Err("Pick a reason.".into());
    }
    let r = json!({"v": 1, "target": format!("r-{realm_id}"), "reason": reason, "by": me.public_hex(), "ts": t});
    Ok(json!({"kind": "report", "sig": me.sign_doc(CTX_REPORT, &r), "report": r}))
}

pub fn check_report(rec: &Value) -> bool {
    let r = &rec["report"];
    rec["kind"] == "report" && r["v"] == 1 && r["by"].as_str().is_some_and(hex64)
        && crate::identity::verify_doc(r["by"].as_str().unwrap_or(""), r, CTX_REPORT, rec["sig"].as_str().unwrap_or(""))
}

/// Keep a report to send the council (`<app>/mesh-reports.json`, the newest 200).
pub fn keep_report(app: &Path, rec: &Value) -> Result<(), String> {
    let p = app.join(REPORTS_FILE);
    let mut all: Vec<Value> = std::fs::read(&p).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        .and_then(|v| v.get("reports").and_then(Value::as_array).cloned()).unwrap_or_default();
    all.push(rec.clone());
    let n = all.len();
    if n > 200 {
        all.drain(..n - 200);
    }
    crate::settings::write_atomic(&p, json!({"v": 1, "reports": all}).to_string().as_bytes()).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEED: [u8; 32] = [7; 32];

    fn facts() -> Facts {
        Facts {
            name: "Wren's world".into(), template: "single".into(), ruleset: "Levelling speed ×2".into(), players: 3, bots: 40,
            max_players: 10, version: "0.9.1".into(), region: "eu".into(), tags: vec!["bots".into(), "nonsense".into(), "pvp".into()],
            peer: "ab".repeat(32), device: "cd".repeat(32), code: "ABCDEFGHIJKLMNOPQRSTUVWXYZ".into(), since: 1_000, build: 12340,
        }
    }

    #[test]
    fn the_record_says_what_the_card_needs_and_verifies() {
        let t = mesh::now_secs();
        let rec = heartbeat(SEED, 5, t, &facts(), false).unwrap();
        let (id, seq, out) = mesh::check(&rec, t, &[]).expect("the mesh takes it");
        let rid = mesh::realm_id(&crate::identity::PeerIdentity::from_seed(SEED).unwrap().public_key);
        assert_eq!((id, seq), (format!("r-{rid}"), 5));
        let b = &out["beat"];
        assert_eq!(b["record"]["name"], "Wren's world");
        assert_eq!(b["record"]["template"], "single");
        assert_eq!(b["record"]["version"], "0.9.1", "the version is a data field");
        assert_eq!(b["record"]["region"], "eu");
        assert_eq!(b["record"]["tags"], json!(["pvp", "bots"]), "known tags only, in their order");
        assert_eq!(b["record"]["hosted_by"], "player");
        assert_eq!(b["record"]["join"], json!({"by": "key", "peer": "ab".repeat(32), "device": "cd".repeat(32), "code": "ABCDEFGHIJKLMNOPQRSTUVWXYZ"}));
        assert_eq!(b["status"]["players"], 3);
        assert_eq!(b["status"]["bots"], 40);
        assert!(out["endpoints"].as_array().unwrap().is_empty(), "no relay, no address");
        let text = rec.to_string();
        assert!(!text.contains("127.0.0.1") && !text.contains("\"addr"), "never an address");
        // no join keys: refused (the connections are off)
        let mut f = facts();
        f.device.clear();
        assert!(heartbeat(SEED, 6, t, &f, false).is_err());
        // tampered: refused by the mesh
        let mut bad = rec.clone();
        bad["beat"]["status"]["players"] = json!(300);
        assert_eq!(mesh::check(&bad, t, &[]).unwrap_err(), "signature");
    }

    #[test]
    fn closing_replaces_the_live_record_and_hides_the_world() {
        let t = mesh::now_secs();
        let live = heartbeat(SEED, next_seq(0, t * 1000), t, &facts(), false).unwrap();
        let mut m = Merged::default();
        assert!(m.offer(&live, t, &[]));
        assert_eq!(from_merged(&m, &HashSet::new(), t, &HashMap::new()).len(), 1);
        let closing = heartbeat(SEED, next_seq(t * 1000, t * 1000), t, &f_closing(), true).unwrap();
        assert!(closing["beat"]["record"].get("join").is_none(), "the code goes with it");
        assert_eq!(closing["beat"]["status"]["closing"], true);
        assert!(m.offer(&closing, t, &[]), "a higher seq replaces the live record");
        assert!(!m.offer(&live, t, &[]), "and the live one can't come back");
        assert!(from_merged(&m, &HashSet::new(), t, &HashMap::new()).is_empty());
    }

    fn f_closing() -> Facts {
        Facts { device: String::new(), code: String::new(), ..facts() }
    }

    #[test]
    fn the_refresh_timer() {
        let mut tk = Ticker::default();
        let listed = vec!["single".to_string()];
        let up = |_: &str| true;
        let down = |_: &str| false;
        assert_eq!(tk.tick(100, &listed, &up), vec![Action::Publish("single".into())], "first: at once");
        tk.done(&Action::Publish("single".into()), 100);
        assert!(tk.tick(100 + REFRESH - 1, &listed, &up).is_empty(), "not before REFRESH");
        assert_eq!(tk.tick(100 + REFRESH, &listed, &up), vec![Action::Publish("single".into())]);
        tk.done(&Action::Publish("single".into()), 100 + REFRESH);
        assert!(REFRESH * 2 < mesh::REALM_TTL, "a record is put again well before it runs out");
        // the world stops: withdrawn once
        assert_eq!(tk.tick(400, &listed, &down), vec![Action::Withdraw("single".into())]);
        tk.done(&Action::Withdraw("single".into()), 400);
        assert!(tk.tick(500, &listed, &down).is_empty(), "nothing to withdraw twice");
        assert!(tk.tick(500, &[], &up).is_empty(), "never listed: nothing");
        // unlisted while running: withdrawn
        tk.done(&Action::Publish("vanilla".into()), 600);
        assert_eq!(tk.tick(700, &listed, &down), vec![Action::Withdraw("vanilla".into())]);
        // Leyline exits: every world put is withdrawn, the others say nothing
        let mut tk = Ticker::default();
        assert!(tk.on_exit().is_empty(), "nothing put: nothing sent on exit");
        tk.done(&Action::Publish("single".into()), 800);
        assert_eq!(tk.on_exit(), vec![Action::Withdraw("single".into())]);
        tk.done(&Action::Withdraw("single".into()), 900);
        assert!(tk.on_exit().is_empty());
        assert_eq!(next_seq(5000, 4000), 5001);
        assert_eq!(next_seq(5000, 9000), 9000);
    }

    #[test]
    fn the_choice_is_kept_across_restarts() {
        let d = tempfile::tempdir().unwrap();
        assert!(!load(d.path()).worlds.get("single").is_some_and(|w| w.listed), "off by default");
        let w = set_listed(d.path(), "single", true, 1234).unwrap();
        assert!(w.listed && code_ok(&w.code) && w.since == 1234);
        set_details(d.path(), Some("single"), Some("oce"), Some(&["rp".to_string(), "x".to_string()])).unwrap();
        assert!(set_details(d.path(), None, Some("mars"), None).is_err());
        // a restart: read from disk again
        let s = load(d.path());
        assert_eq!(s.worlds["single"], WorldListing { listed: true, code: w.code.clone(), tags: vec!["rp".into()], since: 1234 });
        assert_eq!(s.region, "oce");
        // listed again: the same code while it stays listed
        assert_eq!(set_listed(d.path(), "single", true, 9999).unwrap().code, w.code);
        // unlisted: the code is forgotten, a new one next time
        let off = set_listed(d.path(), "single", false, 2000).unwrap();
        assert!(!off.listed && off.code.is_empty());
        let again = set_listed(d.path(), "single", true, 3000).unwrap();
        assert!(code_ok(&again.code) && again.code != w.code);
        // a broken code in the file is dropped
        let mut s = load(d.path());
        s.worlds.get_mut("single").unwrap().code = "short".into();
        save(d.path(), &s).unwrap();
        assert!(load(d.path()).worlds["single"].code.is_empty());
    }

    #[test]
    fn the_public_code_opens_only_its_world() {
        let rid = "abcdefgh234567ab";
        let code = "ABCDEFGHIJKLMNOPQRSTUVWXY2";
        assert!(!public_knock_ok(&format!("world:{rid}:login"), &super::super::link::knock(rid, code)));
        set_public(rid, Some(code));
        assert_eq!(public_code(rid).as_deref(), Some(code));
        assert!(public_knock_ok(&format!("world:{rid}:login"), &super::super::link::knock(rid, code)));
        assert!(public_knock_ok(&format!("world:{rid}:world"), &super::super::link::knock(rid, code)));
        assert!(!public_knock_ok("world:bbbbbbbbbbbbbbbb:login", &super::super::link::knock(rid, code)), "another world");
        assert!(!public_knock_ok(&format!("world:{rid}:login"), &super::super::link::knock(rid, "ZZZZZZZZZZZZZZZZZZZZZZZZZZ")));
        assert!(!public_knock_ok("friend", "x"));
        set_public(rid, None);
        assert!(public_code(rid).is_none() && !public_knock_ok(&format!("world:{rid}:login"), &super::super::link::knock(rid, code)));
    }

    #[test]
    fn join_link_is_an_invite_the_join_path_reads() {
        let t = mesh::now_secs();
        let rec = heartbeat(SEED, 1, t, &facts(), false).unwrap();
        let l = listed_of(&rec["beat"], t, &HashMap::new()).unwrap();
        let (relay, rid, secret) = crate::realms::parse_invite(&l.link).expect("join_invite reads it");
        assert_eq!((relay.as_str(), rid.as_str(), secret.as_str()), (crate::realms::RELAY, l.realm_id.as_str(), "ABCDEFGHIJKLMNOPQRSTUVWXYZ"));
        assert!(crate::host::worldfriends::marked(&l.link), "a lasting login, like an invite");
        assert!(crate::host::litenet::guest_in(&l.link).is_none(), "no one-time login: the public code is enough");
        assert_eq!(super::super::link::key_in(&l.link), Some([0xab; 32]));
        assert_eq!(super::super::link::device_in(&l.link), Some([0xcd; 32]));
        assert!(l.hosted_by_player);
        assert_eq!((l.players, l.bots, l.uptime), (3, 40, t - 1000));
    }

    fn beat_with(seed: u8, name: &str, players: u64, since: u64, ts: u64) -> Value {
        let f = Facts { name: name.into(), players, since, ..facts() };
        heartbeat([seed; 32], ts * 1000, ts, &f, false).unwrap()
    }

    #[test]
    fn fair_order_and_expired_records_left_out() {
        let t = mesh::now_secs();
        let mut m = Merged::default();
        for r in [beat_with(1, "Busy", 25, t - 3600, t), beat_with(2, "Quiet", 0, t - 3600, t), beat_with(3, "New", 4, t - 10, t),
                  beat_with(4, "Stale", 4, t - 10, t - 600), beat_with(5, "Long", 4, t - 20 * 3600, t)] {
            assert!(m.offer(&r, t, &[]));
        }
        let names = |v: &[Listed]| v.iter().map(|l| l.name.clone()).collect::<Vec<_>>();
        let v = from_merged(&m, &HashSet::new(), t, &HashMap::new());
        assert_eq!(names(&v), ["Busy", "Long", "New", "Stale", "Quiet"], "players first, then uptime, then freshness");
        // a far round trip moves a world down; a record's own claims can't move it up
        let rid_new = v.iter().find(|l| l.name == "New").unwrap().realm_id.clone();
        let rtt: HashMap<String, u64> = [(rid_new, 400)].into();
        let v = from_merged(&m, &HashSet::new(), t, &rtt);
        assert_eq!(names(&v), ["Busy", "Long", "Stale", "New", "Quiet"]);
        // 20 minutes on: everything expired, nothing shown (the mesh refuses expired records on the way in too)
        assert!(from_merged(&m, &HashSet::new(), t + mesh::REALM_TTL + 60, &HashMap::new()).is_empty());
        let old = beat_with(6, "Old", 50, t - 7200, t - mesh::REALM_TTL - 60);
        assert!(!Merged::default().offer(&old, t, &[]), "expired on arrival");
        // the player's own block
        let busy = format!("r-{}", v[0].realm_id);
        let blocked: HashSet<String> = [busy].into();
        assert!(!from_merged(&m, &blocked, t, &HashMap::new()).iter().any(|l| l.name == "Busy"));
    }

    #[test]
    fn paid_or_featured_fields_change_nothing() {
        let t = mesh::now_secs();
        let me = crate::identity::PeerIdentity::from_seed([9; 32]).unwrap();
        let mut rec = heartbeat([9; 32], 1, t, &Facts { players: 0, ..facts() }, false).unwrap();
        rec["beat"]["record"]["featured"] = json!(true);
        rec["beat"]["record"]["paid"] = json!(1000);
        rec["beat"]["status"]["boost"] = json!(99);
        rec["sig"] = json!(me.sign_doc(CTX_HEARTBEAT, &rec["beat"]));
        let a = listed_of(&rec["beat"], t, &HashMap::new()).unwrap();
        let b = listed_of(&heartbeat([9; 32], 1, t, &Facts { players: 0, ..facts() }, false).unwrap()["beat"], t, &HashMap::new()).unwrap();
        assert_eq!(a.score, b.score);
    }

    #[test]
    fn the_mesh_list_carries_listed_worlds_to_the_realms_page() {
        let t = mesh::now_secs();
        let mut m = Merged::default();
        m.offer(&beat_with(1, "Busy", 25, t - 3600, t), t, &[]);
        let doc = mesh::realms_doc(&m, &HashMap::new(), false, &[], t);
        assert_eq!(doc["realms"][0]["state"], "live", "a key-joined world is live without a relay");
        let v = from_doc(&doc, &HashSet::new(), t, &HashMap::new());
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].name, "Busy");
        // and the static list never shows it as a relay realm
        assert!(crate::realms::parse_community(&doc).is_empty());
    }

    #[test]
    fn reports_are_signed_by_the_player() {
        let d = tempfile::tempdir().unwrap();
        let me = crate::identity::PeerIdentity::from_seed([3; 32]).unwrap();
        let r = report_record(&me, "abcdefgh234567ab", "rude", 10).unwrap();
        assert!(check_report(&r));
        let mut bad = r.clone();
        bad["report"]["reason"] = json!("spam");
        assert!(!check_report(&bad));
        assert!(report_record(&me, "nope", "rude", 10).is_err());
        assert!(report_record(&me, "abcdefgh234567ab", "because", 10).is_err());
        keep_report(d.path(), &r).unwrap();
        keep_report(d.path(), &r).unwrap();
        let v: Value = serde_json::from_slice(&std::fs::read(d.path().join(REPORTS_FILE)).unwrap()).unwrap();
        assert_eq!(v["reports"].as_array().unwrap().len(), 2);
    }
}
