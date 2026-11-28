//! Visits and moves on fixture database rows, two launchers in one process, messages passed by a fake transport with
//! the same trait as the friends' network (charsave `FriendLink`).

use super::*;
use crate::host::charsave::{CharState, Item};
use std::cell::RefCell;

fn key(n: u8) -> PeerIdentity {
    PeerIdentity::from_seed([n; 32]).unwrap()
}

fn with_key(app: &Path, n: u8) {
    std::fs::create_dir_all(app).unwrap();
    std::fs::write(identity::key_path(app), identity::hex(&[n; 32]) + "\n").unwrap();
}

/// A PC's keys: its Passport root `root` (the player's key for a world is the root's world key, as on a real PC) and
/// its worlds' keys.
struct TestKeys {
    root: u8,
    world: u8,
}
impl Keys for TestKeys {
    fn player(&self, realm: &str) -> Result<PeerIdentity, String> {
        Ok(crate::passport::world_identity(&key(self.root), realm))
    }
    fn world(&self, kind: Kind) -> Result<PeerIdentity, String> {
        Ok(key(self.world + kind as u8))
    }
}

fn tamsin() -> CharState {
    CharState {
        guid: 7,
        account: "SOLO".into(),
        name: "Tamsin".into(),
        race: 4,
        class: 11,
        female: true,
        level: 70,
        xp: 1200,
        money: 5_000_000,
        played: 36000,
        looks: [1, 2, 3, 4, 5],
        items: vec![
            Item { entry: 19019, count: 1, enchants: vec![(0, 1900)], suffix: 0, place: "worn" },
            Item { entry: 13446, count: 45, enchants: vec![], suffix: 0, place: "bags" },
        ],
        done: vec![100, 200],
        active: vec![300],
        rep: vec![(72, 3000, 17)],
        skills: vec![(43, 350, 350), (171, 300, 375)],
        spells: vec![133, 2054],
        achievements: vec![(6, 1_700_000_000)],
        raids: vec![],
    }
}

fn num_after(s: &str, pat: &str) -> Option<u64> {
    let i = s.find(pat)? + pat.len();
    s[i..].chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse().ok()
}

/// The rows of one `INSERT ... VALUES (..), (..)` statement in `sql` for `table`.
fn tuples_of(sql: &str, table: &str) -> Vec<Vec<String>> {
    let mut out = Vec::new();
    for line in sql.lines().filter(|l| l.contains(&format!("INTO {table} ("))) {
        let Some(i) = line.find(" VALUES ") else { continue };
        let mut v = &line[i + 8..];
        if let Some(j) = v.find(" ON DUPLICATE") {
            v = &v[..j];
        }
        let v = v.trim_end_matches(';').trim();
        for row in v.split("), (") {
            out.push(row.trim_matches(|c| c == '(' || c == ')').split(", ").map(|x| x.trim().to_string()).collect());
        }
    }
    out
}

/// A world's database: characters by row (with their account: 0 while set aside), what an import makes, and the
/// answers the customs ask for.
struct FakeDb {
    kind: Kind,
    rows: RefCell<BTreeMap<u64, (CharState, u64)>>,
    import_as: CharState,
    next: RefCell<u64>,
    login: Option<(String, String)>,
    execs: RefCell<Vec<String>>,
    items: String,
    quests: String,
}

impl FakeDb {
    fn new(kind: Kind) -> FakeDb {
        FakeDb { kind, rows: RefCell::new(BTreeMap::new()), import_as: CharState::default(), next: RefCell::new(50), login: None, execs: RefCell::new(Vec::new()),
            items: "19019\t60\t1\t125\tA sword\n13446\t45\t5\t0\tA potion\n2589\t10\t20\t0\tCloth\n".into(), quests: "100\n200\n300\n".into() }
    }
    fn row(&self, g: u64) -> Option<(CharState, u64)> {
        self.rows.borrow().get(&g).cloned()
    }
    fn play(&self, g: u64, f: impl FnOnce(&mut CharState)) {
        f(&mut self.rows.borrow_mut().get_mut(&g).unwrap().0)
    }
}

