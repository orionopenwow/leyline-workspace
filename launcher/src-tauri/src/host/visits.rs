//! Visits and moving onto a friend's world (docs/leyline/characters.md, docs/UNSTOPPABLE.md phase 4): take a character
//! to a friend's world for a while and bring it home, or move it there for good.
//!
//! * **The records** (canonical JSON, Ed25519 over `<context> + "\n" + canonical(doc)`, like every Leyline record):
//!   - `char-away` ([`make_away`], [`check_away`], `leyline-char-away-v1`): the character leaves its home for a visit.
//!     It names the newest save it leaves from (`save` = sha256 of that save's document, `seq`), the home world, the
//!     friend's world (`to`, the id of `host`, that world's key) and the visit's tier. Signed by the player's key for the
//!     home world (`player_sig`) and by the player's key for the friend's world (`visitor_sig`): the one place the two
//!     world keys are tied together, and only for that friend's world.
//!   - `char-checkpoint` ([`make_checkpoint`], [`check_checkpoint`], `leyline-char-checkpoint-v1`): the host's world
//!     signs what the visiting character is now (`who`, the same shape as a save's). Number 0 is the arrival (after the
//!     host's customs); each one points at the one before (`prev`; number 0 at the away record).
//!   - `char-visit` ([`make_visit`], [`check_visit`], `leyline-char-visit-v1`): the end of the visit, signed by the
//!     host's world: where it started (`start`, the hash of checkpoint 0), the last checkpoint (`prev`, `n`), the
//!     character at the end (`who`) and what it proposes to send home under the tier (`changes`, [`diff`]).
//!   - `char-moved` ([`make_moved`], [`check_moved`], `leyline-char-moved-v1`): the character moves for good. Signed by
//!     the old home key, the new world key (`mover`) and, once it is made there, the new world's key (`host_sig`). Kept
//!     in `<app>/characters/<char>/moved.json`; after it, saves of the old home past `seq` are refused and the new world
//!     key may sign the character's saves ([`moved_links`], [`home_ok`], called by charsave `put_save`).
//!   The away, checkpoint and visit records hang off the character's save chain (the away record names the newest
//!   save; the first home save after the visit carries `visit` = the hash of the visit record it applied). Test
//!   vectors: `p2p/characters-v1-vectors.json`.
//! * **Tiers** ([`Tier`]): Story brings achievements home; Adventure also levels and XP, finished quests, standing,
//!   skills and new spells; Full also items, within the home world's caps ([`ITEMS_PER_VISIT`] item stacks, items the
//!   home world knows and the level can use; others to the vault). Gold never travels.
//! * **The away lock**: while a character visits (or is moving), its home row is hidden from the home world's login
//!   ([`lock_sql`]: its account set aside in `deleteInfos_Account`), no home save is made, and it can't visit, move or
//!   be brought anywhere else. "Go home" ends the visit; the host's launcher signs the visit record, deletes the visiting
//!   row ([`delete_sql`]) and sends the record back; the home side reviews it ([`review`], "What came home") and applies
//!   what the player accepts ([`apply_sql`], the lock lifted in the same transaction). A lost connection resolves to the
//!   home copy plus what the signed checkpoints prove, items to the vault. A visit record for a visit already closed
//!   is refused: nothing can come home twice.
//! * **Transport**: friends' sealed messages of kind `chars` (charsave [`FriendLink`]), ops `visit-*` and `move-*`;
//!   big bodies in parts (charsave `send_parts`). The save travels sealed to the host's own key. The host's world and
//!   the player's home world are behind [`WorldDb`]; [`Env`] says which worlds this PC has.
//!
//! No game data is ever copied or sent: only ids and numbers.

use crate::host::charsave::{self as cs, FriendLink, Keys};
use crate::host::engine::{self as eng, Kind};
use crate::identity::{self, PeerIdentity};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

pub const CTX_AWAY: &str = "leyline-char-away-v1";
pub const CTX_CHECKPOINT: &str = "leyline-char-checkpoint-v1";
pub const CTX_VISIT: &str = "leyline-char-visit-v1";
pub const CTX_MOVED: &str = "leyline-char-moved-v1";
/// A checkpoint while a visitor plays, this often (only when something changed).
pub const CHECKPOINT_EVERY: u64 = 5 * 60;
/// Item stacks one visit brings home at most (Full).
pub const ITEMS_PER_VISIT: usize = 12;
/// Checkpoints one visit keeps at most (the newest are what count).
pub const CHECKPOINTS_MAX: usize = 400;
/// One record at most (a visit record holds one character's `who`).
const REC_MAX: usize = cs::SAVE_MAX + 32 * 1024;
/// The friend logins on a world (worldfriends.rs): what a visiting row may live on.
const VISIT_FLAG_BOUND: u64 = 1;

pub fn now_secs() -> u64 {
    now()
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn hex64(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn pid(hex: &str) -> String {
    identity::unhex32(hex).map(|k| identity::peer_id(&k)).unwrap_or_default()
}

fn deflate(b: &[u8]) -> Vec<u8> {
    let mut e = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::best());
    let _ = e.write_all(b);
    e.finish().unwrap_or_default()
}

fn inflate(b: &[u8], max: usize) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    flate2::read::DeflateDecoder::new(b).take(max as u64 + 1).read_to_end(&mut out).map_err(|_| "not a record".to_string())?;
    if out.len() > max {
        return Err("too big".into());
    }
    Ok(out)
}

/// A record packed for the wire: base32 of deflate(canonical).
fn pack(v: &Value) -> String {
    identity::b32(&deflate(identity::canonical(v).as_bytes()))
}

fn unpack(text: &str) -> Result<Value, String> {
    serde_json::from_slice(&inflate(&identity::unb32(text).ok_or("not a record")?, 2 * REC_MAX)?).map_err(|_| "not a record".to_string())
}

// ------------------------------------------------------------------------------------------------ tiers

/// What a friend's world sends home from a visit.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tier {
    /// Achievements only.
    #[default]
    Story,
    /// Also levels and XP, finished quests, standing, skills and new spells.
    Adventure,
    /// Also items, within the home world's caps.
    Full,
}

impl Tier {
    pub fn word(self) -> &'static str {
        match self {
            Tier::Story => "story",
            Tier::Adventure => "adventure",
            Tier::Full => "full",
        }
    }
    pub fn from_word(s: &str) -> Option<Tier> {
        [Tier::Story, Tier::Adventure, Tier::Full].into_iter().find(|t| t.word() == s)
    }
    pub fn title(self) -> &'static str {
        match self {
            Tier::Story => "Story",
            Tier::Adventure => "Adventure",
            Tier::Full => "Full",
        }
    }
    /// The keys of [`diff`]'s changes this tier carries.
    pub fn carries(self, key: &str) -> bool {
        match key {
            "achievements" => true,
            "level" | "quests" | "rep" | "skills" | "spells" => self >= Tier::Adventure,
            "items" => self == Tier::Full,
            _ => false,
        }
    }
}

// ------------------------------------------------------------------------------------------------ the records

fn size_ok(rec: &Value) -> bool {
    identity::canonical(rec).len() <= REC_MAX
}

/// The away record's document: leaving the newest save `save` for the world of `host` (key hex).
pub fn away_doc(save: &Value, visitor: &str, host: &str, tier: Tier, made: u64) -> Value {
    let s = &save["save"];
    json!({"v": 1, "char": s["char"], "seq": s["seq"], "save": cs::hash_doc(s), "home": s["world"], "player": s["player"],
           "to": pid(host), "host": host, "visitor": visitor, "tier": tier.word(), "made": made})
}

pub fn make_away(doc: Value, player: &PeerIdentity, visitor: &PeerIdentity) -> Value {
    json!({"kind": "char-away", "player_sig": player.sign_doc(CTX_AWAY, &doc), "visitor_sig": visitor.sign_doc(CTX_AWAY, &doc), "away": doc})
}

/// An away record: its shape and both signatures; with `save`, that it leaves from that save.
pub fn check_away(rec: &Value, save: Option<&Value>) -> Result<(), String> {
    let a = &rec["away"];
    if rec["kind"] != "char-away" || a["v"].as_u64() != Some(1) || !size_ok(rec) {
        return Err("not an away record".into());
    }
    let s = |k: &str| a[k].as_str().unwrap_or("");
    if !cs::char_id_ok(s("char")) || a["seq"].as_u64().unwrap_or(0) == 0 || !hex64(s("save")) || a["made"].as_u64().is_none() {
        return Err("away fields".into());
    }
    if !hex64(s("player")) || !hex64(s("host")) || !hex64(s("visitor")) || s("player") == s("visitor") || s("home").is_empty() || Tier::from_word(s("tier")).is_none() {
        return Err("away fields".into());
    }
    if s("to") != pid(s("host")) {
        return Err("the world isn't the host key's".into());
    }
    if !identity::verify_doc(s("player"), a, CTX_AWAY, rec["player_sig"].as_str().unwrap_or("")) {
        return Err("the player's signature doesn't match".into());
    }
    if !identity::verify_doc(s("visitor"), a, CTX_AWAY, rec["visitor_sig"].as_str().unwrap_or("")) {
        return Err("the visitor's signature doesn't match".into());
    }
    if let Some(sv) = save {
        cs::check_record(sv)?;
        let d = &sv["save"];
        if a["char"] != d["char"] || a["seq"] != d["seq"] || a["player"] != d["player"] || a["home"] != d["world"] || s("save") != cs::hash_doc(d) {
            return Err("the away record isn't about this save".into());
        }
    }
    Ok(())
}

pub fn checkpoint_doc(away: &Value, n: u64, prev: &str, host: &PeerIdentity, who: Value, made: u64) -> Value {
    json!({"v": 1, "char": away["away"]["char"], "away": cs::hash_doc(&away["away"]), "n": n, "prev": prev,
           "world": identity::peer_id(&host.public_key), "host": host.public_hex(), "made": made, "who": who})
}

pub fn make_checkpoint(doc: Value, host: &PeerIdentity) -> Value {
    json!({"kind": "char-checkpoint", "host_sig": host.sign_doc(CTX_CHECKPOINT, &doc), "checkpoint": doc})
}

/// A checkpoint of this away: its shape, the host's signature, the host and world the away record names. Its number.
pub fn check_checkpoint(rec: &Value, away: &Value) -> Result<u64, String> {
    let c = &rec["checkpoint"];
    let a = &away["away"];
    if rec["kind"] != "char-checkpoint" || c["v"].as_u64() != Some(1) || !size_ok(rec) || !c["who"].is_object() || c["made"].as_u64().is_none() {
        return Err("not a checkpoint".into());
    }
    if c["char"] != a["char"] || c["away"].as_str() != Some(cs::hash_doc(a).as_str()) {
        return Err("a checkpoint of another visit".into());
    }
    if c["host"] != a["host"] || c["world"] != a["to"] {
        return Err("a checkpoint by another world".into());
    }
    if !identity::verify_doc(c["host"].as_str().unwrap_or(""), c, CTX_CHECKPOINT, rec["host_sig"].as_str().unwrap_or("")) {
        return Err("the world's signature doesn't match".into());
    }
    c["n"].as_u64().ok_or_else(|| "checkpoint number".to_string())
}

