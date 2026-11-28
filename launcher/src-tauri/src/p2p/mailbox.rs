//! The blind mailbox of a community relay (docs/leyline/joining.md, network.md): when no friend you share is online
//! to keep a sealed message for an offline friend (p2p/linknet.rs `hold`), it can wait at a Be a node launcher that
//! carries for the community, the way the old relay's mailbox did (hosting/relay/wurelay/mailbox.py, same caps).
//!
//! * **Post** `{"op": "post", "env": {"v": 1, "to": <peer id>, "box": <base32 sealed bytes>, "tag"?: <32 hex>}}`:
//!   kept until fetched or for a day. A tag replaces the older box with the same tag. Only the envelope's own four
//!   fields are kept; anything else is refused. The relay can't open a box: it is sealed to the recipient's key.
//! * **Fetch** `{"op": "fetch"}`: the boxes for the peer id of the key that asks, removed as they are handed over.
//!   Over a launcher connection that key is already proven (both sides' Passport device records, p2p/linknet.rs), so
//!   [`Mailbox::fetch_owner`] needs no more; [`Mailbox::fetch_signed`] takes the old relay's signed proof
//!   (`leyline-mailbox-fetch-v1` over `{v, peer_id, relay, ts}`, 5 minutes) for any other way of mounting it.
//! * **Caps**: 16 KB a box, 64 boxes a recipient, [`TOTAL`] boxes and [`BYTES_MAX`] in all, 60 posts and 20 fetches
//!   a minute per asking key; a fetch answer carries at most [`ANSWER_MAX`] bytes and says `more` when boxes are
//!   left. Nothing is written to disk: a restart empties it.
//!
//! What the relay sees: the recipient's peer id, the posting launcher's key, sizes and times. Never what a box says,
//! and never who wrote it when a go-between carried it.
//!
//! Mounting: [`Mailbox::handle`] answers one JSON request from a proven key; [`serve`] / [`request`] carry one
//! request and its answer over any byte stream (4-byte length, then JSON). p2p/linknet.rs mounts [`node`] as the
//! `mailbox` service while Be a node carries for the community.

use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use crate::identity::{self, PeerIdentity};

pub const SVC: &str = "mailbox";
pub const CTX_FETCH: &str = "leyline-mailbox-fetch-v1";
pub const BOX_MAX: usize = 16 * 1024;
pub const PER_PEER: usize = 64;
pub const TOTAL: usize = 4_000;
pub const BYTES_MAX: usize = 16 * 1024 * 1024;
pub const TTL: u64 = 24 * 3600;
pub const SKEW: u64 = 300;
pub const POSTS_PER_MIN: u32 = 60;
pub const FETCHES_PER_MIN: u32 = 20;
/// Most bytes of boxes in one fetch answer (the rest next time: `more`).
pub const ANSWER_MAX: usize = 256 * 1024;
/// Most bytes of a request or answer frame.
pub const FRAME_MAX: usize = ANSWER_MAX + 64 * 1024;
/// How many community relays a sender posts to, and a reader asks.
pub const FAN_OUT: usize = 3;

struct Stored {
    at: u64,
    tag: Option<String>,
    env: Value,
    size: usize,
}

/// One relay's mailbox, in memory.
#[derive(Default)]
pub struct Mailbox {
    boxes: HashMap<String, Vec<Stored>>,
    count: usize,
    bytes: usize,
    hits: HashMap<String, (u64, u32)>,
}

fn b32_ok(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_lowercase() || (b'2'..=b'7').contains(&b))
}