impl WorldDb for FakeDb {
    fn kind(&self) -> Kind {
        self.kind
    }
    fn query(&self, db: &str, sql: &str) -> Result<String, String> {
        let rows = self.rows.borrow();
        if sql.contains("c.facialStyle") {
            let g = num_after(sql, "c.guid = ").unwrap_or(0);
            return Ok(match rows.get(&g) {
                Some((st, acc)) if *acc != 0 => format!("{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n", st.name, st.race, st.class, u8::from(st.female), st.level, st.xp, st.money, st.played,
                    st.looks[0], st.looks[1], st.looks[2], st.looks[3], st.looks[4], st.account),
                _ => String::new(),
            });
        }
        if sql.contains("UNION ALL") {
            let g = num_after(sql, "ci.guid = ").unwrap_or(0);
            let Some((st, _)) = rows.get(&g) else { return Ok(String::new()) };
            let mut l = Vec::new();
            for it in &st.items {
                let slot = match it.place { "worn" => 15, "bank" => 40, "keys" => 90, _ => 23 };
                let mut e = [0u64; 36];
                for (s, id) in &it.enchants {
                    e[*s as usize * 3] = *id;
                }
                let ench: String = e.iter().map(|x| format!("{x} ")).collect();
                l.push(format!("i\t{}\t{}\t{}\t0\t{slot}\t{ench}", it.entry, it.count, it.suffix));
            }
            l.extend(st.done.iter().map(|q| format!("q\t{q}\t0\t0\t0\t0\t")));
            l.extend(st.active.iter().map(|q| format!("a\t{q}\t3\t0\t0\t0\t")));
            l.extend(st.rep.iter().map(|(f, s, fl)| format!("r\t{f}\t{s}\t{fl}\t0\t0\t")));
            l.extend(st.skills.iter().map(|(s, v, m)| format!("s\t{s}\t{v}\t{m}\t0\t0\t")));
            l.extend(st.spells.iter().map(|s| format!("p\t{s}\t0\t0\t0\t0\t")));
            l.extend(st.achievements.iter().map(|(a, d)| format!("h\t{a}\t{d}\t0\t0\t0\t")));
            return Ok(l.join("\n") + "\n");
        }
        if sql.starts_with("SELECT account FROM characters WHERE guid") {
            return Ok(rows.get(&num_after(sql, "guid = ").unwrap_or(0)).map(|r| format!("{}\n", r.1)).unwrap_or_default());
        }
        if sql.contains("WHERE c.name = ") {
            return Ok(rows.iter().filter(|(_, (st, acc))| *acc != 0 && sql.contains(&format!("c.name = '{}'", st.name))).map(|(g, _)| format!("{g}\n")).collect());
        }
        Ok(match db {
            "acore_world" if sql.contains("item_template") => self.items.clone(),
            "acore_world" if sql.contains("quest_template") => self.quests.clone(),
            "acore_world" if sql.contains("playercreateinfo") => "1\t141\t10311.3\t832.463\t1326.41\t5.69632\n".into(),
            "acore_characters" if sql.contains("LIKE") => String::new(),
            "acore_characters" if sql.contains("COUNT(*)") => "1\n".into(),
            _ => return Err(format!("unexpected: {db} {sql}")),
        })
    }
    fn exec(&self, _db: &str, sql: &str) -> Result<(), String> {
        self.execs.borrow_mut().push(sql.to_string());
        let mut rows = self.rows.borrow_mut();
        if sql.contains("INSERT INTO characters ") {
            let g = *self.next.borrow();
            *self.next.borrow_mut() += 1;
            rows.insert(g, (CharState { guid: g, ..self.import_as.clone() }, 1));
        }
        if sql.contains("SET deleteInfos_Account = account, account = 0") {
            if let Some(r) = rows.get_mut(&num_after(sql, "WHERE guid = ").unwrap_or(0)) {
                r.1 = 0;
            }
        }
        if sql.contains("SET account = deleteInfos_Account") {
            if let Some(r) = rows.get_mut(&num_after(sql, "WHERE guid = ").unwrap_or(0)) {
                r.1 = 1;
            }
        }
        if sql.contains("DELETE FROM characters WHERE guid = ") {
            rows.remove(&num_after(sql, "DELETE FROM characters WHERE guid = ").unwrap_or(0));
        }
        if let Some(lvl) = num_after(sql, "SET level = GREATEST(level, ") {
            let g = num_after(&sql[sql.find("SET level").unwrap()..], "WHERE guid = ").unwrap();
            let xp = num_after(sql, "), xp = ").unwrap_or(0);
            let st = &mut rows.get_mut(&g).unwrap().0;
            st.level = st.level.max(lvl);
            st.xp = xp;
        }
        for t in tuples_of(sql, "character_queststatus_rewarded") {
            let (Ok(g), Ok(q)) = (t[0].parse::<u64>(), t[1].parse::<u64>()) else { continue };
            let st = &mut rows.get_mut(&g).unwrap().0;
            if !st.done.contains(&q) {
                st.done.push(q);
                st.done.sort_unstable();
            }
        }
        for t in tuples_of(sql, "character_achievement") {
            let (Ok(g), Ok(a), Ok(d)) = (t[0].parse::<u64>(), t[1].parse::<u64>(), t[2].parse::<u64>()) else { continue };
            let st = &mut rows.get_mut(&g).unwrap().0;
            if !st.achievements.iter().any(|x| x.0 == a) {
                st.achievements.push((a, d));
                st.achievements.sort_unstable();
            }
        }
        Ok(())
    }
    fn login_for(&self, key: &str) -> Option<String> {
        self.login.as_ref().filter(|(k, _)| k == key).map(|(_, l)| l.clone())
    }
}

struct TestEnv<'a> {
    keys: TestKeys,
    running: Option<&'a FakeDb>,
    home: Option<&'a FakeDb>,
}
impl Env for TestEnv<'_> {
    fn keys(&self) -> &dyn Keys {
        &self.keys
    }
    fn running(&self) -> Option<&dyn WorldDb> {
        self.running.map(|r| r as &dyn WorldDb)
    }
    fn home(&self, kind: Kind) -> Option<&dyn WorldDb> {
        self.home.filter(|h| h.kind == kind).map(|h| h as &dyn WorldDb)
    }
}

struct Out {
    friends: Vec<(String, String, u64)>,
    sent: RefCell<Vec<(String, Value)>>,
    up: RefCell<bool>,
}
impl Out {
    fn new(friend: &PeerIdentity, name: &str) -> Out {
        Out { friends: vec![(friend.public_hex(), name.into(), 1)], sent: RefCell::new(Vec::new()), up: RefCell::new(true) }
    }
}
impl FriendLink for Out {
    fn friends(&self) -> Vec<(String, String, u64)> {
        self.friends.clone()
    }
    fn send(&self, to: &str, body: Value) -> Result<(), String> {
        if !*self.up.borrow() {
            return Err("not reachable".into());
        }
        self.sent.borrow_mut().push((to.into(), body));
        Ok(())
    }
}

struct Side<'a> {
    app: &'a Path,
    me: PeerIdentity,
    out: Out,
    env: TestEnv<'a>,
}

/// Messages passed both ways until nobody has more: each answer as "<op>: <result>".
fn pump(a: &Side, b: &Side, t: u64) -> Vec<String> {
    let mut said = Vec::new();
    loop {
        let (ma, mb) = (a.out.sent.take(), b.out.sent.take());
        if ma.is_empty() && mb.is_empty() {
            return said;
        }
        for (from, to, msgs) in [(a, b, ma), (b, a, mb)] {
            for (dest, body) in msgs {
                if dest != to.me.public_hex() {
                    continue;
                }
                let r = on_message_with(to.app, &to.me, &from.me.public_hex(), &body, &to.out, &to.env, t);
                if r != Ok("part") {
                    said.push(format!("{}: {}", body["op"].as_str().unwrap_or(""), match r { Ok(s) => s.to_string(), Err(e) => format!("ERR {e}") }));
                }
            }
        }
    }
}

const LOGIN: &str = "GABCDEFGHIJKLMNO";

/// The player's PC (root key 1, Single player with Tamsin on row 7, a save made) and the host's (root key 2, Single
/// player running, visitors taken at `tier`). The player knows the host's offer.
struct Two {
    a: tempfile::TempDir,
    b: tempfile::TempDir,
    home: FakeDb,
    host: FakeDb,
    id: String,
}