/// Checkpoints of one away, in order: 0, 1, 2... each pointing at the one before (0 at the away record).
pub fn check_checkpoints(cps: &[Value], away: &Value) -> Result<(), String> {
    let mut prev = cs::hash_doc(&away["away"]);
    for (i, c) in cps.iter().enumerate() {
        if check_checkpoint(c, away)? != i as u64 {
            return Err(format!("checkpoint {i}: out of order"));
        }
        if c["checkpoint"]["prev"].as_str() != Some(prev.as_str()) {
            return Err(format!("checkpoint {i}: doesn't follow the one before"));
        }
        prev = cs::hash_doc(&c["checkpoint"]);
    }
    Ok(())
}

pub fn visit_doc(away: &Value, cps: &[Value], host: &PeerIdentity, who: Value, ended: &str, made: u64) -> Value {
    let tier = Tier::from_word(away["away"]["tier"].as_str().unwrap_or("")).unwrap_or_default();
    let (first, last) = (&cps[0]["checkpoint"], &cps[cps.len() - 1]["checkpoint"]);
    let changes = diff(&first["who"], &who, tier);
    json!({"v": 1, "char": away["away"]["char"], "away": cs::hash_doc(&away["away"]), "start": cs::hash_doc(first), "prev": cs::hash_doc(last),
           "n": last["n"], "world": identity::peer_id(&host.public_key), "host": host.public_hex(), "tier": tier.word(),
           "made": made, "ended": ended, "who": who, "changes": changes})
}

pub fn make_visit(doc: Value, host: &PeerIdentity) -> Value {
    json!({"kind": "char-visit", "host_sig": host.sign_doc(CTX_VISIT, &doc), "visit": doc})
}

/// A visit record of this away: its shape, the host's signature, the same world and tier as the away record.
pub fn check_visit(rec: &Value, away: &Value) -> Result<(), String> {
    let v = &rec["visit"];
    let a = &away["away"];
    if rec["kind"] != "char-visit" || v["v"].as_u64() != Some(1) || !size_ok(rec) || !v["who"].is_object() || !v["changes"].is_object() {
        return Err("not a visit record".into());
    }
    if !matches!(v["ended"].as_str(), Some("home") | Some("stopped")) || !hex64(v["start"].as_str().unwrap_or("")) || !hex64(v["prev"].as_str().unwrap_or("")) || v["n"].as_u64().is_none() {
        return Err("visit fields".into());
    }
    if v["char"] != a["char"] || v["away"].as_str() != Some(cs::hash_doc(a).as_str()) {
        return Err("a record of another visit".into());
    }
    if v["host"] != a["host"] || v["world"] != a["to"] {
        return Err("a record by another world".into());
    }
    if v["tier"] != a["tier"] {
        return Err("a record with another tier than the visit's".into());
    }
    if !identity::verify_doc(v["host"].as_str().unwrap_or(""), v, CTX_VISIT, rec["host_sig"].as_str().unwrap_or("")) {
        return Err("the world's signature doesn't match".into());
    }
    Ok(())
}

pub fn moved_doc(save: &Value, mover: &str, host: &str, made: u64) -> Value {
    let s = &save["save"];
    json!({"v": 1, "char": s["char"], "seq": s["seq"], "save": cs::hash_doc(s), "home": s["world"], "player": s["player"],
           "to": pid(host), "host": host, "mover": mover, "made": made})
}

pub fn make_moved(doc: Value, player: &PeerIdentity, mover: &PeerIdentity) -> Value {
    json!({"kind": "char-moved", "player_sig": player.sign_doc(CTX_MOVED, &doc), "mover_sig": mover.sign_doc(CTX_MOVED, &doc), "host_sig": "", "moved": doc})
}

/// The new world's signature: the character is made there.
pub fn host_sign_moved(rec: &Value, host: &PeerIdentity) -> Value {
    let mut r = rec.clone();
    r["host_sig"] = json!(host.sign_doc(CTX_MOVED, &rec["moved"]));
    r
}

/// A moved record: its shape and the player's and mover's signatures; `need_host`: the new world's too.
pub fn check_moved(rec: &Value, need_host: bool) -> Result<(), String> {
    let m = &rec["moved"];
    if rec["kind"] != "char-moved" || m["v"].as_u64() != Some(1) || !size_ok(rec) {
        return Err("not a moved record".into());
    }
    let s = |k: &str| m[k].as_str().unwrap_or("");
    if !cs::char_id_ok(s("char")) || m["seq"].as_u64().unwrap_or(0) == 0 || !hex64(s("save")) || m["made"].as_u64().is_none() || s("home").is_empty() {
        return Err("moved fields".into());
    }
    if !hex64(s("player")) || !hex64(s("host")) || !hex64(s("mover")) || s("to") != pid(s("host")) {
        return Err("moved fields".into());
    }
    if !identity::verify_doc(s("player"), m, CTX_MOVED, rec["player_sig"].as_str().unwrap_or("")) {
        return Err("the player's signature doesn't match".into());
    }
    if !identity::verify_doc(s("mover"), m, CTX_MOVED, rec["mover_sig"].as_str().unwrap_or("")) {
        return Err("the new key's signature doesn't match".into());
    }
    let hs = rec["host_sig"].as_str().unwrap_or("");
    if (need_host || !hs.is_empty()) && !identity::verify_doc(s("host"), m, CTX_MOVED, hs) {
        return Err("the new world's signature doesn't match".into());
    }
    Ok(())
}

// ------------------------------------------------------------------------------------------------ moves in the save chain

fn moved_file(app: &Path, id: &str) -> PathBuf {
    cs::dir(app).join(id).join("moved.json")
}

/// The character's moves, oldest first (only whole ones: the new world signed too).
pub fn moves(app: &Path, id: &str) -> Vec<Value> {
    if !cs::char_id_ok(id) {
        return Vec::new();
    }
    std::fs::read_to_string(moved_file(app, id)).ok().and_then(|t| serde_json::from_str::<Vec<Value>>(&t).ok()).unwrap_or_default()
        .into_iter().filter(|m| check_moved(m, true).is_ok() && m["moved"]["char"] == id).collect()
}

pub fn keep_move(app: &Path, rec: &Value) -> Result<(), String> {
    check_moved(rec, true)?;
    let id = rec["moved"]["char"].as_str().unwrap_or("").to_string();
    let mut all = moves(app, &id);
    if all.iter().any(|m| m["moved"] == rec["moved"]) {
        return Ok(());
    }
    all.push(rec.clone());
    let f = moved_file(app, &id);
    if let Some(d) = f.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    crate::settings::write_atomic(&f, serde_json::to_string(&all).unwrap_or_default().as_bytes()).map_err(|e| e.to_string())
}

/// charsave `put_save`: a save signed by another player key than the newest (`last`) is taken only when a move links
/// them (the old key to the new world's key, for that world).
pub fn moved_links(app: &Path, id: &str, last: &Value, rec: &Value) -> bool {
    moves(app, id).iter().any(|m| {
        let d = &m["moved"];
        d["player"] == last["save"]["player"] && d["mover"] == rec["save"]["player"] && d["to"] == rec["save"]["world"]
    })
}

/// charsave `put_save`: after a move, a save past the move must be the new world's.
pub fn home_ok(app: &Path, id: &str, rec: &Value) -> Result<(), String> {
    let Some(m) = moves(app, id).pop() else { return Ok(()) };
    let seq = rec["save"]["seq"].as_u64().unwrap_or(0);
    if seq > m["moved"]["seq"].as_u64().unwrap_or(0) && rec["save"]["world"] != m["moved"]["to"] {
        return Err("this character moved to another world".into());
    }
    Ok(())
}

/// A local re-home (charsave `bring`) written down as a move, all three keys on this PC: the old home key
/// (`player`), the player's key for the new world and the new world's own key.
pub fn record_local_move(app: &Path, save: &Value, player: &PeerIdentity, mover: &PeerIdentity, host: &PeerIdentity, t: u64) -> Result<(), String> {
    let rec = host_sign_moved(&make_moved(moved_doc(save, &mover.public_hex(), &host.public_hex(), t), player, mover), host);
    keep_move(app, &rec)
}

// ------------------------------------------------------------------------------------------------ what changed

fn strs(v: &Value) -> BTreeSet<String> {
    v.as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect()
}

fn by_id(v: &Value) -> BTreeMap<String, Value> {
    v.as_array().into_iter().flatten().filter_map(|x| Some((x["id"].as_str()?.to_string(), x.clone()))).collect()
}

fn item_counts(who: &Value) -> BTreeMap<String, u64> {
    let mut m = BTreeMap::new();
    for it in who["items"].as_array().into_iter().flatten() {
        if let Some(id) = it["id"].as_str() {
            *m.entry(id.to_string()).or_insert(0) += it["n"].as_u64().unwrap_or(1);
        }
    }
    m
}

/// What changed from `from` to `to` (two `who`s), as far as `tier` carries: only gains, never losses.
pub fn diff(from: &Value, to: &Value, tier: Tier) -> Value {
    let mut c = json!({});
    let had: BTreeSet<String> = by_id(&from["achievements"]).into_keys().collect();
    let new: Vec<Value> = by_id(&to["achievements"]).into_iter().filter(|(k, _)| !had.contains(k)).map(|(_, v)| json!({"id": v["id"], "date": v["date"]})).collect();
    if !new.is_empty() {
        c["achievements"] = json!(new);
    }
    if tier >= Tier::Adventure {
        let (fl, tl) = (from["level"].as_u64().unwrap_or(0), to["level"].as_u64().unwrap_or(0));
        let (fx, tx) = (from["xp"].as_u64().unwrap_or(0), to["xp"].as_u64().unwrap_or(0));
        if tl > fl || (tl == fl && tx > fx) {
            c["level"] = json!({"from": fl, "to": tl, "xp": tx});
        }
        let done = strs(&from["quests"]["done"]);
        let q: Vec<String> = strs(&to["quests"]["done"]).into_iter().filter(|x| !done.contains(x)).collect();
        if !q.is_empty() {
            c["quests"] = json!(q);
        }
        let fr = by_id(&from["rep"]);
        let r: Vec<Value> = by_id(&to["rep"]).into_iter()
            .filter(|(k, v)| fr.get(k).map_or(true, |o| v["standing"].as_i64().unwrap_or(0) > o["standing"].as_i64().unwrap_or(0)))
            .map(|(_, v)| json!({"id": v["id"], "standing": v["standing"], "flags": v["flags"]})).collect();
        if !r.is_empty() {
            c["rep"] = json!(r);
        }
        let fs = by_id(&from["skills"]);
        let s: Vec<Value> = by_id(&to["skills"]).into_iter()
            .filter(|(k, v)| fs.get(k).map_or(true, |o| v["value"].as_u64() > o["value"].as_u64() || v["max"].as_u64() > o["max"].as_u64()))
            .map(|(_, v)| json!({"id": v["id"], "value": v["value"], "max": v["max"]})).collect();
        if !s.is_empty() {
            c["skills"] = json!(s);
        }
        let had = strs(&from["spells"]);
        let sp: Vec<String> = strs(&to["spells"]).into_iter().filter(|x| !had.contains(x)).collect();
        if !sp.is_empty() {
            c["spells"] = json!(sp);
        }
    }
    if tier == Tier::Full {
        let fc = item_counts(from);
        let mut items = Vec::new();
        for (id, n) in item_counts(to) {
            let gain = n.saturating_sub(fc.get(&id).copied().unwrap_or(0));
            if gain == 0 {
                continue;
            }
            let mut o = json!({"id": id, "n": gain});
            if let Some(x) = to["items"].as_array().into_iter().flatten().find(|x| x["id"] == id.as_str()) {
                if x.get("ench").is_some() {
                    o["ench"] = x["ench"].clone();
                }
                if x.get("suffix").is_some() {
                    o["suffix"] = x["suffix"].clone();
                }
            }
            items.push(o);
        }
        if !items.is_empty() {
            c["items"] = json!(items);
        }
    }
    c
}

