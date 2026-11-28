//! Leyline's core: game clients, launching, settings, the mod catalog and mod manager, the realm list,
//! hosting through the host kit, and the launcher's own update check.
//!
//! Everything here is plain Rust with no webview, so `cargo test --no-default-features` runs it anywhere.
//! The desktop app (`app` feature) wraps these modules in Tauri commands; see `app.rs`.
//!
//! Leyline never offers game files: a client is the player's own folder, zip or link to their own backup
//! (`clientimport`), and never comes peer-to-peer (except with Settings › Testing's switch, off by default:
//! `clienttorrent`). It sends no telemetry: the one count
//! it sends is an anonymous "this mod was installed" (a mod id, a build and a fresh random id per install, never
//! an account or machine id; Settings turns it off: `rankings`). Its network
//! calls: the Workshop catalog and mod zips (`catalog`, `mods`), the Leyline addons listing and zip on the public release (`addons`), the hub's rankings (`rankings`), the relay's realm list, realm lookup and
//! invite knock (`realms`, `host`), the official realm's status file (`status`), the website's forum, read only
//! (`forum`), and GitHub's release list (`update`). Each has an 8 second timeout; the listings fall back to a cached copy.

#[macro_use]
pub mod addresses; // the public names: site, game, relay, new first with the old ones as fallback (docs/DOMAIN-MOVE.md)
pub mod agents; // the Agents page and `Leyline mcp`: the player's own AI assistant, read / ask / never tiers (agents.rs)
pub mod addons; // the Leyline addons: our own in-game addons for a 3.3.5a client (ui/addons.js)
pub mod boards; // Leaderboards: Boss Rush and Duels boards signed by the realms, checked here; local runs apart (boards.rs)
pub mod bugs; // Help › Report a bug: one report to the website's bug list as the signed-in player (bugs.rs)
pub mod branding; // launcher/branding.json: name, look, update sources, release-log key (docs/FORKING.md)
pub mod catalog;
pub mod clientimport; // drop a game folder, a zip or a link to your own backup on the client list (clientimport.rs)
pub mod clienttorrent; // magnets and .torrents for game clients: the owner's testing switch, off by default (clienttorrent.rs)
pub mod clients;
pub mod combos; // the official realm's race and class choices: CharBaseInfo & co. from the player's own files, patch-Y (combos.rs)
pub mod cover; // the sign-in cover: Leyline's "Logging you in…" screen over the game while the launcher signs in (cover.rs)
pub mod deeplink; // leyline://install/<id> (hub rankings agent)
pub mod door; // doors: existing servers on the network through their Leyline door, the login agreement there (door.rs)
pub mod denmarket; // Mods & Addons › Dens: shared Dens and stamps, Share, Open in my Den, Add as a stamp (stream/denmarket.py)
pub mod denclick; // My Den in one click on the desktop game: sign-in keys, the game's asks, the den-play command (denclick.rs)
pub mod gfx; // Mods & Addons › Graphics: the client's own graphics settings in Config.wtf (gfx.rs)
pub mod forum; // the Forum page: reading the website's forum (stream/forum.py)
pub mod herokey; // Hero Key sign-in to community realms (docs/HERO-KEY-SSO.md; the herokey_sso flag)
pub mod identity; // this launcher's own peer key (peer.key), signatures and sealed boxes for friends (docs/LEYLINE-FRIENDS.md)
pub mod hybrid; // the hybrid client: the desktop game signs in and loads like the browser game (docs/HYBRID-CLIENT.md)
pub mod host;
pub mod launch;
pub mod loadouts; // Loadouts: named sets of mods, addons and looks per game folder; Clean is every Leyline mod off (loadouts.rs)
pub mod linkloop; // instant link: the link page asks this launcher for its code on 127.0.0.1 (linkloop.rs)
pub mod listed; // listed mods: what players list with "List your mod", installed from the author (stream/listings.py)
pub mod listing; // List your mod from the launcher: check, list, report, edit, remove (stream/listings.py)
pub mod looks; // Looks: graphics packs, UI looks and presets in one click, and back to the original look (looks.rs)
pub mod modes; // the Modes page: game modes one click away (modes agent)
pub mod mods;
pub mod mpq; // a small MPQ writer for the hybrid client's patch archive (our files and Forever UI's glue only)
pub mod news; // the News page: the website's news feed, read only (news.rs)
pub mod net;
pub mod p2p;
pub mod pairqr; // the second device's QR code: the pairing code and a device hint, drawn as SVG (pairqr.rs)
pub mod passport; // the Passport: recovery phrase, devices, world keys, login agreements, guardians (passport.rs, docs/leyline/passport.md)
pub mod playtest; // `Leyline play-test`: the first-run test on the official realm, its arguments (docs/FIRST-RUN-TEST.md)
pub mod pe_version;
pub mod rankings; // Discover's sort tabs, install counts and ratings (hub rankings agent)
pub mod realms;
pub mod releaselog; // the signed, hash-chained release log ("the chain"; docs/RESILIENCE.md)
pub mod settings;
pub mod sptest; // `Leyline play-test --single`: single player's self-driving playtest, its checks, SQL and report (sptest.rs)
pub mod social;
pub mod status;
pub mod themes; // theme packs (themes agent)
pub mod update;
pub mod vault; // the Passport at rest: a passphrase on peer.key, Argon2id + ChaCha20-Poly1305 (vault.rs, docs/leyline/privacy.md)
pub mod upstream; // upstream addons: curated third-party addons installed from the author's repo (ui/market.js)

