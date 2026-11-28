// The bytes of a picture without its provenance record (C2PA "Content Credentials"). Each copy of a picture gets its
// own signed record when it passes through a tool that stamps them (a new instance id and time per copy), so two
// copies of the same drawing can differ in that record while every pixel and every other byte is the same. The
// record is kept in the files (never stripped); only this comparison leaves it out.
//   PNG: the `caBX` chunk.  WebP (RIFF): the `C2PA` chunk.  Anything else: the bytes as they are.
function withoutProvenance(buf) {
  if (buf.length > 8 && buf.readUInt32BE(0) === 0x89504e47) {
    const parts = [buf.subarray(0, 8)];
    for (let i = 8; i + 12 <= buf.length;) {
      const n = buf.readUInt32BE(i), type = buf.toString('latin1', i + 4, i + 8), end = i + 12 + n;
      if (type !== 'caBX') parts.push(buf.subarray(i, end));
      i = end;
    }
    return Buffer.concat(parts);
  }
  if (buf.length > 12 && buf.toString('latin1', 0, 4) === 'RIFF' && buf.toString('latin1', 8, 12) === 'WEBP') {
    const parts = [];
    for (let i = 12; i + 8 <= buf.length;) {
      const type = buf.toString('latin1', i, i + 4), n = buf.readUInt32LE(i + 4), end = i + 8 + n + (n & 1);
      if (type !== 'C2PA') parts.push(buf.subarray(i, end));
      i = end;
    }
    return Buffer.concat([Buffer.from('WEBP', 'latin1'), ...parts]);
  }
  return buf;
}

/** True when two pictures are the same drawing, byte for byte, apart from their provenance records. */
function sameArt(a, b) {
  return withoutProvenance(a).equals(withoutProvenance(b));
}

module.exports = { withoutProvenance, sameArt };