// ------------------------------------------------------------------------------------------------ "What came home"

/// The home world's rules for what a visit brings back.
#[derive(Debug, Clone, Default)]
pub struct HomeRules {
    pub title: String,
    pub cap: u64,
    /// The home copy's level and XP.
    pub level: u64,
    pub xp: u64,
    /// entry: (required level, stack size, max durability, name)
    pub items: HashMap<u64, (u64, u64, u64, String)>,
    pub quests: HashSet<u64>,
}

/// One line of "What came home": `ok` lines can be accepted (by `key`); the others say why not.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Line {
    pub key: String,
    pub text: String,
    pub ok: bool,
    pub why: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Review {
    pub ok: bool,
    pub why: String,
    pub char: String,
    pub name: String,
    pub tier: String,
    /// The connection was lost: what the signed checkpoints prove (items to the vault).
    pub lost: bool,
    pub lines: Vec<Line>,
    /// (new level, XP)
    pub level: Option<(u64, u64)>,
    pub quests: Vec<u64>,
    pub achievements: Vec<(u64, u64)>,
    pub rep: Vec<(u64, i64, u64)>,
    pub skills: Vec<(u64, u64, u64)>,
    pub spells: Vec<u64>,
    pub items: Vec<cs::Carried>,
    pub vault: Vec<cs::Vaulted>,
}

fn label(key: &str) -> &'static str {
    match key {
        "achievements" => "Achievements",
        "level" => "Levels and XP",
        "quests" => "Finished quests",
        "rep" => "Standing",
        "skills" => "Skills",
        "spells" => "New spells",
        "items" => "Items",
        "money" | "gold" => "Gold",
        _ => "Something else",
    }
}

fn line(r: &mut Review, key: &str, text: String, ok: bool, why: &str) {
    r.lines.push(Line { key: key.into(), text, ok, why: why.into() });
}

fn plural(n: usize, one: &str, many: &str) -> String {
    if n == 1 { format!("1 {one}") } else { format!("{n} {many}") }
}

/// What a visit sends home, as the home world takes it: the host's proposal (or, with no visit record, what the
/// checkpoints prove) kept to what the visit's own start and end show, the tier the player agreed to, and the home
/// world's caps.
pub fn review(away: &Value, cps: &[Value], visit: Option<&Value>, rules: &HomeRules) -> Review {
    let a = &away["away"];
    let tier = Tier::from_word(a["tier"].as_str().unwrap_or("")).unwrap_or_default();
    let mut r = Review { char: a["char"].as_str().unwrap_or("").into(), tier: tier.word().into(), lost: visit.is_none(), ..Default::default() };
    let refuse = |mut r: Review, why: String| {
        r.ok = false;
        r.why = why;
        r.lines.clear();
        r
    };
    if let Err(e) = check_away(away, None) {
        return refuse(r, format!("This visit's record doesn't check out ({e})."));
    }
    if cps.is_empty() {
        r.ok = true;
        r.why = "Nothing was signed on the visit: your character comes home as it left.".into();
        return r;
    }
    if let Err(e) = check_checkpoints(cps, away) {
        return refuse(r, format!("The visit's checkpoints don't check out ({e})."));
    }
    let first = &cps[0]["checkpoint"];
    let last = &cps[cps.len() - 1]["checkpoint"];
    let (end, proposed) = match visit {
        Some(v) => {
            if let Err(e) = check_visit(v, away) {
                return refuse(r, format!("The visit record doesn't check out ({e})."));
            }
            let d = &v["visit"];
            if d["start"].as_str() != Some(cs::hash_doc(first).as_str()) {
                return refuse(r, "The visit record doesn't start where the visit started.".into());
            }
            let (vn, ln) = (d["n"].as_u64().unwrap_or(0), last["n"].as_u64().unwrap_or(0));
            if vn < ln {
                return refuse(r, "The visit record leaves out checkpoints the world signed: nothing of it is taken.".into());
            }
            if vn == ln && d["prev"].as_str() != Some(cs::hash_doc(last).as_str()) {
                return refuse(r, "The visit record doesn't follow the visit's checkpoints.".into());
            }
            (d["who"].clone(), d["changes"].clone())
        }
        None => (last["who"].clone(), diff(&first["who"], &last["who"], tier)),
    };
    r.name = end["name"].as_str().unwrap_or("").into();
    let truth = diff(&first["who"], &end, tier);
    let ns = cs::NS;
    let Some(prop) = proposed.as_object() else { return refuse(r, "The visit record proposes nothing readable.".into()) };
    for k in prop.keys() {
        if k == "money" || k == "gold" {
            line(&mut r, "gold", "Gold".into(), false, "Gold never travels.");
        } else if !tier.carries(k) {
            line(&mut r, k, label(k).into(), false, &format!("not part of a {} visit", tier.title()));
        }
    }
    let shown = |k: &str, x: &Value| truth[k].as_array().into_iter().flatten().any(|t| t == x);
    // achievements
    if tier.carries("achievements") {
        let (mut ok, mut bad) = (Vec::new(), 0);
        for x in proposed["achievements"].as_array().into_iter().flatten() {
            match (shown("achievements", x), entry(x["id"].as_str(), ns, "achievement")) {
                (true, Some(id)) => ok.push((id, x["date"].as_u64().unwrap_or(0))),
                _ => bad += 1,
            }
        }
        if bad > 0 {
            line(&mut r, "achievements", plural(bad, "achievement", "achievements"), false, "the visit itself doesn't show it");
        }
        if !ok.is_empty() {
            line(&mut r, "achievements", plural(ok.len(), "achievement", "achievements"), true, "");
            r.achievements = ok;
        }
    }
    // levels and XP
    if tier.carries("level") && proposed.get("level").is_some() {
        let (p, t) = (&proposed["level"], &truth["level"]);
        if t.is_null() || p["from"] != t["from"] || p["to"].as_u64() > t["to"].as_u64() || p["xp"].as_u64() > t["xp"].as_u64() {
            line(&mut r, "level", "Levels and XP".into(), false, "the visit itself doesn't show it");
        } else {
            let gained = p["to"].as_u64().unwrap_or(0).saturating_sub(p["from"].as_u64().unwrap_or(0));
            let to = (rules.level + gained).min(rules.cap.max(1));
            let xp = if to >= rules.cap { 0 } else { p["xp"].as_u64().unwrap_or(0) };
            if to > rules.level {
                line(&mut r, "level", format!("Level {} → {to}", rules.level), true, "");
                r.level = Some((to, xp));
            } else if gained == 0 && to < rules.cap && xp > rules.xp {
                line(&mut r, "level", "XP".into(), true, "");
                r.level = Some((to, xp));
            } else if gained > 0 {
                line(&mut r, "level", format!("{} levels", gained), false, &format!("{} level {} is this world's highest", rules.title, rules.cap));
            }
        }
    }
    // finished quests
    if tier.carries("quests") {
        let (mut ok, mut unknown, mut bad) = (Vec::new(), 0, 0);
        for x in proposed["quests"].as_array().into_iter().flatten() {
            match (shown("quests", x), entry(x.as_str(), ns, "quest")) {
                (true, Some(q)) if rules.quests.contains(&q) => ok.push(q),
                (true, Some(_)) => unknown += 1,
                _ => bad += 1,
            }
        }
        if bad > 0 {
            line(&mut r, "quests", plural(bad, "finished quest", "finished quests"), false, "the visit itself doesn't show it");
        }
        if unknown > 0 {
            line(&mut r, "quests", plural(unknown, "finished quest", "finished quests"), false, &format!("{} doesn't have it", rules.title));
        }
        if !ok.is_empty() {
            line(&mut r, "quests", plural(ok.len(), "finished quest", "finished quests"), true, "");
            r.quests = ok;
        }
    }
    // standing
    if tier.carries("rep") {
        let tr = by_id(&truth["rep"]);
        let (mut ok, mut bad) = (Vec::new(), 0);
        for x in proposed["rep"].as_array().into_iter().flatten() {
            let id = x["id"].as_str().unwrap_or("");
            match (tr.get(id), entry(Some(id), ns, "faction")) {
                (Some(t), Some(f)) if x["standing"].as_i64() <= t["standing"].as_i64() => {
                    ok.push((f, x["standing"].as_i64().unwrap_or(0).clamp(-42000, 42999), x["flags"].as_u64().unwrap_or(0) & 0xff))
                }
                _ => bad += 1,
            }
        }
        if bad > 0 {
            line(&mut r, "rep", plural(bad, "faction's standing", "factions' standing"), false, "the visit itself doesn't show it");
        }
        if !ok.is_empty() {
            line(&mut r, "rep", format!("Standing with {}", plural(ok.len(), "faction", "factions")), true, "");
            r.rep = ok;
        }
    }
    // skills
    if tier.carries("skills") {
        let ts = by_id(&truth["skills"]);
        let (mut ok, mut bad) = (Vec::new(), 0);
        for x in proposed["skills"].as_array().into_iter().flatten() {
            let id = x["id"].as_str().unwrap_or("");
            match (ts.get(id), entry(Some(id), ns, "skill")) {
                (Some(t), Some(s)) if x["value"].as_u64() <= t["value"].as_u64() && x["max"].as_u64() <= t["max"].as_u64() => {
                    let m = x["max"].as_u64().unwrap_or(0).min(450);
                    ok.push((s, x["value"].as_u64().unwrap_or(0).min(m), m))
                }
                _ => bad += 1,
            }
        }
        if bad > 0 {
            line(&mut r, "skills", plural(bad, "skill", "skills"), false, "the visit itself doesn't show it");
        }
        if !ok.is_empty() {
            line(&mut r, "skills", format!("{} went up", plural(ok.len(), "skill", "skills")), true, "");
            r.skills = ok;
        }
    }
    // spells
    if tier.carries("spells") {
        let (mut ok, mut bad) = (Vec::new(), 0);
        for x in proposed["spells"].as_array().into_iter().flatten() {
            match (shown("spells", x), entry(x.as_str(), ns, "spell")) {
                (true, Some(s)) => ok.push(s),
                _ => bad += 1,
            }
        }
        if bad > 0 {
            line(&mut r, "spells", plural(bad, "spell", "spells"), false, "the visit itself doesn't show it");
        }
        if !ok.is_empty() {
            line(&mut r, "spells", plural(ok.len(), "new spell", "new spells"), true, "");
            r.spells = ok;
        }
    }
    // items
    if tier.carries("items") && proposed.get("items").is_some() {
        let tc: BTreeMap<String, u64> = truth["items"].as_array().into_iter().flatten().filter_map(|x| Some((x["id"].as_str()?.to_string(), x["n"].as_u64()?))).collect();
        let level = r.level.map(|l| l.0).unwrap_or(rules.level);
        let (mut stacks, mut vault, mut bad) = (Vec::new(), Vec::new(), 0usize);
        for x in proposed["items"].as_array().into_iter().flatten() {
            let id = x["id"].as_str().unwrap_or("").to_string();
            let n = x["n"].as_u64().unwrap_or(0).clamp(1, 100_000);
            if tc.get(&id).map_or(true, |t| n > *t) {
                bad += 1;
                continue;
            }
            if r.lost {
                vault.push(cs::Vaulted { id, n, why: "not sure it came home: the connection was lost".into() });
                continue;
            }
            let Some(e) = entry(Some(&id), ns, "item") else {
                vault.push(cs::Vaulted { id, n, why: "not an item this world knows".into() });
                continue;
            };
            let Some((req, stack, dur, lbl)) = rules.items.get(&e) else {
                vault.push(cs::Vaulted { id, n, why: format!("{} doesn't have it", rules.title) });
                continue;
            };
            if *req > level {
                vault.push(cs::Vaulted { id, n, why: format!("needs level {req}") });
                continue;
            }
            let ench: Vec<(u64, u64)> = x["ench"].as_array().into_iter().flatten()
                .filter_map(|y| Some((y[0].as_u64()?.min(11), entry(y[1].as_str(), ns, "enchant")?))).filter(|(s, _)| *s != 1).collect();
            let mut left = n;
            let stack = (*stack).max(1);
            while left > 0 {
                let take = left.min(stack);
                stacks.push(cs::Carried { entry: e, n: take, ench: ench.clone(), suffix: x["suffix"].as_i64().unwrap_or(0), durability: *dur, label: lbl.clone() });
                left -= take;
            }
        }
        if bad > 0 {
            line(&mut r, "items", plural(bad, "item", "items"), false, "the visit itself doesn't show it");
        }
        if stacks.len() > ITEMS_PER_VISIT {
            line(&mut r, "items", plural(stacks.len(), "item", "items"), false, &format!("more than one visit brings home ({ITEMS_PER_VISIT})"));
        } else if !stacks.is_empty() {
            line(&mut r, "items", format!("{}, by mail", plural(stacks.len(), "item", "items")), true, "");
            r.items = stacks;
        }
        if !vault.is_empty() {
            line(&mut r, "vault", format!("{} to your vault", plural(vault.len(), "item", "items")), false, "kept for a world that can take them");
            r.vault = vault;
        }
    }
    r.ok = true;
    if r.lines.iter().all(|l| !l.ok) && r.why.is_empty() {
        r.why = "Nothing from this visit can come home.".into();
    }
    r
}

