// List this world (ui/worldlist.js; src-tauri/src/p2p/worldlist.rs; docs/leyline/host-for-friends.md "List your world") in
// Chromium with a fake Tauri core: the running world's card has the "List this world" switch (off by default, its "i",
// region and tags once on, off again); the Realms page shows listed worlds as cards ("Hosted by a player", players,
// rules) beside the hand-picked list, Join goes by the host's key with no invite, Report hides it (and copies a signed
// report for the council); a website's leyline://realm/<id> lights a listed world's card.
//
//   NODE_PATH=$(npm root -g) node --test launcher/tests/worldlist.browser.test.cjs
'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const path = require('node:path');
const { chromium } = require('playwright');

const INDEX = 'file://' + path.join(__dirname, '..', 'ui', 'index.html');
const BRAND = /world of warcraft|\bwow\b|warcraft|lich king|(?<!endorsed by )blizzard/i;
const LINK = 'x';
const PW = (o) => Object.assign({ realm_id: 'abcdefgh234567ab', name: "Wren's world", template: 'single', ruleset: 'Your own world · levelling ×2', version: '0.9.1',
  region: 'eu', tags: ['pvp', 'bots'], players: 3, bots: 40, max_players: 10, uptime: 7200, age: 30, rtt_ms: null, hosted_by_player: true,
  link: 'https://relay.example/join/abcdefgh234567ab#CODE', score: 30 }, o);

