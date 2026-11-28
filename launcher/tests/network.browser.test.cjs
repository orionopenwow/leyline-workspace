// Settings › Network (ui/linknet.js; p2p/link.rs, p2p/relays.rs; docs/leyline/run-a-relay.md) in Chromium with a fake
// Tauri core: every switch saves what it says (Reach friends, Help friends connect and its cap, Be a node › Carry
// players with its cap and "carried N joins this week", Allow my router to open a port (off until yes), Publish my
// Passport pointer (off), community relays, the region), Carry players starts Be a node and says plainly when Be a
// node can't start or the PC can relay only on its network, and Advanced lists the way each friend was reached and
// the relays known, with no key or address anywhere on the page.
//
//   node --test launcher/tests/network.browser.test.cjs
'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const path = require('node:path');
const { chromium } = require('playwright');

const INDEX = 'file://' + path.join(__dirname, '..', 'ui', 'index.html');
const KEY = 'ab'.repeat(32);

const FAKE = (o) => {
  const calls = (window.__calls = []);
  const settings = Object.assign({ on: true, help_friends: true, help_day_mb: 1024, help_streams: 4, router_port: false, community: true,
    helpers: [], community_relay: false, public_pointer: false, region: '', relay_address: '' }, o.settings || {});
  let node = { settings: { on: !!o.nodeOn, paused: false, upload_kbps: 256, max_peers: 20, day_mb: 2048, only_idle: true, keep_running: false, start_with_windows: false } };
  const view = () => Object.assign({ settings: JSON.parse(JSON.stringify(settings)), running: true, helped_today: 0, refused: 0, held: 0,
    ways: [['Hero BOBO', 'through a relay a player runs'], ['Hero CYCY', 'on the same network']], community_relay_running: false,
    relay: o.relay || { running: false, public: false, why: '', live: 0, turned_away: 0 }, node_on: node.settings.on, node_max_peers: node.settings.max_peers,
    node_day_mb: 2048, joins_week: o.joins || 0,
    relays: [{ name: 'Relay K3QX', region: 'eu', friend: true, from: 'friend', usable: true, in_use: true, load: 2, cap: 20, rtt_ms: 31 },
             { name: 'Relay ZZ9A', region: '', friend: false, from: 'mirror', usable: false, in_use: false, load: 0, cap: 0, rtt_ms: null }],
    my_card: o.card ? { kind: 'relay', node: { pubkey: o.key, link: { helper: 'http://203.0.113.9:3340' } } } : null }, o.extra || {});
  window.__TAURI__ = { core: { invoke: async (cmd, args) => {
    calls.push([cmd, JSON.parse(JSON.stringify(args || {}))]);
    switch (cmd) {
      case 'get_state': return { version: 'test', settings: { clients: [], selected_client: null, selected_realm: 'play.openvanilla.app',
        wine: { enabled: false, command: 'wine', prefix: '' } }, official_realm: 'play.openvanilla.app', windows: true, data_dir: '/tmp' };
      case 'deep_link_take': return null;
      case 'link_state': return view();
      case 'link_set': Object.assign(settings, args.settings); return view();
      case 'node_state': return JSON.parse(JSON.stringify(node));
      case 'node_set':
        if (args.settings.on && !node.settings.on && o.notOffered) throw 'Be a node is not open yet. It opens for everyone at once.';
        node = { settings: args.settings };
        return [args.settings.on && !o.nodeOn ? 'On: this PC is a node now. Thank you.' : 'Saved.', node];
      default: throw 'unknown ' + cmd;
    }
  } } };
};

let browser;
test.before(async () => { browser = await chromium.launch(); });
test.after(async () => { await browser.close(); });

async function open(o) {
  const page = await browser.newPage({ viewport: { width: 1280, height: 900 } });
  const errors = [];
  page.on('pageerror', (e) => errors.push(String(e)));
  await page.addInitScript(FAKE, Object.assign({ key: KEY }, o || {}));
  await page.goto(INDEX);
  await page.evaluate(() => { document.querySelectorAll('.page').forEach((p) => p.classList.remove('on')); document.getElementById('page-settings').classList.add('on'); });
  await page.waitForSelector('#set-network #net-on');
  return { page, errors };
}

const sets = (page) => page.evaluate(() => window.__calls.filter(([c]) => c === 'link_set').map(([, a]) => a.settings));
const last = async (page) => (await sets(page)).pop();