fn entry(s: Option<&str>, ns: &str, kind: &str) -> Option<u64> {
    cs::entry_of(s?, ns, kind)
}

// ------------------------------------------------------------------------------------------------ the SQL

/// The home row hidden from its login while the character is away (its account kept aside). Only when it isn't
/// logged in.
pub fn lock_sql(guid: u64) -> String {
    format!("UPDATE characters SET deleteInfos_Account = account, account = 0 WHERE guid = {guid} AND account <> 0 AND online = 0 AND deleteInfos_Name IS NULL;")
}

pub fn unlock_sql(guid: u64) -> String {
    format!("UPDATE characters SET account = deleteInfos_Account, deleteInfos_Account = NULL WHERE guid = {guid} AND account = 0 AND deleteInfos_Account IS NOT NULL AND deleteInfos_Name IS NULL;")
}

pub fn locked_sql(guid: u64) -> String {
    format!("SELECT account FROM characters WHERE guid = {guid}")
}

fn tuples(rows: impl Iterator<Item = String>) -> Option<String> {
    let v: Vec<String> = rows.collect();
    (!v.is_empty()).then(|| v.join(", "))
}

/// What the player accepted of a review, written into the home row in one transaction, the away lock lifted in it.
/// Items come by in-game mail. Nothing is ever lowered (GREATEST), and nothing is added twice (INSERT IGNORE).
pub fn apply_sql(guid: u64, r: &Review, picks: &[String], t: u64) -> Result<String, String> {
    if !r.ok {
        return Err("That visit can't come home.".into());
    }
    let take = |k: &str| picks.iter().any(|p| p == k) && r.lines.iter().any(|l| l.key == k && l.ok);
    let g = guid;
    let mut s = String::from("START TRANSACTION;\n");
    s.push_str(&unlock_sql(g));
    s.push('\n');
    if let (true, Some((lvl, xp))) = (take("level"), r.level) {
        s.push_str(&format!("UPDATE characters SET level = GREATEST(level, {lvl}), xp = {xp} WHERE guid = {g};\n"));
    }
    if take("quests") {
        if let Some(v) = tuples(r.quests.iter().map(|q| format!("({g}, {q}, 1)"))) {
            s.push_str(&format!("INSERT IGNORE INTO character_queststatus_rewarded (guid, quest, active) VALUES {v};\n"));
        }
    }
    if take("achievements") {
        if let Some(v) = tuples(r.achievements.iter().map(|(a, d)| format!("({g}, {a}, {d})"))) {
            s.push_str(&format!("INSERT IGNORE INTO character_achievement (guid, achievement, date) VALUES {v};\n"));
        }
    }
    if take("rep") {
        if let Some(v) = tuples(r.rep.iter().map(|(f, st, fl)| format!("({g}, {f}, {st}, {fl})"))) {
            s.push_str(&format!("INSERT INTO character_reputation (guid, faction, standing, flags) VALUES {v} ON DUPLICATE KEY UPDATE standing = GREATEST(standing, VALUES(standing));\n"));
        }
    }
    if take("skills") {
        if let Some(v) = tuples(r.skills.iter().map(|(sk, v, m)| format!("({g}, {sk}, {v}, {m})"))) {
            s.push_str(&format!("INSERT INTO character_skills (guid, skill, value, max) VALUES {v} ON DUPLICATE KEY UPDATE value = GREATEST(value, VALUES(value)), max = GREATEST(max, VALUES(max));\n"));
        }
    }
    if take("spells") {
        if let Some(v) = tuples(r.spells.iter().map(|sp| format!("({g}, {sp})"))) {
            s.push_str(&format!("INSERT IGNORE INTO character_spell (guid, spell) VALUES {v};\n"));
        }
    }
    if take("items") && !r.items.is_empty() {
        if r.items.len() > ITEMS_PER_VISIT {
            return Err("More items than one visit brings home.".into());
        }
        s.push_str("SET @i := (SELECT COALESCE(MAX(guid), 0) FROM item_instance);\n");
        s.push_str("SET @m := (SELECT COALESCE(MAX(id), 0) + 1 FROM mail);\n");
        for (i, it) in r.items.iter().enumerate() {
            let mut e = [0u64; 36];
            for (slot, id) in &it.ench {
                e[(*slot as usize).min(11) * 3] = *id;
            }
            let ench: String = e.iter().map(|x| format!("{x} ")).collect();
            s.push_str(&format!(
                "INSERT INTO item_instance (guid, itemEntry, owner_guid, creatorGuid, giftCreatorGuid, count, duration, charges, flags, enchantments, randomPropertyId, durability, playedTime, text) \
                 VALUES (@i + {}, {}, {g}, 0, 0, {}, 0, '0 0 0 0 0 ', 0, '{ench}', {}, {}, 0, '');\n",
                i + 1, it.entry, it.n, it.suffix, it.durability
            ));
        }
        let expire = t + 10 * 365 * 86400;
        s.push_str(&format!(
            "INSERT INTO mail (id, messageType, stationery, mailTemplateId, sender, receiver, subject, body, has_items, expire_time, deliver_time, money, cod, checked) \
             VALUES (@m, 0, 41, 0, {g}, {g}, 'Back from a visit', 'Brought home from a friend''s world.', 1, {expire}, {t}, 0, 0, 0);\n"
        ));
        s.push_str(&format!("INSERT INTO mail_items (mail_id, item_guid, receiver) VALUES {};\n",
            (0..r.items.len()).map(|k| format!("(@m, @i + {}, {g})", k + 1)).collect::<Vec<_>>().join(", ")));
    }
    s.push_str("COMMIT;\n");
    Ok(s)
}

/// The visiting row deleted from the host's world, with everything it owns, in one transaction.
pub fn delete_sql(guid: u64) -> String {
    let g = guid;
    let mut s = String::from("START TRANSACTION;\n");
    s.push_str(&format!("DELETE mi FROM mail_items mi JOIN mail m ON m.id = mi.mail_id WHERE m.receiver = {g};\n"));
    s.push_str(&format!("DELETE FROM mail WHERE receiver = {g};\n"));
    s.push_str(&format!("DELETE FROM item_instance WHERE owner_guid = {g};\n"));
    for t in ["character_inventory", "character_queststatus", "character_queststatus_rewarded", "character_reputation", "character_skills",
              "character_spell", "character_spell_cooldown", "character_talent", "character_achievement", "character_achievement_progress",
              "character_instance", "character_aura", "character_action", "character_homebind", "character_glyphs"] {
        s.push_str(&format!("DELETE FROM {t} WHERE guid = {g};\n"));
    }
    s.push_str(&format!("DELETE FROM characters WHERE guid = {g};\n"));
    s.push_str("COMMIT;\n");
    s
}

// ------------------------------------------------------------------------------------------------ worlds and this PC

/// One world's database, as visits need it.
pub trait WorldDb {
    fn kind(&self) -> Kind;
    /// `-N -B` rows.
    fn query(&self, db: &str, sql: &str) -> Result<String, String>;
    fn exec(&self, db: &str, sql: &str) -> Result<(), String>;
    /// The friend's login on this world made for this Passport world key (worldfriends.rs, a v2 claim).
    fn login_for(&self, key: &str) -> Option<String>;
}

