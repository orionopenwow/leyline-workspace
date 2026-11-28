// Visits to a friend's world and moving there for good (ui/characters.js; app.rs visits_view / visits_ask / visit_go /
// visit_home / visit_review / visit_accept / visit_dismiss / visits_rule / visits_send_home; host/visits.rs), in
// Chromium with a fake Tauri core:
//   * Visit a friend's world: friends are asked, a world is picked, its tier says what comes home, Go;
//   * Move there for good, when the world takes newcomers;
//   * while away a line with Go home; back, What came home: untick a line, Bring it home sends only the picked ones;
//   * a refused visit says why, OK takes it off;
//   * your worlds: Accept visitors' characters, the tier, newcomers; the visitors here with Send home;
//   * no brand words, no page errors.
//
//   NODE_PATH=$(npm root -g) node --test launcher/tests/visits.browser.test.cjs
'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const path = require('node:path');
const { chromium } = require('playwright');

const INDEX = 'file://' + path.join(__dirname, '..', 'ui', 'index.html');
const WRATH = { id: 'c335a-1', name: 'My Wrath', path: 'C:\\Games\\Wrath', build: '3.3.5a', realmlist: '' };
const TAMSIN = { name: 'Tamsin', race: 4, class: 11, female: true, level: 70, played: 7260, last: 1762400000, race_label: 'Night Elf', class_label: 'Druid', side: 'alliance' };
const ODO = { name: 'Odo', race: 1, class: 1, female: false, level: 12, played: 600, last: 0, race_label: 'Human', class_label: 'Warrior', side: 'alliance' };
const LOCAL = [
  { kind: 'single', title: 'Single player', realm: 'Single player', supported: true, set_up: true, running: false, other_running: null, live: false, at: 5, chars: [TAMSIN, ODO] },
  { kind: 'vanilla', title: 'Original world', realm: 'Original world', supported: true, set_up: true, running: false, other_running: null, live: false, at: 9, chars: [] },
  { kind: 'bossrush', title: 'Boss Rush', realm: 'Boss Rush', supported: true, set_up: false, running: false, other_running: null, live: false, at: 0, chars: [] },
];
const PLAN_OK = { ok: true, why: '', name: 'Tamsin', level: 60, from_level: 70,
  comes: ['Tamsin at level 60', '12 items, waiting in your mailbox', '2 finished quests'],
  vault: [{ id: 'stock-335a:item:34000', n: 1, why: 'needs level 70' }, { id: 'stock-335a:item:90001', n: 3, why: "Original world doesn't have it" }],
  stays: ['Gold (500 gold): gold never travels.', '1 raid lockouts: they belong to the old world.', 'Talents: you pick them again.'] };

const OFFERS = [
  { friend: 'f'.repeat(64), friend_name: 'Bo', realm: 'abcdefghijklmnop', title: 'Single player', tier: 'adventure', visitors: true, newcomers: true, cap: 80, running: true },
  { friend: 'e'.repeat(64), friend_name: 'Ann', realm: 'qrstuvwxyzabcdef', title: 'Original world', tier: 'story', visitors: true, newcomers: false, cap: 60, running: false },
];
const VISITS = { away: [], offers: OFFERS, hosting: [], rules: { single: { visitors: false, tier: 'story', newcomers: false }, vanilla: { visitors: false, tier: 'story', newcomers: false } } };
const REVIEW = { ok: true, why: '', name: 'Tamsin', tier: 'full', lost: false, lines: [
  { key: 'level', text: 'Level 70 → 72', ok: true, why: '' },
  { key: 'quests', text: '1 finished quest', ok: true, why: '' },
  { key: 'items', text: '1 item, by mail', ok: true, why: '' },
  { key: 'gold', text: 'Gold', ok: false, why: 'Gold never travels.' }] };

