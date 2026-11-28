//! The Passport at rest (docs/leyline/privacy.md "A passphrase on this PC"): the root key file `peer.key` locked
//! with a passphrase the player chose, or left as it is ("no passphrase on this PC", the default).
//!
//! * **Locked file** `<app>/peer.key.locked`: JSON `{v, kdf: "argon2id", m, t, p, salt, nonce, box, public}`. The
//!   key is Argon2id(passphrase, 16 random bytes of salt; m KiB, t passes, p lanes) (RFC 9106; the `argon2` crate,
//!   MIT OR Apache-2.0), the box is ChaCha20-Poly1305 (ring) over the 32-byte seed with a random 12-byte nonce and
//!   `leyline-vault-v1\n<public key hex>` as associated data, so a box moved under another public key doesn't open.
//!   Defaults: 64 MiB, 3 passes, 1 lane (about half a second on a laptop).
//! * **Unlocked** only in memory, per app folder, for as long as Leyline runs ([`unlock`]); `identity::load_or_create`
//!   reads it from here when `peer.key` is gone and the locked file is there. Until then anything that needs the root
//!   says so in plain words ([`LOCKED`]).
//! * **Lock** ([`lock`]): refused while the 12 words still wait to be written down (they would sit in plain beside
//!   the lock). The locked file is written and opened again before anything moves; then `peer.key` is moved aside to
//!   `passport/peer.key.plain-before-lock-<unix seconds>` (owner-only), never deleted by Leyline. The player may
//!   delete that copy from the Passport page once their passphrase has opened the lock again ([`forget_plain_copy`]).
//! * **Remove the passphrase** ([`unlock_for_good`]): `peer.key` written back; the locked file kept aside as
//!   `peer.key.locked.before-<unix seconds>`.
//! * **No OS keychain**: the small cross-platform keychain crates need D-Bus/Secret Service on Linux (a system
//!   library and a running service); left out on purpose. The device key (`passport/device.key`) is not locked: it
//!   signs day to day and can be removed from the Passport by the root.
//!
//! Never logs or returns the passphrase, the seed or the derived key.

use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::identity::{self, hex, unhex, unhex32, PeerIdentity};

pub const LOCKED_FILE: &str = "peer.key.locked";
const AAD: &str = "leyline-vault-v1";
/// What anything needing the root says while the Passport is locked.
pub const LOCKED: &str = "Your Passport is locked on this PC. Open Your Passport and type your passphrase.";
/// The shortest passphrase taken.
pub const MIN_LEN: usize = 8;

/// Argon2id's cost: memory in KiB, passes, lanes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cost {
    pub m: u32,
    pub t: u32,
    pub p: u32,
}

pub const COST: Cost = Cost { m: 64 * 1024, t: 3, p: 1 };
/// Bounds on a file's own cost (a planted file can't ask for gigabytes).
const MAX_M: u32 = 1024 * 1024;
const MAX_T: u32 = 10;

static OPEN: Mutex<Option<HashMap<PathBuf, [u8; 32]>>> = Mutex::new(None);

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn random<const N: usize>() -> Result<[u8; N], String> {
    use ring::rand::SecureRandom;
    let mut b = [0u8; N];
    ring::rand::SystemRandom::new().fill(&mut b).map_err(|_| "This PC has no random source.".to_string())?;
    Ok(b)
}

pub fn locked_path(app: &Path) -> PathBuf {
    app.join(LOCKED_FILE)
}

/// Whether this PC's root is behind a passphrase.
pub fn has_locked(app: &Path) -> bool {
    locked_path(app).is_file()
}

fn remember(app: &Path, seed: [u8; 32]) {
    if let Ok(mut g) = OPEN.lock() {
        g.get_or_insert_with(HashMap::new).insert(app.to_path_buf(), seed);
    }
}

/// The root seed while unlocked (this run of Leyline only).
pub fn unlocked_seed(app: &Path) -> Option<[u8; 32]> {
    OPEN.lock().ok().and_then(|g| g.as_ref().and_then(|m| m.get(app).copied()))
}

/// Forget the open root (tests; and "Lock now").
pub fn close(app: &Path) {
    if let Ok(mut g) = OPEN.lock() {
        if let Some(m) = g.as_mut() {
            m.remove(app);
        }
    }
}