/// What this PC has: its keys, the world running now (a host's), and its home worlds.
pub trait Env {
    fn keys(&self) -> &dyn Keys;
    fn running(&self) -> Option<&dyn WorldDb>;
    /// A world of this PC that is set up (None: not on this PC, or gone).
    fn home(&self, kind: Kind) -> Option<&dyn WorldDb>;
}

/// A Built-in engine world on this PC. `direct`: it runs now (its database answers); otherwise its database is
/// started for the moment (never while another world runs: they share the ports).
pub struct LocalDb {
    pub p: eng::Paths,
    pub direct: bool,
}

impl LocalDb {
    fn guard(&self) -> Result<(), String> {
        if let Some(o) = eng::other_running(&self.p) {
            return Err(format!("{} is running on this PC: stop it first, then try again.", o.title()));
        }
        Ok(())
    }
}

impl WorldDb for LocalDb {
    fn kind(&self) -> Kind {
        self.p.kind
    }
    fn query(&self, db: &str, sql: &str) -> Result<String, String> {
        if self.direct {
            return eng::query(&self.p, db, sql);
        }
        self.guard()?;
        eng::with_db(&self.p, || eng::query(&self.p, db, sql))
    }
    fn exec(&self, db: &str, sql: &str) -> Result<(), String> {
        if self.direct {
            return eng::sql(&self.p, db, sql);
        }
        self.guard()?;
        eng::with_db(&self.p, || eng::sql(&self.p, db, sql))
    }
    fn login_for(&self, key: &str) -> Option<String> {
        let share = crate::host::worldshare::dir(&self.p.root);
        crate::host::worldfriends::load(&share).friends.into_iter().find(|f| f.key == key && f.enabled && !f.user.is_empty()).map(|f| f.user)
    }
}

pub struct LocalEnv {
    keys: cs::LocalKeys,
    running: Option<LocalDb>,
    homes: Vec<LocalDb>,
}

impl LocalEnv {
    pub fn new(app: &Path) -> LocalEnv {
        let running = eng::active().filter(|k| cs::can_take(*k) && eng::port_answers(eng::WORLD_PORT)).map(|k| LocalDb { p: eng::Paths::for_kind(app, k), direct: true });
        let homes = [Kind::Single, Kind::Vanilla].into_iter().filter(|k| eng::status(&eng::Paths::for_kind(app, *k)).set_up)
            .map(|k| LocalDb { p: eng::Paths::for_kind(app, k), direct: running.as_ref().is_some_and(|r| r.p.kind == k) }).collect();
        LocalEnv { keys: cs::LocalKeys { app: app.to_path_buf() }, running, homes }
    }
}

impl Env for LocalEnv {
    fn keys(&self) -> &dyn Keys {
        &self.keys
    }
    fn running(&self) -> Option<&dyn WorldDb> {
        self.running.as_ref().map(|r| r as &dyn WorldDb)
    }
    fn home(&self, kind: Kind) -> Option<&dyn WorldDb> {
        self.homes.iter().find(|h| h.p.kind == kind).map(|h| h as &dyn WorldDb)
    }
}

// ------------------------------------------------------------------------------------------------ the store

fn vdir(app: &Path) -> PathBuf {
    app.join("visits")
}

fn read_json<T: serde::de::DeserializeOwned + Default>(f: &Path) -> T {
    std::fs::read_to_string(f).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn write_json<T: Serialize>(f: &Path, v: &T) -> Result<(), String> {
    if let Some(d) = f.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    crate::settings::write_atomic(f, serde_json::to_string_pretty(v).unwrap_or_default().as_bytes()).map_err(|e| e.to_string())
}

static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// A world's rules for visitors and newcomers.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WorldRule {
    /// "Accept visitors' characters".
    pub visitors: bool,
    pub tier: Tier,
    /// Characters may move here for good.
    pub newcomers: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HostSettings {
    pub worlds: BTreeMap<String, WorldRule>,
}

pub fn host_settings(app: &Path) -> HostSettings {
    read_json(&vdir(app).join("host.json"))
}

pub fn set_rule(app: &Path, kind: Kind, rule: WorldRule) -> Result<(), String> {
    if !cs::can_take(kind) {
        return Err(format!("{} doesn't take characters from elsewhere.", kind.title()));
    }
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut s = host_settings(app);
    s.worlds.insert(kind.word().into(), rule);
    write_json(&vdir(app).join("host.json"), &s)
}

/// A friend's world that takes visitors or newcomers, as its host said.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OfferWorld {
    pub realm: String,
    pub host: String,
    pub kind: String,
    pub title: String,
    pub tier: Tier,
    pub visitors: bool,
    pub newcomers: bool,
    pub cap: u64,
    pub running: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Offer {
    pub name: String,
    pub at: u64,
    pub worlds: Vec<OfferWorld>,
}

pub fn offers(app: &Path) -> BTreeMap<String, Offer> {
    read_json(&vdir(app).join("offers.json"))
}

/// One of my characters away (visiting, or moving), on this PC.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Away {
    pub char: String,
    pub name: String,
    /// The host's friends key, and its name.
    pub friend: String,
    pub friend_name: String,
    pub realm: String,
    pub world_title: String,
    /// The home world on this PC ("single", "vanilla"; "" when it isn't here) and the home row.
    pub kind: String,
    pub guid: u64,
    pub db_locked: bool,
    pub tier: Tier,
    pub moving: bool,
    /// asked, away, back, refused, closed, moved
    pub status: String,
    pub why: String,
    pub since: u64,
    pub away: Value,
    pub save: Value,
    pub cps: Vec<Value>,
    pub visit: Value,
    pub moved: Value,
}

fn away_file(app: &Path, id: &str) -> PathBuf {
    vdir(app).join("away").join(format!("{id}.json"))
}

pub fn away_of(app: &Path, id: &str) -> Option<Away> {
    if !cs::char_id_ok(id) {
        return None;
    }
    let a: Away = read_json(&away_file(app, id));
    (!a.char.is_empty()).then_some(a)
}

fn put_away(app: &Path, a: &Away) -> Result<(), String> {
    write_json(&away_file(app, &a.char), a)
}

/// Whether a character is away (visiting or moving) now: it can't be saved at home, visit, move or be brought.
pub fn is_away(app: &Path, id: &str) -> bool {
    away_of(app, id).is_some_and(|a| matches!(a.status.as_str(), "asked" | "away" | "back"))
}

/// charsave `preview`/`bring`, and every visit and move: a character that is away, or moved, stays where it is.
pub fn not_away(app: &Path, id: &str) -> Result<(), String> {
    if is_away(app, id) {
        return Err("That character is visiting a friend's world: bring it home first.".into());
    }
    if away_of(app, id).is_some_and(|a| a.status == "moved") || cs::load_index(app).chars.iter().any(|e| e.id == id && e.mine && !e.moved.is_empty()) {
        return Err("That character moved to a friend's world: it lives there now.".into());
    }
    Ok(())
}

/// A visiting character on this PC's world.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Hosting {
    pub char: String,
    pub name: String,
    pub kind: String,
    /// The visitor's friends key.
    pub friend: String,
    pub login: String,
    pub guid: u64,
    pub tier: Tier,
    pub since: u64,
    pub last_cp: u64,
    pub ended: bool,
    pub away: Value,
    pub cps: Vec<Value>,
    pub visit: Value,
}

fn hosting_file(app: &Path, id: &str) -> PathBuf {
    vdir(app).join("hosting").join(format!("{id}.json"))
}

pub fn hosting_of(app: &Path, id: &str) -> Option<Hosting> {
    if !cs::char_id_ok(id) {
        return None;
    }
    let h: Hosting = read_json(&hosting_file(app, id));
    (!h.char.is_empty()).then_some(h)
}

fn put_hosting(app: &Path, h: &Hosting) -> Result<(), String> {
    write_json(&hosting_file(app, &h.char), h)
}

pub fn hostings(app: &Path) -> Vec<Hosting> {
    let mut v: Vec<Hosting> = std::fs::read_dir(vdir(app).join("hosting")).into_iter().flatten().flatten()
        .filter_map(|f| serde_json::from_str::<Hosting>(&std::fs::read_to_string(f.path()).ok()?).ok()).filter(|h| !h.char.is_empty()).collect();
    v.sort_by_key(|h| h.since);
    v
}

/// charsave `host_friend_saves`: a visiting row is the visitor's home's, never saved here.
pub fn is_visiting_row(app: &Path, kind: Kind, guid: u64) -> bool {
    hostings(app).iter().any(|h| !h.ended && h.kind == kind.word() && h.guid == guid)
}

fn set_entry(app: &Path, id: &str, f: impl FnOnce(&mut cs::Entry)) -> Result<(), String> {
    cs::with_index(app, |idx| {
        if let Some(e) = idx.chars.iter_mut().find(|e| e.id == id && e.mine) {
            f(e);
        }
    })
}

// ------------------------------------------------------------------------------------------------ the player's side

/// Ask every friend which of their worlds take visitors or newcomers (answers come as `visit-offer`).
pub fn ask_offers(link: &dyn FriendLink) -> usize {
    link.friends().iter().filter(|f| hex64(&f.0)).filter(|f| link.send(&f.0, json!({"op": "visit-worlds"})).is_ok()).count()
}

fn my_save(app: &Path, env: &dyn Env, id: &str) -> Result<(cs::Entry, Value, PeerIdentity, PeerIdentity), String> {
    let e = cs::load_index(app).chars.into_iter().find(|e| e.id == id && e.mine).ok_or("That character isn't one of yours on this PC.")?;
    if !e.away.is_empty() || !e.moved.is_empty() {
        return Err("That character is away already.".into());
    }
    not_away(app, id)?;
    let save = cs::newest(app, id).ok_or("There is no save of that character on this PC yet: back it up first.")?;
    let root = identity::load_or_create(app)?;
    let home = cs::my_player_key(&root, &save).ok_or("That character's saves aren't yours.")?;
    let _ = env;
    Ok((e, save, root, home))
}

fn offer_world(app: &Path, friend: &str, realm: &str) -> Result<(Offer, OfferWorld), String> {
    let o = offers(app).remove(friend).ok_or("That friend hasn't said which worlds take visitors: ask again.")?;
    let w = o.worlds.iter().find(|w| w.realm == realm).cloned().ok_or("That friend's world isn't offered any more: ask again.")?;
    if !hex64(&w.host) || pid(&w.host) != w.realm {
        return Err("That world's key doesn't look right.".into());
    }
    Ok((o, w))
}

/// The home row hidden from its login (when its world is on this PC). Whether it was.
fn lock_home(env: &dyn Env, e: &cs::Entry) -> Result<bool, String> {
    let Some(k) = Kind::from_word(&e.world) else { return Ok(false) };
    let Some(home) = env.home(k) else { return Ok(false) };
    if e.guid == 0 {
        return Ok(false);
    }
    home.exec("acore_characters", &lock_sql(e.guid))?;
    let acc = home.query("acore_characters", &locked_sql(e.guid))?;
    if acc.trim() != "0" {
        return Err(format!("{} couldn't be set aside in {}: log out of it there first.", e.name, k.title()));
    }
    Ok(true)
}