// The app: on a computer the whole launcher (app.rs); on a phone the short list of shared commands (mobile.rs,
// docs/ANDROID.md). `desktop` and `mobile` come from build.rs.
#[cfg(all(feature = "app", desktop))]
mod app;
#[cfg(all(feature = "app", desktop))]
pub use app::{bossrush_play_test_cli, den_play_cli, play_test_cli, run, single_play_test_cli};
#[cfg(all(feature = "app", mobile))]
mod mobile;
#[cfg(all(feature = "app", mobile))]
pub use mobile::run;

/// What the UI is running on (the `platform` command; ui/platform.js reads it before it lays the page out): the
/// phone app hides everything that needs a computer (game folders, the native game, hosting, Your Den, Docker,
/// patches, Project Reforged) and shows the phone layout.
#[derive(serde::Serialize, Clone, Debug, PartialEq, Eq)]
pub struct Platform {
    /// "windows", "macos", "linux", "android" or "ios".
    pub os: &'static str,
    /// A phone or tablet: the phone layout, and only the shared features.
    pub mobile: bool,
    /// Be a node on this device (p2p/node.rs). Off on phones for now: the node needs a computer.
    pub node: bool,
}

/// This build's [`Platform`].
pub fn platform() -> Platform {
    let os = if cfg!(target_os = "android") {
        "android"
    } else if cfg!(target_os = "ios") {
        "ios"
    } else if cfg!(windows) {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        "linux"
    };
    let mobile = cfg!(mobile);
    Platform { os, mobile, node: !mobile }
}

/// The official realm's realmlist (desktop players): `leylinelauncher.com`. `play.openvanilla.app` reaches the same
/// server forever; `addresses::official_realm()` picks the old one on a computer that cannot resolve the new one yet.
pub const OFFICIAL_REALM: &str = addresses::SITE_HOST;
/// The browser client.
pub const BROWSER_PLAY_URL: &str = crate::site!("/wrath");

