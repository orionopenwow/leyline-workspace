//! Feature flags for the P2P and torrent features. Everything ships OFF except [`DEFAULT_ON`]: the realm list from
//! signed records (`mesh_realms`) and the DHT lookup (`dht`), which need no server of ours (docs/leyline/network.md).
//!
//! Two layers:
//! * the site's file, `https://leylinelauncher.com/wrath/leyline/flags.json` (written by the admin console
//!   through `stream/leyline_net.py: write_flags`), checked by its sha256 and cached for offline use;
//! * this PC's own overrides (Settings > Advanced), in `<app data>/leyline-flags-local.json`.
//!
//! Not here: reaching friends by key (`link.rs`, Settings › Network, `<app data>/link.json`). There is no server to
//! set a site flag, so that is on by default for friends and only this PC's own switches turn it off; Be a node's
//! relay for other players is this PC's own opt-in too (decision of 27 Nov 2026, docs/UNSTOPPABLE.md section 3).
//!
//! A local override wins over the site, both ways: a player can turn a feature off that the site turned on,
//! or try one early. A missing, broken or tampered site file counts as "all off". The format is in
//! `docs/P2P-AND-TORRENT.md`.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const URL: &str = crate::site!("/wrath/leyline/flags.json");
pub const FORMAT: u64 = 1;
pub const LOCAL_FILE: &str = "leyline-flags-local.json";

/// Every flag, in display order, with its plain-words label. Unknown flags in the file are ignored.
pub const KNOWN: &[(&str, &str)] = &[
    ("p2p_hosting", "Direct connections to hosted realms (falls back to the relay)"),
    ("torrent_downloads", "Download packages over BitTorrent, with the website as fallback"),
    ("torrent_seeding", "Share downloaded packages back (uses your upload)"),
    ("webrtc_presence", "See friends online over a direct browser link"),
    ("mesh_realms", "Read the realm list from the Leyline network (signed records), with our site as fallback"),
    ("mesh_relays", "Play through community relays when they are closer (our relay stays the fallback)"),
    ("relay_volunteer", "Help the network: relay for others (only when you turn it on for this PC)"),
    ("herokey_sso", "Sign in to community realms with your Hero Key (no account per realm)"),
    ("magnet_links", "Open shared magnet links, only for Leyline's own checked packages"),
    ("share_own_files", "Help share Leyline's own files: our signed installers, Host packs, addons and server source code (uses your upload, 256 KB/s unless you set a cap; on with Be a node, asked once otherwise)"),
    ("be_a_node", "Offer Be a node on the Host page: this PC shares Leyline's own files while idle (only when you turn it on for this PC)"),
    ("dht", "Find realms and friends on the public DHT (signed address records; nothing about you is published unless you choose to)"),
];