fn tag_ok(s: &str) -> bool {
    s.len() == 32 && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// An envelope as a mailbox keeps it: exactly `{v: 1, to, box, tag?}`, sizes in bounds. (to, tag, clean copy).
pub fn check_envelope(env: &Value) -> Result<(String, Option<String>, Value), String> {
    let o = env.as_object().ok_or("not an envelope")?;
    if o.keys().any(|k| !["v", "to", "box", "tag"].contains(&k.as_str())) {
        return Err("unknown fields".into());
    }
    if env["v"] != 1 {
        return Err("not an envelope".into());
    }
    let to = env["to"].as_str().filter(|t| identity::peer_id_ok(t)).ok_or("to")?.to_string();
    let bx = env["box"].as_str().filter(|b| b32_ok(b) && b.len() <= BOX_MAX).ok_or("box")?;
    let tag = match env.get("tag") {
        None => None,
        Some(t) => Some(t.as_str().filter(|t| tag_ok(t)).ok_or("tag")?.to_string()),
    };
    let mut clean = json!({"v": 1, "to": to, "box": bx});
    if let Some(t) = &tag {
        clean["tag"] = json!(t);
    }
    Ok((to, tag, clean))
}

impl Mailbox {
    fn limit(&mut self, kind: &str, who: &str, per_min: u32, now: u64) -> bool {
        let m = now / 60;
        if self.hits.len() > 50_000 {
            self.hits.retain(|_, v| v.0 == m);
        }
        let h = self.hits.entry(format!("{kind}:{who}")).or_insert((m, 0));
        if h.0 != m {
            *h = (m, 0);
        }
        h.1 += 1;
        h.1 <= per_min
    }

    /// Boxes older than a day go.
    pub fn sweep(&mut self, now: u64) {
        let cut = now.saturating_sub(TTL);
        let (mut count, mut bytes) = (0, 0);
        self.boxes.retain(|_, q| {
            q.retain(|s| s.at >= cut);
            count += q.len();
            bytes += q.iter().map(|s| s.size).sum::<usize>();
            !q.is_empty()
        });
        (self.count, self.bytes) = (count, bytes);
    }

    /// (boxes, bytes) held now.
    pub fn held(&self) -> (usize, usize) {
        (self.count, self.bytes)
    }

    /// Keep a sealed envelope for its recipient. `sender`: the key that posts it (hex), for the rate cap only.
    pub fn post(&mut self, env: &Value, sender: &str, now: u64) -> Result<(), String> {
        if !self.limit("post", sender, POSTS_PER_MIN, now) {
            return Err("slow down".into());
        }
        let (to, tag, clean) = check_envelope(env)?;
        let size = identity::canonical(&clean).len();
        self.sweep(now);
        let q = self.boxes.entry(to).or_default();
        if let Some(t) = &tag {
            if let Some(i) = q.iter().position(|s| s.tag.as_deref() == Some(t.as_str())) {
                let old = q.remove(i);
                self.count -= 1;
                self.bytes -= old.size;
            }
        }
        if q.len() >= PER_PEER {
            return Err("this mailbox is full".into());
        }
        if self.count >= TOTAL || self.bytes + size > BYTES_MAX {
            return Err("the mailbox is full, try later".into());
        }
        q.push(Stored { at: now, tag, env: clean, size });
        self.count += 1;
        self.bytes += size;
        Ok(())
    }

    fn take(&mut self, pid: &str) -> (Vec<Value>, bool) {
        let Some(q) = self.boxes.get_mut(pid) else { return (Vec::new(), false) };
        let mut out = Vec::new();
        let mut size = 0;
        while let Some(s) = q.first() {
            if !out.is_empty() && size + s.size > ANSWER_MAX {
                break;
            }
            let s = q.remove(0);
            size += s.size;
            self.count -= 1;
            self.bytes -= s.size;
            out.push(s.env);
        }
        let more = !q.is_empty();
        if !more {
            self.boxes.remove(pid);
        }
        (out, more)
    }

    /// The boxes of the launcher whose key is proven to be `owner` (a launcher connection): (boxes, more left).
    pub fn fetch_owner(&mut self, owner: &[u8; 32], now: u64) -> Result<(Vec<Value>, bool), String> {
        let pid = identity::peer_id(owner);
        if !self.limit("fetch", &pid, FETCHES_PER_MIN, now) {
            return Err("slow down".into());
        }
        self.sweep(now);
        Ok(self.take(&pid))
    }

    /// The old relay's signed proof (for a mount with no proven key): `pub_hex` is the mailbox's key, `relay` one of
    /// `names` (this relay's), `ts` within five minutes.
    pub fn fetch_signed(&mut self, proof: &Value, names: &[String], now: u64) -> Result<(Vec<Value>, bool), String> {
        let pub_hex = proof["pub"].as_str().filter(|p| identity::unhex32(p).is_some()).ok_or("proof")?;
        let pk = identity::unhex32(pub_hex).ok_or("proof")?;
        let ts = proof["ts"].as_u64().ok_or("proof")?;
        let relay = proof["relay"].as_str().unwrap_or("");
        let pid = identity::peer_id(&pk);
        if proof.get("peer_id").is_some_and(|p| p.as_str() != Some(pid.as_str())) {
            return Err("not this mailbox's key".into());
        }
        if now.abs_diff(ts) > SKEW {
            return Err("proof expired: check this PC's clock".into());
        }
        if !names.iter().any(|n| n == relay) {
            return Err("proof for another relay".into());
        }
        let doc = json!({"v": 1, "peer_id": pid, "relay": relay, "ts": ts});
        if !identity::verify_doc(pub_hex, &doc, CTX_FETCH, proof["sig"].as_str().unwrap_or("")) {
            return Err("proof".into());
        }
        if !self.limit("fetch", &pid, FETCHES_PER_MIN, now) {
            return Err("slow down".into());
        }
        self.sweep(now);
        Ok(self.take(&pid))
    }

    /// One request from the proven key `from`: `{"op": "post", "env"}` or `{"op": "fetch"}` (or a signed fetch with
    /// `proof`, checked against `names`). The answer: `{"ok": true}`, `{"ok": true, "boxes": [...], "more"}` or
    /// `{"ok": false, "error"}`.
    pub fn handle(&mut self, from: &[u8; 32], req: &Value, names: &[String], now: u64) -> Value {
        let r = match req["op"].as_str() {
            Some("post") => self.post(&req["env"], &identity::hex(from), now).map(|_| json!({"ok": true})),
            Some("fetch") if req.get("proof").is_some() => self.fetch_signed(&req["proof"], names, now).map(|(b, m)| json!({"ok": true, "boxes": b, "more": m})),
            Some("fetch") => self.fetch_owner(from, now).map(|(b, m)| json!({"ok": true, "boxes": b, "more": m})),
            _ => Err("unknown request".into()),
        };
        r.unwrap_or_else(|e| json!({"ok": false, "error": e}))
    }
}

/// The proof the old relay's fetch takes, signed by the mailbox's own key.
pub fn fetch_proof(me: &PeerIdentity, relay: &str, now: u64) -> Value {
    let doc = json!({"v": 1, "peer_id": me.peer_id, "relay": relay, "ts": now});
    json!({"pub": me.public_hex(), "peer_id": me.peer_id, "relay": relay, "ts": now, "sig": me.sign_doc(CTX_FETCH, &doc)})
}

/// This launcher's own mailbox, while Be a node carries for the community (p2p/linknet.rs mounts it).
pub fn node() -> &'static Mutex<Mailbox> {
    static M: OnceLock<Mutex<Mailbox>> = OnceLock::new();
    M.get_or_init(|| Mutex::new(Mailbox::default()))
}