/// The only pages the launcher opens in the player's browser, by name. The UI names one; it can never pass a URL.
pub const LINKS: &[(&str, &str)] = &[
    ("play", BROWSER_PLAY_URL),
    // Forge's source (GPL-3.0: the source beside the program; ui/den.js "Get Forge")
    ("forge-source", host::forge::SOURCE_URL),
    ("account", crate::site!("/wrath")),
    // Manage account (ui/account.js): the website's profile page, the Hero Key page, linking another way, linked launchers
    ("profile", crate::site!("/wrath/profile")),
    ("herokey", crate::site!("/account/key")),
    ("linkgoogle", crate::site!("/auth/google/start?link=1")),
    ("linkedlaunchers", crate::site!("/wrath/link")),
    ("news", crate::site!("/wrath/leyline/news")),
    ("docs", crate::site!("/wrath/docs")),
    ("start", crate::site!("/wrath/start")), // Start here: the four ways in (Help, the tour; stream/wrath_portal.py)
    ("gettingstarted", crate::site!("/wrath/docs/getting-started")), // the player guide (Help, Find your game files)
    // the "i" button's Learn more (ui/info.js): the docs page for the page on screen (stream/docs.py PAGES)
    ("docsingle", crate::site!("/wrath/docs/single-player")),
    ("docsplay", crate::site!("/wrath/docs/play")),
    ("docsmods", crate::site!("/wrath/docs/mods")),
    ("docslauncher", crate::site!("/wrath/docs/launcher")),
    ("docsden", crate::site!("/wrath/docs/den")), // Your Den
    ("docsdeninvite", crate::site!("/wrath/docs/den-invite")), // a friend in your Den
    ("docsmobile", crate::site!("/wrath/docs/mobile")), // the phone's Play page
    ("docsherokey", crate::site!("/wrath/docs/hero-key")), // Manage account
    ("docssolo", crate::site!("/wrath/docs/solo")), // Leyline Solo, the small first-era app
    ("docscommands", crate::site!("/wrath/docs/commands")), // Boss Rush and Modes: the chat commands
    ("docspublishing", crate::site!("/wrath/docs/publishing")), // a mod or a theme onto the Workshop
    ("docsmodes", crate::site!("/wrath/docs/wrath-unleashed#duels-boss-rush-and-your-den")), // Boss Rush, Duels, the boards
    ("mods", crate::site!("/wrath/mods")),
    ("discord", "https://discord.gg/RfChVr8J7T"),
    ("forum", forum::PAGE), // the website's forum: posting happens there (forum.rs)
    ("bugs", crate::site!("/wrath/bugs")), // the website's Report a bug form (signed out: Help › Report a bug)
    ("forumnew", crate::site!("/wrath/leyline/forum/new")),
    ("github", "https://github.com/orionopenwow/Leyline"),
    // Help › Found a bug? (no server of ours: the launcher's public repo's issues; ui/bugreport.js Copy debug info)
    ("issues", "https://github.com/orionopenwow/Leyline/issues"),
    // TODO(owner): Leyline's Reddit address for the Community card (ui/lite.js REDDIT); until then the card shows the Discord only
    // Melty (ui/home.js meltyPane, owner 2 Nov 23:28-23:29): their site and its download page
    ("melty", "https://melty.gg"),
    ("meltydl", "https://melty.gg/download"),
    ("host", host::HOST_PAGE),
    // Leyline HQ (docs/ADMIN-CONSOLE.md): the official realm's staff tools; the website checks you are staff
    // (ui/gmcenter.js, the GM command center's one line for the official realm)
    ("hq", crate::site!("/wrath/admin")),
    ("hostguide", crate::site!("/wrath/docs/hosting")), // the Host pack and its settings
    ("hostfriends", crate::site!("/wrath/docs/host-for-friends")), // Play with friends: steps and fixes (ui/hostfriends.js)
    ("agentsguide", crate::site!("/wrath/docs/agents")), // Agents and Help: docs/leyline/agents.md
    ("hostdocs", crate::site!("/wrath/docs/hosting")), // the host console's guide (host/console.rs)
    ("hostarealm", crate::site!("/wrath/docs/host-a-realm")), // the Host page's full guide (ui/hostflow.js; docs/leyline/host-a-realm.md)
    ("alwayson", crate::site!("/wrath/docs/always-on")),
    ("network", crate::site!("/wrath/docs/network")), // the host guide's first item: how the network works
    ("beanode", crate::site!("/wrath/docs/be-a-node")), // Become a node: the play bar's skip-the-line card (docs/QUEUE.md)
    // Make a theme (Discover › Themes) and Make a mod (Discover): the website's public docs, never the private repo
    ("themes", crate::site!("/wrath/docs/themes")),
    ("modders", crate::site!("/wrath/docs/mods")),
    ("releases", update::RELEASES_PAGE),
    ("docker", host::docker::DESKTOP_URL),
    ("dockerengine", host::docker::ENGINE_URL),
];

/// The address for a named link, if it is one of `LINKS`.
pub fn link(name: &str) -> Option<&'static str> {
    LINKS.iter().find(|(n, _)| *n == name).map(|(_, u)| *u)
}

// Chaos tests, the CI gate "site and relays off": realm list, updates, friends and joins with one place gone (chaos.rs)
#[cfg(all(test, not(feature = "solo")))]
mod chaos;