/// Flags that are on unless the site's file (or this PC) says off: they work with no server of ours.
pub const DEFAULT_ON: &[&str] = &["mesh_realms", "dht"];
/// Flags only this PC sets: the site's file can't switch them either way (the DHT needs no site at all; sharing
/// Leyline's own files has no server to switch it any more, `share_choice`).
pub const LOCAL_ONLY: &[&str] = &["dht", "share_own_files"];

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Limits {
    /// Upload cap while seeding, KB/s. 0 = never upload.
    pub seed_upload_kbps: u32,
    /// Stop seeding a package after this much upload, percent of its size. 0 = never seed.
    pub seed_ratio_pct: u32,
    /// Most peers at once.
    pub max_peers: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Flags {
    pub p2p_hosting: bool,
    pub torrent_downloads: bool,
    pub torrent_seeding: bool,
    pub webrtc_presence: bool,
    /// The Leyline mesh (`mesh.rs`, docs/LEYLINE-MESH.md): the realm list from signed records.
    pub mesh_realms: bool,
    /// Community relays may carry this PC's game traffic when they are closer than ours.
    pub mesh_relays: bool,
    /// "Help the network: relay for others" is offered. It never starts on the site's word alone: see
    /// `volunteer_allowed`.
    pub relay_volunteer: bool,
    /// Hero Key sign-in on Beacons (`crate::herokey`, docs/HERO-KEY-SSO.md): "Sign in with your Hero Key" on join.
    pub herokey_sso: bool,
    /// Shared `magnet:` links (`p2p::magnet`): opened only when the info-hash is one of Leyline's own checked
    /// packages in the catalog. Off: every magnet link is ignored.
    pub magnet_links: bool,
    /// "Help share Leyline's own files" (`p2p::share`): seed the files the signed release log names, never
    /// anything else. This PC's own choice only (`LOCAL_ONLY`; `share_choice`).
    pub share_own_files: bool,
    /// "Be a node" (`p2p::node`, docs/BE-A-NODE.md): the Host page's one switch is offered. The owner's switch for
    /// everyone, and the kill switch: off here stops every node at its next look (30 minutes at most). Like
    /// `relay_volunteer` it never starts a node on the site's word alone: each PC turns it on itself.
    pub be_a_node: bool,
    /// The DHT (`p2p::dht`): resolve signed address records of peers and realms. On by default, this PC's own switch.
    pub dht: bool,
    pub limits: Limits,
    /// STUN servers for the NAT check (`host:port`), only used when `p2p_hosting` is on.
    pub stun: Vec<String>,
}

impl Default for Flags {
    /// Everything off but [`DEFAULT_ON`].
    fn default() -> Self {
        let mut f = Flags {
            p2p_hosting: false, torrent_downloads: false, torrent_seeding: false, webrtc_presence: false, mesh_realms: false,
            mesh_relays: false, relay_volunteer: false, herokey_sso: false, magnet_links: false, share_own_files: false,
            be_a_node: false, dht: false, limits: Limits::default(), stun: vec![],
        };
        for k in DEFAULT_ON {
            f.set(k, true);
        }
        f
    }
}

impl Flags {
    pub fn get(&self, name: &str) -> Option<bool> {
        Some(match name {
            "p2p_hosting" => self.p2p_hosting,
            "torrent_downloads" => self.torrent_downloads,
            "torrent_seeding" => self.torrent_seeding,
            "webrtc_presence" => self.webrtc_presence,
            "mesh_realms" => self.mesh_realms,
            "mesh_relays" => self.mesh_relays,
            "relay_volunteer" => self.relay_volunteer,
            "herokey_sso" => self.herokey_sso,
            "magnet_links" => self.magnet_links,
            "share_own_files" => self.share_own_files,
            "be_a_node" => self.be_a_node,
            "dht" => self.dht,
            _ => return None,
        })
    }
    fn set(&mut self, name: &str, on: bool) {
        match name {
            "p2p_hosting" => self.p2p_hosting = on,
            "torrent_downloads" => self.torrent_downloads = on,
            "torrent_seeding" => self.torrent_seeding = on,
            "webrtc_presence" => self.webrtc_presence = on,
            "mesh_realms" => self.mesh_realms = on,
            "mesh_relays" => self.mesh_relays = on,
            "relay_volunteer" => self.relay_volunteer = on,
            "herokey_sso" => self.herokey_sso = on,
            "magnet_links" => self.magnet_links = on,
            "share_own_files" => self.share_own_files = on,
            "be_a_node" => self.be_a_node = on,
            "dht" => self.dht = on,
            _ => {}
        }
    }
    /// Seeding needs downloads on, seeding on, and a non-zero upload cap and ratio.
    pub fn seeding_allowed(&self) -> bool {
        self.torrent_downloads && self.torrent_seeding && self.limits.seed_upload_kbps > 0 && self.limits.seed_ratio_pct > 0
    }
}

/// JSON with sorted keys and no spaces: what the sha256 is taken over. Matches Python's
/// `json.dumps(x, sort_keys=True, separators=(",", ":"), ensure_ascii=False)` for the values this file holds.
pub fn canonical(v: &Value) -> String {
    match v {
        Value::Object(m) => {
            let sorted: BTreeMap<&String, &Value> = m.iter().collect();
            let parts: Vec<String> = sorted.iter().map(|(k, x)| format!("{}:{}", Value::String((*k).clone()), canonical(x))).collect();
            format!("{{{}}}", parts.join(","))
        }
        Value::Array(a) => format!("[{}]", a.iter().map(canonical).collect::<Vec<_>>().join(",")),
        other => other.to_string(),
    }
}

/// The hash a flags document must carry: sha256 of the canonical JSON of everything but `sha256`.
pub fn doc_hash(doc: &Value) -> String {
    use sha2::{Digest, Sha256};
    let mut body = doc.clone();
    if let Some(m) = body.as_object_mut() {
        m.remove("sha256");
    }
    crate::net::hex(&Sha256::digest(canonical(&body).as_bytes()))
}

/// Check a site document: format 1 and a matching sha256.
pub fn check(doc: &Value) -> Result<(), String> {
    if doc.get("format").and_then(Value::as_u64) != Some(FORMAT) {
        return Err("unknown flags format".into());
    }
    let want = doc.get("sha256").and_then(Value::as_str).ok_or("the flags file has no sha256")?;
    if want != doc_hash(doc) {
        return Err("the flags file's sha256 does not match".into());
    }
    Ok(())
}

fn stun_ok(s: &str) -> bool {
    match s.rsplit_once(':') {
        Some((h, p)) => {
            p.parse::<u16>().is_ok_and(|p| p > 0)
                && !h.is_empty()
                && h.len() <= 253
                && h.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
        }
        None => false,
    }
}

/// The flags a (checked) site document sets. Anything malformed is off; a [`DEFAULT_ON`] flag the file doesn't name
/// stays on, and a [`LOCAL_ONLY`] one is never read from it.
pub fn from_doc(doc: &Value) -> Flags {
    let mut f = Flags::default();
    if let Some(m) = doc.get("flags").and_then(Value::as_object) {
        for (k, _) in KNOWN.iter().filter(|(k, _)| !LOCAL_ONLY.contains(k)) {
            f.set(k, m.get(*k).and_then(Value::as_bool).unwrap_or(m.get(*k).is_none() && DEFAULT_ON.contains(k)));
        }
    }
    if let Some(l) = doc.get("limits") {
        let n = |k: &str, max: u64| l.get(k).and_then(Value::as_u64).map(|v| v.min(max) as u32).unwrap_or(0);
        f.limits = Limits { seed_upload_kbps: n("seed_upload_kbps", 100_000), seed_ratio_pct: n("seed_ratio_pct", 1000), max_peers: n("max_peers", 200) };
    }
    f.stun = doc
        .get("stun")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).filter(|s| stun_ok(s)).take(4).map(String::from).collect())
        .unwrap_or_default();
    f
}

