//! Be a node › Carry players as a real relay (docs/leyline/run-a-relay.md): iroh's own relay server
//! (`iroh-relay`, feature `server`, MIT OR Apache-2.0) inside the launcher, so any launcher can use this PC as its
//! hole-punch helper and, when punching fails, pass its encrypted QUIC packets through here. No relay of ours.
//!
//! * **Plain HTTP on one TCP port** ([`relays::RELAY_PORT`], another when that one is taken), no TLS and no QUIC
//!   address discovery: those need a public name with a certificate, which a home PC doesn't have. What passes is
//!   iroh's relay protocol: each client proves its key, and every packet is end-to-end encrypted QUIC between the two
//!   launchers (and inside that, Leyline's own seal). This PC sees only encrypted bytes and the two endpoint keys.
//! * **Reachable from anywhere** only when the router opens the port (UPnP, NAT-PMP or PCP through n0's
//!   `portmapper`, TCP), and only with the player's OK (Settings › Network, "Allow my router to open a port"), or
//!   when the player opened one by hand and typed its address. Otherwise it serves this PC's own network only, and
//!   the card says so (`relays::Reach::Lan`).
//! * **Caps are Be a node's** (p2p/node.rs): connections at once (`max_peers`) here at the door ([`Gate`]); data a
//!   day (`day_mb`) by node.rs, which counts what passes here into its daily total and stops the relay at the cap.
//!   A join is one launcher connecting; "carried N joins this week" counts them.
//!
//! Nothing here logs a key or an address.

use iroh_relay::server::{Access, AccessControl, ClientRequest, ConnectionId, RelayConfig, Server, ServerConfig};
use std::net::{IpAddr, SocketAddr, SocketAddrV4};
use std::num::NonZeroU16;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::Arc;

use super::relays;

/// The door: at most `max_live` launchers at once, none while the day's data is used up.
#[derive(Debug, Default)]
pub struct Gate {
    pub live: AtomicU32,
    pub max_live: AtomicU32,
    pub closed: AtomicBool,
    /// Launchers let in since the relay started, and turned away.
    pub joins: AtomicU64,
    pub refused: AtomicU64,
}

impl Gate {
    pub fn new(max_live: u32) -> Arc<Gate> {
        let g = Gate::default();
        g.max_live.store(max_live, Ordering::Relaxed);
        Arc::new(g)
    }

    /// One launcher at the door.
    pub fn admit(&self) -> Result<(), &'static str> {
        if self.closed.load(Ordering::Relaxed) {
            self.refused.fetch_add(1, Ordering::Relaxed);
            return Err("This relay has carried all it may today.");
        }
        let max = self.max_live.load(Ordering::Relaxed);
        let r = self.live.fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| (n < max).then_some(n + 1));
        if r.is_err() {
            self.refused.fetch_add(1, Ordering::Relaxed);
            return Err("This relay is full right now.");
        }
        self.joins.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }

    pub fn left(&self) {
        let _ = self.live.fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1));
    }
}

#[derive(Debug, Clone)]
struct Door(Arc<Gate>);

impl AccessControl for Door {
    async fn on_connect(&self, _r: &ClientRequest) -> Access {
        match self.0.admit() {
            Ok(()) => Access::Allow,
            Err(why) => Access::Deny { reason: Some(why.into()) },
        }
    }

    fn on_disconnect(&self, _e: iroh::EndpointId, _c: ConnectionId) {
        self.0.left();
    }
}

/// The running relay.
pub struct RelayNode {
    server: Server,
    pub gate: Arc<Gate>,
    pub port: u16,
    mapper: Option<portmapper::Client>,
    /// The blind mailbox this relay keeps (p2p/mailbox.rs), served over Leyline connections by p2p/linknet.rs
    /// while the relay runs; a new one each start (nothing is written to disk).
    pub mailbox: Arc<std::sync::Mutex<super::mailbox::Mailbox>>,
}

impl std::fmt::Debug for RelayNode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RelayNode").field("port", &self.port).finish()
    }
}