/// Which relays to post to / read from: up to [`FAN_OUT`] of `community`, never `me` or the recipient.
pub fn pick(community: &[[u8; 32]], me: &[u8; 32], to: &[u8; 32]) -> Vec<[u8; 32]> {
    community.iter().filter(|k| *k != me && *k != to).take(FAN_OUT).copied().collect()
}

// ------------------------------------------------------------------------------------------------ the wire

#[cfg(feature = "link")]
mod wire {
    use super::*;
    use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

    pub async fn read_msg<R: AsyncRead + Unpin + ?Sized>(r: &mut R) -> Result<Value, String> {
        let mut l = [0u8; 4];
        r.read_exact(&mut l).await.map_err(|_| "the other side closed".to_string())?;
        let n = u32::from_be_bytes(l) as usize;
        if n > FRAME_MAX {
            return Err("too big".into());
        }
        let mut b = vec![0u8; n];
        r.read_exact(&mut b).await.map_err(|_| "the other side closed".to_string())?;
        serde_json::from_slice(&b).map_err(|_| "not understood".to_string())
    }

    pub async fn write_msg<W: AsyncWrite + Unpin + ?Sized>(w: &mut W, v: &Value) -> Result<(), String> {
        let b = v.to_string().into_bytes();
        if b.len() > FRAME_MAX {
            return Err("too big".into());
        }
        w.write_all(&(b.len() as u32).to_be_bytes()).await.map_err(|e| e.to_string())?;
        w.write_all(&b).await.map_err(|e| e.to_string())?;
        w.flush().await.map_err(|e| e.to_string())
    }