#[cfg(test)]
mod platform_tests {
    #[test]
    fn a_computer_is_not_a_phone_and_keeps_be_a_node() {
        let p = super::platform();
        assert!(["windows", "macos", "linux"].contains(&p.os), "{p:?}");
        assert!(!p.mobile);
        assert!(p.node);
        let j = serde_json::to_value(&p).unwrap();
        assert_eq!(j["mobile"], false);
        assert!(j["os"].is_string());
    }
}

#[cfg(test)]
mod link_tests {
    #[test]
    fn only_listed_links_open() {
        assert_eq!(super::link("discord"), Some("https://discord.gg/RfChVr8J7T"));
        assert!(super::link("https://example.com").is_none());
        assert!(super::LINKS.iter().all(|(_, u)| u.starts_with("https://")));
    }

    #[test]
    fn make_a_mod_and_a_theme_open_public_pages() {
        assert_eq!(super::link("modders"), Some("https://leylinelauncher.com/wrath/docs/mods"));
        assert_eq!(super::link("themes"), Some("https://leylinelauncher.com/wrath/docs/themes"));
        // the working repo is private: a player would get a 404
        for n in ["modders", "themes", "docs", "gettingstarted"] {
            let u = super::link(n).unwrap().to_ascii_lowercase();
            assert!(!u.contains("wrathunleashed/") && !u.contains("leyline-workspace"), "{n}");
        }
    }

    #[test]
    fn the_info_bubble_docs_pages_are_on_the_site() {
        for (n, p) in [("docsden", "den"), ("docsdeninvite", "den-invite"), ("docsmobile", "mobile"), ("docsherokey", "hero-key"),
            ("docssolo", "solo"), ("docscommands", "commands"), ("docspublishing", "publishing"),
            ("docsmodes", "wrath-unleashed#duels-boss-rush-and-your-den")] {
            assert_eq!(super::link(n), Some(format!("https://leylinelauncher.com/wrath/docs/{p}").as_str()), "{n}");
        }
    }

    #[test]
    fn the_forum_links_to_the_site() {
        assert_eq!(super::link("forum"), Some("https://leylinelauncher.com/wrath/leyline/forum"));
        assert_eq!(super::link("forumnew"), Some("https://leylinelauncher.com/wrath/leyline/forum/new"));
        assert_eq!(super::link("bugs"), Some("https://leylinelauncher.com/wrath/bugs"));
    }

    #[test]
    fn manage_account_links_to_the_site() {
        assert_eq!(super::link("profile"), Some("https://leylinelauncher.com/wrath/profile"));
        assert_eq!(super::link("herokey"), Some("https://leylinelauncher.com/account/key"));
        assert_eq!(super::link("linkgoogle"), Some("https://leylinelauncher.com/auth/google/start?link=1"));
        assert!(super::link("linkdiscord").is_none(), "Discord sign-in was removed (2 Nov)");
        assert_eq!(super::link("linkedlaunchers"), Some("https://leylinelauncher.com/wrath/link"));
    }

    #[test]
    fn news_and_the_player_guide_link_to_the_site_and_nothing_asks_for_money() {
        assert_eq!(super::link("news"), Some("https://leylinelauncher.com/wrath/leyline/news"));
        assert_eq!(super::link("docsingle"), Some("https://leylinelauncher.com/wrath/docs/single-player"));
        assert_eq!(super::link("docslauncher"), Some("https://leylinelauncher.com/wrath/docs/launcher"));
        assert_eq!(super::link("gettingstarted"), Some("https://leylinelauncher.com/wrath/docs/getting-started"));
        assert_eq!(super::link("start"), Some("https://leylinelauncher.com/wrath/start"));
        assert!(super::link("support").is_none());
        assert!(super::LINKS.iter().all(|(_, u)| !u.contains("ko-fi") && !u.contains("patreon")));
    }

    #[test]
    fn the_host_guide_links_to_the_site_docs() {
        assert_eq!(super::link("hostdocs"), Some("https://leylinelauncher.com/wrath/docs/hosting"));
        assert_eq!(super::link("hostguide"), Some("https://leylinelauncher.com/wrath/docs/hosting"));
        assert_eq!(super::link("alwayson"), Some("https://leylinelauncher.com/wrath/docs/always-on"));
        assert_eq!(super::link("network"), Some("https://leylinelauncher.com/wrath/docs/network"));
        let mut names: Vec<&str> = super::LINKS.iter().map(|(n, _)| *n).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), super::LINKS.len(), "every name once");
    }
}
