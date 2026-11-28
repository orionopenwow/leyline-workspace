// fixtures/sameart.cjs: only the provenance record is left out of the comparison; any other changed byte still counts.
const test = require('node:test');
const assert = require('node:assert');
const fs = require('node:fs');
const path = require('node:path');
const { sameArt, withoutProvenance } = require('./fixtures/sameart.cjs');

const ui = path.join(__dirname, '..', 'ui');
for (const [a, b] of [['art/brand/leyline-crystal-128.png', '../ui-solo/art/leyline-crystal-128.png'], ['art/looks/look-max.webp', '../../stream/www-files/art/looks/look-max.webp']]) {
  test(`${path.basename(a)}: two copies are the same drawing; a changed pixel byte is not`, () => {
    const x = fs.readFileSync(path.join(ui, a)), y = fs.readFileSync(path.join(ui, b));
    assert.ok(sameArt(x, y));
    assert.ok(withoutProvenance(x).length < x.length, 'the record is there and is left out');
    const img = y.indexOf(Buffer.from(a.endsWith('.png') ? 'IDAT' : 'VP8 ', 'latin1'));
    const w = Buffer.from(y);
    w[img + 20] ^= 1;
    assert.ok(!sameArt(x, w), 'a changed image byte counts');
  });
}