const FAKE = (o) => {
  const calls = (window.__calls = []);
  window.__visits = JSON.parse(JSON.stringify(o.visits));
  try { localStorage.clear(); localStorage.setItem('leyline.mode', 'online'); } catch (_) { /* fine */ }
  const now = Math.floor(Date.now() / 1000);
  const st = { version: 'test', settings: { clients: [o.client], selected_client: o.client.id, selected_realm: '', wine: { enabled: false, command: 'wine', prefix: '' } },
    official_realm: '', browser_url: '', windows: true, data_dir: '/tmp' };
  window.__TAURI__ = { core: { invoke: async (cmd, args) => {
    calls.push([cmd, args]);
    switch (cmd) {
      case 'get_state': return JSON.parse(JSON.stringify(st));
      case 'local_characters': return JSON.parse(JSON.stringify(o.local));
      case 'online_characters': return { realm: '', chars: [] };
      case 'chars_saves': return { holders: 3, keep_for_friends: true, held_bytes: 0, held_owners: 0, chars: [
        { id: 'caaaaaaaaaaaaaaa', name: 'Tamsin', world: 'single', seq: 4, made: now - 600, holders: ['Bo', 'Ann'], vault: 0 },
        { id: 'cbbbbbbbbbbbbbbb', name: 'Isra', world: '', seq: 9, made: now - 7200, holders: [], vault: 0 }] };
      case 'visits_view': return JSON.parse(JSON.stringify(window.__visits));
      case 'visits_ask': return 'Asked 1 friends which worlds take visitors.';
      case 'visit_go': window.__visits.away = [{ id: args.id, name: 'Tamsin', friend: 'Bo', world: 'Single player', tier: 'adventure', status: 'asked', why: '', moving: !!args.moveForGood, since: now, checkpoints: 0 }]; return args.moveForGood ? "Asked Bo's world to take Tamsin for good." : "Asked Bo's world to take Tamsin. Tamsin waits at home, set aside, until it comes back.";
      case 'visit_home': return "Asked Bo's world to send Tamsin home: what came home shows here in a moment.";
      case 'visit_review': return JSON.parse(JSON.stringify(o.review));
      case 'visit_accept': window.__visits.away = []; return 'Tamsin is home in Single player. Items from the visit wait in the mailbox.';
      case 'visit_dismiss': window.__visits.away = []; return null;
      case 'visits_rule': window.__visits.rules[args.kind] = { visitors: args.visitors, tier: args.tier, newcomers: args.newcomers }; return null;
      case 'visits_send_home': window.__visits.hosting = []; return 'Odo went home.';
      case 'chars_backup_now': return 'Saved one character. 2 friends have a sealed copy.';
      case 'chars_bring_preview': return JSON.parse(JSON.stringify(o.plan));
      case 'chars_bring': return 'Tamsin is in Original world now. Your things wait in the mailbox. 2 went to your vault. Press Play there.';
      case 'chars_ask_back': return 'Asked 2 friends: copies they hold come back by themselves.';
      case 'world_status': return { supported: true, set_up: true, running: false, other_running: null };
      case 'engine_progress': return { idle: true, kind: 'engine', running: false, code: null, step: '', n: 0, of: 7 };
      case 'realms_list': return { realms: [], network: { realms: 0, players: 0, bots: 0 }, from_cache: false, saved_at: 1, error: null };
      case 'mods_catalog': return { categories: [], projects: [], from_cache: false, saved_at: 1, error: null };
      case 'mods_ranked': return { ids: [], metrics: {}, from_cache: false, error: null };
      case 'mods_installed': return { client: args.client, build: '3.3.5a', mods: [] };
      case 'mods_updates': return [];
      case 'themes_list': return { active: 'dark', themes: [] };
      case 'deep_link_take': return null;
      case 'launcher_update_state': return { mode: 'auto', checking: false, downloading: false, ready: null, info: null };
      case 'p2p_flags': return { effective: { p2p_hosting: false, limits: {} }, known: [], local: { overrides: {} }, site: {} };
      default: throw 'unknown ' + cmd;
    }
  } } };
};

let browser;
test.before(async () => { browser = await chromium.launch(); });
test.after(async () => { await browser.close(); });
async function open(o) {
  const ctx = await browser.newContext({ viewport: { width: 1400, height: 900 } });
  const page = await ctx.newPage();
  const errors = [];
  page.on('pageerror', (e) => errors.push(String(e)));
  await page.addInitScript(FAKE, Object.assign({ client: WRATH, local: LOCAL, plan: PLAN_OK, visits: VISITS, review: REVIEW }, o));
  await page.goto(INDEX);
  await page.waitForFunction(() => window.LeylineNav && window.LeylineCharacters);
  await page.evaluate(() => window.LeylineNav.show('characters'));
  await page.waitForSelector('#ch-world-single li[data-name="Tamsin"] .ch-visit-open');
  return { page, ctx, errors };
}
const callsOf = (page, cmd) => page.evaluate((cmd) => window.__calls.filter(([c]) => c === cmd).map(([, a]) => a), cmd);
const noBrand = async (page) => assert.doesNotMatch(await page.evaluate(() => document.body.innerText), /world of warcraft|\bwow\b|warcraft|lich king|blizzard|azerothcore/i);