fn two(tier: Tier, visitors: bool, newcomers: bool) -> Two {
    let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    with_key(a.path(), 1);
    with_key(b.path(), 2);
    let home = FakeDb::new(Kind::Single);
    home.rows.borrow_mut().insert(7, (tamsin(), 1));
    let mut host = FakeDb::new(Kind::Single);
    host.items = "19019\t60\t1\t125\tA sword\n13446\t45\t5\t0\tA potion\n".into();
    host.import_as = CharState { money: 0, active: vec![], ..tamsin() };
    let host_realm = identity::peer_id(&key(20 + Kind::Single as u8).public_key);
    host.login = Some((crate::passport::world_identity(&key(1), &host_realm).public_hex(), LOGIN.into()));
    let ids = cs::make_saves_with(a.path(), Kind::Single, &|s| home.query("acore_characters", s), &[7], &TestKeys { root: 1, world: 10 }, 1_000).unwrap();
    set_rule(b.path(), Kind::Single, WorldRule { visitors, tier, newcomers }).unwrap();
    Two { id: ids[0].clone(), a, b, home, host }
}

fn sides<'a>(w: &'a Two) -> (Side<'a>, Side<'a>) {
    let p = Side { app: w.a.path(), me: key(1), out: Out::new(&key(2), "Bo"), env: TestEnv { keys: TestKeys { root: 1, world: 10 }, running: None, home: Some(&w.home) } };
    let h = Side { app: w.b.path(), me: key(2), out: Out::new(&key(1), "Ann"), env: TestEnv { keys: TestKeys { root: 2, world: 20 }, running: Some(&w.host), home: None } };
    (p, h)
}

fn offered(p: &Side, h: &Side) -> String {
    assert_eq!(ask_offers(&p.out), 1);
    assert_eq!(pump(p, h, 1_100), vec!["visit-worlds: said which worlds take visitors", "visit-offer: kept a friend's worlds"]);
    let v = view(p.app);
    assert_eq!(v.offers.len(), 1);
    v.offers[0].realm.clone()
}

// ------------------------------------------------------------------------------------------------ the records

#[test]
fn the_away_record_is_signed_by_both_world_keys_and_names_its_save() {
    let w = two(Tier::Adventure, true, false);
    let save = cs::newest(w.a.path(), &w.id).unwrap();
    let home = cs::my_player_key(&key(1), &save).unwrap();
    let visitor = crate::passport::world_identity(&key(1), "abcdefghijklmnop");
    let host = key(40);
    let away = make_away(away_doc(&save, &visitor.public_hex(), &host.public_hex(), Tier::Adventure, 5), &home, &visitor);
    check_away(&away, Some(&save)).unwrap();
    assert_eq!(away["away"]["to"].as_str().unwrap(), identity::peer_id(&host.public_key));
    assert_eq!(away["away"]["save"].as_str().unwrap(), cs::hash_doc(&save["save"]), "it hangs off the save chain");
    let mut t = away.clone();
    t["away"]["tier"] = json!("full");
    assert!(check_away(&t, None).unwrap_err().contains("signature"), "the tier can't be raised");
    let mut v = away.clone();
    v["visitor_sig"] = json!(key(9).sign_doc(CTX_AWAY, &away["away"]));
    assert!(check_away(&v, None).unwrap_err().contains("visitor"));
    let mut p = away.clone();
    p["player_sig"] = json!(visitor.sign_doc(CTX_AWAY, &away["away"]));
    assert!(check_away(&p, None).unwrap_err().contains("player"));
    // another save of the same character isn't the one it leaves from
    let other = cs::make_record(json!({"v": 1, "char": w.id, "seq": 1, "prev": "", "world": save["save"]["world"], "made": 9, "ns": cs::NS, "player": save["save"]["player"],
        "host": save["save"]["host"], "who": {"level": 1}}), Some(&key(10)), Some(&home));
    assert!(check_away(&away, Some(&other)).is_err());
    // the world named must be the host key's
    let mut d = away["away"].clone();
    d["to"] = json!("aaaaaaaaaaaaaaaa");
    assert!(check_away(&make_away(d, &home, &visitor), None).unwrap_err().contains("host key"));
}

#[test]
fn checkpoints_and_the_visit_record_chain_from_the_away_record() {
    let w = two(Tier::Adventure, true, false);
    let save = cs::newest(w.a.path(), &w.id).unwrap();
    let home = cs::my_player_key(&key(1), &save).unwrap();
    let visitor = key(41);
    let host = key(40);
    let away = make_away(away_doc(&save, &visitor.public_hex(), &host.public_hex(), Tier::Adventure, 5), &home, &visitor);
    let who0 = save["save"]["who"].clone();
    let mut who1 = who0.clone();
    who1["level"] = json!(71);
    let cp0 = make_checkpoint(checkpoint_doc(&away, 0, &cs::hash_doc(&away["away"]), &host, who0.clone(), 6), &host);
    let cp1 = make_checkpoint(checkpoint_doc(&away, 1, &cs::hash_doc(&cp0["checkpoint"]), &host, who1.clone(), 7), &host);
    check_checkpoints(&[cp0.clone(), cp1.clone()], &away).unwrap();
    assert!(check_checkpoints(&[cp1.clone(), cp0.clone()], &away).is_err(), "out of order");
    assert!(check_checkpoints(&[cp1.clone()], &away).is_err(), "number 0 first");
    let forged = make_checkpoint(checkpoint_doc(&away, 0, &cs::hash_doc(&away["away"]), &key(42), who0.clone(), 6), &key(42));
    assert!(check_checkpoint(&forged, &away).unwrap_err().contains("another world"), "only the world the visit went to signs");
    let v = make_visit(visit_doc(&away, &[cp0.clone(), cp1.clone()], &host, who1.clone(), "home", 8), &host);
    check_visit(&v, &away).unwrap();
    assert_eq!(v["visit"]["start"].as_str().unwrap(), cs::hash_doc(&cp0["checkpoint"]));
    assert_eq!(v["visit"]["prev"].as_str().unwrap(), cs::hash_doc(&cp1["checkpoint"]));
    assert_eq!(v["visit"]["changes"]["level"], json!({"from": 70, "to": 71, "xp": 1200}));
    let mut t = v.clone();
    t["visit"]["changes"]["level"]["to"] = json!(80);
    assert!(check_visit(&t, &away).is_err(), "tampered");
    let mut tier = v["visit"].clone();
    tier["tier"] = json!("full");
    assert!(check_visit(&make_visit(tier, &host), &away).unwrap_err().contains("tier"));
    // the tiers: Story carries achievements only; Full items too
    let mut who2 = who1.clone();
    who2["achievements"].as_array_mut().unwrap().push(json!({"id": "stock-335a:achievement:7", "date": 9}));
    who2["items"].as_array_mut().unwrap().push(json!({"id": "stock-335a:item:2589", "n": 3, "at": "bags"}));
    who2["money"] = json!(99_999_999);
    let story = diff(&who0, &who2, Tier::Story);
    assert_eq!(story.as_object().unwrap().keys().collect::<Vec<_>>(), vec!["achievements"]);
    let full = diff(&who0, &who2, Tier::Full);
    assert_eq!(full["items"], json!([{"id": "stock-335a:item:2589", "n": 3}]));
    assert!(full.get("money").is_none(), "gold never travels");
    assert!(diff(&who0, &who2, Tier::Adventure).get("items").is_none());
    assert_eq!(diff(&who2, &who0, Tier::Full), json!({}), "losses aren't changes");
}