fn derive(pass: &str, salt: &[u8], c: Cost) -> Result<[u8; 32], String> {
    use argon2::{Algorithm, Argon2, Params, Version};
    let params = Params::new(c.m, c.t, c.p, Some(32)).map_err(|_| "That lock's settings aren't right.".to_string())?;
    let mut out = [0u8; 32];
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params).hash_password_into(pass.as_bytes(), salt, &mut out).map_err(|_| "That lock's settings aren't right.".to_string())?;
    Ok(out)
}

fn aad(public_hex: &str) -> Vec<u8> {
    format!("{AAD}\n{public_hex}").into_bytes()
}

/// The locked file's JSON for `seed` under `pass`.
pub fn seal(seed: &[u8; 32], pass: &str, c: Cost) -> Result<Value, String> {
    use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, CHACHA20_POLY1305};
    let public = PeerIdentity::from_seed(*seed)?.public_hex();
    let salt: [u8; 16] = random()?;
    let nonce: [u8; 12] = random()?;
    let k = derive(pass, &salt, c)?;
    let key = LessSafeKey::new(UnboundKey::new(&CHACHA20_POLY1305, &k).map_err(|_| "key")?);
    let mut buf = seed.to_vec();
    key.seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), Aad::from(aad(&public)), &mut buf).map_err(|_| "seal".to_string())?;
    Ok(json!({"v": 1, "kdf": "argon2id", "m": c.m, "t": c.t, "p": c.p, "salt": hex(&salt), "nonce": hex(&nonce), "box": hex(&buf), "public": public}))
}

/// The seed in a locked file, when `pass` is right.
pub fn open(v: &Value, pass: &str) -> Result<[u8; 32], String> {
    use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, CHACHA20_POLY1305};
    let bad = || "That file isn't a Leyline locked key.".to_string();
    if v["v"] != 1 || v["kdf"] != "argon2id" {
        return Err(bad());
    }
    let n = |k: &str| v[k].as_u64().and_then(|x| u32::try_from(x).ok()).ok_or_else(bad);
    let c = Cost { m: n("m")?, t: n("t")?, p: n("p")? };
    if c.m > MAX_M || c.t > MAX_T || c.p > 8 {
        return Err(bad());
    }
    let salt = v["salt"].as_str().and_then(unhex).filter(|s| s.len() >= 16).ok_or_else(bad)?;
    let nonce: [u8; 12] = v["nonce"].as_str().and_then(unhex).and_then(|x| x.try_into().ok()).ok_or_else(bad)?;
    let mut buf = v["box"].as_str().and_then(unhex).filter(|b| b.len() == 48).ok_or_else(bad)?;
    let public = v["public"].as_str().filter(|p| unhex32(p).is_some()).ok_or_else(bad)?.to_ascii_lowercase();
    let k = derive(pass, &salt, c)?;
    let key = LessSafeKey::new(UnboundKey::new(&CHACHA20_POLY1305, &k).map_err(|_| bad())?);
    let plain = key.open_in_place(Nonce::assume_unique_for_key(nonce), Aad::from(aad(&public)), &mut buf).map_err(|_| "That passphrase isn't right.".to_string())?;
    let seed: [u8; 32] = plain.try_into().map_err(|_| bad())?;
    if PeerIdentity::from_seed(seed)?.public_hex() != public {
        return Err(bad());
    }
    Ok(seed)
}

fn read_locked(app: &Path) -> Result<Value, String> {
    let t = std::fs::read_to_string(locked_path(app)).map_err(|_| "This PC's Passport has no passphrase.".to_string())?;
    serde_json::from_str(&t).map_err(|_| "That file isn't a Leyline locked key.".to_string())
}

fn write_secret(path: &Path, bytes: &[u8]) -> Result<(), String> {
    crate::settings::write_atomic(path, bytes).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

fn plain_copies(app: &Path) -> Vec<PathBuf> {
    let d = crate::passport::dir(app);
    let mut v: Vec<PathBuf> = std::fs::read_dir(&d)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("peer.key.plain-before-lock-")))
        .collect();
    v.sort();
    v
}

