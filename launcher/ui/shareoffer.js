// Leyline: "Help share Leyline's own files?", asked once, under the Be a node card on the Host page (p2p/share.rs,
// p2p/flags.rs share_choice). There is no server to switch it for everyone any more: a PC with Be a node on shares by
// default; every other PC is asked here once. Yes or No thanks is kept on this PC (the share_own_files setting) and
// the question never comes back; Settings > Advanced can change it later. Only Leyline's own signed files are shared,
// never game files, at most 256 KB/s unless this PC set its own cap.
"use strict";
(() => {
  const call = window.__TAURI__ && window.__TAURI__.core ? window.__TAURI__.core.invoke : null;
  const page = document.getElementById("page-host");
  if (!call || !page) return;
  const mk = (tag, cls, text) => { const e = document.createElement(tag); if (cls) e.className = cls; if (text !== undefined) e.textContent = text; return e; };

  // TODO(owner): the question in your words.
  const ASK = "Help share Leyline's own files?";
  const LINE = "Your PC passes Leyline's own downloads to other players. Never game files.";
  const MORE = "Only the files Leyline signs: the launcher, the Host pack, addons and server source code. Each file is checked "
    + "before it is shared, and game files are always refused. Upload stays at 256 KB/s unless you set your own cap in "
    + "Settings > Advanced. You can change your answer there.";

  const box = mk("section", "share-offer");
  box.id = "share-offer";
  box.hidden = true;
  box.setAttribute("aria-labelledby", "share-offer-title");
  const title = mk("h3", "", ASK);
  title.id = "share-offer-title";
  const info = mk("button", "btn small share-offer-i", "i");
  info.type = "button";
  info.setAttribute("aria-label", "More about sharing Leyline's files");
  info.setAttribute("aria-expanded", "false");
  const more = mk("p", "hint", MORE);
  more.id = "share-offer-more";
  more.hidden = true;
  info.addEventListener("click", () => { more.hidden = !more.hidden; info.setAttribute("aria-expanded", String(!more.hidden)); });
  const yes = mk("button", "btn primary", "Yes, help share");
  yes.id = "share-offer-yes";
  yes.type = "button";
  const no = mk("button", "btn small", "No thanks");
  no.id = "share-offer-no";
  no.type = "button";
  const status = mk("p", "status");
  status.setAttribute("role", "status");
  const head = mk("div", "row");
  head.append(title, info);
  const row = mk("div", "row");
  row.append(yes, no);
  box.append(head, mk("p", "", LINE), more, row, status);

  function place() {
    if (box.isConnected) return;
    const card = document.getElementById("node-card");
    if (card) card.after(box); else page.prepend(box);
  }

  async function answer(on) {
    yes.disabled = no.disabled = true;
    try {
      await call("p2p_set_flag", { name: "share_own_files", value: on });
      box.hidden = true;
    } catch (e) {
      status.textContent = window.LeylineFriendly ? window.LeylineFriendly(e) : String(e);
      yes.disabled = no.disabled = false;
    }
  }
  yes.addEventListener("click", () => answer(true));
  no.addEventListener("click", () => answer(false));

  // Asked when nothing is answered yet and Be a node is off (with it on, sharing is already on).
  async function check() {
    let flags, node;
    try { flags = await call("p2p_flags"); } catch (_) { return; }
    try { node = await call("node_state"); } catch (_) { node = null; }
    const answered = !!(flags && flags.local && flags.local.overrides && Object.prototype.hasOwnProperty.call(flags.local.overrides, "share_own_files"));
    const capZero = !!(flags && flags.local && flags.local.limits && flags.local.limits.seed_upload_kbps === 0);
    const nodeOn = !!(node && node.settings && node.settings.on);
    place();
    box.hidden = answered || capZero || nodeOn;
  }
  document.addEventListener("leyline:page", (e) => { if (e.detail && e.detail.page === "host") check(); });
  window.LeylineShareOffer = { check };
})();