    /// The relay's side: one request from the proven key `from`, one answer.
    pub async fn serve<S: AsyncRead + AsyncWrite + Unpin + ?Sized>(mb: &Mutex<Mailbox>, from: [u8; 32], names: &[String], s: &mut S, now: u64) -> Result<(), String> {
        let req = read_msg(s).await?;
        let ans = mb.lock().map_err(|_| "busy")?.handle(&from, &req, names, now);
        write_msg(s, &ans).await
    }

    /// The asking side: one request, its answer (an `ok: false` answer becomes the error).
    pub async fn request<S: AsyncRead + AsyncWrite + Unpin + ?Sized>(s: &mut S, req: &Value) -> Result<Value, String> {
        write_msg(s, req).await?;
        let a = read_msg(s).await?;
        if a["ok"] == true {
            Ok(a)
        } else {
            Err(a["error"].as_str().unwrap_or("refused").chars().take(120).collect())
        }
    }
}

#[cfg(feature = "link")]
pub use wire::{request, serve};

// ------------------------------------------------------------------------------------------------ tests

#[cfg(test)]
mod tests {
    use super::*;

    fn key(n: u8) -> PeerIdentity {
        PeerIdentity::from_seed([n; 32]).unwrap()
    }

    fn env_for(to: &PeerIdentity, text: &str, tag: Option<&str>) -> Value {
        let sealed = identity::seal(&to.public_key, text.as_bytes()).unwrap();
        let mut e = json!({"v": 1, "to": to.peer_id, "box": identity::b32(&sealed)});
        if let Some(t) = tag {
            e["tag"] = json!(t);
        }
        e
    }

    #[test]
    fn sealed_boxes_wait_for_their_owner_alone() {
        let (bob, carol, sender) = (key(2), key(3), key(1));
        let mut m = Mailbox::default();
        let e = env_for(&bob, "hello bob", None);
        m.post(&e, &sender.public_hex(), 1_000).unwrap();
        assert_eq!(m.held().0, 1);
        // someone else asking gets nothing; the owner gets it once, and it can only be opened by them
        assert_eq!(m.fetch_owner(&carol.public_key, 1_001).unwrap(), (vec![], false));
        let (got, more) = m.fetch_owner(&bob.public_key, 1_002).unwrap();
        assert!(!more);
        assert_eq!(got, vec![e.clone()]);
        let plain = bob.open(&identity::unb32(got[0]["box"].as_str().unwrap()).unwrap()).unwrap();
        assert_eq!(plain, b"hello bob");
        assert!(carol.open(&identity::unb32(got[0]["box"].as_str().unwrap()).unwrap()).is_err(), "nobody else can open it");
        assert_eq!(m.fetch_owner(&bob.public_key, 1_003).unwrap().0.len(), 0, "handed over once");
        assert_eq!(m.held(), (0, 0));
    }