const FAKE = (o) => {
  const calls = (window.__calls = []);
  window.__clicks = 0;
  document.addEventListener('click', (e) => { if (e.isTrusted) window.__clicks++; }, true);
  try { localStorage.clear(); } catch (_) { /* fine */ }
  const worlds = { single: { set_up: true, running: !!o.running }, vanilla: { set_up: false, running: false } };
  window.__wl = { listed: false };
  window.__listed = o.listed || [];
  const status = (kind) => ({ kind, supported: true, set_up: worlds[kind] ? worlds[kind].set_up : false, running: worlds[kind] ? worlds[kind].running : false,
    other_running: null, characters: [], engine: 'builtin' });
  let job = null, prep = null;
  window.__TAURI__ = { core: { invoke: async (cmd, args) => {
    calls.push([cmd, args]);
    switch (cmd) {
      case 'get_state': return { version: 'test', settings: { clients: [{ id: 'c335a-1', name: 'Wrath 3.3.5a', path: '/games/wrath', build: '3.3.5a', realmlist: '' }],
        selected_client: 'c335a-1', selected_realm: 'leylinelauncher.com', wine: { enabled: false, command: 'wine', prefix: '' }, world_get_ready: o.getReady !== false },
        official_realm: 'leylinelauncher.com', browser_url: 'https://leylinelauncher.com/wrath', windows: true, data_dir: '/tmp/leyline' };
      case 'platform': return { os: 'windows', mobile: false, node: true };
      case 'deep_link_take': { const l = o.link || null; o.link = null; return l; }
      case 'realms_list_cached': return null;
      case 'realms_list': return { realms: [], network: { realms: 0, players: 0, bots: 0 }, from_cache: false, saved_at: 1, error: null, listed: window.__listed };
      case 'world_listed_get': return { listed: !!window.__wl.listed, region: window.__wl.region || '', tags: window.__wl.tags || [], running: true,
        regions: ['na-east', 'na-west', 'sa', 'eu', 'africa', 'me', 'asia', 'oce'], all_tags: ['blizzlike', 'boosted', 'custom', 'pvp', 'rp', 'hangout', 'bots'] };
      case 'world_set_listed': if (o.listFails && args.listed) throw 'Listing a world needs this PC\'s connections on (Settings › Network).'; window.__wl.listed = args.listed; return args.listed;
      case 'world_listing_details': if (args.region !== null) window.__wl.region = args.region; if (args.tags) window.__wl.tags = args.tags; return null;
      case 'world_friends_join': if (args.on !== null && args.on !== undefined) { if (o.fjFails) throw 'Could not save that. Try again.'; window.__wl.fj = args.on; } return window.__wl.fj !== false;
      case 'world_set_name': window.__wl.name = args.name.trim().slice(0, 32); return window.__wl.name;
      case 'world_listing_record': return '{"kind":"realm","sig":"00","beat":{}}';
      case 'listed_world_join': return { address: '127.0.0.1:41000', name: "Your friend's world", way: 'key', tried: [], guest: { auto: true, account: 'GQ', password: '', why: '', message: 'ok' } };
      case 'listed_world_report': return args.council ? '{"kind":"report"}' : null;
      case 'mods_catalog': case 'mods_catalog_cached': return { categories: [], projects: [], from_cache: false, saved_at: 1, error: null };
      case 'mods_ranked': return { ids: [], metrics: {}, from_cache: false, error: null };
      case 'mods_installed': return { client: 'c335a-1', build: '3.3.5a', mods: [] };
      case 'mods_updates': return [];
      case 'themes_list': return { active: 'dark', themes: [] };
      case 'launcher_update_state': return { mode: 'auto', checking: false, downloading: false, ready: null, info: { current: '0.4.0', latest: '0.4.0' }, checked_at: 1 };
      case 'host_info': return { dir: null, is_kit: false, problems: [], seeds: [], realm: null };
      case 'host_progress': return { idle: true, kind: 'host', running: false, code: null };
      case 'modes_list': return { modes: [], from_cache: false, builtin: true, saved_at: null, error: null };
      case 'news_list': return { items: [], from_cache: false };
      case 'p2p_flags': return { effective: { p2p_hosting: false, limits: {} }, known: [], local: { overrides: {} }, site: {} };
      case 'world_status': return status(args.kind);
      case 'engine_status': return status('single');
      case 'world_resume_pending': return null;
      case 'world_find_folder': return { picked: 'c335a-1', found: [] };
      case 'world_setup': case 'world_start': job = { kind: args.kind, n: 0 }; return 'Getting the engine…';
      case 'engine_progress': {
        if (!job) return { idle: true, kind: 'engine', running: false, code: null };
        job.n++;
        const done = job.n >= 3;
        if (done) { worlds[job.kind].running = true; worlds[job.kind].set_up = true; }
        const steps = o.setUp ? ['Starting your world'] : ['Copying your prepared world (seconds, not minutes)', 'Creating your local login', 'Starting your world'];
        return { idle: false, kind: job.kind === 'single' ? 'engine' : job.kind, running: !done, code: done ? 0 : null, step: done ? 'Ready' : steps[Math.min(job.n - 1, steps.length - 1)],
          n: job.n, of: 3, secs: job.n, problem: null, pct: null, detail: '' };
      }
      case 'world_invite_link': return { invite: 'lw1.abc.def', app_link: 'leyline://join/lw1.abc.def', site_link: 'https://leylinelauncher.com/j/#lw1.abc.def', expires: 9, ways: [] };
      case 'world_prepare': prep = 0; return 'Getting worlds ready in the background.';
      case 'world_prepare_progress': {
        if (prep === null) return { idle: true, kind: 'prepare', running: false, code: null };
        prep++;
        return prep < 2 ? { idle: false, kind: 'prepare', running: true, code: null, step: 'Reading the maps from your game folder (one time)', pct: 42 }
          : { idle: false, kind: 'prepare', running: false, code: 0, step: 'Ready' };
      }
      case 'invite_open': if (o.badInvite) throw "That invite has run out (they last a week). Ask your friend for a new one.";
        return { title: "Join Bo's world?", name: 'Bo', peer: 'abcdefghabcdefgh', kind: 'single', expires: 9, ways: ['192.168.1.20:3724'], link: o.legacyLink };
      case 'join_invite': window.__joined = args; return { address: '127.0.0.1:3724', name: "Your friend's world", way: 'lan', tried: [],
        guest: { auto: true, account: 'GABC12345', password: '', why: '', message: 'ok' } };
      case 'agents_state': return { allow: false, waiting: [], audit: [], cc: {}, desktop: {}, raw: '', json: '{}', tiers: { read: [], ask: [], never: [] } };
      case 'friends_state': return { friends: [], me: null };
      case 'friend_worlds': return [];
      case 'addons_should_offer': return false;
      case 'addons_status': return { pack: { version: '1', addons: [] }, from_cache: false, error: null, prefs: { auto_update: true, dont_ask: false },
        clients: [{ client: 'c335a-1', installed: true, update: false, missing: [] }] };
      default: return null;
    }
  } } };
};

