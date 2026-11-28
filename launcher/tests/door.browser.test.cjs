// A realm behind an existing server's Leyline door (door.rs, docs/leyline/bring-your-server.md) on the Realms page:
// Play asks the door for this Passport's login (`door_join`) instead of `play_realm`, and says the game signs in by
// itself, or shows the login to type when the game can't take it from outside.
//
//   NODE_PATH=$(npm root -g) node --test launcher/tests/door.browser.test.cjs
'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const path = require('node:path');
const { chromium } = require('playwright');
require('./fixtures/server-on.cjs');

const INDEX = 'file://' + path.join(__dirname, '..', 'ui', 'index.html');
const KEY = 'ab'.repeat(32);

const FAKE = (auto) => {
  const calls = (window.__calls = []);
  const realm = { slug: 'c-dddddddddddddddd', realm_id: 'dddddddddddddddd', name: 'Old Friends', official: false, kind: 'PvE',
    ruleset: '', state: 'live', version: '', core: 'trinitycore', build: '3.3.5a', tags: [], region: null, region_estimated: false,
    language: null, max_players: null, uptime_24h: null, uptime_7d: null, is_new: false, score: 20, featured: false,
    verified: false, direct: false, rules: [], claimed: false, players: 4, bots: 0, tagline: '', summary: '', join_url: null,
    discord: null, relay: 'play.example.org', address: 'play.example.org:3724', group: 'community',
    door: { door: 'play.example.org:8087', key: 'ab'.repeat(32) }, report_url: null };
  window.__TAURI__ = { core: { invoke: async (cmd, args) => {
    calls.push([cmd, args]);
    switch (cmd) {
      case 'get_state': return { version: 'test', settings: { clients: [{ id: 'c335a-1', name: 'My Wrath', path: '/x', build: '3.3.5a', realmlist: '' }],
        selected_client: 'c335a-1', selected_realm: '', wine: { enabled: true, command: 'wine', prefix: '' } },
        official_realm: 'play.openvanilla.app', browser_url: '', windows: false, data_dir: '/tmp' };
      case 'realms_list': return { realms: [realm], network: { realms: 1, players: 4, bots: 0 }, from_cache: false, saved_at: 1, error: null };
      case 'p2p_flags': return { effective: { p2p_hosting: false, limits: {} }, known: [], local: { overrides: {} }, site: {} };
      case 'host_info': return { dir: null, is_kit: false, problems: [], seeds: [], realm: null };
      case 'door_join': return { address: args.address, name: '', way: 'door', tried: [],
        guest: { auto, account: 'GUORUZU76ADWMOWM', password: auto ? '' : 'Q7W8E9R0T1Y2U3I4', why: '', message: '' } };
      case 'deep_link_take': return null;
      default: throw 'unknown ' + cmd;
    }
  } } };
};

let browser;
test.before(async () => { browser = await chromium.launch(); });
test.after(async () => { await browser.close(); });

async function playIt(auto) {
  const page = await browser.newPage();
  const errors = [];
  page.on('pageerror', (e) => errors.push(String(e)));
  await page.addInitScript(FAKE, auto);
  await page.goto(INDEX);
  await page.click('.nav[data-page="realms"]');
  await page.click('#rl-tab-community');
  await page.waitForFunction(() => document.querySelectorAll('#rl-list .realm-card').length > 0);
  await page.locator('#rl-list .realm-card .acts .btn').first().click();
  await page.waitForFunction(() => window.__calls.some(([c]) => c === 'door_join'));
  await page.waitForFunction(() => /Started on Old Friends/.test(document.querySelector('#rl-status').textContent));
  return { page, errors };
}

test('Play on a door realm asks its door for this Passport\'s login, never play_realm, and the game signs in', async () => {
  const { page, errors } = await playIt(true);
  const calls = await page.evaluate(() => window.__calls);
  assert.deepEqual(calls.filter(([c]) => c === 'door_join').map(([, a]) => a),
    [{ client: 'c335a-1', realmId: 'dddddddddddddddd', door: 'play.example.org:8087', key: KEY, address: 'play.example.org:3724' }]);
  assert.ok(!calls.some(([c]) => c === 'play_realm'));
  assert.equal(await page.textContent('#rl-status'), 'Started on Old Friends. The game signs you in by itself.');
  assert.deepEqual(errors, []);
  await page.close();
});

test('a game that can\'t take the login from outside shows the login to type', async () => {
  const { page, errors } = await playIt(false);
  assert.match(await page.textContent('#rl-status'), /type GUORUZU76ADWMOWM and Q7W8E9R0T1Y2U3I4: Leyline made this login for you there\./);
  assert.deepEqual(errors, []);
  await page.close();
});