    #[test]
    fn only_sealed_envelopes_and_only_within_the_caps() {
        let (bob, s) = (key(2), key(1).public_hex());
        let mut m = Mailbox::default();
        // not an envelope: refused
        for bad in [json!({"v": 1, "to": bob.peer_id, "box": "Not Base32!"}), json!({"v": 2, "to": bob.peer_id, "box": "abc"}),
            json!({"v": 1, "to": "nope", "box": "abc"}), json!({"v": 1, "to": bob.peer_id, "box": "abc", "from": "x"}),
            json!({"v": 1, "to": bob.peer_id, "box": "a".repeat(BOX_MAX + 1)}), json!({"v": 1, "to": bob.peer_id, "box": "abc", "tag": "zz"})] {
            assert!(m.post(&bad, &s, 1).is_err(), "{bad}");
        }
        // a tag keeps only the newest (presence)
        let t = "ab".repeat(16);
        m.post(&env_for(&bob, "one", Some(&t)), &s, 10).unwrap();
        m.post(&env_for(&bob, "two", Some(&t)), &s, 11).unwrap();
        assert_eq!(m.held().0, 1);
        // 64 a recipient (posts from many keys, so the rate cap isn't what stops it)
        for i in 0..PER_PEER as u64 {
            let _ = m.post(&env_for(&bob, "x", None), &format!("k{i}"), 100 + i);
        }
        assert_eq!(m.boxes[&bob.peer_id].len(), PER_PEER);
        assert!(m.post(&env_for(&bob, "x", None), "k-more", 200).unwrap_err().contains("full"));
        // 60 posts a minute per key
        let carol = key(3);
        let mut n = 0;
        for _ in 0..70 {
            if m.post(&env_for(&carol, "x", None), "fast", 6_000).is_ok() {
                n += 1;
            }
        }
        assert_eq!(n, 60);
        assert!(m.post(&env_for(&carol, "x", None), "fast", 6_060).is_ok(), "the next minute");
        // a day later, gone
        m.sweep(6_000 + TTL + 1);
        assert_eq!(m.held().0, 1, "only the box posted at 6060 is younger than a day");
        // a fetch answer is bounded and says more
        let mut m = Mailbox::default();
        let big = "a".repeat(15_000);
        for i in 0..40 {
            m.post(&json!({"v": 1, "to": bob.peer_id, "box": big}), &format!("s{i}"), 1).unwrap();
        }
        let (a, more) = m.fetch_owner(&bob.public_key, 2).unwrap();
        assert!(more && a.len() < 40 && a.len() * 15_000 <= ANSWER_MAX + 15_100);
        let (mut total, mut asks, mut more) = (a.len(), 1, more);
        while more {
            let (b, m2) = m.fetch_owner(&bob.public_key, 3).unwrap();
            total += b.len();
            asks += 1;
            more = m2;
        }
        assert_eq!((total, asks), (40, 3));
    }

    #[test]
    fn the_old_relays_signed_fetch_still_works() {
        let bob = key(2);
        let mut m = Mailbox::default();
        let e = env_for(&bob, "hi", None);
        m.post(&e, "s", 1_000).unwrap();
        let names = vec!["relay-a".to_string()];
        assert!(m.fetch_signed(&fetch_proof(&bob, "relay-b", 1_000), &names, 1_000).unwrap_err().contains("another relay"));
        assert!(m.fetch_signed(&fetch_proof(&bob, "relay-a", 1_000), &names, 1_000 + SKEW + 1).unwrap_err().contains("expired"));
        let mut forged = fetch_proof(&key(3), "relay-a", 1_000);
        forged["pub"] = json!(bob.public_hex());
        assert!(m.fetch_signed(&forged, &names, 1_000).is_err(), "another key's signature");
        assert_eq!(m.fetch_signed(&fetch_proof(&bob, "relay-a", 1_000), &names, 1_010).unwrap().0, vec![e]);
        // through handle, as the mount answers
        let a = m.handle(&key(1).public_key, &json!({"op": "post", "env": env_for(&bob, "x", None)}), &names, 1_020);
        assert_eq!(a["ok"], true);
        let a = m.handle(&bob.public_key, &json!({"op": "fetch"}), &names, 1_021);
        assert_eq!(a["boxes"].as_array().unwrap().len(), 1);
        assert_eq!(m.handle(&bob.public_key, &json!({"op": "rm"}), &names, 1_022)["ok"], false);
        assert_eq!(pick(&[key(5).public_key, bob.public_key, key(1).public_key, key(6).public_key, key(7).public_key], &key(1).public_key, &bob.public_key).len(), 3);
    }

    #[cfg(feature = "link")]
    #[tokio::test]
    async fn one_request_and_its_answer_over_a_stream() {
        let bob = key(2);
        let mb = Mutex::new(Mailbox::default());
        let (mut a, mut b) = tokio::io::duplex(1 << 20);
        let e = env_for(&bob, "hi", None);
        let srv = async { serve(&mb, key(1).public_key, &[], &mut b, 5).await.unwrap() };
        let cli = async { request(&mut a, &json!({"op": "post", "env": e})).await.unwrap() };
        let (_, ans) = tokio::join!(srv, cli);
        assert_eq!(ans["ok"], true);
        let (mut a, mut b) = tokio::io::duplex(1 << 20);
        let srv = async { serve(&mb, key(3).public_key, &[], &mut b, 6).await.unwrap() };
        let cli = async { request(&mut a, &json!({"op": "post", "env": {"v": 1}})).await };
        let (_, ans) = tokio::join!(srv, cli);
        assert!(ans.is_err());
    }
}
