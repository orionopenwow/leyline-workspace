// Leyline: List this world (p2p/worldlist.rs; docs/leyline/host-for-friends.md "List your world").
//
//   1. The world card's switch (worlds.js asks switchFor(kind) for a running world): off by default; on lists the
//      world on the Leyline network while it runs (world_set_listed, kept per world), with the player's own region
//      and the world's tags (world_listing_details). The "i" opens the detail. "Copy the listing for the website"
//      copies the signed record (world_listing_record) for the site's hand-kept list.
//   2. The Realms page's listed worlds (app.js rows of type "pw" from realms_list's `listed`, already in their fair
//      order): a card each with players, rules, "Hosted by a player", Join (listed_world_join: by the host's key, no
//      invite) and Report (listed_world_report: hidden for you at once; "also tell the council" adds a signed report).
//
// Every core answer is shown with textContent. Loaded after worlds.js.
"use strict";
(() => {
  const call = window.__TAURI__ && window.__TAURI__.core
    ? window.__TAURI__.core.invoke
    : async () => { throw "This is a preview page: open it in the Leyline app."; };
  const oops = (e, fb) => (window.LeylineFriendly ? window.LeylineFriendly(e, fb) : (typeof e === "string" ? e : fb || "Something went wrong. Try again."));
  const mk = (tag, cls, text) => { const e = document.createElement(tag); if (cls) e.className = cls; if (text !== undefined) e.textContent = text; return e; };
  const btn = (label, cls, on, id) => { const b = mk("button", cls || "btn small", label); b.type = "button"; if (id) b.id = id; if (on) b.addEventListener("click", on); return b; };
  const REGION = { "na-east": "North America (east)", "na-west": "North America (west)", sa: "South America", eu: "Europe", africa: "Africa",
    me: "Middle East", asia: "Asia", oce: "Oceania" };
  const TAG = { blizzlike: "Classic rules", boosted: "Faster levelling", custom: "Custom", pvp: "PvP", rp: "Roleplay", hangout: "Hangout", bots: "Bots" };
  const TEMPLATE = { single: "Your own world", vanilla: "The original world", bossrush: "Boss Rush" };
  const WORLD_BUILD = "3.3.5a";
  let listed = [];   // the Realms page's listed worlds as last shown

  // ---------------------------------------------------------------- 1. the world card's switch
  function switchFor(kind) {
    const box = mk("div", "wl-box");
    box.id = "wl-box";
    const row = mk("label", "wl-row");
    const input = mk("input");
    input.type = "checkbox";
    input.id = "wl-switch";
    input.setAttribute("role", "switch");
    input.disabled = true;
    row.append(input, mk("span", "wl-sw"), mk("b", "wl-label", "List this world"));
    const info = btn("i", "wl-i", () => { more.hidden = !more.hidden; info.setAttribute("aria-expanded", String(!more.hidden)); }, "wl-i");
    info.setAttribute("aria-label", "About listing this world");
    info.setAttribute("aria-expanded", "false");
    const more = mk("p", "wl-more", "Listed: anyone on the Leyline network can find this world on their Realms page and join it while it runs, with no invite. "
      + "Your PC is reached by its key, never by its address. Turn it off any time: the world leaves the list at once.");
    more.id = "wl-more";
    more.hidden = true;
    const top = mk("div", "wl-top");
    top.append(row, info);
    const opts = mk("div", "wl-opts");
    opts.id = "wl-opts";
    opts.hidden = true;
    const line = mk("p", "status wl-status");
    line.id = "wl-status";
    line.setAttribute("role", "status");
    box.append(top, more, opts, line);
    const say = (t, k) => { line.textContent = t || ""; line.className = "status wl-status" + (k ? " " + k : ""); };

    const paintOpts = (v) => {
      opts.textContent = "";
      opts.hidden = !v.listed;
      if (!v.listed) return;
      const reg = mk("select", "wl-region");
      reg.id = "wl-region";
      reg.setAttribute("aria-label", "Your region");
      reg.append(new Option("Region: not said", ""));
      for (const r of v.regions || Object.keys(REGION)) reg.append(new Option(REGION[r] || r, r));
      reg.value = v.region || "";
      reg.addEventListener("change", async () => {
        try { await call("world_listing_details", { kind, region: reg.value, tags: null }); say("Saved.", "ok"); } catch (e) { say(oops(e), "bad"); }
      });
      const tags = mk("div", "wl-tags");
      for (const t of v.all_tags || Object.keys(TAG)) {
        const l = mk("label", "wl-tag");
        const c = mk("input");
        c.type = "checkbox";
        c.value = t;
        c.checked = (v.tags || []).includes(t);
        c.addEventListener("change", async () => {
          const on = [...tags.querySelectorAll("input:checked")].map((x) => x.value);
          try { await call("world_listing_details", { kind, region: null, tags: on }); say("Saved.", "ok"); } catch (e) { say(oops(e), "bad"); }
        });
        l.append(c, document.createTextNode(" " + (TAG[t] || t)));
        tags.append(l);
      }
      const site = btn("Copy the listing for the website", "link-s", async () => {
        try { const rec = await call("world_listing_record", { kind }); await navigator.clipboard.writeText(rec); say("Copied: send it to the website's owner to show your world there.", "ok"); }
        catch (e) { say(oops(e, "It couldn't be copied. Try again."), "bad"); }
      }, "wl-site");
      opts.append(reg, tags, site);
    };

    input.addEventListener("change", async () => {
      const want = input.checked;
      input.disabled = true;
      say(want ? "Listing your world…" : "Taking it off the list…");
      try {
        await call("world_set_listed", { kind, listed: want });
        const v = await call("world_listed_get", { kind });
        input.checked = !!v.listed;
        paintOpts(v);
        say(want ? "Listed. Players can find your world on their Realms page while it runs." : "Off the list. Nobody new can join without your invite.", "ok");
      } catch (e) {
        input.checked = !want;
        say(oops(e, "That didn't work. Try again."), "bad");
      }
      input.disabled = false;
    });

    (async () => {
      try {
        const v = await call("world_listed_get", { kind });
        input.checked = !!v.listed;
        input.disabled = false;
        paintOpts(v);
      } catch (_) { say("This Leyline can't list worlds yet: update Leyline.", "warn"); }
    })();
    return box;
  }

  // ---------------------------------------------------------------- 2. the Realms page's listed worlds
  function setListed(v) { listed = Array.isArray(v) ? v.slice() : []; }
  function find(id) { return listed.find((p) => p.realm_id === id) || null; }
  function words(p) { return [p.name, p.ruleset, TEMPLATE[p.template], REGION[p.region], ...(p.tags || []).map((t) => TAG[t] || t), "hosted by a player", "listed"]; }
  function uptime(s) {
    if (!s || s < 60) return "just listed";
    if (s < 3600) return `listed ${Math.round(s / 60)} min`;
    return `listed ${Math.round(s / 3600)} h`;
  }

  function card(p, ctx, hooks) {
    const card = mk("article", "realm-card rl rl-pw");
    card.dataset.realmId = p.realm_id;
    if (hooks && hooks.linked && hooks.linked() === "p:" + p.realm_id) card.classList.add("linked");
    card.dataset.live = "1";
    const main = mk("div", "rl-main");
    const title = mk("div", "rl-title");
    const name = mk("b", "name");
    if (ctx && ctx.hl) name.append(ctx.hl(p.name)); else name.textContent = p.name;
    title.append(name);
    if (p.version) { const v = mk("span", "rl-ver", WORLD_BUILD); v.title = "Game client version"; title.append(v); }
    title.append(mk("span", "rl-bdg pw", "Hosted by a player"));
    const line = mk("div", "rl-meta");
    const bits = [p.ruleset || TEMPLATE[p.template] || "", ...(p.tags || []).map((t) => TAG[t] || t).slice(0, 2)];
    line.append(mk("span", "", bits.filter(Boolean).join(" · ")));
    line.title = [p.region ? REGION[p.region] || p.region : "", uptime(p.uptime), p.rtt_ms != null ? `${p.rtt_ms} ms away` : "",
      "On a player's own PC: it's online while they run it."].filter(Boolean).join(" · ");
    main.append(title, line);
    const links = mk("div", "rl-links");
    const rep = btn("Report", "link-s rl-pw-report", () => reportBox(p, main, hooks));
    rep.title = "Hide this world for you, and tell the council if you want";
    links.append(rep);
    main.append(links);
    const pop = mk("div", "rl-pop");
    const st = mk("span", "state is-online");
    st.append(mk("span", "dot"));
    const n = mk("span", "");
    n.append(mk("b", "rl-n", String(p.players || 0)), document.createTextNode(p.max_players ? ` / ${p.max_players}` : " playing"));
    st.append(n);
    st.title = `${p.players || 0} playing` + (p.bots ? ` · ${p.bots} bots` : "");
    pop.append(st);
    if (p.bots) pop.append(mk("span", "rl-bots", ` · ${p.bots} bots`));
    const acts = mk("div", "acts");
    const go = btn("Join", "btn small primary rl-play rl-pw-join", () => join(p, go, hooks));
    go.title = "No invite needed: your launcher reaches the host's PC by its key and makes your login there";
    acts.append(go);
    if (ctx && ctx.star) acts.append(ctx.star());
    card.append(hooks && hooks.icon ? hooks.icon(p.name) : mk("span", "rl-icon"), main, pop, acts);
    return card;
  }

  async function join(p, b, hooks) {
    const say = (hooks && hooks.say) || (() => {});
    const clients = (hooks && hooks.clients && hooks.clients()) || [];
    const picked = hooks && hooks.selected ? hooks.selected() : null;
    const c = clients.find((x) => x.id === picked && x.build === WORLD_BUILD) || clients.find((x) => x.build === WORLD_BUILD);
    if (!c) { say("This world plays with your own game folder of the same version as the host's: add it with Add a game folder… in the play bar, then press Join again.", "warn"); return; }
    b.disabled = true;
    say(`Joining ${p.name}…`);
    try {
      const j = await call("listed_world_join", { client: c.id, realmId: p.realm_id });
      const g = j && j.guest;
      say(g && !g.auto ? `Joining ${p.name}. At the login screen: account ${g.account}, password ${g.password}.`
        : `Joining ${p.name}: your game signs you in by itself. Your character is kept there for next time.`, "ok");
    } catch (e) { say(oops(e, "The world didn't answer. It may have just closed: try Refresh."), "bad"); }
    b.disabled = false;
  }

  function reportBox(p, main, hooks) {
    const say = (hooks && hooks.say) || (() => {});
    const old = main.querySelector(".wl-report");
    if (old) { old.remove(); return; }
    const box = mk("div", "wl-report");
    const sel = mk("select", "wl-reason");
    sel.setAttribute("aria-label", "Why");
    for (const [v, t] of [["rude", "Rude or hateful"], ["cheat", "Cheating"], ["gamedata", "Shares game files"], ["spam", "Spam"], ["broken", "Doesn't work"], ["other", "Something else"]]) sel.append(new Option(t, v));
    const tell = mk("label", "wl-council");
    const cb = mk("input");
    cb.type = "checkbox";
    tell.append(cb, document.createTextNode(" Also tell the council (a report signed by your key, to send them)"));
    const go = btn("Hide this world", "btn small", async () => {
      go.disabled = true;
      try {
        const rec = await call("listed_world_report", { realmId: p.realm_id, reason: sel.value, council: cb.checked });
        listed = listed.filter((x) => x.realm_id !== p.realm_id);
        if (rec) { try { await navigator.clipboard.writeText(rec); } catch (_) { /* kept in the launcher's folder too */ } }
        say(rec ? "Hidden for you. Your signed report is copied: paste it to the council on Discord." : "Hidden for you.", "ok");
        if (hooks && hooks.changed) hooks.changed();
      } catch (e) { say(oops(e), "bad"); go.disabled = false; }
    }, "wl-report-go");
    box.append(sel, tell, go);
    main.append(box);
  }

  window.LeylineWorldList = { switchFor, setListed, find, card, join, words, list: () => listed.slice() };
})();