#[test]
fn a_move_hands_the_chain_to_the_new_worlds_key_and_old_home_saves_stop() {
    let w = two(Tier::Story, false, true);
    let app = w.a.path();
    let save = cs::newest(app, &w.id).unwrap();
    let old = cs::my_player_key(&key(1), &save).unwrap();
    let host = key(40);
    let realm = identity::peer_id(&host.public_key);
    let mover = crate::passport::world_identity(&key(1), &realm);
    let m = make_moved(moved_doc(&save, &mover.public_hex(), &host.public_hex(), 9), &old, &mover);
    check_moved(&m, false).unwrap();
    assert!(check_moved(&m, true).is_err(), "not made there yet");
    assert!(keep_move(app, &m).is_err(), "a move is kept only once the new world signed");
    let mut t = m.clone();
    t["moved"]["to"] = json!(identity::peer_id(&key(41).public_key));
    assert!(check_moved(&t, false).is_err());
    let signed = host_sign_moved(&m, &host);
    check_moved(&signed, true).unwrap();
    let mut forged = m.clone();
    forged["host_sig"] = json!(key(41).sign_doc(CTX_MOVED, &m["moved"]));
    assert!(check_moved(&forged, true).is_err());
    // before the move: a save by the new key is someone else's
    let st = tamsin();
    let next = |world: &PeerIdentity, player: &PeerIdentity, level: u64| {
        let prev = cs::newest(app, &w.id);
        let doc = cs::save_doc(&CharState { level, ..st.clone() }, prev.as_ref(), &w.id, &identity::peer_id(&world.public_key), &player.public_hex(), &world.public_hex(), 20);
        cs::make_record(doc, Some(world), Some(player))
    };
    assert!(cs::put_save(app, &next(&host, &mover, 71), false).unwrap_err().contains("someone else"));
    keep_move(app, &signed).unwrap();
    keep_move(app, &signed).unwrap();
    assert_eq!(moves(app, &w.id).len(), 1);
    assert!(cs::put_save(app, &next(&key(10 + Kind::Single as u8), &old, 72), false).unwrap_err().contains("moved"), "the old home's next save is refused");
    assert!(cs::put_save(app, &next(&host, &mover, 71), false).unwrap(), "the new world's save follows the chain");
    cs::check_chain(&cs::saves(app, &w.id)[1..]).unwrap();
}

#[test]
fn characters_vectors_match_the_file() {
    let v = vectors();
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/p2p/characters-v1-vectors.json");
    if std::env::var("LEYLINE_WRITE_VECTORS").is_ok() {
        std::fs::write(&path, serde_json::to_string_pretty(&v).unwrap() + "\n").unwrap();
    }
    let file: Value = serde_json::from_str(include_str!("../../p2p/characters-v1-vectors.json")).unwrap();
    assert_eq!(file, v, "regenerate with LEYLINE_WRITE_VECTORS=1");
    let save = &file["cases"][0]["record"];
    let away = &file["cases"][2]["record"];
    for c in file["cases"].as_array().unwrap() {
        let r = &c["record"];
        let ok = match c["kind"].as_str().unwrap() {
            "char-save" => cs::check_record(r).is_ok(),
            "char-away" => check_away(r, Some(save)).is_ok(),
            "char-checkpoint" => check_checkpoint(r, away).is_ok(),
            "char-visit" => check_visit(r, away).is_ok(),
            _ => check_moved(r, true).is_ok(),
        };
        assert_eq!(ok, c["expect"] == "ok", "{}", c["name"]);
    }
}