/// This PC's overrides: flag name -> on/off, plus optional limits.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Local {
    pub overrides: BTreeMap<String, bool>,
    pub limits: Option<Limits>,
}

pub fn local_path(app_dir: &Path) -> PathBuf {
    app_dir.join(LOCAL_FILE)
}

pub fn load_local(app_dir: &Path) -> Local {
    std::fs::read(local_path(app_dir)).ok().and_then(|b| serde_json::from_slice::<Local>(&b).ok()).map(|mut l| {
        l.overrides.retain(|k, _| KNOWN.iter().any(|(n, _)| n == k));
        l
    }).unwrap_or_default()
}

/// Set (Some) or clear (None: follow the site) one override.
pub fn set_local(app_dir: &Path, name: &str, value: Option<bool>) -> Result<Local, String> {
    if !KNOWN.iter().any(|(n, _)| *n == name) {
        return Err("Unknown setting.".into());
    }
    let mut l = load_local(app_dir);
    match value {
        Some(v) => l.overrides.insert(name.to_string(), v),
        None => l.overrides.remove(name),
    };
    save_local(app_dir, &l)?;
    Ok(l)
}

pub fn set_local_limits(app_dir: &Path, limits: Option<Limits>) -> Result<Local, String> {
    let mut l = load_local(app_dir);
    l.limits = limits.map(|x| Limits { seed_upload_kbps: x.seed_upload_kbps.min(100_000), seed_ratio_pct: x.seed_ratio_pct.min(1000), max_peers: x.max_peers.min(200) });
    save_local(app_dir, &l)?;
    Ok(l)
}

