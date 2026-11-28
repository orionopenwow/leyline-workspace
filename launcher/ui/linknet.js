// Leyline: Settings › Network (p2p/link.rs, p2p/relays.rs, docs/leyline/joining.md, docs/leyline/run-a-relay.md).
// How this PC reaches friends from anywhere by their key, with no relay of ours: the main switch, "Help friends
// connect" (pass sealed bytes between two of your friends, capped per day), "Be a node › Carry players" (this PC
// becomes a relay anyone can use, within Be a node's caps), letting the router open a port (off until the player says
// yes), publishing the Passport pointer (off), the player's region, and Advanced: the way each friend was reached
// last time and the relays this launcher knows. Counts and names only: never a key or an address (the relay card is
// copied, never shown). Text only (textContent). An older core without the commands hides the section.
"use strict";
(() => {
  const call = window.__TAURI__ && window.__TAURI__.core
    ? window.__TAURI__.core.invoke
    : async () => { throw "This is a preview page: open it in the Leyline app."; };
  const oops = (e, fb) => (window.LeylineFriendly ? window.LeylineFriendly(e, fb) : (typeof e === "string" ? e : (fb || "Something went wrong. Try again.")));
  const missing = (e) => /not found|unknown (command )?/i.test(String(e || ""));
  const mk = (tag, cls, text) => { const e = document.createElement(tag); if (cls) e.className = cls; if (text !== undefined) e.textContent = text; return e; };
  const page = document.getElementById("page-settings");
  if (!page) return;

  const REGIONS = [["", "Not set"], ["na-east", "North America, east"], ["na-west", "North America, west"], ["sa", "South America"],
    ["eu", "Europe"], ["africa", "Africa"], ["me", "Middle East"], ["asia", "Asia"], ["oce", "Oceania"]];
  const FROM = { friend: "a friend", gossip: "friends' lists", mirror: "a mirror", dht: "the lookup network" };

  const box = mk("section", "set-network");
  box.id = "set-network";
  box.setAttribute("aria-label", "Network");
  const line = mk("p", "status");
  line.setAttribute("role", "status");
  let view = null;
  let advancedOpen = false;

  const say = (text, ok) => { line.textContent = text; line.className = "status " + (ok ? "ok" : "bad"); };

  function check(id, label, checked, onChange, hint) {
    const l = mk("label", "row");
    const c = document.createElement("input");
    c.type = "checkbox";
    c.checked = !!checked;
    c.id = id;
    c.addEventListener("change", () => onChange(c.checked));
    l.append(c, mk("span", "", label));
    const wrap = mk("div", "net-opt");
    wrap.append(l);
    if (hint) wrap.append(mk("p", "lede", hint));
    return wrap;
  }

  function toggle(key, label, hint) {
    return check("net-" + key, label, view.settings[key], (v) => save({ [key]: v }), hint);
  }

  function number(id, label, value, min, max, step, onChange) {
    const r = mk("label", "row");
    const n = document.createElement("input");
    n.type = "number"; n.min = String(min); n.max = String(max); n.step = String(step); n.value = String(value); n.id = id;
    n.addEventListener("change", () => onChange(Math.min(max, Math.max(min, parseInt(n.value, 10) || min))));
    r.append(mk("span", "", label), n);
    return r;
  }

  async function save(change) {
    try {
      view = await call("link_set", { settings: Object.assign({}, view.settings, change) });
      say("Saved.", true);
    } catch (e) {
      if (missing(e)) { box.hidden = true; return; }
      say(oops(e, "That wasn't saved. Try again."), false);
    }
    paint();
  }

  // Be a node's own settings (p2p/node.rs): the relay's caps are Be a node's.
  async function node(change) {
    const nv = await call("node_state");
    const r = await call("node_set", { settings: Object.assign({}, nv.settings, change) });
    return Array.isArray(r) ? r[0] : "Saved.";
  }

  async function carry(on) {
    try {
      view = await call("link_set", { settings: Object.assign({}, view.settings, { community_relay: on }) });
      if (on && !view.node_on) {
        try {
          say(await node({ on: true }), true);
          view.node_on = true;
        } catch (e) {
          say(oops(e, "Be a node couldn't start.") + " Carry players starts when Be a node is on.", false);
        }
      } else {
        say(on ? "On: this PC carries players while Be a node runs." : "Off. This PC doesn't carry players now.", true);
      }
    } catch (e) {
      if (missing(e)) { box.hidden = true; return; }
      say(oops(e, "That wasn't saved. Try again."), false);
    }
    paint();
  }

  async function carryCap(n) {
    try {
      say(await node({ max_peers: n }), true);
      view.node_max_peers = n;
    } catch (e) {
      say(oops(e, "That wasn't saved. Try again."), false);
    }
    paint();
  }

  function carrySection(s) {
    const out = [check("net-carry", "Be a node › Carry players", s.community_relay, carry,
      "This PC becomes a relay: friends and other players who can't reach each other directly connect through it. It passes only encrypted bytes it can't read, within Be a node's caps.")];
    if (!s.community_relay) return out;
    out.push(number("net-carry-cap", "Most players at once: ", view.node_max_peers || 20, 1, 200, 1, carryCap));
    const st = mk("p", "lede");
    st.id = "net-carry-state";
    const r = view.relay || {};
    const parts = [];
    if (!view.node_on) parts.push("Waiting for Be a node (Host page).");
    else if (!r.running) parts.push("Starts at Be a node's next look (it rests while you use the PC, if you chose that).");
    else if (r.public) parts.push(`Relaying for anyone now${r.live ? `: ${r.live} connected` : ""}.`);
    else parts.push(r.why || "This PC can relay only for friends on its network.");
    parts.push(`Carried ${view.joins_week || 0} ${view.joins_week === 1 ? "join" : "joins"} this week.`);
    if (r.turned_away) parts.push(`Turned away by your caps: ${r.turned_away}.`);
    st.textContent = parts.join(" ");
    out.push(st);
    return out;
  }

  function regionSelect(s) {
    const r = mk("label", "row");
    const sel = document.createElement("select");
    sel.id = "net-region";
    for (const [v, t] of REGIONS) {
      const o = mk("option", "", t);
      o.value = v;
      if (v === (s.region || "")) o.selected = true;
      sel.append(o);
    }
    sel.addEventListener("change", () => save({ region: sel.value }));
    r.append(mk("span", "", "Your region: "), sel);
    const wrap = mk("div", "net-opt");
    wrap.append(r, mk("p", "lede", "Your choice, never worked out from your address. Relays near you are picked first, and your relay's card says it."));
    return wrap;
  }

  function advanced(s) {
    const d = document.createElement("details");
    d.id = "net-advanced";
    d.open = advancedOpen;
    d.addEventListener("toggle", () => { advancedOpen = d.open; });
    d.append(mk("summary", "", "Advanced"));
    d.append(mk("h4", "", "How each friend was reached last time"));
    const ways = view.ways || [];
    const ul = mk("ul", "net-ways");
    ul.id = "net-ways";
    if (!ways.length) ul.append(mk("li", "", "No connections yet."));
    for (const [who, way] of ways) ul.append(mk("li", "", `${who}: ${way}`));
    d.append(ul);
    d.append(mk("h4", "", "Relays this launcher knows"));
    const rl = mk("ul", "net-relays");
    rl.id = "net-relays";
    const relays = view.relays || [];
    if (!relays.length) rl.append(mk("li", "", "None yet. Relays are learned from friends, friends' lists, mirrors and the lookup network."));
    for (const k of relays) {
      const bits = [k.name];
      if (k.friend) bits.push("a friend's");
      if (k.region) bits.push((REGIONS.find(([v]) => v === k.region) || [, k.region])[1]);
      bits.push(`from ${FROM[k.from] || k.from}`);
      if (k.cap) bits.push(`${k.load} of ${k.cap} in use`);
      if (k.rtt_ms != null) bits.push(`${k.rtt_ms} ms`);
      bits.push(k.in_use ? "in use" : k.usable ? "ready" : "waiting for a fresh card");
      rl.append(mk("li", "", bits.join(" · ")));
    }
    d.append(rl);
    if (s.community_relay) {
      const r = mk("label", "row");
      const t = document.createElement("input");
      t.type = "text"; t.id = "net-relay-address"; t.placeholder = "host:port"; t.value = s.relay_address || ""; t.spellcheck = false;
      t.addEventListener("change", () => save({ relay_address: t.value.trim() }));
      r.append(mk("span", "", "A port I opened by hand for my relay: "), t);
      d.append(r);
      if (view.my_card) {
        const b = mk("button", "btn", "Copy my relay card");
        b.id = "net-copy-card";
        b.type = "button";
        b.addEventListener("click", async () => {
          try {
            await navigator.clipboard.writeText(JSON.stringify(view.my_card));
            say("Copied. Add it to a mirror's mesh/snapshot.json so launchers find your relay.", true);
          } catch (_) {
            say("Couldn't copy here.", false);
          }
        });
        d.append(b);
      }
    }
    return d;
  }

  function paint() {
    if (!view) return;
    const s = view.settings;
    const nodes = [mk("h3", "", "Network"),
      mk("p", "lede", "Your launcher reaches friends' launchers by their key, from anywhere: on the same network, straight across, by hole punching, or through a relay a player runs. Everything is sealed with your two keys; nothing of Leyline's sits in between.")];
    nodes.push(toggle("on", "Reach friends from anywhere", null));
    if (s.on) {
      nodes.push(toggle("help_friends", "Help friends connect", "When two of your friends can't reach each other, your launcher passes their sealed bytes along while you're online. It can't read them."));
      if (s.help_friends) {
        nodes.push(number("net-help-mb", "Most data passed for friends per day (MB): ", s.help_day_mb, 16, 1000000, 64, (n) => save({ help_day_mb: n })));
      }
      nodes.push(...carrySection(s));
      nodes.push(toggle("router_port", "Allow my router to open a port", "Off until you say yes. Uses your router's automatic port opening (UPnP, NAT-PMP or PCP), so friends reach you directly more often and your relay can carry players from anywhere."));
      nodes.push(toggle("public_pointer", "Publish my Passport pointer", "Anyone with your Passport key can then find this PC on the public lookup network. It names no address. Friends find you without it."));
      nodes.push(toggle("community", "Use community relays when nothing else works", "Relays run by players who chose to carry others. They pass sealed bytes only."));
      nodes.push(regionSelect(s));
      const st = [];
      st.push(view.running ? "On." : "Not running (open the Friends list, or share a world).");
      if (view.helped_today) st.push(`Passed for friends today: ${Math.round(view.helped_today / 1048576)} MB.`);
      if (view.refused) st.push(`Refused by your caps: ${view.refused}.`);
      if (view.held) st.push(`Messages kept for friends who are offline: ${view.held}.`);
      const p = mk("p", "lede", st.join(" "));
      p.id = "net-state";
      nodes.push(p);
      nodes.push(advanced(s));
    }
    nodes.push(line);
    box.replaceChildren(...nodes);
  }

  async function load() {
    try {
      view = await call("link_state");
    } catch (e) {
      if (missing(e)) { box.hidden = true; return; }
      line.textContent = oops(e, "Network settings couldn't be read.");
    }
    paint();
  }

  const key = document.getElementById("set-peerkey");
  if (key && key.parentNode) key.parentNode.insertBefore(box, key);
  else page.append(box);
  load();
})();
