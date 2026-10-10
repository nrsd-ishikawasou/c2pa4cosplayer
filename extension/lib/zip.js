// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// ZIP の書き出し（STORE だけ。PKWARE APPNOTE 6.3。名前は UTF-8 の旗）と、試験のための最小の読み手。
(function (root) {
  const NrsdCapture = root.NrsdCapture || (root.NrsdCapture = {});

  const CRC_TABLE = (() => {
    const t = new Uint32Array(256);
    for (let n = 0; n < 256; n++) {
      let c = n;
      for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
      t[n] = c >>> 0;
    }
    return t;
  })();

  function crc32(bytes) {
    let c = 0xffffffff;
    for (let i = 0; i < bytes.length; i++) c = CRC_TABLE[(c ^ bytes[i]) & 0xff] ^ (c >>> 8);
    return (c ^ 0xffffffff) >>> 0;
  }

  function dosDateTime(d) {
    const time = (d.getUTCHours() << 11) | (d.getUTCMinutes() << 5) | (d.getUTCSeconds() >> 1);
    const date = ((d.getUTCFullYear() - 1980) << 9) | ((d.getUTCMonth() + 1) << 5) | d.getUTCDate();
    return { time, date };
  }

  function concat(parts) {
    let n = 0;
    for (const p of parts) n += p.length;
    const out = new Uint8Array(n);
    let o = 0;
    for (const p of parts) {
      out.set(p, o);
      o += p.length;
    }
    return out;
  }

  /** entries: [{path, bytes}] → ZIP のバイト列（STORE）。並びは与えた順。 */
  function write(entries, when) {
    const enc = new TextEncoder();
    const { time, date } = dosDateTime(when || new Date());
    const locals = [];
    const centrals = [];
    let offset = 0;
    for (const e of entries) {
      const name = enc.encode(e.path);
      const crc = crc32(e.bytes);
      const lh = new DataView(new ArrayBuffer(30));
      lh.setUint32(0, 0x04034b50, true);
      lh.setUint16(4, 20, true); // version needed
      lh.setUint16(6, 0x0800, true); // UTF-8 の名前
      lh.setUint16(8, 0, true); // STORE
      lh.setUint16(10, time, true);
      lh.setUint16(12, date, true);
      lh.setUint32(14, crc, true);
      lh.setUint32(18, e.bytes.length, true);
      lh.setUint32(22, e.bytes.length, true);
      lh.setUint16(26, name.length, true);
      lh.setUint16(28, 0, true);
      const lhb = new Uint8Array(lh.buffer);
      locals.push(lhb, name, e.bytes);
      const ch = new DataView(new ArrayBuffer(46));
      ch.setUint32(0, 0x02014b50, true);
      ch.setUint16(4, 20, true); // version made by
      ch.setUint16(6, 20, true);
      ch.setUint16(8, 0x0800, true);
      ch.setUint16(10, 0, true);
      ch.setUint16(12, time, true);
      ch.setUint16(14, date, true);
      ch.setUint32(16, crc, true);
      ch.setUint32(20, e.bytes.length, true);
      ch.setUint32(24, e.bytes.length, true);
      ch.setUint16(28, name.length, true);
      ch.setUint16(30, 0, true); // extra
      ch.setUint16(32, 0, true); // comment
      ch.setUint16(34, 0, true); // disk
      ch.setUint16(36, 0, true); // internal attr
      ch.setUint32(38, 0, true); // external attr
      ch.setUint32(42, offset, true);
      centrals.push(new Uint8Array(ch.buffer), name);
      offset += lhb.length + name.length + e.bytes.length;
    }
    const cd = concat(centrals);
    const eocd = new DataView(new ArrayBuffer(22));
    eocd.setUint32(0, 0x06054b50, true);
    eocd.setUint16(4, 0, true);
    eocd.setUint16(6, 0, true);
    eocd.setUint16(8, entries.length, true);
    eocd.setUint16(10, entries.length, true);
    eocd.setUint32(12, cd.length, true);
    eocd.setUint32(16, offset, true);
    eocd.setUint16(20, 0, true);
    return concat([...locals, cd, new Uint8Array(eocd.buffer)]);
  }

  /** 試験のための読み手：中央の見出しから {path, bytes, crc} を返す（STORE だけ）。 */
  function read(zip) {
    const dv = new DataView(zip.buffer, zip.byteOffset, zip.byteLength);
    const dec = new TextDecoder();
    let eocd = zip.length - 22;
    while (eocd >= 0 && dv.getUint32(eocd, true) !== 0x06054b50) eocd--;
    if (eocd < 0) throw new Error('no EOCD');
    const count = dv.getUint16(eocd + 10, true);
    let p = dv.getUint32(eocd + 16, true);
    const out = [];
    for (let i = 0; i < count; i++) {
      if (dv.getUint32(p, true) !== 0x02014b50) throw new Error('bad central header');
      const method = dv.getUint16(p + 10, true);
      const crc = dv.getUint32(p + 16, true);
      const size = dv.getUint32(p + 20, true);
      const nlen = dv.getUint16(p + 28, true);
      const xlen = dv.getUint16(p + 30, true);
      const clen = dv.getUint16(p + 32, true);
      const lho = dv.getUint32(p + 42, true);
      const path = dec.decode(zip.subarray(p + 46, p + 46 + nlen));
      if (method !== 0) throw new Error('not STORE: ' + path);
      const lnlen = dv.getUint16(lho + 26, true);
      const lxlen = dv.getUint16(lho + 28, true);
      const start = lho + 30 + lnlen + lxlen;
      const bytes = zip.subarray(start, start + size);
      if (crc32(bytes) !== crc) throw new Error('crc mismatch: ' + path);
      out.push({ path, bytes, crc });
      p += 46 + nlen + xlen + clen;
    }
    return out;
  }

  NrsdCapture.zip = { write, read, crc32, concat };
  if (typeof module !== 'undefined' && module.exports) module.exports = NrsdCapture.zip;
})(globalThis);