fn save_local(app_dir: &Path, l: &Local) -> Result<(), String> {
    let b = serde_json::to_vec_pretty(l).map_err(|e| e.to_string())?;
    crate::settings::write_atomic(&local_path(app_dir), &b).map_err(|e| format!("Could not save: {e}"))
}

/// Relaying for others needs both: the site offers it (`relay_volunteer` on the site, so the owner can stop the
/// whole community relay network) and this PC's own "On" (a local override). The site alone never makes a PC relay.
pub fn volunteer_allowed(site: &Flags, local: &Local) -> bool {
    site.relay_volunteer && local.overrides.get("relay_volunteer") == Some(&true)
}

/// The upload cap for "Help share Leyline's own files" when this PC set no limits of its own, KB/s.
pub const SHARE_DEFAULT_KBPS: u32 = 256;

/// Where "Help share Leyline's own files" stands on this PC.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ShareChoice {
    On,
    Off,
    /// Not answered yet: offered once (the Host page's prompt), off until the answer.
    Ask,
}

/// "Help share Leyline's own files" with no server (owner, 26 Nov 2026: there is no site to be the switch any more,
/// so the site's file never sets it, `LOCAL_ONLY`):
/// * this PC said Off, or set an upload cap of 0: off;
/// * this PC said On: on;
/// * not answered: on when this PC turned on Be a node (it already chose to share; `node_on` is its own setting,
///   not the site's offer), else asked once.
///
/// What may be shared is unchanged: only the files the signed release log names, never game data (`p2p::share`).
pub fn share_choice(local: &Local, node_on: bool) -> ShareChoice {
    if local.limits.as_ref().is_some_and(|l| l.seed_upload_kbps == 0) {
        return ShareChoice::Off;
    }
    match local.overrides.get("share_own_files") {
        Some(true) => ShareChoice::On,
        Some(false) => ShareChoice::Off,
        None if node_on => ShareChoice::On,
        None => ShareChoice::Ask,
    }
}

/// True when this PC shares Leyline's own files now (`share_choice` is On).
pub fn share_allowed(local: &Local, node_on: bool) -> bool {
    share_choice(local, node_on) == ShareChoice::On
}

/// The upload cap while sharing: this PC's own (Settings > Advanced), else `SHARE_DEFAULT_KBPS`. Never above
/// what `set_local_limits` allows.
pub fn share_upload_kbps(local: &Local) -> u32 {
    local.limits.as_ref().map(|l| l.seed_upload_kbps).unwrap_or(SHARE_DEFAULT_KBPS).min(100_000)
}

/// Site flags with this PC's overrides on top.
pub fn effective(site: &Flags, local: &Local) -> Flags {
    let mut f = site.clone();
    for (k, v) in &local.overrides {
        f.set(k, *v);
    }
    if let Some(l) = &local.limits {
        f.limits = l.clone();
    }
    f
}

/// What the Settings page shows.
#[derive(Debug, Clone, Serialize)]
pub struct View {
    pub site: Flags,
    pub local: Local,
    pub effective: Flags,
    pub known: Vec<(String, String)>,
    pub from_cache: bool,
    pub error: Option<String>,
}

pub fn cache_path(app_dir: &Path) -> PathBuf {
    app_dir.join("cache").join("leyline-flags.json")
}