test('every switch saves what it says, the off-until-yes ones start off', async () => {
  const { page, errors } = await open();
  for (const id of ['#net-router_port', '#net-public_pointer', '#net-carry']) {
    assert.equal(await page.isChecked(id), false, `${id} starts off`);
  }
  for (const [id, key] of [['#net-router_port', 'router_port'], ['#net-public_pointer', 'public_pointer'], ['#net-community', 'community'], ['#net-help_friends', 'help_friends']]) {
    const was = await page.isChecked(id);
    await page.click(id);
    assert.equal((await last(page))[key], !was, key);
    await page.waitForSelector('#set-network .status.ok');
  }
  await page.click('#net-help_friends');   // back on: its cap comes back
  await page.fill('#net-help-mb', '256');
  await page.press('#net-help-mb', 'Enter');
  await page.waitForFunction(() => window.__calls.some(([c, a]) => c === 'link_set' && a.settings.help_day_mb === 256));
  await page.selectOption('#net-region', 'eu');
  assert.equal((await last(page)).region, 'eu');
  assert.equal(await page.inputValue('#net-region'), 'eu');
  // the main switch off hides the rest
  await page.click('#net-on');
  assert.equal((await last(page)).on, false);
  assert.equal(await page.$('#net-carry'), null);
  assert.deepEqual(errors, []);
  await page.close();
});

test('Carry players: one switch starts Be a node, its cap, joins this week, and plain words about reach', async () => {
  const { page, errors } = await open({ joins: 3, relay: { running: true, public: false, why: 'This PC can relay only for friends on its network: allow your router to open a port, or type a port you opened.', live: 0, turned_away: 2 } });
  await page.click('#net-carry');
  await page.waitForSelector('#net-carry-cap');
  assert.equal((await last(page)).community_relay, true);
  const calls = await page.evaluate(() => window.__calls.map(([c, a]) => [c, a.settings && a.settings.on]));
  assert.ok(calls.some(([c, on]) => c === 'node_set' && on === true), 'Be a node turned on with it');
  const st = await page.textContent('#net-carry-state');
  assert.match(st, /only for friends on its network/);
  assert.match(st, /Carried 3 joins this week/);
  assert.match(st, /Turned away by your caps: 2/);
  await page.fill('#net-carry-cap', '7');
  await page.press('#net-carry-cap', 'Enter');
  await page.waitForFunction(() => window.__calls.some(([c, a]) => c === 'node_set' && a.settings.max_peers === 7));
  // off again
  await page.click('#net-carry');
  assert.equal((await last(page)).community_relay, false);
  assert.equal(await page.$('#net-carry-cap'), null);
  assert.deepEqual(errors, []);
  await page.close();
});

test('Carry players says so when Be a node can\'t start, and when it relays for anyone', async () => {
  let { page } = await open({ notOffered: true });
  await page.click('#net-carry');
  await page.waitForSelector('#set-network .status.bad');
  assert.match(await page.textContent('#set-network .status'), /not open yet.*Carry players starts when Be a node is on/);
  assert.match(await page.textContent('#net-carry-state'), /Waiting for Be a node/);
  await page.close();
  ({ page } = await open({ nodeOn: true, settings: { community_relay: true }, joins: 1, relay: { running: true, public: true, why: '', live: 2, turned_away: 0 } }));
  assert.match(await page.textContent('#net-carry-state'), /Relaying for anyone now: 2 connected\. Carried 1 join this week\./);
  await page.close();
});

test('Advanced: the way each friend was reached, the relays known, a typed port, no key or address on the page', async () => {
  const { page, errors } = await open({ nodeOn: true, card: true, settings: { community_relay: true }, relay: { running: true, public: true, why: '', live: 0, turned_away: 0 } });
  await page.click('#net-advanced summary');
  const ways = await page.textContent('#net-ways');
  assert.match(ways, /Hero BOBO: through a relay a player runs/);
  assert.match(ways, /Hero CYCY: on the same network/);
  const rel = await page.textContent('#net-relays');
  assert.match(rel, /Relay K3QX · a friend's · Europe · from a friend · 2 of 20 in use · 31 ms · in use/);
  assert.match(rel, /Relay ZZ9A · from a mirror · waiting for a fresh card/);
  await page.fill('#net-relay-address', 'relay.example.org:3340');
  await page.press('#net-relay-address', 'Enter');
  await page.waitForFunction(() => window.__calls.some(([c, a]) => c === 'link_set' && a.settings.relay_address === 'relay.example.org:3340'));
  assert.ok(await page.$('#net-copy-card'), 'the card can be copied for a mirror');
  const text = await page.textContent('#set-network');
  assert.ok(!text.includes(KEY) && !text.includes('203.0.113.9'), 'no key, no address');
  assert.ok(!/world of warcraft|\bwow\b|warcraft|blizzard/i.test(text));
  assert.deepEqual(errors, []);
  await page.close();
});