fn release(app: &Path, env: &dyn Env, a: &mut Away) -> Result<(), String> {
    if a.db_locked {
        let k = Kind::from_word(&a.kind).ok_or("home world")?;
        let home = env.home(k).ok_or_else(|| format!("{} isn't on this PC any more.", k.title()))?;
        home.exec("acore_characters", &unlock_sql(a.guid))?;
        a.db_locked = false;
    }
    set_entry(app, &a.char, |e| e.away.clear())
}

fn send_sealed(link: &dyn FriendLink, to: &str, op: &str, id: &str, seq: u64, body: &Value) -> Result<(), String> {
    let pk = identity::unhex32(to).ok_or("friend key")?;
    let blob = identity::b32(&identity::seal(&pk, &deflate(identity::canonical(body).as_bytes()))?);
    cs::send_parts(link, to, op, id, seq.max(1), &blob)
}

fn open_sealed(me: &PeerIdentity, blob: &str) -> Result<Value, String> {
    let b = identity::unb32(blob).ok_or("not a sealed record")?;
    serde_json::from_slice(&inflate(&me.open(&b)?, 2 * REC_MAX)?).map_err(|_| "not a sealed record".to_string())
}

/// "Visit a friend's world": the newest save, sealed to the host, with the away record; the home row set aside.
pub fn visit_go(app: &Path, link: &dyn FriendLink, env: &dyn Env, id: &str, friend: &str, realm: &str, t: u64) -> Result<String, String> {
    let (e, save, root, home) = my_save(app, env, id)?;
    let (o, w) = offer_world(app, friend, realm)?;
    if !w.visitors {
        return Err(format!("{} doesn't take visitors right now.", w.title));
    }
    let visitor = crate::passport::world_identity(&root, realm);
    let away = make_away(away_doc(&save, &visitor.public_hex(), &w.host, w.tier, t), &home, &visitor);
    check_away(&away, Some(&save))?;
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let db_locked = lock_home(env, &e)?;
    let mut a = Away { char: id.into(), name: e.name.clone(), friend: friend.into(), friend_name: o.name.clone(), realm: realm.into(), world_title: w.title.clone(),
        kind: e.world.clone(), guid: e.guid, db_locked, tier: w.tier, status: "asked".into(), since: t, away: away.clone(), save: save.clone(), ..Default::default() };
    set_entry(app, id, |x| x.away = cs::hash_doc(&away["away"]))?;
    put_away(app, &a)?;
    if let Err(err) = send_sealed(link, friend, "visit-go", id, save["save"]["seq"].as_u64().unwrap_or(1), &json!({"away": away, "save": save})) {
        let _ = release(app, env, &mut a);
        let _ = std::fs::remove_file(away_file(app, id));
        return Err(format!("Your friend's launcher couldn't be reached ({err}). Nothing changed."));
    }
    Ok(format!("Asked {}'s world to take {}. {} waits at home, set aside, until it comes back.", name_or(&o.name), e.name, e.name))
}

fn name_or(n: &str) -> &str {
    if n.is_empty() { "your friend" } else { n }
}

/// "Move to a friend's world": like a visit, but for good (the world must take newcomers).
pub fn move_go(app: &Path, link: &dyn FriendLink, env: &dyn Env, id: &str, friend: &str, realm: &str, t: u64) -> Result<String, String> {
    let (e, save, root, home) = my_save(app, env, id)?;
    let (o, w) = offer_world(app, friend, realm)?;
    if !w.newcomers {
        return Err(format!("{} doesn't take newcomers right now.", w.title));
    }
    let mover = crate::passport::world_identity(&root, realm);
    let moved = make_moved(moved_doc(&save, &mover.public_hex(), &w.host, t), &home, &mover);
    check_moved(&moved, false)?;
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let db_locked = lock_home(env, &e)?;
    let mut a = Away { char: id.into(), name: e.name.clone(), friend: friend.into(), friend_name: o.name.clone(), realm: realm.into(), world_title: w.title.clone(),
        kind: e.world.clone(), guid: e.guid, db_locked, moving: true, status: "asked".into(), since: t, save: save.clone(), moved: moved.clone(), ..Default::default() };
    set_entry(app, id, |x| x.away = format!("move:{}", cs::hash_doc(&moved["moved"])))?;
    put_away(app, &a)?;
    if let Err(err) = send_sealed(link, friend, "move-go", id, save["save"]["seq"].as_u64().unwrap_or(1), &json!({"moved": moved, "save": save})) {
        let _ = release(app, env, &mut a);
        let _ = std::fs::remove_file(away_file(app, id));
        return Err(format!("Your friend's launcher couldn't be reached ({err}). Nothing changed."));
    }
    Ok(format!("Asked {}'s world to take {} for good.", name_or(&o.name), e.name))
}

/// "Go home": the host is asked to end the visit and send the record back. A visit not taken yet is called off.
pub fn go_home(app: &Path, link: &dyn FriendLink, env: &dyn Env, id: &str) -> Result<String, String> {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut a = away_of(app, id).ok_or("That character isn't visiting.")?;
    match a.status.as_str() {
        "asked" if !a.moving => {
            let _ = link.send(&a.friend, json!({"op": "visit-home", "char": id}));
            release(app, env, &mut a)?;
            a.status = "closed".into();
            a.why = "called off".into();
            put_away(app, &a)?;
            Ok(format!("{} stayed home.", a.name))
        }
        "away" => match link.send(&a.friend, json!({"op": "visit-home", "char": id})) {
            Ok(()) => Ok(format!("Asked {}'s world to send {} home: what came home shows here in a moment.", name_or(&a.friend_name), a.name)),
            Err(_) => Err(format!("{}'s world didn't answer. You can bring home what was saved on the visit instead.", name_or(&a.friend_name))),
        },
        "back" => Ok("It's home already: look at what came home.".into()),
        _ => Err("That character isn't visiting.".into()),
    }
}

/// The home world's rules for this character (its own database when it is on this PC).
pub fn home_rules(app: &Path, env: &dyn Env, a: &Away, end_who: &Value) -> Result<HomeRules, String> {
    let saved = &a.save["save"]["who"];
    let mut rules = HomeRules { title: "Your home world".into(), cap: 80, level: saved["level"].as_u64().unwrap_or(1), xp: saved["xp"].as_u64().unwrap_or(0), ..Default::default() };
    let _ = app;
    if let Some(home) = Kind::from_word(&a.kind).and_then(|k| env.home(k)) {
        let k = home.kind();
        let fake = json!({"save": {"who": end_who, "ns": cs::NS}});
        let t = cs::target_facts(k, &fake, "", &|db, sql| home.query(db, sql))?;
        rules.title = k.title().into();
        rules.cap = cs::level_cap(k);
        rules.items = t.items;
        rules.quests = t.quests;
    }
    Ok(rules)
}

fn end_who(a: &Away) -> Value {
    if !a.visit.is_null() {
        return a.visit["visit"]["who"].clone();
    }
    a.cps.last().map(|c| c["checkpoint"]["who"].clone()).unwrap_or_else(|| a.save["save"]["who"].clone())
}

/// "What came home" (or, while the host doesn't answer, what the signed checkpoints prove).
pub fn review_now(app: &Path, env: &dyn Env, id: &str) -> Result<Review, String> {
    let a = away_of(app, id).ok_or("That character isn't visiting.")?;
    if !matches!(a.status.as_str(), "back" | "away") || a.moving {
        return Err("Nothing is waiting to come home.".into());
    }
    let rules = home_rules(app, env, &a, &end_who(&a))?;
    let visit = (!a.visit.is_null()).then_some(&a.visit);
    let mut r = review(&a.away, &a.cps, visit, &rules);
    if r.name.is_empty() {
        r.name = a.name.clone();
    }
    Ok(r)
}

/// Accept what came home (all of it, or the lines picked): written into the home row with its own caps, the lock
/// lifted, and a new home save made that names the visit. With no visit record (the connection was lost), what the
/// checkpoints prove. A visit comes home once.
pub fn accept(app: &Path, env: &dyn Env, link: Option<&dyn FriendLink>, id: &str, picks: &[String], t: u64) -> Result<String, String> {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut a = away_of(app, id).ok_or("That character isn't visiting.")?;
    if !matches!(a.status.as_str(), "back" | "away") || a.moving {
        return Err("This visit came home already.".into());
    }
    let rules = home_rules(app, env, &a, &end_who(&a))?;
    let lost = a.visit.is_null();
    let r = review(&a.away, &a.cps, (!lost).then_some(&a.visit), &rules);
    if !r.ok {
        return Err(r.why);
    }
    let picks: Vec<String> = picks.iter().filter(|p| r.lines.iter().any(|l| l.ok && &l.key == *p)).cloned().collect();
    let home = Kind::from_word(&a.kind).and_then(|k| env.home(k).map(|h| (k, h)));
    let said = match home {
        Some((k, h)) if a.guid > 0 => {
            h.exec("acore_characters", &apply_sql(a.guid, &r, &picks, t)?)?;
            a.db_locked = false;
            // the home save after the visit, naming what it applied
            let st = cs::read_char(&|s: &str| h.query("acore_characters", s), a.guid)?;
            let host = env.keys().world(k)?;
            let realm = identity::peer_id(&host.public_key);
            let player = env.keys().player(&realm)?;
            let prev = cs::newest(app, id);
            let mut doc = cs::save_doc(&st, prev.as_ref(), id, &realm, &player.public_hex(), &host.public_hex(), t);
            doc["visit"] = json!(if lost { a.cps.last().map(|c| cs::hash_doc(&c["checkpoint"])).unwrap_or_default() } else { cs::hash_doc(&a.visit["visit"]) });
            let rec = cs::make_record(doc, Some(&host), Some(&player));
            cs::put_save(app, &rec, false)?;
            let seq = rec["save"]["seq"].as_u64().unwrap_or(0);
            cs::with_index(app, |idx| {
                if let Some(e) = idx.chars.iter_mut().find(|e| e.id == id && e.mine) {
                    e.seq = seq;
                    e.made = t;
                    e.away.clear();
                }
            })?;
            format!("{} is home in {}.", a.name, k.title())
        }
        _ => {
            // the home world isn't on this PC: what was accepted is kept with the character's saves
            let f = vdir(app).join("carried").join(format!("{id}-{}.json", t));
            write_json(&f, &json!({"away": a.away, "visit": a.visit, "cps": a.cps.last(), "picks": picks, "at": t}))?;
            set_entry(app, id, |e| e.away.clear())?;
            format!("{} is home. Its home world isn't on this PC, so what came home is kept with its saves.", a.name)
        }
    };
    cs::with_index(app, |idx| {
        for v in &r.vault {
            idx.vault.push(cs::VaultItem { char: id.into(), id: v.id.clone(), n: v.n, why: v.why.clone(), at: t });
        }
    })?;
    a.status = "closed".into();
    a.why = if lost { "lost".into() } else { "home".into() };
    put_away(app, &a)?;
    if lost {
        if let Some(l) = link {
            let _ = l.send(&a.friend, json!({"op": "visit-home", "char": id}));
        }
    }
    let n = picks.len();
    let mut t2 = said;
    if n == 0 {
        t2.push_str(" Nothing from the visit was kept.");
    } else if !r.items.is_empty() && picks.iter().any(|p| p == "items") {
        t2.push_str(" Items from the visit wait in the mailbox.");
    }
    if !r.vault.is_empty() {
        t2.push_str(&format!(" {} went to your vault.", r.vault.len()));
    }
    Ok(t2)
}