/// Fixed keys and times: the same bytes every time. Numbers and ids only.
fn vectors() -> Value {
    let (root, home_world, visit_world, new_world) = (key(1), key(2), key(3), key(4));
    let home_realm = identity::peer_id(&home_world.public_key);
    let player = crate::passport::world_identity(&root, &home_realm);
    let visitor = crate::passport::world_identity(&root, &identity::peer_id(&visit_world.public_key));
    let mover = crate::passport::world_identity(&root, &identity::peer_id(&new_world.public_key));
    let st = CharState { level: 20, xp: 100, money: 0, items: vec![Item { entry: 25, count: 1, enchants: vec![], suffix: 0, place: "worn" }], done: vec![7], achievements: vec![], ..tamsin() };
    let id = cs::char_id(&home_realm, 7);
    let save = cs::make_record(cs::save_doc(&st, None, &id, &home_realm, &player.public_hex(), &home_world.public_hex(), 1764300000), Some(&home_world), Some(&player));
    let away = make_away(away_doc(&save, &visitor.public_hex(), &visit_world.public_hex(), Tier::Adventure, 1764300100), &player, &visitor);
    let mut tampered_away = away.clone();
    tampered_away["away"]["tier"] = json!("full");
    let who0 = cs::content(&st);
    let who1 = cs::content(&CharState { level: 21, done: vec![7, 8], achievements: vec![(6, 1764300500)], ..st.clone() });
    let cp0 = make_checkpoint(checkpoint_doc(&away, 0, &cs::hash_doc(&away["away"]), &visit_world, who0, 1764300200), &visit_world);
    let cp1 = make_checkpoint(checkpoint_doc(&away, 1, &cs::hash_doc(&cp0["checkpoint"]), &visit_world, who1.clone(), 1764300600), &visit_world);
    let wrong_host = make_checkpoint(checkpoint_doc(&away, 0, &cs::hash_doc(&away["away"]), &new_world, cs::content(&st), 1764300200), &new_world);
    let visit = make_visit(visit_doc(&away, &[cp0.clone(), cp1.clone()], &visit_world, who1, "home", 1764300700), &visit_world);
    let mut tampered_visit = visit.clone();
    tampered_visit["visit"]["changes"]["level"]["to"] = json!(60);
    let moved = host_sign_moved(&make_moved(moved_doc(&save, &mover.public_hex(), &new_world.public_hex(), 1764300800), &player, &mover), &new_world);
    let mut unsigned = moved.clone();
    unsigned["host_sig"] = json!("");
    json!({
        "format": "leyline-characters-v1-vectors",
        "about": "Ed25519 over context + \"\\n\" + canonical JSON (sorted keys, no spaces, no floats). Seeds are 32 bytes of the byte shown. The player's key for a world = the Passport world key (passport-v1-vectors.json) of root seed byte 1. Hashes are sha256 hex of canonical(document). The away record names the save it leaves from (save = hash of its `save` document); checkpoint 0 points at the away document, each next one at the one before; the visit record names checkpoint 0 (start) and the last (prev). char-moved needs host_sig by the new world's key to be whole.",
        "keys": {"root_seed_byte": 1, "home_world_seed_byte": 2, "visit_world_seed_byte": 3, "new_world_seed_byte": 4,
                 "contexts": {"char-save": cs::CTX_SAVE, "char-away": CTX_AWAY, "char-checkpoint": CTX_CHECKPOINT, "char-visit": CTX_VISIT, "char-moved": CTX_MOVED}},
        "cases": [
            {"name": "save", "kind": "char-save", "record": save, "expect": "ok"},
            {"name": "away-tampered-tier", "kind": "char-away", "record": tampered_away, "expect": "refused"},
            {"name": "away", "kind": "char-away", "record": away, "expect": "ok"},
            {"name": "checkpoint-0", "kind": "char-checkpoint", "record": cp0, "expect": "ok"},
            {"name": "checkpoint-1", "kind": "char-checkpoint", "record": cp1, "expect": "ok"},
            {"name": "checkpoint-by-another-world", "kind": "char-checkpoint", "record": wrong_host, "expect": "refused"},
            {"name": "visit", "kind": "char-visit", "record": visit, "expect": "ok"},
            {"name": "visit-tampered", "kind": "char-visit", "record": tampered_visit, "expect": "refused"},
            {"name": "moved", "kind": "char-moved", "record": moved, "expect": "ok"},
            {"name": "moved-without-the-new-world", "kind": "char-moved", "record": unsigned, "expect": "refused"},
        ]
    })
}

// ------------------------------------------------------------------------------------------------ the whole visit

#[test]
fn a_visit_round_trip_brings_xp_a_quest_and_an_item_home() {
    let w = two(Tier::Full, true, false);
    let (p, h) = sides(&w);
    let realm = offered(&p, &h);
    let home_realm = cs::newest(p.app, &w.id).unwrap()["save"]["world"].as_str().unwrap().to_string();
    let said = visit_go(p.app, &p.out, &p.env, &w.id, &key(2).public_hex(), &realm, 1_200).unwrap();
    assert!(said.contains("Tamsin"), "{said}");
    // the away lock: the home row is set aside, the index says away
    assert_eq!(w.home.row(7).unwrap().1, 0, "the home row is hidden from its login");
    assert!(is_away(p.app, &w.id));
    assert_eq!(pump(&p, &h, 1_300), vec!["visit-go: a visitor arrived", "visit-ok: a visit began"]);
    let hs = hosting_of(h.app, &w.id).unwrap();
    assert_eq!((hs.login.as_str(), hs.guid, hs.tier), (LOGIN, 50, Tier::Full), "the visiting row is on the visitor's world-key login");
    assert!(w.host.execs.borrow().iter().any(|s| s.contains(&format!("username = '{LOGIN}'")) && s.contains("SET flags = flags | 1")), "made on that login; its things bound to it");
    assert!(is_visiting_row(h.app, Kind::Single, 50));
    assert_eq!(view(h.app).hosting.len(), 1);
    // the visitor plays: two levels, a quest, an achievement, standing, a skill, a spell, an item, and gold
    w.host.play(50, |st| {
        st.level = 72;
        st.xp = 500;
        st.done.push(300);
        st.achievements.push((7, 1_700_100_000));
        st.rep = vec![(72, 3500, 17)];
        st.skills = vec![(43, 350, 350), (171, 310, 375)];
        st.spells.push(5000);
        st.items.push(Item { entry: 2589, count: 3, enchants: vec![], suffix: 0, place: "bags" });
        st.money = 9_000_000;
    });
    assert!(host_checkpoint(h.app, &h.env, &h.out, &w.id, 1_700).unwrap());
    assert!(!host_checkpoint(h.app, &h.env, &h.out, &w.id, 1_800).unwrap(), "nothing changed: no checkpoint");
    assert_eq!(pump(&p, &h, 1_700), vec!["visit-cp: kept a checkpoint"]);
    // Go home
    assert!(go_home(p.app, &p.out, &p.env, &w.id).unwrap().contains("send Tamsin home"));
    assert_eq!(pump(&p, &h, 2_000), vec!["visit-home: sent a visitor home", "visit-end: a visit came home"]);
    assert!(w.host.row(50).is_none(), "the visiting row is gone from the host's world");
    assert!(!is_visiting_row(h.app, Kind::Single, 50) && view(h.app).hosting.is_empty());
    // What came home
    let r = review_now(p.app, &p.env, &w.id).unwrap();
    assert!(r.ok && !r.lost, "{}", r.why);
    let ok: Vec<(&str, &str)> = r.lines.iter().filter(|l| l.ok).map(|l| (l.key.as_str(), l.text.as_str())).collect();
    assert_eq!(ok, vec![("achievements", "1 achievement"), ("level", "Level 70 → 72"), ("quests", "1 finished quest"), ("rep", "Standing with 1 faction"),
        ("skills", "1 skill went up"), ("spells", "1 new spell"), ("items", "1 item, by mail")]);
    assert!(r.lines.iter().all(|l| l.ok), "nothing refused: {:?}", r.lines);
    // accept some: everything but the spell
    let picks: Vec<String> = ["achievements", "level", "quests", "rep", "skills", "items"].iter().map(|s| s.to_string()).collect();
    let done = accept(p.app, &p.env, Some(&p.out), &w.id, &picks, 2_100).unwrap();
    assert!(done.contains("is home in Single player") && done.contains("mailbox"), "{done}");
    let sql = w.home.execs.borrow().last().unwrap().clone();
    assert!(sql.starts_with("START TRANSACTION;") && sql.trim_end().ends_with("COMMIT;"), "one transaction");
    assert!(sql.contains("SET account = deleteInfos_Account"), "the lock lifted in it");
    assert!(sql.contains("UPDATE characters SET level = GREATEST(level, 72), xp = 500 WHERE guid = 7;"));
    assert_eq!(tuples_of(&sql, "character_queststatus_rewarded"), vec![vec!["7", "300", "1"]]);
    assert_eq!(tuples_of(&sql, "character_achievement"), vec![vec!["7", "7", "1700100000"]]);
    assert_eq!(tuples_of(&sql, "character_reputation"), vec![vec!["7", "72", "3500", "17"]]);
    assert_eq!(tuples_of(&sql, "character_skills"), vec![vec!["7", "171", "310", "375"]]);
    assert!(tuples_of(&sql, "character_spell").is_empty(), "the spell wasn't picked");
    let items = tuples_of(&sql, "item_instance");
    assert_eq!(items.len(), 1);
    assert_eq!((items[0][1].as_str(), items[0][2].as_str(), items[0][5].as_str()), ("2589", "7", "3"));
    assert_eq!(tuples_of(&sql, "mail_items").len(), 1);
    assert!(tuples_of(&sql, "mail")[0].iter().rev().take(3).all(|x| x == "0"), "no gold, no cash on delivery");
    assert!(!sql.contains("money = ") && !sql.contains("9000000"), "gold never travels");
    // the home rows, and the save after the visit naming it
    let (st, acc) = w.home.row(7).unwrap();
    assert_eq!((acc, st.level, st.xp, st.money), (1, 72, 500, 5_000_000));
    assert!(st.done.contains(&300) && st.achievements.iter().any(|a| a.0 == 7));
    let saves = cs::saves(p.app, &w.id);
    assert_eq!(saves.len(), 2);
    cs::check_chain(&saves).unwrap();
    let a = away_of(p.app, &w.id).unwrap();
    assert_eq!(saves[1]["save"]["visit"].as_str().unwrap(), cs::hash_doc(&a.visit["visit"]), "the home chain names the visit it applied");
    assert_eq!(saves[1]["save"]["world"].as_str().unwrap(), home_realm);
    assert_eq!(saves[1]["save"]["who"]["level"], 72);
    assert!(!is_away(p.app, &w.id) && cs::load_index(p.app).chars[0].away.is_empty());
    // a visit comes home once
    assert!(accept(p.app, &p.env, None, &w.id, &picks, 2_200).unwrap_err().contains("came home already"));
    p.out.sent.borrow_mut().push((key(2).public_hex(), json!({"op": "visit-home", "char": w.id})));
    let again = pump(&p, &h, 2_300);
    assert!(again.iter().any(|s| s.starts_with("visit-end: ERR") && s.contains("closed")), "{again:?}");
}