let browser;
test.before(async () => { browser = await chromium.launch(); });
test.after(async () => { await browser.close(); });

async function open(o = {}) {
  const ctx = await browser.newContext({ colorScheme: 'dark', viewport: { width: 1280, height: 800 }, permissions: ['clipboard-read', 'clipboard-write'] });
  const page = await ctx.newPage();
  const errors = [];
  page.on('pageerror', (e) => errors.push(String(e)));
  await page.route(/^https?:\/\//, (r) => r.abort());
  await page.addInitScript(`(${FAKE.toString()})(${JSON.stringify(Object.assign({ legacyLink: LINK }, o))})`);
  await page.goto(INDEX);
  await page.waitForFunction(() => window.LeylineNav && window.LeylineHostWorlds && window.LeylineWorldList && document.querySelector('.page.on'));
  return { page, ctx, errors };
}
const called = (page, cmd) => page.evaluate((c) => window.__calls.filter(([n]) => n === c).map(([, a]) => a), cmd);

test('a running world has the List this world switch: off by default, on, details, off', async () => {
  const { page, ctx, errors } = await open({ running: true });
  await page.click('.nav[data-page="worlds"]');
  await page.click('#wd-t-single');
  await page.waitForSelector('#wd-card[data-state="running"]');
  await page.waitForFunction(() => { const s = document.getElementById('wl-switch'); return s && !s.disabled; });
  assert.equal(await page.isChecked('#wl-switch'), false, 'off by default');
  assert.equal(await page.isVisible('#wl-opts'), false);
  assert.equal(await page.locator('#wd-card .btn.primary').count(), 1, 'still one main button (Play)');
  // the "i" says what listing means
  assert.equal(await page.isVisible('#wl-more'), false);
  await page.click('#wl-i');
  assert.match(await page.textContent('#wl-more'), /Realms page/);
  assert.match(await page.textContent('#wl-more'), /never by its address/);
  // on
  await page.click('.wl-row');
  await page.waitForFunction(() => document.getElementById('wl-switch').checked && !document.getElementById('wl-opts').hidden);
  assert.deepEqual(await called(page, 'world_set_listed'), [{ kind: 'single', listed: true }]);
  assert.match(await page.textContent('#wl-status'), /Listed/);
  // region and tags
  await page.selectOption('#wl-region', 'oce');
  await page.waitForFunction(() => window.__calls.some(([n, a]) => n === 'world_listing_details' && a.region === 'oce'));
  await page.check('.wl-tag input[value="rp"]');
  await page.waitForFunction(() => window.__calls.some(([n, a]) => n === 'world_listing_details' && a.tags && a.tags.includes('rp')));
  // the listing for the website, copied
  await page.click('#wl-site');
  await page.waitForFunction(() => /Copied/.test(document.getElementById('wl-status').textContent));
  assert.match(await page.evaluate(() => navigator.clipboard.readText()), /"kind":"realm"/);
  // the choice is the core's (kept per world): the card drawn again shows it on
  await page.click('#wd-t-single');
  await page.waitForFunction(() => { const s = document.getElementById('wl-switch'); return s && !s.disabled && s.checked; });
  // off
  await page.click('.wl-row');
  await page.waitForFunction(() => !document.getElementById('wl-switch').checked);
  assert.deepEqual((await called(page, 'world_set_listed')).pop(), { kind: 'single', listed: false });
  assert.match(await page.textContent('#wl-status'), /Off the list/);
  assert.ok(!BRAND.test(await page.textContent('#wd-card')));
  assert.deepEqual(errors, []);
  await ctx.close();
});

test('a failed listing says why and the switch goes back', async () => {
  const { page, ctx, errors } = await open({ running: true, listFails: true });
  await page.click('.nav[data-page="worlds"]');
  await page.click('#wd-t-single');
  await page.waitForFunction(() => { const s = document.getElementById('wl-switch'); return s && !s.disabled; });
  await page.click('.wl-row');
  await page.waitForFunction(() => /connections/.test(document.getElementById('wl-status').textContent));
  assert.equal(await page.isChecked('#wl-switch'), false);
  assert.deepEqual(errors, []);
  await ctx.close();
});

test('the Realms page shows listed worlds; Join needs no invite; Report hides one', async () => {
  const listed = [PW(), PW({ realm_id: 'bbbbbbbbbbbbbbbb', name: 'Quiet place', players: 0, bots: 0, tags: [], ruleset: 'The original world', max_players: null })];
  const { page, ctx, errors } = await open({ listed });
  await page.click('.nav[data-page="realms"]');
  await page.click('#rl-tab-community');
  await page.waitForSelector('#rl-list .rl-pw');
  const cards = await page.$$eval('#rl-list .rl-pw', (c) => c.map((x) => ({ id: x.dataset.realmId, name: x.querySelector('.name').textContent, text: x.textContent })));
  assert.deepEqual(cards.map((c) => c.name), ["Wren's world", 'Quiet place'], 'in the core\'s fair order');
  assert.match(cards[0].text, /Hosted by a player/);
  assert.match(cards[0].text, /3\s*\/ 10/);
  assert.match(cards[0].text, /levelling ×2/);
  assert.match(cards[0].text, /40 bots/);
  assert.match(cards[1].text, /0 playing/);
  // search finds them
  await page.fill('#rl-q', 'quiet');
  await page.waitForFunction(() => document.querySelectorAll('#rl-list .rl-pw').length === 1);
  await page.fill('#rl-q', '');
  await page.waitForFunction(() => document.querySelectorAll('#rl-list .rl-pw').length === 2);
  // Join: the key way, the player's own game folder; no invite asked for
  await page.click('#rl-list .rl-pw[data-realm-id="abcdefgh234567ab"] .rl-pw-join');
  await page.waitForFunction(() => window.__calls.some(([n]) => n === 'listed_world_join'));
  assert.deepEqual(await called(page, 'listed_world_join'), [{ client: 'c335a-1', realmId: 'abcdefgh234567ab' }]);
  await page.waitForFunction(() => /signs you in by itself/.test(document.getElementById('rl-status').textContent));
  assert.equal((await called(page, 'join_invite')).length, 0, 'no invite link pasted anywhere');
  // Report: hidden for this player, a signed report copied for the council
  await page.click('#rl-list .rl-pw[data-realm-id="bbbbbbbbbbbbbbbb"] .rl-pw-report');
  await page.selectOption('.wl-reason', 'spam');
  await page.check('.wl-council input');
  await page.click('#wl-report-go');
  await page.waitForFunction(() => document.querySelectorAll('#rl-list .rl-pw').length === 1);
  assert.deepEqual(await called(page, 'listed_world_report'), [{ realmId: 'bbbbbbbbbbbbbbbb', reason: 'spam', council: true }]);
  assert.match(await page.textContent('#rl-status'), /Hidden for you/);
  assert.match(await page.evaluate(() => navigator.clipboard.readText()), /"kind":"report"/);
  assert.ok(!BRAND.test(await page.textContent('#rl-list')));
  assert.deepEqual(errors, []);
  await ctx.close();
});

test('Join without a game folder of the right version says what to do', async () => {
  const { page, ctx, errors } = await open({ listed: [PW()] });
  await page.click('.nav[data-page="realms"]');
  await page.click('#rl-tab-community');
  await page.waitForSelector('#rl-list .rl-pw');
  // a card's hooks read the clients at click time: none of 3.3.5a
  await page.evaluate(() => { const s = window.LeylineWorldList; const p = s.list()[0]; const b = document.createElement('button');
    return s.join(p, b, { say: (t) => { window.__said = t; }, clients: () => [{ id: 'x', build: '1.12.1' }], selected: () => 'x' }); });
  assert.match(await page.evaluate(() => window.__said), /game folder/);
  assert.equal((await called(page, 'listed_world_join')).length, 0);
  assert.deepEqual(errors, []);
  await ctx.close();
});

test("a website's leyline://realm/<id> lights a listed world's card", async () => {
  const { page, ctx, errors } = await open({ listed: [PW()], link: { action: 'realm', id: 'abcdefgh234567ab' } });
  await page.waitForSelector('#rl-list .rl-pw.linked', { timeout: 10000 });
  assert.match(await page.textContent('#rl-status'), /hosted by a player/i);
  assert.equal(await page.evaluate(() => document.activeElement && document.activeElement.classList.contains('rl-pw-join')), true, 'Join focused, nothing joined');
  assert.equal((await called(page, 'listed_world_join')).length, 0);
  assert.deepEqual(errors, []);
  await ctx.close();
});

test('a running world: Friends can join without an invite (on by default, off, back on) and Name this world', async () => {
  const { page, ctx, errors } = await open({ running: true });
  await page.click('.nav[data-page="worlds"]');
  await page.click('#wd-t-single');
  await page.waitForSelector('#wd-card[data-state="running"] #wo-box');
  await page.waitForFunction(() => { const s = document.getElementById('wo-friends'); return s && !s.disabled; });
  assert.equal(await page.isChecked('#wo-friends'), true, 'on by default for a world shared with friends');
  assert.deepEqual((await called(page, 'world_friends_join'))[0], { kind: 'single', on: null });
  assert.equal(await page.locator('#wd-card .btn.primary').count(), 1, 'still one main button (Play)');
  await page.click('#wo-i');
  assert.match(await page.textContent('#wo-more'), /Friends list/);
  // off, then on again
  await page.click('#wo-box .wl-row');
  await page.waitForFunction(() => /Only friends you invite/.test(document.getElementById('wo-status').textContent));
  assert.equal(await page.isChecked('#wo-friends'), false);
  assert.deepEqual((await called(page, 'world_friends_join')).pop(), { kind: 'single', on: false });
  await page.click('#wo-box .wl-row');
  await page.waitForFunction(() => /Friends can join from your name/.test(document.getElementById('wo-status').textContent));
  assert.deepEqual((await called(page, 'world_friends_join')).pop(), { kind: 'single', on: true });
  // Name this world
  assert.equal(await page.isVisible('#wo-name'), false);
  await page.click('#wo-name-open');
  await page.fill('#wo-name-in', '  Wren\'s keep ');
  await page.click('#wo-name-save');
  await page.waitForFunction(() => /now see/.test(document.getElementById('wo-status').textContent));
  assert.deepEqual(await called(page, 'world_set_name'), [{ kind: 'single', name: "Wren's keep" }]);
  assert.equal(await page.isVisible('#wo-name'), false, 'closed after saving');
  // an empty name brings the usual one back
  await page.click('#wo-name-open');
  await page.fill('#wo-name-in', '');
  await page.press('#wo-name-in', 'Enter');
  await page.waitForFunction(() => /usual name is back/.test(document.getElementById('wo-status').textContent));
  assert.ok(!BRAND.test(await page.textContent('#wd-card')));
  assert.deepEqual(errors, []);
  await ctx.close();
});

test('a failed Friends-can-join change says why and the switch goes back', async () => {
  const { page, ctx, errors } = await open({ running: true, fjFails: true });
  await page.click('.nav[data-page="worlds"]');
  await page.click('#wd-t-single');
  await page.waitForFunction(() => { const s = document.getElementById('wo-friends'); return s && !s.disabled; });
  await page.click('#wo-box .wl-row');
  await page.waitForFunction(() => /Try again/.test(document.getElementById('wo-status').textContent));
  assert.equal(await page.isChecked('#wo-friends'), true);
  assert.deepEqual(errors, []);
  await ctx.close();
});