// ------------------------------------------------------------------------------------------------ the host's side

fn host_world<'a>(env: &'a dyn Env, app: &Path) -> Result<(&'a dyn WorldDb, WorldRule, PeerIdentity), String> {
    let w = env.running().ok_or("Your friend's world isn't running right now.")?;
    let rule = host_settings(app).worlds.get(w.kind().word()).cloned().unwrap_or_default();
    let host = env.keys().world(w.kind())?;
    Ok((w, rule, host))
}

fn find_guid(w: &dyn WorldDb, name: &str, login: &str) -> Result<u64, String> {
    w.query("acore_characters", &format!("SELECT c.guid FROM characters c JOIN acore_auth.account a ON a.id = c.account WHERE c.name = '{}' AND a.username = '{}'", name, login.to_ascii_uppercase()))?
        .lines().next().and_then(|l| l.trim().parse().ok()).ok_or_else(|| "The character was made but couldn't be found again.".to_string())
}

/// The customs of this world for a save, and the character made on the friend's login. (plan, guid)
fn import(w: &dyn WorldDb, save: &Value, login: &str, bound: bool, t: u64) -> Result<(cs::Plan, u64), String> {
    let facts = cs::target_facts(w.kind(), save, login, &|db, sql| w.query(db, sql))?;
    let plan = cs::customs(save, &facts);
    if !plan.ok {
        return Err(plan.why);
    }
    let start = facts.start.clone().ok_or("no start")?;
    let mut sql = cs::import_sql(&plan, login, &start, t)?;
    if bound {
        // a visitor's things are bound to it: nothing it brought can be given to anyone on this world
        sql.push_str(&format!("UPDATE item_instance SET flags = flags | {VISIT_FLAG_BOUND} WHERE owner_guid = @g;\n"));
    }
    w.exec("acore_characters", &sql)?;
    let guid = find_guid(w, &plan.name, login)?;
    Ok((plan, guid))
}

/// A visitor arrives: its save and away record checked, this world's customs, the visiting row made on the friend's
/// login for that world key, checkpoint 0 signed and sent back.
pub fn host_arrive(app: &Path, me: &PeerIdentity, from: &str, blob: &str, env: &dyn Env, link: &dyn FriendLink, t: u64) -> Result<String, String> {
    let body = open_sealed(me, blob)?;
    let (away, save) = (&body["away"], &body["save"]);
    let id = away["away"]["char"].as_str().unwrap_or("").to_string();
    let r = (|| -> Result<Hosting, String> {
        let (w, rule, host) = host_world(env, app)?;
        if !rule.visitors {
            return Err(format!("{} doesn't take visitors right now.", w.kind().title()));
        }
        check_away(away, Some(save))?;
        let a = &away["away"];
        if a["host"].as_str() != Some(host.public_hex().as_str()) {
            return Err("That visit is for another world.".into());
        }
        if a["tier"].as_str() != Some(rule.tier.word()) {
            return Err(format!("This world's visits are {} now: ask again.", rule.tier.title()));
        }
        let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        if hosting_of(app, &id).is_some_and(|h| !h.ended) {
            return Err("That character is visiting here already.".into());
        }
        let login = w.login_for(a["visitor"].as_str().unwrap_or("")).ok_or_else(|| format!("Join {} once first (ask your friend for an invite), then visit.", w.kind().title()))?;
        let (plan, guid) = import(w, save, &login, true, t)?;
        let st = cs::read_char(&|s: &str| w.query("acore_characters", s), guid)?;
        let cp0 = make_checkpoint(checkpoint_doc(away, 0, &cs::hash_doc(a), &host, cs::content(&st), t), &host);
        let h = Hosting { char: id.clone(), name: plan.name.clone(), kind: w.kind().word().into(), friend: from.into(), login, guid,
            tier: rule.tier, since: t, last_cp: t, away: away.clone(), cps: vec![cp0], ..Default::default() };
        put_hosting(app, &h)?;
        Ok(h)
    })();
    match r {
        Ok(h) => {
            cs::send_parts(link, from, "visit-ok", &id, 1, &pack(&h.cps[0]))?;
            Ok("a visitor arrived")
        }
        Err(why) => {
            let _ = link.send(from, json!({"op": "visit-no", "char": id, "why": why}));
            Ok("refused a visit")
        }
    }
    .map(String::from)
}

/// A checkpoint of a visiting character, when it changed since the last one. Whether one was made.
pub fn host_checkpoint(app: &Path, env: &dyn Env, link: &dyn FriendLink, id: &str, t: u64) -> Result<bool, String> {
    let (w, _, host) = host_world(env, app)?;
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = hosting_of(app, id).filter(|h| !h.ended && h.kind == w.kind().word()).ok_or("That visitor isn't here.")?;
    let st = cs::read_char(&|s: &str| w.query("acore_characters", s), h.guid)?;
    let who = cs::content(&st);
    let last = h.cps.last().ok_or("no checkpoint")?.clone();
    h.last_cp = t;
    if last["checkpoint"]["who"] == who || h.cps.len() >= CHECKPOINTS_MAX {
        put_hosting(app, &h)?;
        return Ok(false);
    }
    let n = last["checkpoint"]["n"].as_u64().unwrap_or(0) + 1;
    let cp = make_checkpoint(checkpoint_doc(&h.away, n, &cs::hash_doc(&last["checkpoint"]), &host, who, t), &host);
    h.cps.push(cp.clone());
    put_hosting(app, &h)?;
    let _ = cs::send_parts(link, &h.friend, "visit-cp", id, n + 1, &pack(&cp));
    Ok(true)
}

/// The end of a visit ("home": the visitor asked; "stopped": the world stops): the visit record signed, the visiting
/// row deleted, the record sent back (kept here, and sent again if the visitor asks).
pub fn host_end(app: &Path, env: &dyn Env, link: &dyn FriendLink, id: &str, ended: &str, t: u64) -> Result<Value, String> {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = hosting_of(app, id).ok_or("That visitor isn't here.")?;
    if h.ended {
        let _ = cs::send_parts(link, &h.friend, "visit-end", id, 1, &pack(&h.visit));
        return Ok(h.visit);
    }
    let (w, _, host) = host_world(env, app)?;
    if h.kind != w.kind().word() {
        return Err("That visitor is on another world.".into());
    }
    let who = cs::read_char(&|s: &str| w.query("acore_characters", s), h.guid).map(|st| cs::content(&st))
        .unwrap_or_else(|_| h.cps.last().map(|c| c["checkpoint"]["who"].clone()).unwrap_or_default());
    let visit = make_visit(visit_doc(&h.away, &h.cps, &host, who, ended, t), &host);
    w.exec("acore_characters", &delete_sql(h.guid))?;
    h.ended = true;
    h.visit = visit.clone();
    put_hosting(app, &h)?;
    let _ = cs::send_parts(link, &h.friend, "visit-end", id, 1, &pack(&visit));
    Ok(visit)
}

/// engine.rs `stop` (through charsave `on_world_stop`, while the database still runs): every visit on that world ends.
pub fn on_world_stop(p: &eng::Paths) {
    let app = &p.app;
    let open: Vec<Hosting> = hostings(app).into_iter().filter(|h| !h.ended && h.kind == p.kind.word()).collect();
    if open.is_empty() {
        return;
    }
    let env = LocalEnv { keys: cs::LocalKeys { app: app.clone() }, running: Some(LocalDb { p: eng::Paths::for_kind(app, p.kind), direct: true }), homes: Vec::new() };
    let hub = crate::p2p::friendnet::current();
    let hl = hub.as_ref().map(|h| cs::HubLink(h));
    let link: &dyn FriendLink = match &hl {
        Some(l) => l,
        None => &NoLink,
    };
    for h in open {
        let _ = host_end(app, &env, link, &h.char, "stopped", now());
    }
}

/// charsave's timer, every minute while a world runs: visitors' checkpoints when due.
pub fn tick(app: &Path, kind: Kind, t: u64) {
    let due: Vec<Hosting> = hostings(app).into_iter().filter(|h| !h.ended && h.kind == kind.word() && t.saturating_sub(h.last_cp) >= CHECKPOINT_EVERY).collect();
    if due.is_empty() {
        return;
    }
    let Some(hub) = crate::p2p::friendnet::current() else { return };
    let env = LocalEnv::new(app);
    for h in due {
        let _ = host_checkpoint(app, &env, &cs::HubLink(&hub), &h.char, t);
    }
}

/// "Send home" on the host's list of visitors.
pub fn send_home(app: &Path, env: &dyn Env, link: &dyn FriendLink, id: &str, t: u64) -> Result<String, String> {
    let h = hosting_of(app, id).filter(|h| !h.ended).ok_or("That visitor isn't here.")?;
    host_end(app, env, link, id, "home", t)?;
    Ok(format!("{} went home.", h.name))
}

