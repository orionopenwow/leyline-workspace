// Leyline: two choices on a running world's card (host/coop.rs; docs/leyline/joining.md "Join a friend without an
// invite", docs/leyline/host-for-friends.md):
//
//   1. "Friends can join without an invite": a switch (world_friends_join, read with on: null, set with on: true or
//      false). On, friends on your Friends list see Join beside your name while the world runs; nobody else can.
//   2. "Name this world": the name friends see on invites and on the Friends list (world_set_name; "" takes it off and
//      the usual name comes back). A small link opens the box; Save keeps it.
//
// worlds.js asks boxFor(kind) for a running world. Every core answer is shown with textContent. Loaded after worlds.js.
"use strict";
(() => {
  const call = window.__TAURI__ && window.__TAURI__.core
    ? window.__TAURI__.core.invoke
    : async () => { throw "This is a preview page: open it in the Leyline app."; };
  const oops = (e, fb) => (window.LeylineFriendly ? window.LeylineFriendly(e, fb) : (typeof e === "string" ? e : fb || "Something went wrong. Try again."));
  const mk = (tag, cls, text) => { const e = document.createElement(tag); if (cls) e.className = cls; if (text !== undefined) e.textContent = text; return e; };
  const btn = (label, cls, on, id) => { const b = mk("button", cls || "btn small", label); b.type = "button"; if (id) b.id = id; if (on) b.addEventListener("click", on); return b; };

  function boxFor(kind) {
    const box = mk("div", "wl-box wo-box");
    box.id = "wo-box";
    const line = mk("p", "status wl-status");
    line.id = "wo-status";
    line.setAttribute("role", "status");
    const say = (t, k) => { line.textContent = t || ""; line.className = "status wl-status" + (k ? " " + k : ""); };

    // 1. Friends can join without an invite
    const row = mk("label", "wl-row");
    const input = mk("input");
    input.type = "checkbox";
    input.id = "wo-friends";
    input.setAttribute("role", "switch");
    input.disabled = true;
    row.append(input, mk("span", "wl-sw"), mk("b", "wl-label", "Friends can join without an invite"));
    const info = btn("i", "wl-i", () => { more.hidden = !more.hidden; info.setAttribute("aria-expanded", String(!more.hidden)); }, "wo-i");
    info.setAttribute("aria-label", "About friends joining without an invite");
    info.setAttribute("aria-expanded", "false");
    const more = mk("p", "wl-more", "On: friends on your Friends list see Join beside your name while this world runs, and come in with their Passport. "
      + "Nobody else can. Off: only people you send an invite to.");
    more.id = "wo-more";
    more.hidden = true;
    const top = mk("div", "wl-top");
    top.append(row, info);
    call("world_friends_join", { kind, on: null })
      .then((on) => { input.checked = !!on; input.disabled = false; })
      .catch(() => { input.disabled = true; });
    input.addEventListener("change", async () => {
      const want = input.checked;
      input.disabled = true;
      try {
        const on = await call("world_friends_join", { kind, on: want });
        input.checked = !!on;
        say(on ? "Friends can join from your name on their Friends list." : "Only friends you invite can join now.", "ok");
      } catch (e) {
        input.checked = !want;
        say(oops(e), "bad");
      }
      input.disabled = false;
    });

    // 2. Name this world
    const nameLink = btn("Name this world", "link-s", () => { form.hidden = !form.hidden; if (!form.hidden) field.focus(); }, "wo-name-open");
    const form = mk("div", "wo-name");
    form.id = "wo-name";
    form.hidden = true;
    const field = mk("input", "wo-name-in");
    field.id = "wo-name-in";
    field.maxLength = 32;
    field.placeholder = "The name friends see";
    field.setAttribute("aria-label", "This world's name");
    const save = btn("Save", "btn small", async () => {
      save.disabled = true;
      try {
        const n = await call("world_set_name", { kind, name: field.value.trim() });
        field.value = n || "";
        say(n ? `Friends now see "${n}".` : "The usual name is back.", "ok");
        form.hidden = true;
      } catch (e) { say(oops(e), "bad"); }
      save.disabled = false;
    }, "wo-name-save");
    field.addEventListener("keydown", (e) => { if (e.key === "Enter") save.click(); });
    form.append(field, save);

    box.append(top, more, nameLink, form, line);
    return box;
  }

  window.LeylineWorldOpts = { boxFor };
})();
