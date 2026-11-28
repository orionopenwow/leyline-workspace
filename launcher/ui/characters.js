// Leyline: Characters (docs/SINGLE-PLAYER-ONE-CLICK.md), after the way a well-loved action game of 2000 kept them: a
// character of your own on this PC, and an online one on a shared realm, side by side, each one click from play.
//
// Two tabs:
//   * On this PC: each local world (Single player, the original world, Boss Rush: app.rs local_characters) and its
//     characters (read from the world that runs, the others as they were when they last ran). Play starts the right
//     world (set up once, started when stopped; another world running is said, with "Stop it and play") and enters
//     that character (world_play's pick: the game's own character select, signed in by itself). An empty world offers
//     Quick start (the Single player page).
//     Each character also shows its last backup (a signed save, host/charsave.rs) and which friends hold a sealed
//     copy; each world has Back up now; Bring to another world picks a world, previews what comes, what goes to the
//     vault and what stays, then brings it (chars_saves, chars_backup_now, chars_bring_preview, chars_bring).
//     Visits (host/visits.rs): "Visit a friend's world" under a character picks one of friends' worlds that take
//     visitors, says what its tier brings home, and goes (or moves there for good); while away a line with Go home;
//     back, "What came home" to accept all or some. Your worlds' rules for visitors and the visitors here sit below
//     (visits_view, visits_ask, visit_go, visit_home, visit_review, visit_accept, visit_dismiss, visits_rule,
//     visits_send_home).
//   * Online: the official realm. Its characters live on the realm; the ones this PC's game folders played there are
//     listed by name (online_characters: the game's own settings folders, nothing else is read). Play joins the realm
//     as its card on the Realms page does (sign-in first).
// Loaded after app.js and vanilla.js (window.LeylineWorlds).
"use strict";
(() => {
  const call = window.__TAURI__ && window.__TAURI__.core
    ? window.__TAURI__.core.invoke
    : async () => { throw "This is a preview page: open it in the Leyline app."; };
  const oops = (e, fb) => (window.LeylineFriendly ? window.LeylineFriendly(e, fb) : (typeof e === "string" ? e : fb || "Something went wrong. Try again."));
  const mk = (tag, cls, text) => { const e = document.createElement(tag); if (cls) e.className = cls; if (text !== undefined) e.textContent = text; return e; };
  const btn = (label, cls, on, id) => { const b = mk("button", cls || "btn small", label); b.type = "button"; if (id) b.id = id; if (on) b.addEventListener("click", on); return b; };
  const byId = (id) => document.getElementById(id);
  const nav = (id) => { if (window.LeylineNav) window.LeylineNav.show(id); };
  const page = byId("page-characters");
  const root = byId("ch");
  if (!page || !root) return;
  const store = { get: (k) => { try { return localStorage.getItem(k); } catch (_) { return null; } },
    set: (k, v) => { try { localStorage.setItem(k, v); } catch (_) { /* private window */ } } };

  // TODO(owner): the page's words
  const LOCAL_LABEL = "On this PC: just you (and friends you invite)";
  const ONLINE_LABEL = "Online: a shared realm";
  let tab = store.get("leyline.chars.tab") === "online" ? "online" : "local";
  let worlds = null;     // local_characters
  let online = null;     // online_characters
  let busy = null;       // "<kind>:<name>" being started
  let ask = null;        // { kind, name, other }
  let job = null;
  let line = ["", ""];
  let saves = null;      // chars_saves
  let bring = null;      // { id, name, from, to, plan, busy }
  let visits = null;     // visits_view
  let visit = null;      // { id, name, pick: "<friend>|<realm>", move, busy }
  let review = null;     // { id, r, picks: Set, busy }

  const W = () => window.LeylineWorlds || null;
  function say(text, kind) { line = [text || "", kind || ""]; const s = byId("ch-status"); if (s) { s.textContent = line[0]; s.className = "status ch-status" + (line[1] ? " " + line[1] : ""); } }
  const played = (secs) => { const h = Math.floor((secs || 0) / 3600); const m = Math.floor(((secs || 0) % 3600) / 60); return h ? `${h} h ${m} min played` : m ? `${m} min played` : "new"; };

  async function read() {
    try { worlds = await call("local_characters"); } catch (_) { worlds = worlds || []; }
    try { online = await call("online_characters"); } catch (_) { online = online || { realm: "", chars: [] }; }
    try { saves = await call("chars_saves"); } catch (_) { saves = saves || { chars: [] }; }
    try { visits = await call("visits_view"); } catch (_) { visits = visits || { away: [], offers: [], hosting: [], rules: {} }; }
    paint();
  }

  async function play(kind, name, stopOther) {
    const w = W();
    if (!w || busy) return;
    ask = null;
    busy = `${kind}:${name || ""}`;
    paint();
    try {
      const r = await w.run(kind, { pick: name || null, stopOther, say: (t, k) => say(t, k), job: (p) => { job = p; paint(); } });
      const [t, k] = w.played(r, w.WORLDS[kind].title);
      say(name && r && r.auto !== false ? `${r.hero ? "Logged in with your Hero Key. " : ""}Taking ${name} into ${w.WORLDS[kind].title}…` : t, k);
    } catch (e) {
      if (e && e.other) { ask = { kind, name, other: e.other }; say(""); }
      else if (e && e.docker) say("The Built-in engine is made for Windows PCs for now: on this PC, Single player runs in Docker (its page).", "warn");
      else if (e && e.folder) say("Add your game folder first (Game folders): your worlds read their maps from it once.", "warn");
      else say(oops(e, "That world didn't start. Try again."), "bad");
    }
    job = null;
    busy = null;
    read();
  }

  function playOnline(b) {
    const A = window.LeylineApp;
    const r = A && A.realms ? (A.realms() || []).find((x) => x.official) : null;
    if (r && A.playRealm) { A.playRealm(r, b); return; }
    nav("realms");
  }

  const ago = (t) => {
    const s = Math.max(0, Math.floor(Date.now() / 1000) - (t || 0));
    if (s < 90) return "just now";
    if (s < 5400) return `${Math.round(s / 60)} min ago`;
    if (s < 172800) return `${Math.round(s / 3600)} h ago`;
    return `${Math.round(s / 86400)} days ago`;
  };
  const saveOf = (kind, name) => ((saves && saves.chars) || []).find((x) => x.world === kind && x.name === name) || null;
  // the worlds a character can be brought into (Boss Rush's heroes are its own)
  const TAKES = [["single", "Single player"], ["vanilla", "Original world"]];
  function backupLine(sv) {
    if (!sv) return "Not backed up yet.";
    const who = sv.holders && sv.holders.length ? ` · copies with ${sv.holders.join(", ")}` : "";
    return `Backed up ${ago(sv.made)}${who}`;
  }

  async function backUp(kind) {
    say("Backing up…");
    try { say(await call("chars_backup_now", { kind }), "ok"); } catch (e) { say(oops(e, "That didn't work. Try again."), "bad"); }
    read();
  }

  function openBring(sv, from) {
    const to = TAKES.find(([k]) => k !== from && (worlds || []).some((w) => w.kind === k && w.set_up));
    bring = { id: sv.id, name: sv.name, from, to: to ? to[0] : "", plan: null, busy: false };
    say("");
    paint();
  }

  async function previewBring() {
    if (!bring || !bring.to) return;
    bring.busy = true; bring.plan = null; paint();
    try { bring.plan = await call("chars_bring_preview", { id: bring.id, to: bring.to }); }
    catch (e) { say(oops(e, "That world couldn't be read. Try again."), "bad"); }
    if (bring) bring.busy = false;
    paint();
  }

  async function doBring() {
    if (!bring || !bring.plan || !bring.plan.ok) return;
    bring.busy = true; paint();
    try { say(await call("chars_bring", { id: bring.id, to: bring.to }), "ok"); bring = null; }
    catch (e) { say(oops(e, "Nothing was brought. Try again."), "bad"); if (bring) bring.busy = false; }
    read();
  }

  function bringPanel() {
    const b = mk("div", "sv-other ch-bring");
    b.id = "ch-bring";
    b.append(mk("p", "sp-line", `Bring ${bring.name} to another world`));
    const choices = TAKES.filter(([k]) => k !== bring.from && (worlds || []).some((w) => w.kind === k && w.set_up));
    if (!choices.length) {
      b.append(mk("p", "ch-fine", "Set up another world first (Single player or the original world)."));
      const r = mk("div", "sp-row");
      r.append(btn("Close", "btn small", () => { bring = null; paint(); }, "ch-bring-close"));
      b.append(r);
      return b;
    }
    const sel = mk("select", "ch-bring-to");
    sel.id = "ch-bring-to";
    sel.setAttribute("aria-label", "Bring to");
    for (const [k, t] of choices) { const o = mk("option", "", t); o.value = k; if (k === bring.to) o.selected = true; sel.append(o); }
    sel.addEventListener("change", () => { bring.to = sel.value; bring.plan = null; paint(); });
    b.append(sel);
    const p = bring.plan;
    if (p && !p.ok) b.append(mk("p", "ch-fine bad", p.why));
    if (p && p.ok) {
      const list = (title, items, id) => {
        const box = mk("div", "ch-bring-list");
        box.id = id;
        box.append(mk("b", "", title));
        const ul = mk("ul", "");
        for (const x of items) ul.append(mk("li", "", x));
        if (!items.length) ul.append(mk("li", "", "Nothing."));
        box.append(ul);
        return box;
      };
      b.append(list("What comes", p.comes, "ch-bring-comes"));
      b.append(list("Goes to your vault (kept for a world that has it)", p.vault.map((v) => `${v.id.replace(/^[^:]+:item:/, "Item ")}${v.n > 1 ? ` ×${v.n}` : ""}: ${v.why}`), "ch-bring-vault"));
      b.append(list("Stays behind", p.stays, "ch-bring-stays"));
    }
    const r = mk("div", "sp-row");
    if (p && p.ok) r.append(btn(bring.busy ? "Bringing…" : "Bring", "btn small primary", doBring, "ch-bring-go"));
    else r.append(btn(bring.busy ? "Looking…" : "See what comes", "btn small primary", previewBring, "ch-bring-look"));
    r.append(btn("Not now", "btn small", () => { bring = null; paint(); }, "ch-bring-close"));
    for (const x of r.querySelectorAll("button")) if (bring.busy && x.id !== "ch-bring-close") x.disabled = true;
    b.append(r);
    b.append(mk("p", "ch-fine", "Gold never travels, and items can't be sent between worlds. The world is backed up first, and both worlds must be stopped."));
    return b;
  }

  function charCard(w, c) {
    const card = mk("li", "ch-card " + (c.side || ""));
    card.dataset.name = c.name;
    const t = mk("div", "ch-card-t");
    t.append(mk("b", "", c.name), mk("span", "ch-fine", `Level ${c.level} ${c.race_label} ${c.class_label}`.replace(/\s+/g, " ").trim()), mk("span", "ch-fine", played(c.played)));
    const sv = saveOf(w.kind, c.name);
    const bl = mk("span", "ch-fine ch-backup", backupLine(sv));
    t.append(bl);
    if (sv && w.kind !== "bossrush") {
      const mv = btn("Bring to another world", "linkish ch-bring-open", () => openBring(sv, w.kind));
      mv.setAttribute("aria-label", `Bring ${c.name} to another world`);
      t.append(mv);
      const vi = btn("Visit a friend's world", "linkish ch-visit-open", () => openVisit(sv));
      vi.setAttribute("aria-label", `Take ${c.name} to a friend's world`);
      t.append(vi);
    }
    const key = `${w.kind}:${c.name}`;
    const go = btn(busy === key ? "Starting…" : "Play", "btn small primary", () => play(w.kind, c.name, false));
    go.disabled = !!busy || !w.supported;
    go.setAttribute("aria-label", `Play ${c.name}`);
    card.append(t, go);
    return card;
  }

  function worldBlock(w) {
    const sec = mk("section", "ch-world");
    sec.id = `ch-world-${w.kind}`;
    sec.dataset.kind = w.kind;
    const head = mk("div", "ch-world-h");
    const state = !w.set_up ? ["", "Not set up"] : w.running ? ["ok", "Running"] : ["warn", "Stopped"];
    const chip = mk("span", "sp-dock " + state[0], state[1]);
    head.append(mk("h3", "", w.title), chip);
    sec.append(head);
    if (!w.set_up) {
      sec.append(mk("p", "ch-fine", w.supported ? "Not on this PC yet." : "The Built-in engine is made for Windows PCs for now."));
      const r = mk("div", "sp-row");
      r.append(btn(w.kind === "bossrush" ? "Open Boss Rush" : "Set it up", "btn small", () => nav(w.kind === "bossrush" ? "bossrush" : "single")));
      sec.append(r);
      return sec;
    }
    if (!w.chars.length) {
      sec.append(mk("p", "ch-fine", w.kind === "bossrush" ? "No heroes yet: pick a fight on the Boss Rush page." : "No characters yet."));
      const r = mk("div", "sp-row");
      if (w.kind === "bossrush") r.append(btn("Pick a fight", "btn small", () => nav("bossrush")));
      else {
        r.append(btn("Play", "btn small primary", () => play(w.kind, null, false)), btn("Quick start", "btn small", () => nav("single")));
      }
      sec.append(r);
      return sec;
    }
    const ul = mk("ul", "ch-list");
    for (const c of w.chars) ul.append(charCard(w, c));
    sec.append(ul);
    if (!w.live && w.at) sec.append(mk("p", "ch-fine", "As they were when this world last ran."));
    const br = mk("div", "sp-row");
    br.append(btn("Back up now", "btn small", () => backUp(w.kind), `ch-backup-${w.kind}`));
    sec.append(br);
    return sec;
  }

  function localPane() {
    const box = mk("div", "ch-pane");
    box.id = "ch-pane-local";
    box.append(mk("p", "ch-lede", LOCAL_LABEL));
    box.append(mk("p", "ch-fine", "Each world keeps its own characters on this PC. One world runs at a time; your characters are saved when it stops."));
    if (ask) {
      const o = mk("div", "sv-other");
      o.id = "ch-other";
      const t = W() ? W().WORLDS[ask.kind].title : ask.kind;
      o.append(mk("p", "sp-line", `${ask.other.title} is running on this PC, and one world runs at a time. Stop it (its characters are saved) and play ${ask.name || t}?`));
      const r = mk("div", "sp-row");
      r.append(btn(`Stop ${ask.other.title} and play`, "btn small primary", () => play(ask.kind, ask.name, true), "ch-other-go"), btn("Not now", "btn small", () => { ask = null; paint(); }));
      o.append(r);
      box.append(o);
    }
    if (job) {
      const p = mk("p", "ch-fine ch-job", `${job.step || "Getting ready"} · step ${Math.max(1, job.n || 1)} of ${job.of || 7}${typeof job.pct === "number" ? ` · ${job.pct}%` : ""}`);
      p.id = "ch-job";
      box.append(p);
    }
    if (bring) box.append(bringPanel());
    const aw = awayBlock();
    if (aw) box.append(aw);
    if (review) box.append(reviewPanel());
    if (visit) box.append(visitPanel());
    if (!worlds) { box.append(mk("p", "ch-fine", "Reading your worlds…")); return box; }
    for (const w of worlds) box.append(worldBlock(w));
    box.append(backupsBlock());
    box.append(visitorsBlock());
    return box;
  }

  // characters brought back from friends' sealed copies (not in a world on this PC yet), and asking for them
  function backupsBlock() {
    const sec = mk("section", "ch-world");
    sec.id = "ch-world-backups";
    const head = mk("div", "ch-world-h");
    head.append(mk("h3", "", "Your backups"));
    sec.append(head);
    const loose = ((saves && saves.chars) || []).filter((x) => !x.world);
    if (loose.length) {
      const ul = mk("ul", "ch-list");
      for (const x of loose) {
        const li = mk("li", "ch-card");
        li.dataset.name = x.name;
        const t = mk("div", "ch-card-t");
        t.append(mk("b", "", x.name), mk("span", "ch-fine", `Saved ${ago(x.made)}, from a friend's copy`));
        const go = btn("Bring to a world", "btn small primary", () => openBring(x, ""));
        go.setAttribute("aria-label", `Bring ${x.name} to a world`);
        li.append(t, go);
        ul.append(li);
      }
      sec.append(ul);
    } else sec.append(mk("p", "ch-fine", "Each character is saved and signed when its world stops, and every 30 minutes while it runs. A sealed copy goes to friends you play with: they can't open it."));
    const r = mk("div", "sp-row");
    r.append(btn("Get my characters back from friends", "btn small", async () => {
      try { say(await call("chars_ask_back"), "ok"); } catch (e) { say(oops(e, "That didn't work. Try again."), "bad"); }
      setTimeout(read, 4000);
    }, "ch-ask-back"));
    sec.append(r);
    return sec;
  }

  // ---- visits (host/visits.rs)
  const TIER = {
    story: "Story: only achievements come home.",
    adventure: "Adventure: levels, XP, finished quests, standing, skills and new spells come home.",
    full: "Full: all of that, and a few items a visit, if your home world has them.",
  };
  const TIER_NAME = { story: "Story", adventure: "Adventure", full: "Full" };
  const offersOf = (move) => ((visits && visits.offers) || []).filter((o) => (move ? o.newcomers : o.visitors));

  async function openVisit(sv) {
    visit = { id: sv.id, name: sv.name, pick: "", move: false, busy: false };
    say("");
    paint();
    try { await call("visits_ask"); } catch (e) { say(oops(e, "Your friends couldn't be asked."), "warn"); }
    setTimeout(read, 2500);
  }

  async function goVisit() {
    if (!visit || !visit.pick) return;
    const [friend, realm] = visit.pick.split("|");
    visit.busy = true; paint();
    try { say(await call("visit_go", { id: visit.id, friend, realm, moveForGood: !!visit.move }), "ok"); visit = null; }
    catch (e) { say(oops(e, "That didn't work. Try again."), "bad"); if (visit) visit.busy = false; }
    read();
  }

  function visitPanel() {
    const b = mk("div", "sv-other ch-visit");
    b.id = "ch-visit";
    b.append(mk("p", "sp-line", visit.move ? `Move ${visit.name} to a friend's world for good` : `Take ${visit.name} to a friend's world`));
    const list = offersOf(visit.move);
    if (!list.length) {
      b.append(mk("p", "ch-fine", visit.move
        ? "No friend's world takes newcomers right now. A friend turns it on under Characters, on their PC."
        : "No friend's world takes visitors right now. A friend turns on “Accept visitors' characters” under Characters, on their PC."));
    } else {
      if (!list.some((o) => `${o.friend}|${o.realm}` === visit.pick)) visit.pick = `${list[0].friend}|${list[0].realm}`;
      const sel = mk("select", "ch-visit-to");
      sel.id = "ch-visit-to";
      sel.setAttribute("aria-label", "Friend's world");
      for (const o of list) {
        const opt = mk("option", "", `${o.friend_name || "A friend"}: ${o.title}${o.running ? "" : " (not running now)"}`);
        opt.value = `${o.friend}|${o.realm}`;
        if (opt.value === visit.pick) opt.selected = true;
        sel.append(opt);
      }
      sel.addEventListener("change", () => { visit.pick = sel.value; paint(); });
      b.append(sel);
      const o = list.find((x) => `${x.friend}|${x.realm}` === visit.pick);
      const pv = mk("div", "ch-bring-list");
      pv.id = "ch-visit-preview";
      if (visit.move) {
        pv.append(mk("p", "ch-fine", `${visit.name} lives on ${o.friend_name || "your friend"}'s ${o.title} from now on, up to level ${o.cap}. Items it doesn't have go to your vault; gold stays behind.`));
      } else {
        pv.append(mk("b", "", `${TIER_NAME[o.tier] || o.tier} visit`));
        pv.append(mk("p", "ch-fine", TIER[o.tier] || ""));
        pv.append(mk("p", "ch-fine", `Up to level ${o.cap} there. Gold never comes home. ${visit.name} waits at home, set aside, until it's back.`));
      }
      b.append(pv);
    }
    if ((visits && visits.offers || []).some((o) => o.newcomers)) {
      const lab = mk("label", "ch-fine");
      const cb = mk("input");
      cb.type = "checkbox"; cb.id = "ch-visit-move"; cb.checked = !!visit.move;
      cb.addEventListener("change", () => { visit.move = cb.checked; visit.pick = ""; paint(); });
      lab.append(cb, document.createTextNode(" Move there for good"));
      b.append(lab);
    }
    const r = mk("div", "sp-row");
    if (list.length) {
      const go = btn(visit.busy ? "Going…" : visit.move ? "Move" : "Go", "btn small primary", goVisit, "ch-visit-go");
      go.disabled = visit.busy;
      r.append(go);
    } else r.append(btn("Ask again", "btn small", () => openVisit(visit), "ch-visit-ask"));
    r.append(btn("Not now", "btn small", () => { visit = null; paint(); }, "ch-visit-close"));
    b.append(r);
    return b;
  }

  async function goHome(a) {
    try { say(await call("visit_home", { id: a.id }), "ok"); }
    catch (e) { say(oops(e, "Your friend's world didn't answer."), "warn"); }
    read();
    setTimeout(read, 3000);
  }

  async function openReview(a) {
    try {
      const r = await call("visit_review", { id: a.id });
      review = { id: a.id, r, picks: new Set(r.lines.filter((l) => l.ok).map((l) => l.key)), busy: false };
    } catch (e) { say(oops(e, "That couldn't be read. Try again."), "bad"); }
    paint();
  }

  async function acceptReview() {
    if (!review) return;
    review.busy = true; paint();
    try { say(await call("visit_accept", { id: review.id, picks: [...review.picks] }), "ok"); review = null; }
    catch (e) { say(oops(e, "Nothing changed. Try again."), "bad"); if (review) review.busy = false; }
    read();
  }

  function reviewPanel() {
    const r = review.r;
    const b = mk("div", "sv-other ch-review");
    b.id = "ch-review";
    b.append(mk("p", "sp-line", `What came home with ${r.name}`));
    if (!r.ok) {
      b.append(mk("p", "ch-fine bad", r.why));
    } else {
      if (r.lost) b.append(mk("p", "ch-fine warn", "Your friend's world didn't answer: this is what its signed checkpoints prove. Items wait in your vault."));
      if (r.why) b.append(mk("p", "ch-fine", r.why));
      const ul = mk("ul", "ch-review-lines");
      for (const l of r.lines) {
        const li = mk("li", l.ok ? "ok" : "no");
        li.dataset.key = l.key;
        if (l.ok) {
          const lab = mk("label", "");
          const cb = mk("input");
          cb.type = "checkbox"; cb.checked = review.picks.has(l.key);
          cb.setAttribute("aria-label", l.text);
          cb.addEventListener("change", () => { if (cb.checked) review.picks.add(l.key); else review.picks.delete(l.key); });
          lab.append(cb, document.createTextNode(" " + l.text));
          li.append(lab);
        } else li.append(mk("span", "ch-fine", `${l.text}: ${l.why}`));
        ul.append(li);
      }
      b.append(ul);
    }
    const row = mk("div", "sp-row");
    if (r.ok) {
      const go = btn(review.busy ? "Bringing…" : "Bring it home", "btn small primary", acceptReview, "ch-review-go");
      go.disabled = review.busy;
      row.append(go);
    }
    row.append(btn("Not now", "btn small", () => { review = null; paint(); }, "ch-review-close"));
    b.append(row);
    b.append(mk("p", "ch-fine", "Untick what you don't want. Gold never comes home, and nothing can come home twice."));
    return b;
  }

  function awayBlock() {
    const list = (visits && visits.away) || [];
    if (!list.length) return null;
    const sec = mk("section", "ch-world ch-away");
    sec.id = "ch-away";
    const ul = mk("ul", "ch-list");
    for (const a of list) {
      const li = mk("li", "ch-card");
      li.dataset.id = a.id;
      const t = mk("div", "ch-card-t");
      const r = mk("div", "sp-row");
      const where = `${a.friend}'s ${a.world || "world"}`;
      if (a.status === "asked") {
        t.append(mk("b", "", a.name), mk("span", "ch-fine", a.moving ? `Moving to ${where}…` : `On the way to ${where}…`));
        if (!a.moving) r.append(btn("Call it off", "btn small", () => goHome(a), `ch-visit-home-${a.id}`));
      } else if (a.status === "away") {
        t.append(mk("b", "", a.name), mk("span", "ch-fine", `Visiting ${where} · ${TIER_NAME[a.tier] || a.tier}`));
        r.append(btn("Go home", "btn small primary", () => goHome(a), `ch-visit-home-${a.id}`));
        r.append(btn("Bring home what was saved", "linkish", () => openReview(a), `ch-visit-lost-${a.id}`));
      } else if (a.status === "back") {
        t.append(mk("b", "", a.name), mk("span", "ch-fine", `Back from ${where}.`));
        r.append(btn("See what came home", "btn small primary", () => openReview(a), `ch-visit-review-${a.id}`));
      } else {
        t.append(mk("b", "", a.name), mk("span", "ch-fine", a.status === "moved" ? `Lives on ${where} now.` : `${where} didn't take it${a.why ? `: ${a.why}` : "."}`));
        r.append(btn("OK", "btn small", async () => { try { await call("visit_dismiss", { id: a.id }); } catch (_) { /* fine */ } read(); }, `ch-visit-ok-${a.id}`));
      }
      li.append(t, r);
      ul.append(li);
    }
    sec.append(ul);
    return sec;
  }

  async function setRule(kind, patch) {
    const cur = Object.assign({ visitors: false, tier: "story", newcomers: false }, ((visits && visits.rules) || {})[kind] || {}, patch);
    try { await call("visits_rule", { kind, visitors: !!cur.visitors, tier: cur.tier, newcomers: !!cur.newcomers }); say("Saved.", "ok"); }
    catch (e) { say(oops(e, "That didn't save. Try again."), "bad"); }
    read();
  }

  // your worlds' rules for friends' characters, and the visitors on them now
  function visitorsBlock() {
    const sec = mk("section", "ch-world");
    sec.id = "ch-world-visitors";
    const head = mk("div", "ch-world-h");
    head.append(mk("h3", "", "Friends' characters on your worlds"));
    sec.append(head);
    const rules = (visits && visits.rules) || {};
    const mine = TAKES.filter(([k]) => (worlds || []).some((w) => w.kind === k && w.set_up));
    if (!mine.length) sec.append(mk("p", "ch-fine", "Set up Single player or the original world first."));
    for (const [k, title] of mine) {
      const rule = Object.assign({ visitors: false, tier: "story", newcomers: false }, rules[k] || {});
      const box = mk("div", "ch-vis-rule");
      box.dataset.kind = k;
      box.append(mk("b", "", title));
      const l1 = mk("label", "ch-fine");
      const c1 = mk("input"); c1.type = "checkbox"; c1.id = `ch-vis-${k}`; c1.checked = rule.visitors;
      c1.addEventListener("change", () => setRule(k, { visitors: c1.checked }));
      l1.append(c1, document.createTextNode(" Accept visitors' characters"));
      const sel = mk("select", "");
      sel.id = `ch-vis-tier-${k}`;
      sel.setAttribute("aria-label", `What visitors take home from ${title}`);
      for (const t of ["story", "adventure", "full"]) { const o = mk("option", "", TIER[t]); o.value = t; if (t === rule.tier) o.selected = true; sel.append(o); }
      sel.disabled = !rule.visitors;
      sel.addEventListener("change", () => setRule(k, { tier: sel.value }));
      const l2 = mk("label", "ch-fine");
      const c2 = mk("input"); c2.type = "checkbox"; c2.id = `ch-new-${k}`; c2.checked = rule.newcomers;
      c2.addEventListener("change", () => setRule(k, { newcomers: c2.checked }));
      l2.append(c2, document.createTextNode(" Friends can move a character here for good"));
      box.append(l1, sel, l2);
      sec.append(box);
    }
    const here = (visits && visits.hosting) || [];
    if (here.length) {
      const ul = mk("ul", "ch-list");
      ul.id = "ch-visitors";
      for (const h of here) {
        const li = mk("li", "ch-card");
        li.dataset.id = h.id;
        const t = mk("div", "ch-card-t");
        t.append(mk("b", "", h.name), mk("span", "ch-fine", `Visiting ${h.world} since ${ago(h.since)} · ${TIER_NAME[h.tier] || h.tier}`));
        const go = btn("Send home", "btn small", async () => {
          try { say(await call("visits_send_home", { id: h.id }), "ok"); } catch (e) { say(oops(e, "That didn't work. Try again."), "bad"); }
          read();
        }, `ch-send-home-${h.id}`);
        li.append(t, go);
        ul.append(li);
      }
      sec.append(ul);
    } else if (mine.length) sec.append(mk("p", "ch-fine", "No visitors right now. A visitor's character is set aside at their home while it is here, and goes home when they say, or when your world stops."));
    return sec;
  }

  function onlinePane() {
    const box = mk("div", "ch-pane");
    box.id = "ch-pane-online";
    box.append(mk("p", "ch-lede", ONLINE_LABEL));
    const sec = mk("section", "ch-world");
    sec.id = "ch-world-online";
    const head = mk("div", "ch-world-h");
    const realm = (online && online.realm) || "The official realm";
    head.append(mk("h3", "", realm), mk("span", "sp-dock ok", "Online"));
    sec.append(head, mk("p", "ch-fine", "Your characters there live on the realm, shared with everyone who plays it. You pick one at character select after you log in."));
    const chars = (online && online.chars) || [];
    if (chars.length) {
      const ul = mk("ul", "ch-list");
      for (const c of chars) {
        const li = mk("li", "ch-card");
        li.dataset.name = c.name;
        const t = mk("div", "ch-card-t");
        t.append(mk("b", "", c.name), mk("span", "ch-fine", "Played from this PC"));
        const go = btn("Play", "btn small primary", (ev) => playOnline(ev.currentTarget));
        go.setAttribute("aria-label", `Play ${c.name} on ${realm}`);
        li.append(t, go);
        ul.append(li);
      }
      sec.append(ul);
    } else sec.append(mk("p", "ch-fine", "None played from this PC yet."));
    const r = mk("div", "sp-row");
    r.append(btn(`Play on ${realm}`, "btn small primary", (ev) => playOnline(ev.currentTarget), "ch-online-play"));
    sec.append(r);
    box.append(sec);
    return box;
  }

  function paint() {
    const head = mk("div", "ch-head");
    head.append(mk("h2", "", "Characters"));
    const tabs = mk("div", "page-tabs");
    tabs.setAttribute("role", "tablist");
    tabs.setAttribute("aria-label", "Characters");
    // lite (lite.js): the official realm is gone, so only this PC's worlds
    const lite = !!(window.LeylineLite && window.LeylineLite.lite);
    if (lite) tab = "local";
    for (const [id, label] of (lite ? [["local", "On this PC"]] : [["local", "On this PC"], ["online", "Online"]])) {
      const t = btn(label, "page-tab", () => { tab = id; store.set("leyline.chars.tab", id); paint(); }, `ch-tab-${id}`);
      t.setAttribute("role", "tab");
      t.setAttribute("aria-selected", String(tab === id));
      tabs.append(t);
    }
    head.append(tabs);
    const s = mk("p", "status ch-status" + (line[1] ? " " + line[1] : ""), line[0]);
    s.id = "ch-status";
    s.setAttribute("role", "status");
    root.replaceChildren(head, tab === "local" ? localPane() : onlinePane(), s);
  }

  document.addEventListener("leyline:page", (e) => { if (e.detail && e.detail.page === "characters") read(); });
  window.LeylineCharacters = { read, play, backUp, tab: () => tab };
  paint();
  if (page.classList.contains("on")) read();
})();