test("Visit a friend's world: pick a world, its tier says what comes home, Go", async () => {
  const { page, ctx, errors } = await open();
  await page.click('#ch-world-single li[data-name="Tamsin"] .ch-visit-open');
  await page.waitForSelector('#ch-visit-to');
  assert.equal((await callsOf(page, 'visits_ask')).length, 1, 'friends are asked');
  assert.deepEqual(await page.$$eval('#ch-visit-to option', (o) => o.map((x) => x.textContent)), ['Bo: Single player', 'Ann: Original world (not running now)']);
  assert.match(await page.textContent('#ch-visit-preview'), /Adventure visit.*levels, XP, finished quests.*Up to level 80 there\. Gold never comes home/);
  await page.selectOption('#ch-visit-to', 'e'.repeat(64) + '|qrstuvwxyzabcdef');
  assert.match(await page.textContent('#ch-visit-preview'), /Story visit.*only achievements come home.*level 60/);
  await page.click('#ch-visit-go');
  await page.waitForFunction(() => /waits at home, set aside/.test(document.getElementById('ch-status').textContent));
  assert.deepEqual(await callsOf(page, 'visit_go'), [{ id: 'caaaaaaaaaaaaaaa', friend: 'e'.repeat(64), realm: 'qrstuvwxyzabcdef', moveForGood: false }]);
  assert.equal(await page.locator('#ch-visit').count(), 0, 'the panel closes');
  await page.waitForSelector('#ch-away li[data-id="caaaaaaaaaaaaaaa"]');
  assert.match(await page.textContent('#ch-away'), /On the way to Bo's Single player/);
  await noBrand(page);
  assert.deepEqual(errors, []);
  await ctx.close();
});

test('Move there for good: only worlds that take newcomers', async () => {
  const { page, ctx, errors } = await open();
  await page.click('#ch-world-single li[data-name="Tamsin"] .ch-visit-open');
  await page.check('#ch-visit-move');
  assert.deepEqual(await page.$$eval('#ch-visit-to option', (o) => o.map((x) => x.value)), ['f'.repeat(64) + '|abcdefghijklmnop']);
  assert.match(await page.textContent('#ch-visit-preview'), /lives on Bo's Single player from now on.*gold stays behind/);
  assert.equal(await page.textContent('#ch-visit-go'), 'Move');
  await page.click('#ch-visit-go');
  await page.waitForFunction(() => /for good/.test(document.getElementById('ch-status').textContent));
  assert.equal((await callsOf(page, 'visit_go'))[0].moveForGood, true);
  assert.deepEqual(errors, []);
  await ctx.close();
});

test('no friend takes visitors: said plainly, Ask again', async () => {
  const { page, ctx, errors } = await open({ visits: Object.assign({}, VISITS, { offers: [] }) });
  await page.click('#ch-world-single li[data-name="Tamsin"] .ch-visit-open');
  await page.waitForSelector('#ch-visit-ask');
  assert.match(await page.textContent('#ch-visit'), /No friend's world takes visitors right now/);
  assert.equal(await page.locator('#ch-visit-go').count(), 0);
  assert.deepEqual(errors, []);
  await ctx.close();
});

test('while away: Go home; back: What came home, accept some', async () => {
  const away = { id: 'caaaaaaaaaaaaaaa', name: 'Tamsin', friend: 'Bo', world: 'Single player', tier: 'full', status: 'away', why: '', moving: false, since: 1, checkpoints: 2 };
  const { page, ctx, errors } = await open({ visits: Object.assign({}, VISITS, { away: [away] }) });
  await page.waitForSelector('#ch-away');
  assert.match(await page.textContent('#ch-away'), /Visiting Bo's Single player · Full/);
  await page.click('#ch-visit-home-caaaaaaaaaaaaaaa');
  await page.waitForFunction(() => /send Tamsin home/.test(document.getElementById('ch-status').textContent));
  assert.deepEqual(await callsOf(page, 'visit_home'), [{ id: 'caaaaaaaaaaaaaaa' }]);
  // back
  await page.evaluate(() => { window.__visits.away[0].status = 'back'; return window.LeylineCharacters.read(); });
  await page.click('#ch-visit-review-caaaaaaaaaaaaaaa');
  await page.waitForSelector('#ch-review');
  assert.match(await page.textContent('#ch-review'), /What came home with Tamsin/);
  assert.match(await page.textContent('#ch-review li[data-key="gold"]'), /Gold: Gold never travels\./);
  assert.equal(await page.locator('#ch-review li[data-key="gold"] input').count(), 0, "a refused line can't be picked");
  await page.uncheck('#ch-review li[data-key="items"] input');
  await page.click('#ch-review-go');
  await page.waitForFunction(() => /is home in Single player/.test(document.getElementById('ch-status').textContent));
  assert.deepEqual(await callsOf(page, 'visit_accept'), [{ id: 'caaaaaaaaaaaaaaa', picks: ['level', 'quests'] }]);
  assert.equal(await page.locator('#ch-review').count(), 0);
  await noBrand(page);
  assert.deepEqual(errors, []);
  await ctx.close();
});

test("a lost connection: Bring home what was saved shows what the checkpoints prove", async () => {
  const away = { id: 'caaaaaaaaaaaaaaa', name: 'Tamsin', friend: 'Bo', world: 'Single player', tier: 'full', status: 'away', why: '', moving: false, since: 1, checkpoints: 2 };
  const lost = Object.assign({}, REVIEW, { lost: true, lines: [{ key: 'level', text: 'Level 70 → 71', ok: true, why: '' }, { key: 'vault', text: '1 item to your vault', ok: false, why: 'kept for a world that can take them' }] });
  const { page, ctx, errors } = await open({ visits: Object.assign({}, VISITS, { away: [away] }), review: lost });
  await page.click('#ch-visit-lost-caaaaaaaaaaaaaaa');
  await page.waitForSelector('#ch-review');
  assert.match(await page.textContent('#ch-review'), /didn't answer: this is what its signed checkpoints prove/);
  await page.click('#ch-review-go');
  await page.waitForFunction(() => /is home/.test(document.getElementById('ch-status').textContent));
  assert.deepEqual(await callsOf(page, 'visit_accept'), [{ id: 'caaaaaaaaaaaaaaa', picks: ['level'] }]);
  assert.deepEqual(errors, []);
  await ctx.close();
});

test('a refused visit says why, OK takes it off', async () => {
  const away = { id: 'caaaaaaaaaaaaaaa', name: 'Tamsin', friend: 'Bo', world: 'Single player', tier: 'story', status: 'refused', why: 'Join Single player once first (ask your friend for an invite), then visit.', moving: false, since: 1, checkpoints: 0 };
  const { page, ctx, errors } = await open({ visits: Object.assign({}, VISITS, { away: [away] }) });
  assert.match(await page.textContent('#ch-away'), /didn't take it: Join Single player once first/);
  await page.click('#ch-visit-ok-caaaaaaaaaaaaaaa');
  await page.waitForFunction(() => !document.getElementById('ch-away'));
  assert.deepEqual(await callsOf(page, 'visit_dismiss'), [{ id: 'caaaaaaaaaaaaaaa' }]);
  assert.deepEqual(errors, []);
  await ctx.close();
});

test("your worlds: Accept visitors' characters, the tier, newcomers; visitors here and Send home", async () => {
  const hosting = [{ id: 'cbbbbbbbbbbbbbbb', name: 'Odo', world: 'Single player', tier: 'adventure', since: Math.floor(Date.now() / 1000) - 600, checkpoints: 3 }];
  const { page, ctx, errors } = await open({ visits: Object.assign({}, VISITS, { hosting }) });
  assert.equal(await page.isDisabled('#ch-vis-tier-single'), true, 'the tier waits until visitors are taken');
  await page.check('#ch-vis-single');
  await page.waitForFunction(() => !document.getElementById('ch-vis-tier-single').disabled);
  await page.selectOption('#ch-vis-tier-single', 'full');
  await page.waitForFunction(() => window.__calls.filter(([c]) => c === 'visits_rule').length === 2);
  await page.check('#ch-new-vanilla');
  await page.waitForFunction(() => window.__calls.filter(([c]) => c === 'visits_rule').length === 3);
  assert.deepEqual(await callsOf(page, 'visits_rule'), [
    { kind: 'single', visitors: true, tier: 'story', newcomers: false },
    { kind: 'single', visitors: true, tier: 'full', newcomers: false },
    { kind: 'vanilla', visitors: false, tier: 'story', newcomers: true }]);
  assert.match(await page.textContent('#ch-visitors li[data-id="cbbbbbbbbbbbbbbb"]'), /Odo.*Visiting Single player since 10 min ago · Adventure/);
  await page.click('#ch-send-home-cbbbbbbbbbbbbbbb');
  await page.waitForFunction(() => /Odo went home/.test(document.getElementById('ch-status').textContent));
  await page.waitForFunction(() => !document.getElementById('ch-visitors'));
  await noBrand(page);
  assert.deepEqual(errors, []);
  await ctx.close();
});