/// A newcomer moves here for good: save and moved record checked, customs, made on the friend's login for that world
/// key, the moved record signed by this world and sent back; the character's chain continues here.
pub fn host_move(app: &Path, me: &PeerIdentity, from: &str, blob: &str, env: &dyn Env, link: &dyn FriendLink, t: u64) -> Result<String, String> {
    let body = open_sealed(me, blob)?;
    let (moved, save) = (&body["moved"], &body["save"]);
    let id = moved["moved"]["char"].as_str().unwrap_or("").to_string();
    let r = (|| -> Result<(Value, String), String> {
        let (w, rule, host) = host_world(env, app)?;
        if !rule.newcomers {
            return Err(format!("{} doesn't take newcomers right now.", w.kind().title()));
        }
        cs::check_record(save)?;
        check_moved(moved, false)?;
        let (m, s) = (&moved["moved"], &save["save"]);
        if m["char"] != s["char"] || m["seq"] != s["seq"] || m["player"] != s["player"] || m["home"] != s["world"] || m["save"].as_str() != Some(cs::hash_doc(s).as_str()) {
            return Err("That move isn't about this save.".into());
        }
        if m["host"].as_str() != Some(host.public_hex().as_str()) {
            return Err("That move is for another world.".into());
        }
        let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        if !moves(app, &id).is_empty() || hosting_of(app, &id).is_some_and(|h| !h.ended) {
            return Err("That character is here already.".into());
        }
        let login = w.login_for(m["mover"].as_str().unwrap_or("")).ok_or_else(|| format!("Join {} once first (ask your friend for an invite), then move.", w.kind().title()))?;
        let (plan, guid) = import(w, save, &login, false, t)?;
        let signed = host_sign_moved(moved, &host);
        // the chain continues here: the save it left from, then the move (the next saves are this world's)
        cs::put_save(app, save, true)?;
        keep_move(app, &signed)?;
        let realm = identity::peer_id(&host.public_key);
        cs::with_index(app, |idx| {
            if !idx.chars.iter().any(|e| e.id == id) {
                idx.chars.push(cs::Entry { id: id.clone(), name: plan.name.clone(), world: w.kind().word().into(), realm: realm.clone(), guid, mine: false,
                    seq: s["seq"].as_u64().unwrap_or(0), made: t, ..Default::default() });
            }
        })?;
        Ok((signed, plan.name))
    })();
    match r {
        Ok((signed, name)) => {
            link.send(from, json!({"op": "move-ok", "char": id, "moved": signed, "name": name}))?;
            Ok("a newcomer moved in".into())
        }
        Err(why) => {
            let _ = link.send(from, json!({"op": "move-no", "char": id, "why": why}));
            Ok("refused a move".into())
        }
    }
}

struct NoLink;
impl FriendLink for NoLink {
    fn friends(&self) -> Vec<(String, String, u64)> {
        Vec::new()
    }
    fn send(&self, _to: &str, _body: Value) -> Result<(), String> {
        Err("the friends list is off".into())
    }
}

// ------------------------------------------------------------------------------------------------ messages

/// `visit-*` and `move-*` messages (kind `chars`, from friends only: charsave `on_message`).
pub fn on_message(app: &Path, me: &PeerIdentity, from: &str, body: &Value, link: &dyn FriendLink, t: u64) -> Result<&'static str, String> {
    let env = LocalEnv::new(app);
    on_message_with(app, me, from, body, link, &env, t)
}

pub fn on_message_with(app: &Path, me: &PeerIdentity, from: &str, body: &Value, link: &dyn FriendLink, env: &dyn Env, t: u64) -> Result<&'static str, String> {
    let id = body["char"].as_str().unwrap_or("").to_string();
    match body["op"].as_str().unwrap_or("") {
        // the host's side
        "visit-worlds" => {
            let s = host_settings(app);
            let mut worlds = Vec::new();
            for (word, rule) in &s.worlds {
                let Some(k) = Kind::from_word(word) else { continue };
                if !(rule.visitors || rule.newcomers) || env.home(k).is_none() && env.running().map(|r| r.kind()) != Some(k) {
                    continue;
                }
                let Ok(host) = env.keys().world(k) else { continue };
                worlds.push(OfferWorld { realm: identity::peer_id(&host.public_key), host: host.public_hex(), kind: word.clone(), title: k.title().into(), tier: rule.tier,
                    visitors: rule.visitors, newcomers: rule.newcomers, cap: cs::level_cap(k), running: env.running().map(|r| r.kind()) == Some(k) });
            }
            link.send(from, json!({"op": "visit-offer", "worlds": worlds}))?;
            Ok("said which worlds take visitors")
        }
        "visit-go" => {
            let Some(blob) = cs::take_part(app, from, body, t)? else { return Ok("part") };
            Ok(if host_arrive(app, me, from, &blob, env, link, t)? == "a visitor arrived" { "a visitor arrived" } else { "refused a visit" })
        }
        "visit-home" => {
            let h = hosting_of(app, &id).ok_or("no such visitor")?;
            if h.friend != from {
                return Err("not this visitor's launcher".into());
            }
            host_end(app, env, link, &id, "home", t)?;
            Ok("sent a visitor home")
        }
        "move-go" => {
            let Some(blob) = cs::take_part(app, from, body, t)? else { return Ok("part") };
            Ok(if host_move(app, me, from, &blob, env, link, t)? == "a newcomer moved in" { "a newcomer moved in" } else { "refused a move" })
        }
        // the player's side
        "visit-offer" => {
            let worlds: Vec<OfferWorld> = serde_json::from_value(body["worlds"].clone()).unwrap_or_default();
            let worlds: Vec<OfferWorld> = worlds.into_iter().filter(|w| hex64(&w.host) && pid(&w.host) == w.realm && Kind::from_word(&w.kind).is_some()).take(4).collect();
            let name = link.friends().into_iter().find(|f| f.0 == from).map(|f| f.1).unwrap_or_default();
            let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
            let mut all = offers(app);
            if worlds.is_empty() {
                all.remove(from);
            } else {
                all.insert(from.into(), Offer { name, at: t, worlds });
            }
            write_json(&vdir(app).join("offers.json"), &all)?;
            Ok("kept a friend's worlds")
        }
        "visit-no" | "move-no" => {
            let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
            let mut a = away_of(app, &id).filter(|a| a.friend == from && a.status == "asked").ok_or("no visit waiting")?;
            release(app, env, &mut a)?;
            a.status = "refused".into();
            a.why = body["why"].as_str().unwrap_or("").chars().take(300).collect();
            put_away(app, &a)?;
            Ok("a visit was refused")
        }
        "visit-ok" | "visit-cp" | "visit-end" => {
            let op = body["op"].as_str().unwrap_or("");
            let Some(text) = cs::take_part(app, from, body, t)? else { return Ok("part") };
            let rec = unpack(&text)?;
            let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
            let mut a = away_of(app, &id).filter(|a| a.friend == from && !a.moving).ok_or("no such visit")?;
            match op {
                "visit-ok" => {
                    if a.status != "asked" {
                        return Err("this visit isn't waiting".into());
                    }
                    if check_checkpoint(&rec, &a.away)? != 0 || rec["checkpoint"]["prev"].as_str() != Some(cs::hash_doc(&a.away["away"]).as_str()) {
                        return Err("not the visit's first checkpoint".into());
                    }
                    a.cps = vec![rec];
                    a.status = "away".into();
                }
                "visit-cp" => {
                    if a.status != "away" {
                        return Err("this visit is over".into());
                    }
                    let last = a.cps.last().ok_or("no checkpoint")?;
                    let n = check_checkpoint(&rec, &a.away)?;
                    if n != last["checkpoint"]["n"].as_u64().unwrap_or(0) + 1 || rec["checkpoint"]["prev"].as_str() != Some(cs::hash_doc(&last["checkpoint"]).as_str()) {
                        return Err("a checkpoint out of order".into());
                    }
                    if a.cps.len() < CHECKPOINTS_MAX {
                        a.cps.push(rec);
                    }
                }
                _ => {
                    if a.status != "away" {
                        return Err("this visit is closed: nothing more comes home from it".into());
                    }
                    check_visit(&rec, &a.away)?;
                    a.visit = rec;
                    a.status = "back".into();
                }
            }
            put_away(app, &a)?;
            Ok(match op {
                "visit-ok" => "a visit began",
                "visit-cp" => "kept a checkpoint",
                _ => "a visit came home",
            })
        }
        "move-ok" => {
            let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
            let mut a = away_of(app, &id).filter(|a| a.friend == from && a.moving && a.status == "asked").ok_or("no move waiting")?;
            let rec = &body["moved"];
            check_moved(rec, true)?;
            if rec["moved"] != a.moved["moved"] {
                return Err("not the move asked for".into());
            }
            keep_move(app, rec)?;
            a.moved = rec.clone();
            a.status = "moved".into();
            put_away(app, &a)?;
            let realm = a.realm.clone();
            set_entry(app, &id, |e| {
                e.away.clear();
                e.moved = realm;
                e.world = String::new();
            })?;
            Ok("moved to a friend's world")
        }
        _ => Ok("ignored"),
    }
}

// ------------------------------------------------------------------------------------------------ the page's view

#[derive(Debug, Clone, Serialize)]
pub struct AwayView {
    pub id: String,
    pub name: String,
    pub friend: String,
    pub world: String,
    pub tier: Tier,
    pub status: String,
    pub why: String,
    pub moving: bool,
    pub since: u64,
    pub checkpoints: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct OfferView {
    pub friend: String,
    pub friend_name: String,
    pub realm: String,
    pub title: String,
    pub tier: Tier,
    pub visitors: bool,
    pub newcomers: bool,
    pub cap: u64,
    pub running: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct HostingView {
    pub id: String,
    pub name: String,
    pub world: String,
    pub tier: Tier,
    pub since: u64,
    pub checkpoints: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct View {
    pub away: Vec<AwayView>,
    pub offers: Vec<OfferView>,
    pub hosting: Vec<HostingView>,
    pub rules: BTreeMap<String, WorldRule>,
}

pub fn view(app: &Path) -> View {
    let mut away: Vec<AwayView> = std::fs::read_dir(vdir(app).join("away")).into_iter().flatten().flatten()
        .filter_map(|f| serde_json::from_str::<Away>(&std::fs::read_to_string(f.path()).ok()?).ok())
        .filter(|a| matches!(a.status.as_str(), "asked" | "away" | "back" | "refused" | "moved"))
        .map(|a| AwayView { id: a.char, name: a.name, friend: if a.friend_name.is_empty() { "a friend".into() } else { a.friend_name }, world: a.world_title, tier: a.tier,
            status: a.status, why: a.why, moving: a.moving, since: a.since, checkpoints: a.cps.len() }).collect();
    away.sort_by_key(|a| a.since);
    let offers = offers(app).into_iter().flat_map(|(k, o)| o.worlds.into_iter().map(move |w| OfferView { friend: k.clone(), friend_name: o.name.clone(), realm: w.realm,
        title: w.title, tier: w.tier, visitors: w.visitors, newcomers: w.newcomers, cap: w.cap, running: w.running })).collect();
    let hosting = hostings(app).into_iter().filter(|h| !h.ended).map(|h| HostingView { id: h.char, name: h.name,
        world: Kind::from_word(&h.kind).map(|k| k.title().to_string()).unwrap_or_default(), tier: h.tier, since: h.since, checkpoints: h.cps.len() }).collect();
    let mut rules = host_settings(app).worlds;
    for k in ["single", "vanilla"] {
        rules.entry(k.into()).or_default();
    }
    View { away, offers, hosting, rules }
}

/// A refused or finished line taken off the page.
pub fn dismiss(app: &Path, id: &str) -> Result<(), String> {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut a = away_of(app, id).ok_or("nothing to dismiss")?;
    if matches!(a.status.as_str(), "asked" | "away" | "back") {
        return Err("That character is still away.".into());
    }
    a.status = "closed".into();
    put_away(app, &a)
}

// ------------------------------------------------------------------------------------------------ tests

#[cfg(test)]
mod tests;