#[test]
fn a_lost_connection_brings_home_what_the_checkpoints_prove_and_items_go_to_the_vault() {
    let w = two(Tier::Full, true, false);
    let (p, h) = sides(&w);
    let realm = offered(&p, &h);
    visit_go(p.app, &p.out, &p.env, &w.id, &key(2).public_hex(), &realm, 1_200).unwrap();
    pump(&p, &h, 1_300);
    w.host.play(50, |st| {
        st.level = 71;
        st.items.push(Item { entry: 2589, count: 2, enchants: vec![], suffix: 0, place: "bags" });
    });
    host_checkpoint(h.app, &h.env, &h.out, &w.id, 1_700).unwrap();
    pump(&p, &h, 1_700);
    // more play the player never hears of, then the connection is gone
    w.host.play(50, |st| st.level = 75);
    host_checkpoint(h.app, &h.env, &h.out, &w.id, 2_100).unwrap();
    h.out.sent.borrow_mut().clear();
    *p.out.up.borrow_mut() = false;
    assert!(go_home(p.app, &p.out, &p.env, &w.id).unwrap_err().contains("didn't answer"));
    let r = review_now(p.app, &p.env, &w.id).unwrap();
    assert!(r.ok && r.lost);
    assert_eq!(r.level, Some((71, 1200)), "what the checkpoints this PC holds prove");
    assert!(r.items.is_empty());
    assert_eq!(r.vault.len(), 1);
    assert!(r.vault[0].why.contains("connection was lost"));
    let picks: Vec<String> = r.lines.iter().filter(|l| l.ok).map(|l| l.key.clone()).collect();
    accept(p.app, &p.env, Some(&p.out), &w.id, &picks, 2_200).unwrap();
    let (st, acc) = w.home.row(7).unwrap();
    assert_eq!((acc, st.level), (1, 71), "the home copy, plus what was proved");
    assert_eq!(cs::load_index(p.app).vault.len(), 1, "the uncertain item waits in the vault");
    // the host's world ends the visit later (it stopped): its record finds the visit closed
    *p.out.up.borrow_mut() = true;
    host_end(h.app, &h.env, &h.out, &w.id, "stopped", 3_000).unwrap();
    assert!(w.host.row(50).is_none());
    let late = pump(&p, &h, 3_000);
    assert!(late.iter().any(|s| s.starts_with("visit-end: ERR") && s.contains("closed")), "{late:?}");
    assert_eq!(w.home.row(7).unwrap().0.level, 71, "nothing comes home twice");
}