/// The site's flags (or the cached copy, or all off) with this PC's overrides.
pub fn load(app_dir: &Path, url: &str) -> View {
    let (site, from_cache, error) = match crate::net::fetch_json(url, &cache_path(app_dir), crate::net::TIMEOUT, check) {
        Ok(f) => (from_doc(&f.value), f.from_cache, f.error),
        Err(e) => (Flags::default(), false, Some(e)),
    };
    let local = load_local(app_dir);
    View { effective: effective(&site, &local), site, local, known: KNOWN.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect(), from_cache, error }
}

/// The site's own flags from the cached copy (no overrides, no network): all off without a good copy.
pub fn cached_site(app_dir: &Path) -> Flags {
    crate::net::read_cache(&cache_path(app_dir)).filter(|(v, _)| check(v).is_ok()).map(|(v, _)| from_doc(&v)).unwrap_or_default()
}

/// The flags in force now, without the network (the cached site copy, if any, plus overrides).
pub fn current(app_dir: &Path) -> Flags {
    effective(&cached_site(app_dir), &load_local(app_dir))
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::net::testserver::*;

    /// A site document as `stream/leyline_net.py` writes it (its test checks the same bytes).
    pub fn doc(flags: &[(&str, bool)]) -> Value {
        let mut fl = serde_json::Map::new();
        // every flag the site's file has always carried (it still writes share_own_files; this PC ignores it)
        for (k, _) in KNOWN.iter().filter(|(k, _)| *k != "dht") {
            fl.insert(k.to_string(), Value::Bool(false));
        }
        for (k, v) in flags {
            fl.insert(k.to_string(), Value::Bool(*v));
        }
        let mut d = serde_json::json!({"format": 1, "updated_at": "2026-10-29T00:00:00Z", "flags": fl,
            "limits": {"seed_upload_kbps": 0, "seed_ratio_pct": 0, "max_peers": 0}, "stun": ["stun.cloudflare.com:3478"]});
        let h = doc_hash(&d);
        d["sha256"] = Value::String(h);
        d
    }

    #[test]
    fn defaults_are_all_off() {
        let f = Flags::default();
        assert!(KNOWN.iter().all(|(k, _)| f.get(k) == Some(DEFAULT_ON.contains(k))), "off but the serverless two");
        assert!(f.mesh_realms && f.dht && !f.mesh_relays && !f.relay_volunteer && !f.share_own_files);
        assert!(!f.seeding_allowed());
        let d = tempfile::tempdir().unwrap();
        let v = load(d.path(), &dead_url());
        assert_eq!(v.effective, Flags::default(), "no site file: the defaults (the mesh and the DHT still work)");
        assert!(v.error.is_some());
    }

    #[test]
    fn canonical_matches_python() {
        // python3 -c 'import json;print(json.dumps({"b":[1,True,None],"a":{"z":"é\n","y":0}},sort_keys=True,separators=(",",":"),ensure_ascii=False))'
        let v: Value = serde_json::from_str(r#"{"b":[1,true,null],"a":{"z":"é\n","y":0}}"#).unwrap();
        assert_eq!(canonical(&v), "{\"a\":{\"y\":0,\"z\":\"é\\n\"},\"b\":[1,true,null]}");
    }

    #[test]
    fn site_file_is_hash_checked() {
        let good = doc(&[("torrent_downloads", true)]);
        // The same document from stream/leyline_net.py make_doc() (stream/tests/test_leyline_net.py checks it too).
        assert_eq!(good["sha256"], "aa43aa91be11289e70b85affa30075bf9e4b9a66f15c43b25b3601b5da857d00");
        assert!(check(&good).is_ok());
        let f = from_doc(&good);
        assert!(f.torrent_downloads && !f.p2p_hosting);
        assert_eq!(f.stun, vec!["stun.cloudflare.com:3478"]);
        let mut tampered = good.clone();
        tampered["flags"]["p2p_hosting"] = Value::Bool(true);
        assert!(check(&tampered).unwrap_err().contains("sha256"));
        let d = tempfile::tempdir().unwrap();
        let base = serve_routes(vec![("/f.json", "200 OK", tampered.to_string().into_bytes())]);
        let v = load(d.path(), &format!("{base}/f.json"));
        assert!(!v.effective.p2p_hosting, "a tampered file counts as all off");
        let base = serve_routes(vec![("/f.json", "200 OK", good.to_string().into_bytes())]);
        let v = load(d.path(), &format!("{base}/f.json"));
        assert!(v.effective.torrent_downloads && !v.from_cache);
        assert!(current(d.path()).torrent_downloads, "cached for offline use");
    }

    #[test]
    fn mesh_flags_default_off_and_volunteering_needs_this_pc() {
        let site = from_doc(&doc(&[("mesh_realms", true), ("relay_volunteer", true)]));
        assert!(site.mesh_realms && !site.mesh_relays);
        let d = tempfile::tempdir().unwrap();
        assert!(!volunteer_allowed(&site, &load_local(d.path())), "the site alone never makes a PC relay");
        set_local(d.path(), "relay_volunteer", Some(true)).unwrap();
        assert!(volunteer_allowed(&site, &load_local(d.path())));
        assert!(!volunteer_allowed(&Flags::default(), &load_local(d.path())), "the site took the offer away");
        set_local(d.path(), "relay_volunteer", Some(false)).unwrap();
        assert!(!volunteer_allowed(&site, &load_local(d.path())));
        assert!(Flags::default().mesh_realms && !Flags::default().relay_volunteer, "the mesh list is on by default now");
        assert!(!from_doc(&doc(&[])).mesh_realms, "the site's file can still switch it off");
        assert!(!Flags::default().herokey_sso && !from_doc(&doc(&[])).herokey_sso, "Hero Key sign-in ships off");
    }

    #[test]
    fn magnet_links_ship_off_and_follow_the_layers() {
        assert!(!Flags::default().magnet_links && !from_doc(&doc(&[])).magnet_links, "magnet links ship off");
        let site = from_doc(&doc(&[("magnet_links", true)]));
        assert!(site.magnet_links && site.get("magnet_links") == Some(true));
        let d = tempfile::tempdir().unwrap();
        set_local(d.path(), "magnet_links", Some(false)).unwrap();
        assert!(!effective(&site, &load_local(d.path())).magnet_links, "this PC can switch it off");
        set_local(d.path(), "magnet_links", Some(true)).unwrap();
        assert!(effective(&Flags::default(), &load_local(d.path())).magnet_links, "or try it early");
    }

    #[test]
    fn the_dht_is_this_pcs_switch_only() {
        let mut site = doc(&[]);
        site["flags"]["dht"] = Value::Bool(false);
        assert!(from_doc(&site).dht, "the site can't switch the DHT off");
        let mut no_mention = doc(&[]);
        no_mention["flags"].as_object_mut().unwrap().remove("mesh_realms");
        assert!(from_doc(&no_mention).mesh_realms, "a file from before the switch: on");
        let d = tempfile::tempdir().unwrap();
        set_local(d.path(), "dht", Some(false)).unwrap();
        assert!(!effective(&from_doc(&site), &load_local(d.path())).dht, "this PC can");
    }

    #[test]
    fn local_overrides_win_both_ways() {
        let d = tempfile::tempdir().unwrap();
        let site = from_doc(&doc(&[("torrent_downloads", true)]));
        set_local(d.path(), "torrent_downloads", Some(false)).unwrap();
        set_local(d.path(), "p2p_hosting", Some(true)).unwrap();
        assert!(set_local(d.path(), "nope", Some(true)).is_err());
        let e = effective(&site, &load_local(d.path()));
        assert!(!e.torrent_downloads && e.p2p_hosting);
        set_local(d.path(), "torrent_downloads", None).unwrap();
        assert!(effective(&site, &load_local(d.path())).torrent_downloads);
        set_local_limits(d.path(), Some(Limits { seed_upload_kbps: 999_999, seed_ratio_pct: 150, max_peers: 10 })).unwrap();
        assert_eq!(load_local(d.path()).limits.unwrap().seed_upload_kbps, 100_000);
    }
}