impl RelayNode {
    /// Start on `ip` (0.0.0.0 for a real node, 127.0.0.1 in tests), port `prefer` or any free one. `router_ok`: ask
    /// the router to open the port (the player said yes). Needs the runtime (call inside it).
    pub async fn start(ip: IpAddr, prefer: u16, max_live: u32, router_ok: bool) -> Result<RelayNode, String> {
        let gate = Gate::new(max_live);
        let spawn = |port: u16| {
            let mut rc = RelayConfig::new(SocketAddr::new(ip, port));
            rc.access = Arc::new(Door(gate.clone()));
            let mut sc = ServerConfig::default();
            sc.relay = Some(rc);
            sc.quic = None;
            sc.metrics_addr = None;
            Server::spawn(sc)
        };
        let server = match spawn(prefer).await {
            Ok(s) => s,
            Err(_) => spawn(0).await.map_err(|e| format!("Couldn't open the relay's port: {e}"))?,
        };
        let port = server.http_addr().map(|a| a.port()).ok_or("The relay has no port.")?;
        let mapper = router_ok.then(|| {
            let c = portmapper::Client::new(portmapper::Config { protocol: portmapper::Protocol::Tcp, ..Default::default() });
            if let Some(p) = NonZeroU16::new(port) {
                c.update_local_port(p);
                c.procure_mapping();
            }
            c
        });
        Ok(RelayNode { server, gate, port, mapper, mailbox: Default::default() })
    }

    /// The address the router opened for the relay, if it did.
    pub fn mapped(&self) -> Option<SocketAddrV4> {
        self.mapper.as_ref().and_then(|m| *m.watch_external_address().borrow())
    }

    /// Bytes through the relay since it started (both ways).
    pub fn bytes(&self) -> u64 {
        let m = self.server.metrics();
        m.server.bytes_sent.get().saturating_add(m.server.bytes_recv.get())
    }

    pub fn set_caps(&self, max_live: u32, day_used_up: bool) {
        self.gate.max_live.store(max_live, Ordering::Relaxed);
        self.gate.closed.store(day_used_up, Ordering::Relaxed);
    }

    pub async fn stop(self) {
        if let Some(m) = &self.mapper {
            m.deactivate();
        }
        let _ = self.server.shutdown().await;
    }
}

/// Where the relay can be reached and by whom: a port the player opened by hand (typed `host:port`), else the one
/// the router opened, else this PC's own network address (friends there only).
pub fn reach(typed: &str, mapped: Option<SocketAddrV4>, lan: Option<IpAddr>, port: u16) -> Option<(String, relays::Reach)> {
    if !typed.is_empty() && super::dht::addr_ok(typed) {
        return Some((format!("http://{typed}"), relays::Reach::Public));
    }
    if let Some(m) = mapped.filter(|m| !m.ip().is_unspecified() && !m.ip().is_private()) {
        return Some((format!("http://{m}"), relays::Reach::Public));
    }
    lan.map(|ip| (format!("http://{}", SocketAddr::new(ip, port)), relays::Reach::Lan))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_door_keeps_the_caps() {
        let g = Gate::new(2);
        assert!(g.admit().is_ok() && g.admit().is_ok());
        assert_eq!(g.admit(), Err("This relay is full right now."));
        g.left();
        assert!(g.admit().is_ok());
        g.closed.store(true, Ordering::Relaxed);
        g.left();
        assert_eq!(g.admit(), Err("This relay has carried all it may today."));
        assert_eq!((g.joins.load(Ordering::Relaxed), g.refused.load(Ordering::Relaxed)), (3, 2));
        // more leaving than came never wraps
        for _ in 0..5 {
            g.left();
        }
        assert_eq!(g.live.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn the_card_says_who_can_reach_it() {
        let lan = Some("192.168.1.20".parse().unwrap());
        assert_eq!(reach("relay.example.org:3340", None, lan, 3340), Some(("http://relay.example.org:3340".into(), relays::Reach::Public)));
        assert_eq!(reach("", Some("203.0.113.4:61000".parse().unwrap()), lan, 3340), Some(("http://203.0.113.4:61000".into(), relays::Reach::Public)));
        // a router that hands back a private address hasn't opened anything to the world
        assert_eq!(reach("", Some("10.0.0.2:3340".parse().unwrap()), lan, 3340), Some(("http://192.168.1.20:3340".into(), relays::Reach::Lan)));
        assert_eq!(reach("not an address", None, lan, 3341), Some(("http://192.168.1.20:3341".into(), relays::Reach::Lan)));
        assert_eq!(reach("", None, None, 3340), None);
    }
}