#[test]
fn a_cheating_host_proposes_too_much_and_home_refuses() {
    let w = two(Tier::Full, true, false);
    let save = cs::newest(w.a.path(), &w.id).unwrap();
    let home = cs::my_player_key(&key(1), &save).unwrap();
    let visitor = key(41);
    let host = key(40);
    let away = make_away(away_doc(&save, &visitor.public_hex(), &host.public_hex(), Tier::Full, 5), &home, &visitor);
    let who0 = save["save"]["who"].clone();
    let cp0 = make_checkpoint(checkpoint_doc(&away, 0, &cs::hash_doc(&away["away"]), &host, who0.clone(), 6), &host);
    let mut rules = HomeRules { title: "Single player".into(), cap: 80, level: 70, xp: 0, ..Default::default() };
    for e in 3000..3020 {
        rules.items.insert(e, (1, 1, 0, String::new()));
    }
    // 13 new item stacks, all shown in its own end state: more than one visit brings
    let mut who = who0.clone();
    for e in 3000..3013 {
        who["items"].as_array_mut().unwrap().push(json!({"id": format!("stock-335a:item:{e}"), "n": 1, "at": "bags"}));
    }
    let v = make_visit(visit_doc(&away, &[cp0.clone()], &host, who.clone(), "home", 8), &host);
    let r = review(&away, &[cp0.clone()], Some(&v), &rules);
    assert!(r.ok);
    let items = r.lines.iter().find(|l| l.key == "items").unwrap();
    assert!(!items.ok && items.why.contains("more than one visit brings home (12)"), "{items:?}");
    assert!(r.items.is_empty());
    let sql = apply_sql(7, &r, &["items".to_string()], 9).unwrap();
    assert!(!sql.contains("item_instance"), "nothing of it is written");
    // items, gold and levels it made up: not in its own record of the character
    let mut d = visit_doc(&away, &[cp0.clone()], &host, who0.clone(), "home", 8);
    d["changes"] = json!({"items": [{"id": "stock-335a:item:3000", "n": 5}], "money": 1000000, "level": {"from": 70, "to": 80, "xp": 0}});
    let r = review(&away, &[cp0.clone()], Some(&make_visit(d, &host)), &rules);
    let refused: Vec<(&str, &str)> = r.lines.iter().filter(|l| !l.ok).map(|l| (l.key.as_str(), l.why.as_str())).collect();
    assert!(refused.contains(&("gold", "Gold never travels.")));
    assert!(refused.contains(&("items", "the visit itself doesn't show it")));
    assert!(refused.contains(&("level", "the visit itself doesn't show it")));
    assert!(r.lines.iter().all(|l| !l.ok) && r.why.contains("Nothing"));
    // a Story visit can't send levels home
    let story = make_away(away_doc(&save, &visitor.public_hex(), &host.public_hex(), Tier::Story, 5), &home, &visitor);
    let scp = make_checkpoint(checkpoint_doc(&story, 0, &cs::hash_doc(&story["away"]), &host, who0.clone(), 6), &host);
    let mut lv = who0.clone();
    lv["level"] = json!(75);
    let mut sd = visit_doc(&story, &[scp.clone()], &host, lv, "home", 8);
    sd["changes"]["level"] = json!({"from": 70, "to": 75, "xp": 0});
    let r = review(&story, &[scp.clone()], Some(&make_visit(sd, &host)), &rules);
    assert!(r.lines.iter().any(|l| l.key == "level" && !l.ok && l.why == "not part of a Story visit"));
    assert!(r.level.is_none());
    // signed by another world, starting elsewhere, or hiding a checkpoint: nothing at all
    let other = make_visit(visit_doc(&away, &[cp0.clone()], &key(42), who.clone(), "home", 8), &key(42));
    assert!(!review(&away, &[cp0.clone()], Some(&other), &rules).ok);
    let cp1 = make_checkpoint(checkpoint_doc(&away, 1, &cs::hash_doc(&cp0["checkpoint"]), &host, who.clone(), 7), &host);
    let hiding = make_visit(visit_doc(&away, &[cp0.clone()], &host, who0.clone(), "home", 8), &host);
    let r = review(&away, &[cp0.clone(), cp1.clone()], Some(&hiding), &rules);
    assert!(!r.ok && r.why.contains("leaves out checkpoints"));
}

#[test]
fn a_dupe_attempt_finds_the_character_away_everywhere() {
    let w = two(Tier::Adventure, true, true);
    let (p, h) = sides(&w);
    let realm = offered(&p, &h);
    let friend = key(2).public_hex();
    visit_go(p.app, &p.out, &p.env, &w.id, &friend, &realm, 1_200).unwrap();
    pump(&p, &h, 1_300);
    // the home copy can't be saved, visit again, move, or be brought anywhere while it is away
    let none = cs::make_saves_with(p.app, Kind::Single, &|s| w.home.query("acore_characters", s), &[7], &TestKeys { root: 1, world: 10 }, 1_400).unwrap();
    assert!(none.is_empty(), "no home save while away");
    w.home.rows.borrow_mut().get_mut(&7).unwrap().1 = 1; // even if the home row were made playable again by hand
    assert!(cs::make_saves_with(p.app, Kind::Single, &|s| w.home.query("acore_characters", s), &[7], &TestKeys { root: 1, world: 10 }, 1_400).unwrap().is_empty());
    w.home.rows.borrow_mut().get_mut(&7).unwrap().1 = 0;
    assert!(visit_go(p.app, &p.out, &p.env, &w.id, &friend, &realm, 1_500).unwrap_err().contains("away"));
    assert!(move_go(p.app, &p.out, &p.env, &w.id, &friend, &realm, 1_500).unwrap_err().contains("away"));
    assert!(not_away(p.app, &w.id).unwrap_err().contains("bring it home first"), "charsave preview/bring refuse it");
    // the same away record sent again: the host has the character already
    let a = away_of(p.app, &w.id).unwrap();
    send_sealed(&p.out, &friend, "visit-go", &w.id, 2, &json!({"away": a.away, "save": a.save})).unwrap();
    let r = pump(&p, &h, 1_600);
    assert!(r.contains(&"visit-go: refused a visit".to_string()), "{r:?}");
    assert!(r.iter().any(|s| s.starts_with("visit-no: ERR")), "the player's visit isn't called off by it: {r:?}");
    assert_eq!(away_of(p.app, &w.id).unwrap().status, "away");
    assert_eq!(w.host.rows.borrow().len(), 1, "one visiting row");
    // a checkpoint shown again, or from someone else, isn't taken
    let cp0 = away_of(p.app, &w.id).unwrap().cps[0].clone();
    cs::send_parts(&h.out, &key(1).public_hex(), "visit-cp", &w.id, 9, &pack(&cp0)).unwrap();
    assert!(pump(&p, &h, 1_700).iter().any(|s| s.contains("out of order")));
    // home, then a second "visit record" for the same visit with more in it
    go_home(p.app, &p.out, &p.env, &w.id).unwrap();
    pump(&p, &h, 1_800);
    accept(p.app, &p.env, None, &w.id, &[], 1_900).unwrap();
    let hs = hosting_of(h.app, &w.id).unwrap();
    let mut more = hs.visit["visit"].clone();
    more["changes"] = json!({"level": {"from": 70, "to": 80, "xp": 0}});
    let forged = make_visit(more, &key(20 + Kind::Single as u8));
    cs::send_parts(&h.out, &key(1).public_hex(), "visit-end", &w.id, 3, &pack(&forged)).unwrap();
    assert!(pump(&p, &h, 2_000).iter().any(|s| s.contains("closed")));
    assert_eq!(w.home.row(7).unwrap(), (tamsin(), 1), "accepting nothing leaves the home copy exactly as it was, playable again");
}