/// What the Passport page shows: a passphrase or not, open now or not, a plain copy still kept or not.
pub fn status(app: &Path) -> Value {
    let locked = has_locked(app) && !identity::key_path(app).is_file();
    json!({"passphrase": locked, "unlocked": locked && unlocked_seed(app).is_some(), "plain_copy": !plain_copies(app).is_empty()})
}

/// Put a passphrase on this PC's Passport (the cost given; [`COST`] in the app).
pub fn lock_with(app: &Path, pass: &str, c: Cost) -> Result<String, String> {
    if pass.chars().count() < MIN_LEN {
        return Err(format!("Pick a passphrase of at least {MIN_LEN} characters."));
    }
    if crate::passport::dir(app).join("phrase.pending").is_file() {
        return Err("Write down your recovery phrase first (Back up, Show my phrase), then come back.".into());
    }
    let key = identity::key_path(app);
    let seed = unhex32(std::fs::read_to_string(&key).map_err(|_| "This PC's Passport has a passphrase already.".to_string())?.trim()).ok_or("Your Passport key doesn't look right.")?;
    let v = seal(&seed, pass, c)?;
    // opened again before anything moves
    if open(&v, pass)? != seed {
        return Err("The lock didn't check out, so nothing changed.".into());
    }
    write_secret(&locked_path(app), serde_json::to_string_pretty(&v).map_err(|e| e.to_string())?.as_bytes())?;
    let d = crate::passport::dir(app);
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    let aside = d.join(format!("peer.key.plain-before-lock-{}", now()));
    if let Err(e) = std::fs::rename(&key, &aside).or_else(|_| std::fs::copy(&key, &aside).and_then(|_| std::fs::remove_file(&key))) {
        let _ = std::fs::remove_file(locked_path(app));
        return Err(format!("Your key couldn't be moved aside, so nothing changed: {e}"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&aside, std::fs::Permissions::from_mode(0o600));
    }
    remember(app, seed);
    Ok("Done: your Passport has a passphrase on this PC. Leyline asks for it once each time it starts.".into())
}

pub fn lock(app: &Path, pass: &str) -> Result<String, String> {
    lock_with(app, pass, COST)
}

/// Open the lock for this run of Leyline.
pub fn unlock(app: &Path, pass: &str) -> Result<(), String> {
    let seed = open(&read_locked(app)?, pass)?;
    remember(app, seed);
    Ok(())
}

/// Take the passphrase off: `peer.key` back, the locked file kept aside.
pub fn unlock_for_good(app: &Path, pass: &str) -> Result<String, String> {
    let seed = open(&read_locked(app)?, pass)?;
    write_secret(&identity::key_path(app), (hex(&seed) + "\n").as_bytes())?;
    set_aside(app)?;
    remember(app, seed);
    Ok("Done: no passphrase on this PC any more.".into())
}

/// The locked file moved aside (`peer.key.locked.before-<unix seconds>`), never deleted.
pub fn set_aside(app: &Path) -> Result<(), String> {
    let p = locked_path(app);
    if p.is_file() {
        std::fs::rename(&p, app.join(format!("{LOCKED_FILE}.before-{}", now()))).map_err(|e| format!("Your locked key couldn't be kept aside: {e}"))?;
    }
    close(app);
    Ok(())
}

/// The player's own choice, after the passphrase opened the lock again: delete the plain copies kept when locking.
pub fn forget_plain_copy(app: &Path, pass: &str) -> Result<String, String> {
    let seed = open(&read_locked(app)?, pass)?;
    let mut n = 0;
    for p in plain_copies(app) {
        // only a copy of this very key
        if std::fs::read_to_string(&p).ok().and_then(|t| unhex32(t.trim())) == Some(seed) && std::fs::remove_file(&p).is_ok() {
            n += 1;
        }
    }
    Ok(if n == 0 { "There was no plain copy to delete.".into() } else { "Done: the plain copy is gone. Your passphrase and your recovery phrase are what open your Passport now.".into() })
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHEAP: Cost = Cost { m: 64, t: 1, p: 1 };

    #[test]
    fn seal_and_open_round_trip_and_refuse_the_wrong_passphrase() {
        let seed = [7u8; 32];
        let v = seal(&seed, "correct horse battery", CHEAP).unwrap();
        assert_eq!(open(&v, "correct horse battery").unwrap(), seed);
        assert_eq!(open(&v, "wrong horse battery").unwrap_err(), "That passphrase isn't right.");
        // nothing secret in the file
        let t = v.to_string();
        assert!(!t.contains(&hex(&seed)) && !t.contains("correct"));
        // moved under another public key: refused
        let mut moved = v.clone();
        moved["public"] = json!(PeerIdentity::from_seed([8; 32]).unwrap().public_hex());
        assert!(open(&moved, "correct horse battery").is_err());
        // a planted file can't ask for a huge cost
        let mut greedy = v.clone();
        greedy["m"] = json!(MAX_M as u64 + 1);
        assert!(open(&greedy, "correct horse battery").is_err());
        // two seals of one seed differ (fresh salt and nonce)
        assert_ne!(seal(&seed, "correct horse battery", CHEAP).unwrap()["box"], v["box"]);
    }

    #[test]
    fn lock_unlock_migrate_and_take_off() {
        let d = tempfile::tempdir().unwrap();
        let app = d.path();
        let me = identity::load_or_create(app).unwrap();
        // the 12 words still wait: refused
        assert!(lock_with(app, "a long passphrase", CHEAP).unwrap_err().contains("recovery phrase"));
        crate::passport::phrase_saved(app).unwrap();
        assert!(lock_with(app, "short", CHEAP).unwrap_err().contains("at least"));
        let before = std::fs::read_to_string(identity::key_path(app)).unwrap();
        lock_with(app, "a long passphrase", CHEAP).unwrap();
        // migrated: no plain peer.key; the old file kept aside, never deleted
        assert!(!identity::key_path(app).exists());
        assert!(has_locked(app));
        let copies = plain_copies(app);
        assert_eq!(copies.len(), 1);
        assert_eq!(std::fs::read_to_string(&copies[0]).unwrap(), before);
        assert_eq!(status(app), json!({"passphrase": true, "unlocked": true, "plain_copy": true}));
        // still open this run
        assert_eq!(identity::load_or_create(app).unwrap().peer_id, me.peer_id);
        // a new start: locked, and never a new key made in its place
        close(app);
        assert_eq!(identity::load_or_create(app).unwrap_err(), LOCKED);
        assert!(!identity::key_path(app).exists(), "no new key while locked");
        assert_eq!(unlock(app, "not it at all").unwrap_err(), "That passphrase isn't right.");
        unlock(app, "a long passphrase").unwrap();
        assert_eq!(identity::load_or_create(app).unwrap().peer_id, me.peer_id);
        // the export still works while open
        assert!(identity::export_text(app).unwrap().contains(&hex(&me.secret_seed())));
        // the plain copy goes only with the passphrase, and only a copy of this key
        assert!(forget_plain_copy(app, "nope nope nope").is_err());
        assert_eq!(plain_copies(app).len(), 1);
        forget_plain_copy(app, "a long passphrase").unwrap();
        assert!(plain_copies(app).is_empty());
        // take it off: peer.key back, the locked file kept aside
        unlock_for_good(app, "a long passphrase").unwrap();
        assert!(identity::key_path(app).is_file() && !has_locked(app));
        assert!(std::fs::read_dir(app).unwrap().flatten().any(|e| e.file_name().to_string_lossy().starts_with("peer.key.locked.before-")));
        close(app);
        assert_eq!(identity::load_or_create(app).unwrap().peer_id, me.peer_id);
        assert_eq!(status(app)["passphrase"], false);
    }

    #[test]
    fn a_recovery_on_a_locked_pc_keeps_the_locked_key_aside() {
        let d = tempfile::tempdir().unwrap();
        let app = d.path();
        identity::load_or_create(app).unwrap();
        crate::passport::phrase_saved(app).unwrap();
        lock_with(app, "a long passphrase", CHEAP).unwrap();
        close(app);
        identity::import_seed(app, [9; 32]).unwrap();
        assert_eq!(identity::load_or_create(app).unwrap().public_key, PeerIdentity::from_seed([9; 32]).unwrap().public_key);
        assert!(!has_locked(app));
        assert!(std::fs::read_dir(app).unwrap().flatten().any(|e| e.file_name().to_string_lossy().starts_with("peer.key.locked.before-")));
    }
}