#[test]
fn a_refused_visit_puts_the_character_back_and_says_why() {
    let w = two(Tier::Story, true, false);
    let (p, mut h) = sides(&w);
    let realm = offered(&p, &h);
    h.env.running = None; // the friend's world stopped
    visit_go(p.app, &p.out, &p.env, &w.id, &key(2).public_hex(), &realm, 1_200).unwrap();
    assert_eq!(pump(&p, &h, 1_300), vec!["visit-go: refused a visit", "visit-no: a visit was refused"]);
    let a = view(p.app).away;
    assert_eq!((a[0].status.as_str(), a[0].why.as_str()), ("refused", "Your friend's world isn't running right now."));
    assert_eq!(w.home.row(7).unwrap().1, 1, "the home row is back");
    assert!(!is_away(p.app, &w.id));
    dismiss(p.app, &w.id).unwrap();
    assert!(view(p.app).away.is_empty());
    // no login on that world for this key: told to join first
    let mut w2 = two(Tier::Story, true, false);
    w2.host.login = None;
    let (p2, h2) = sides(&w2);
    let realm2 = offered(&p2, &h2);
    visit_go(p2.app, &p2.out, &p2.env, &w2.id, &key(2).public_hex(), &realm2, 1_200).unwrap();
    pump(&p2, &h2, 1_300);
    assert!(view(p2.app).away[0].why.starts_with("Join Single player once first"));
    // a world that doesn't take visitors offers nothing to visit
    let w3 = two(Tier::Story, false, false);
    let (p3, h3) = sides(&w3);
    ask_offers(&p3.out);
    pump(&p3, &h3, 1);
    assert!(view(p3.app).offers.is_empty());
}

#[test]
fn moving_onto_a_friends_world_makes_it_there_and_marks_it_moved_at_home() {
    let w = two(Tier::Story, false, true);
    let (p, h) = sides(&w);
    let realm = offered(&p, &h);
    let friend = key(2).public_hex();
    assert!(visit_go(p.app, &p.out, &p.env, &w.id, &friend, &realm, 1_200).unwrap_err().contains("doesn't take visitors"));
    move_go(p.app, &p.out, &p.env, &w.id, &friend, &realm, 1_200).unwrap();
    assert_eq!(pump(&p, &h, 1_300), vec!["move-go: a newcomer moved in", "move-ok: moved to a friend's world"]);
    // the host: a lasting row on the mover's login (not bound), the chain continued, the move signed
    let (st, acc) = w.host.row(50).unwrap();
    assert_eq!((st.name.as_str(), acc), ("Tamsin", 1));
    assert!(!w.host.execs.borrow().iter().any(|s| s.contains("SET flags = flags | 1")));
    assert_eq!(moves(h.app, &w.id).len(), 1);
    assert_eq!(cs::newest(h.app, &w.id).unwrap(), cs::newest(p.app, &w.id).unwrap(), "the save it left from is the first in the new world's line");
    let he = cs::load_index(h.app).chars.into_iter().find(|e| e.id == w.id).unwrap();
    assert_eq!((he.guid, he.mine, he.world.as_str()), (50, false, "single"), "the host's saves of it keep its id");
    // the player: moved, the old home row stays set aside, nothing more from the old home
    let e = cs::load_index(p.app).chars.into_iter().find(|e| e.id == w.id).unwrap();
    assert_eq!((e.moved.as_str(), e.world.as_str(), e.away.as_str()), (realm.as_str(), "", ""));
    assert_eq!(w.home.row(7).unwrap().1, 0);
    assert_eq!(view(p.app).away[0].status, "moved");
    assert!(not_away(p.app, &w.id).unwrap_err().contains("moved"));
    assert!(move_go(p.app, &p.out, &p.env, &w.id, &friend, &realm, 1_400).is_err());
    // the new world's next save (its key and the mover's) follows the chain on both PCs; the old home's doesn't
    let host = key(20 + Kind::Single as u8);
    let mover = crate::passport::world_identity(&key(1), &realm);
    let prev = cs::newest(p.app, &w.id).unwrap();
    let next = cs::make_record(cs::save_doc(&CharState { level: 71, ..tamsin() }, Some(&prev), &w.id, &realm, &mover.public_hex(), &host.public_hex(), 2_000), Some(&host), Some(&mover));
    assert!(cs::put_save(h.app, &next, false).unwrap());
    assert!(cs::put_save(p.app, &next, false).unwrap());
    let old = cs::my_player_key(&key(1), &prev).unwrap();
    let home_world = key(10 + Kind::Single as u8);
    let stale = cs::make_record(cs::save_doc(&tamsin(), Some(&prev), &w.id, &identity::peer_id(&home_world.public_key), &old.public_hex(), &home_world.public_hex(), 2_000), Some(&home_world), Some(&old));
    assert!(cs::put_save(p.app, &stale, true).is_err());
    // a second move of the same character onto that world is refused there
    let again = make_moved(moved_doc(&prev, &mover.public_hex(), &host.public_hex(), 3_000), &old, &mover);
    send_sealed(&p.out, &friend, "move-go", &w.id, 1, &json!({"moved": again, "save": prev})).unwrap();
    assert!(pump(&p, &h, 3_000).contains(&"move-go: refused a move".to_string()));
    assert_eq!(w.host.rows.borrow().len(), 1);
}
