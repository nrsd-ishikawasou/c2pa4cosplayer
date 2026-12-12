// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

/*
 * 「告知コードを確かめる」頁の中身（基本設計 第8章 3.3、第2章 2.4・4.1、第5章 3.4）。
 * 外部の部品に依らない1ファイル。ブラウザでは globalThis.NrsdVerify、Node では module.exports。
 * 画像をブラウザの中だけで読み、C2PA署名の証明書の連なりから告知コードを計算する。どこへも送らない。
 */
(function (root) {
  'use strict';

  // ---- bytes
  const te = new TextEncoder();
  const td = new TextDecoder('utf-8', { fatal: false });

  function hex(bytes) {
    let s = '';
    for (let i = 0; i < bytes.length; i++) s += bytes[i].toString(16).padStart(2, '0');
    return s;
  }
  function fromHex(s) {
    const out = new Uint8Array(s.length >> 1);
    for (let i = 0; i < out.length; i++) out[i] = parseInt(s.substr(i * 2, 2), 16);
    return out;
  }
  function eq(a, b) {
    if (a.length !== b.length) return false;
    for (let i = 0; i < a.length; i++) if (a[i] !== b[i]) return false;
    return true;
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
  function u16be(b, o) {
    return (b[o] << 8) | b[o + 1];
  }
  function u32be(b, o) {
    return ((b[o] << 24) | (b[o + 1] << 16) | (b[o + 2] << 8) | b[o + 3]) >>> 0;
  }
  function u16le(b, o) {
    return b[o] | (b[o + 1] << 8);
  }
  function u32le(b, o) {
    return (b[o] | (b[o + 1] << 8) | (b[o + 2] << 16) | (b[o + 3] << 24)) >>> 0;
  }
  function ascii(b, o, n) {
    let s = '';
    for (let i = 0; i < n; i++) s += String.fromCharCode(b[o + i]);
    return s;
  }

  // ---- base64（標準と URL 安全。余りのバイトを落とさない）
  const B64 = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/';
  function b64decode(s) {
    s = s.replace(/-/g, '+').replace(/_/g, '/').replace(/[^A-Za-z0-9+/]/g, '');
    const out = [];
    let buf = 0;
    let bits = 0;
    for (let i = 0; i < s.length; i++) {
      buf = (buf << 6) | B64.indexOf(s[i]);
      bits += 6;
      if (bits >= 8) {
        bits -= 8;
        out.push((buf >> bits) & 0xff);
      }
    }
    return new Uint8Array(out);
  }
  function b64encode(bytes, urlSafe) {
    let s = '';
    let i = 0;
    for (; i + 2 < bytes.length; i += 3) {
      const n = (bytes[i] << 16) | (bytes[i + 1] << 8) | bytes[i + 2];
      s += B64[(n >> 18) & 63] + B64[(n >> 12) & 63] + B64[(n >> 6) & 63] + B64[n & 63];
    }
    if (i < bytes.length) {
      const n = (bytes[i] << 16) | ((bytes[i + 1] || 0) << 8);
      s += B64[(n >> 18) & 63] + B64[(n >> 12) & 63];
      s += i + 1 < bytes.length ? B64[(n >> 6) & 63] : urlSafe ? '' : '=';
      s += urlSafe ? '' : '=';
    }
    return urlSafe ? s.replace(/\+/g, '-').replace(/\//g, '_') : s;
  }

  // ---- SHA-256（FIPS 180-4。自前。file:// で crypto.subtle が無くても動く）
  const K = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
  ];
  function sha256(data) {
    const H = [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];
    const len = data.length;
    const padLen = ((len + 9 + 63) >> 6) << 6;
    const m = new Uint8Array(padLen);
    m.set(data);
    m[len] = 0x80;
    const bitsHi = Math.floor((len * 8) / 0x100000000);
    const bitsLo = (len * 8) >>> 0;
    m[padLen - 8] = (bitsHi >>> 24) & 0xff;
    m[padLen - 7] = (bitsHi >>> 16) & 0xff;
    m[padLen - 6] = (bitsHi >>> 8) & 0xff;
    m[padLen - 5] = bitsHi & 0xff;
    m[padLen - 4] = (bitsLo >>> 24) & 0xff;
    m[padLen - 3] = (bitsLo >>> 16) & 0xff;
    m[padLen - 2] = (bitsLo >>> 8) & 0xff;
    m[padLen - 1] = bitsLo & 0xff;
    const w = new Uint32Array(64);
    for (let off = 0; off < padLen; off += 64) {
      for (let i = 0; i < 16; i++) w[i] = u32be(m, off + i * 4);
      for (let i = 16; i < 64; i++) {
        const a = w[i - 15];
        const b = w[i - 2];
        const s0 = ((a >>> 7) | (a << 25)) ^ ((a >>> 18) | (a << 14)) ^ (a >>> 3);
        const s1 = ((b >>> 17) | (b << 15)) ^ ((b >>> 19) | (b << 13)) ^ (b >>> 10);
        w[i] = (w[i - 16] + s0 + w[i - 7] + s1) >>> 0;
      }
      let [a, b, c, d, e, f, g, h] = H;
      for (let i = 0; i < 64; i++) {
        const S1 = ((e >>> 6) | (e << 26)) ^ ((e >>> 11) | (e << 21)) ^ ((e >>> 25) | (e << 7));
        const ch = (e & f) ^ (~e & g);
        const t1 = (h + S1 + ch + K[i] + w[i]) >>> 0;
        const S0 = ((a >>> 2) | (a << 30)) ^ ((a >>> 13) | (a << 19)) ^ ((a >>> 22) | (a << 10));
        const maj = (a & b) ^ (a & c) ^ (b & c);
        const t2 = (S0 + maj) >>> 0;
        h = g;
        g = f;
        f = e;
        e = (d + t1) >>> 0;
        d = c;
        c = b;
        b = a;
        a = (t1 + t2) >>> 0;
      }
      H[0] = (H[0] + a) >>> 0;
      H[1] = (H[1] + b) >>> 0;
      H[2] = (H[2] + c) >>> 0;
      H[3] = (H[3] + d) >>> 0;
      H[4] = (H[4] + e) >>> 0;
      H[5] = (H[5] + f) >>> 0;
      H[6] = (H[6] + g) >>> 0;
      H[7] = (H[7] + h) >>> 0;
    }
    const out = new Uint8Array(32);
    for (let i = 0; i < 8; i++) {
      out[i * 4] = (H[i] >>> 24) & 0xff;
      out[i * 4 + 1] = (H[i] >>> 16) & 0xff;
      out[i * 4 + 2] = (H[i] >>> 8) & 0xff;
      out[i * 4 + 3] = H[i] & 0xff;
    }
    return out;
  }

  // ---- Crockford Base32（第2章 2.4。core-common の base32 と同じ表）
  const ALPHABET = '0123456789ABCDEFGHJKMNPQRSTVWXYZ';
  function base32(bytes, bitLen) {
    let out = '';
    for (let i = 0; i + 5 <= bitLen; i += 5) {
      let v = 0;
      for (let k = 0; k < 5; k++) {
        const b = i + k;
        v = (v << 1) | ((bytes[b >> 3] >> (7 - (b & 7))) & 1);
      }
      out += ALPHABET[v];
    }
    return out;
  }
  /** 告知コード：SPKI（DER）の SHA-256 の先頭 100 ビット、5文字ごとに `-`、先頭に `NRSD-`。 */
  function noticeCodeOfSpki(spkiDer) {
    const h = sha256(spkiDer);
    const s = base32(h, 100);
    return 'NRSD-' + s.slice(0, 5) + '-' + s.slice(5, 10) + '-' + s.slice(10, 15) + '-' + s.slice(15, 20);
  }

  // ---- DER（X.690）
  function derRead(b, o) {
    // 戻り：{tag, cls, constructed, start(中身), len, end}
    if (o >= b.length) throw new Error('der: eof');
    const t = b[o];
    let tag = t & 0x1f;
    let p = o + 1;
    if (tag === 0x1f) {
      tag = 0;
      let c;
      do {
        c = b[p++];
        tag = (tag << 7) | (c & 0x7f);
      } while (c & 0x80);
    }
    let len = b[p++];
    if (len & 0x80) {
      const n = len & 0x7f;
      if (n === 0 || n > 4) throw new Error('der: length');
      len = 0;
      for (let i = 0; i < n; i++) len = (len << 8) | b[p++];
      len >>>= 0;
    }
    if (p + len > b.length) throw new Error('der: truncated');
    return { tag, cls: t >> 6, constructed: (t & 0x20) !== 0, hdr: o, start: p, len, end: p + len };
  }
  function derChildren(b, node) {
    const out = [];
    let p = node.start;
    while (p < node.end) {
      const c = derRead(b, p);
      out.push(c);
      p = c.end;
    }
    return out;
  }
  function derSlice(b, node) {
    return b.subarray(node.hdr, node.end);
  }
  function derOid(b, node) {
    const v = b.subarray(node.start, node.end);
    const parts = [];
    let acc = 0;
    for (let i = 0; i < v.length; i++) {
      acc = acc * 128 + (v[i] & 0x7f);
      if (!(v[i] & 0x80)) {
        if (parts.length === 0) {
          parts.push(Math.floor(acc / 40) > 2 ? 2 : Math.floor(acc / 40));
          parts.push(acc - parts[0] * 40);
        } else parts.push(acc);
        acc = 0;
      }
    }
    return parts.join('.');
  }
  function derTime(b, node) {
    const s = ascii(b, node.start, node.len);
    if (node.tag === 23) {
      // UTCTime YYMMDDHHMMSSZ（RFC 5280 4.1.2.5.1：50 以上は 19xx）
      const yy = parseInt(s.slice(0, 2), 10);
      const y = yy >= 50 ? 1900 + yy : 2000 + yy;
      return `${y}-${s.slice(2, 4)}-${s.slice(4, 6)}T${s.slice(6, 8)}:${s.slice(8, 10)}:${s.slice(10, 12)}Z`;
    }
    if (node.tag === 24) {
      // GeneralizedTime YYYYMMDDHHMMSSZ（2050 年以降）
      return `${s.slice(0, 4)}-${s.slice(4, 6)}-${s.slice(6, 8)}T${s.slice(8, 10)}:${s.slice(10, 12)}:${s.slice(12, 14)}Z`;
    }
    return s;
  }
  const OID_CN = '2.5.4.3';
  const OID_SAN = '2.5.29.17';
  const OID_BASIC = '2.5.29.19';
  const OID_EC_PUBKEY = '1.2.840.10045.2.1';
  const OID_P256 = '1.2.840.10045.3.1.7';
  const OID_ECDSA_SHA256 = '1.2.840.10045.4.3.2';

  /** 証明書（DER）を読む。SPKI は DER のバイト列そのまま（告知コードの入力）。 */
  function parseCert(der) {
    const cert = derRead(der, 0);
    const [tbs, sigAlg, sigVal] = derChildren(der, cert);
    const f = derChildren(der, tbs);
    let i = 0;
    let version = 1;
    if (f[0].cls === 2 && f[0].tag === 0) {
      version = der[f[0].start + 2] + 1;
      i = 1;
    }
    const serial = hex(der.subarray(f[i].start, f[i].end)).replace(/^0+(?=.)/, '').toUpperCase();
    const issuer = derSlice(der, f[i + 2]);
    const validity = derChildren(der, f[i + 3]);
    const subject = derSlice(der, f[i + 4]);
    const spki = derSlice(der, f[i + 5]);
    const spkiParts = derChildren(der, f[i + 5]);
    const algParts = derChildren(der, spkiParts[0]);
    const keyAlg = derOid(der, algParts[0]);
    const curve = algParts[1] && algParts[1].tag === 6 ? derOid(der, algParts[1]) : null;
    const pubPoint = der.subarray(spkiParts[1].start + 1, spkiParts[1].end); // BIT STRING の未使用ビット数を飛ばす
    const cn = [];
    for (const rdn of derChildren(der, f[i + 4])) {
      for (const atv of derChildren(der, rdn)) {
        const [oid, val] = derChildren(der, atv);
        if (derOid(der, oid) === OID_CN) cn.push(td.decode(der.subarray(val.start, val.end)));
      }
    }
    let san = [];
    let isCa = false;
    for (let k = i + 6; k < f.length; k++) {
      if (f[k].cls === 2 && f[k].tag === 3) {
        for (const ext of derChildren(der, derChildren(der, f[k])[0])) {
          const parts = derChildren(der, ext);
          const oid = derOid(der, parts[0]);
          const oct = parts[parts.length - 1];
          const inner = derRead(der, oct.start);
          if (oid === OID_SAN) {
            for (const g of derChildren(der, inner)) {
              if (g.cls === 2 && g.tag === 6) san.push(ascii(der, g.start, g.len));
            }
          } else if (oid === OID_BASIC) {
            const c = derChildren(der, inner);
            if (c.length && c[0].tag === 1) isCa = der[c[0].start] !== 0;
          }
        }
      }
    }
    const sigAlgOid = derOid(der, derChildren(der, sigAlg)[0]);
    const sig = der.subarray(sigVal.start + 1, sigVal.end);
    return {
      der,
      version,
      serial,
      issuer,
      subject,
      notBefore: derTime(der, validity[0]),
      notAfter: derTime(der, validity[1]),
      spki,
      keyAlg,
      curve,
      pubPoint,
      cn: cn[0] || '',
      san,
      isCa,
      tbs: derSlice(der, tbs),
      sigAlgOid,
      sig,
    };
  }
  /** ECDSA の DER の署名（SEQUENCE{r,s}）を r||s（各32バイト）に。 */
  function ecdsaDerToRaw(sig) {
    const seq = derRead(sig, 0);
    const [r, s] = derChildren(sig, seq);
    const out = new Uint8Array(64);
    const rb = sig.subarray(r.start, r.end);
    const sb = sig.subarray(s.start, s.end);
    out.set(rb.subarray(Math.max(0, rb.length - 32)), 32 - Math.min(32, rb.length));
    out.set(sb.subarray(Math.max(0, sb.length - 32)), 64 - Math.min(32, sb.length));
    return out;
  }
  function subtle() {
    const c = root.crypto || (typeof globalThis !== 'undefined' ? globalThis.crypto : undefined);
    return c && c.subtle ? c.subtle : null;
  }
  /** `child` が `issuer` の鍵で署名されていること（ECDSA P-256 / SHA-256。WebCrypto）。無ければ null。 */
  async function certSignedBy(child, issuer) {
    const s = subtle();
    if (!s) return null;
    if (issuer.keyAlg !== OID_EC_PUBKEY || issuer.curve !== OID_P256 || child.sigAlgOid !== OID_ECDSA_SHA256) return false;
    try {
      const key = await s.importKey('spki', issuer.spki, { name: 'ECDSA', namedCurve: 'P-256' }, false, ['verify']);
      return await s.verify({ name: 'ECDSA', hash: 'SHA-256' }, key, ecdsaDerToRaw(child.sig), child.tbs);
    } catch (e) {
      void e;
      return false;
    }
  }

  // ---- CBOR（RFC 8949。読むだけ）
  function cborDecode(b, o) {
    const r = { v: undefined, end: 0 };
    const ib = b[o];
    const mt = ib >> 5;
    let ai = ib & 0x1f;
    let p = o + 1;
    let n;
    if (ai < 24) n = ai;
    else if (ai === 24) n = b[p++];
    else if (ai === 25) {
      n = u16be(b, p);
      p += 2;
    } else if (ai === 26) {
      n = u32be(b, p);
      p += 4;
    } else if (ai === 27) {
      n = u32be(b, p) * 0x100000000 + u32be(b, p + 4);
      p += 8;
    } else if (ai === 31) n = -1;
    else throw new Error('cbor: ai');
    switch (mt) {
      case 0:
        r.v = n;
        break;
      case 1:
        r.v = -1 - n;
        break;
      case 2:
      case 3: {
        if (n < 0) throw new Error('cbor: indefinite');
        const s = b.subarray(p, p + n);
        p += n;
        r.v = mt === 2 ? s : td.decode(s);
        break;
      }
      case 4: {
        const arr = [];
        if (n < 0) {
          while (b[p] !== 0xff) {
            const c = cborDecode(b, p);
            arr.push(c.v);
            p = c.end;
          }
          p++;
        } else
          for (let i = 0; i < n; i++) {
            const c = cborDecode(b, p);
            arr.push(c.v);
            p = c.end;
          }
        r.v = arr;
        break;
      }
      case 5: {
        const m = new Map();
        const one = () => {
          const k = cborDecode(b, p);
          p = k.end;
          const v = cborDecode(b, p);
          p = v.end;
          m.set(k.v, v.v);
        };
        if (n < 0) {
          while (b[p] !== 0xff) one();
          p++;
        } else for (let i = 0; i < n; i++) one();
        r.v = m;
        break;
      }
      case 6: {
        const c = cborDecode(b, p);
        r.v = { tag: n, value: c.v };
        p = c.end;
        break;
      }
      case 7:
        if (ai === 20) r.v = false;
        else if (ai === 21) r.v = true;
        else if (ai === 22 || ai === 23) r.v = null;
        else if (ai === 25) {
          // 半精度（RFC 8949 付録 D）。n は上で読んだ16ビット。
          const h = n;
          const sgn = h & 0x8000 ? -1 : 1;
          const ex = (h >> 10) & 0x1f;
          const fr = h & 0x3ff;
          r.v = ex === 0 ? sgn * fr * 2 ** -24 : ex === 31 ? (fr ? NaN : sgn * Infinity) : sgn * (1 + fr / 1024) * 2 ** (ex - 15);
        } else if (ai === 26) {
          r.v = new DataView(b.buffer, b.byteOffset + o + 1, 4).getFloat32(0);
        } else if (ai === 27) {
          r.v = new DataView(b.buffer, b.byteOffset + o + 1, 8).getFloat64(0);
        } else r.v = n;
        break;
      default:
        throw new Error('cbor: mt');
    }
    r.end = p;
    return r;
  }
  function mapGet(m, key) {
    if (!(m instanceof Map)) return undefined;
    if (m.has(key)) return m.get(key);
    return undefined;
  }

  // ---- JUMBF（ISO 19566-5）
  function parseBoxes(b, start, end) {
    const out = [];
    let p = start;
    while (p + 8 <= end) {
      let len = u32be(b, p);
      const type = ascii(b, p + 4, 4);
      let hdr = 8;
      if (len === 1) {
        len = u32be(b, p + 8) * 0x100000000 + u32be(b, p + 12);
        hdr = 16;
      } else if (len === 0) len = end - p;
      if (len < hdr || p + len > end) throw new Error('jumbf: box length');
      out.push({ type, start: p + hdr, end: p + len });
      p += len;
    }
    return out;
  }
  /** `jumb` の superbox を木にする。{label, type(uuid hex), children:[], data:[{type,start,end}]} */
  function parseSuperbox(b, box) {
    const inner = parseBoxes(b, box.start, box.end);
    if (!inner.length || inner[0].type !== 'jumd') throw new Error('jumbf: jumd');
    const d = inner[0];
    const uuid = hex(b.subarray(d.start, d.start + 16)).toUpperCase();
    const toggles = b[d.start + 16];
    let p = d.start + 17;
    let label = null;
    if (toggles & 0x02) {
      let e = p;
      while (e < d.end && b[e] !== 0) e++;
      label = td.decode(b.subarray(p, e));
      p = e + 1;
    }
    const node = { label, uuid, children: [], data: [] };
    for (const c of inner.slice(1)) {
      if (c.type === 'jumb') node.children.push(parseSuperbox(b, c));
      else node.data.push(c);
    }
    return node;
  }
  function findChild(node, label) {
    return node.children.find((c) => c.label === label) || null;
  }

  // ---- 容れ物から JUMBF（c2pa の manifest store）を取り出す
  const C2PA = 'c2pa';
  function fromJpeg(b) {
    if (!(b[0] === 0xff && b[1] === 0xd8)) return null;
    let p = 2;
    let en = null;
    const parts = [];
    while (p + 4 <= b.length) {
      if (b[p] !== 0xff) break;
      const marker = b[p + 1];
      if (marker === 0xd8 || (marker >= 0xd0 && marker <= 0xd7) || marker === 0x01) {
        p += 2;
        continue;
      }
      if (marker === 0xd9 || marker === 0xda) break; // EOI・SOS：この先は走査線
      const len = u16be(b, p + 2);
      const s = p + 4;
      const e = p + 2 + len;
      if (marker === 0xeb && e - s > 16 && ascii(b, s, 2) === 'JP') {
        const thisEn = u16be(b, s + 2);
        // 先頭の区画：JP(2) En(2) Z(4) の後に箱（LBox TBox …）。24〜28 バイト目が `c2pa` なら本件
        if (en === null) {
          if (e - s >= 28 && ascii(b, s + 24, 4) === C2PA) {
            en = thisEn;
            parts.push(b.subarray(s + 8, e));
          }
        } else if (thisEn === en) {
          // 続きの区画は LBox・TBox（8バイト）を繰り返すので飛ばす（c2pa-rs の jpeg_io と同じ）
          parts.push(b.subarray(s + 16, e));
        }
      }
      p = e;
    }
    return parts.length ? concat(parts) : null;
  }
  function fromPng(b) {
    const sig = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];
    for (let i = 0; i < 8; i++) if (b[i] !== sig[i]) return null;
    let p = 8;
    while (p + 12 <= b.length) {
      const len = u32be(b, p);
      const type = ascii(b, p + 4, 4);
      if (type === 'caBX') return b.subarray(p + 8, p + 8 + len);
      if (type === 'IEND') break;
      p += 12 + len;
    }
    return null;
  }
  function fromWebp(b) {
    if (ascii(b, 0, 4) !== 'RIFF' || ascii(b, 8, 4) !== 'WEBP') return null;
    let p = 12;
    const end = Math.min(b.length, 8 + u32le(b, 4));
    while (p + 8 <= end) {
      const id = ascii(b, p, 4);
      const len = u32le(b, p + 4);
      if (id === 'C2PA') return b.subarray(p + 8, p + 8 + len);
      p += 8 + len + (len & 1);
    }
    return null;
  }
  function fromTiff(b) {
    const le = b[0] === 0x49 && b[1] === 0x49;
    const be = b[0] === 0x4d && b[1] === 0x4d;
    if (!le && !be) return null;
    const r16 = le ? u16le : u16be;
    const r32 = le ? u32le : u32be;
    const magic = r16(b, 2);
    const big = magic === 43;
    if (magic !== 42 && !big) return null;
    const r64 = (o) => (le ? u32le(b, o + 4) * 0x100000000 + u32le(b, o) : u32be(b, o) * 0x100000000 + u32be(b, o + 4));
    const ifds = [];
    let off = big ? r64(8) : r32(b, 4);
    const seen = new Set();
    while (off && !seen.has(off) && off + 2 <= b.length) {
      seen.add(off);
      const n = big ? r64(off) : r16(b, off);
      const entrySize = big ? 20 : 12;
      const base = off + (big ? 8 : 2);
      const entries = [];
      for (let i = 0; i < n; i++) {
        const e = base + i * entrySize;
        if (e + entrySize > b.length) break;
        const tag = r16(b, e);
        const type = r16(b, e + 2);
        const count = big ? r64(e + 4) : r32(b, e + 4);
        const valOff = big ? e + 12 : e + 8;
        entries.push({ tag, type, count, valOff });
      }
      ifds.push(entries);
      const next = base + n * entrySize;
      off = big ? r64(next) : r32(b, next);
    }
    if (!ifds.length) return null;
    const pick = (entries) => entries.find((e) => e.tag === 0xcd41 && e.type === 7) || null;
    // c2pa-rs は最後の IFD を見て、無ければ最初の IFD（古い TIFF との互換）
    const e = pick(ifds[ifds.length - 1]) || pick(ifds[0]);
    if (!e) return null;
    const inline = big ? 8 : 4;
    const start = e.count <= inline ? e.valOff : big ? r64(e.valOff) : r32(b, e.valOff);
    return b.subarray(start, start + e.count);
  }
  function extractManifestStore(bytes) {
    const b = bytes instanceof Uint8Array ? bytes : new Uint8Array(bytes);
    const tries = [
      ['jpeg', fromJpeg],
      ['png', fromPng],
      ['webp', fromWebp],
      ['tiff', fromTiff],
    ];
    for (const [fmt, f] of tries) {
      const r = f(b);
      if (r) return { format: fmt, jumbf: r };
      if (fmt === 'jpeg' && b[0] === 0xff && b[1] === 0xd8) return { format: fmt, jumbf: null };
      if (fmt === 'png' && b[0] === 0x89 && b[1] === 0x50) return { format: fmt, jumbf: null };
      if (fmt === 'webp' && ascii(b, 0, 4) === 'RIFF') return { format: fmt, jumbf: null };
      if (fmt === 'tiff' && ((b[0] === 0x49 && b[1] === 0x49) || (b[0] === 0x4d && b[1] === 0x4d))) return { format: fmt, jumbf: null };
    }
    return { format: null, jumbf: null };
  }

  // ---- manifest store → 署名の証明書の連なり、claim、jp.nrsd.rights
  function readStore(jumbf) {
    const boxes = parseBoxes(jumbf, 0, jumbf.length);
    const top = boxes.find((x) => x.type === 'jumb');
    if (!top) throw new Error('jumbf: no jumb');
    const store = parseSuperbox(jumbf, top);
    if (store.label !== C2PA) throw new Error('jumbf: not c2pa');
    // 有効な manifest は最後の子（C2PA 技術仕様：active manifest は最後）
    const manifests = store.children;
    if (!manifests.length) throw new Error('jumbf: no manifest');
    const m = manifests[manifests.length - 1];
    const sigBox = findChild(m, 'c2pa.signature');
    const claimBox = findChild(m, 'c2pa.claim.v2') || findChild(m, 'c2pa.claim');
    const assertions = findChild(m, 'c2pa.assertions');
    const out = { manifestLabel: m.label, claimVersion: claimBox && claimBox.label === 'c2pa.claim.v2' ? 2 : 1 };
    if (!sigBox || !sigBox.data.length) throw new Error('jumbf: no signature');
    const sigBytes = jumbf.subarray(sigBox.data[0].start, sigBox.data[0].end);
    let cose = cborDecode(sigBytes, 0).v;
    if (cose && cose.tag === 18) cose = cose.value;
    if (!Array.isArray(cose) || cose.length !== 4) throw new Error('cose: not Sign1');
    const protectedMap = cose[0] && cose[0].length ? cborDecode(cose[0], 0).v : new Map();
    const unprotectedMap = cose[1] instanceof Map ? cose[1] : new Map();
    let chain = mapGet(protectedMap, 33);
    if (chain === undefined) chain = mapGet(protectedMap, 'x5chain');
    if (chain === undefined) chain = mapGet(unprotectedMap, 33);
    if (chain === undefined) chain = mapGet(unprotectedMap, 'x5chain');
    if (chain === undefined) throw new Error('cose: no x5chain');
    const certs = (Array.isArray(chain) ? chain : [chain]).map((c) => parseCert(c));
    out.certs = certs;
    out.alg = mapGet(protectedMap, 1);
    if (claimBox && claimBox.data.length) {
      const claim = cborDecode(jumbf.subarray(claimBox.data[0].start, claimBox.data[0].end), 0).v;
      out.claim = claim;
      out.title = mapGet(claim, 'dc:title');
      const gen = mapGet(claim, 'claim_generator_info');
      out.generator = Array.isArray(gen) && gen[0] instanceof Map ? mapGet(gen[0], 'name') : undefined;
    }
    out.rights = null;
    if (assertions) {
      const r = findChild(assertions, 'jp.nrsd.rights');
      if (r && r.data.length) {
        try {
          out.rights = JSON.parse(td.decode(jumbf.subarray(r.data[0].start, r.data[0].end)));
        } catch (e) {
          void e;
        }
      }
    }
    return out;
  }

  /** 連なりの最後が自己署名の認証局なら告知コード。core-identity の expected_notice_code と同じ条件。 */
  async function expectedNoticeCode(certs) {
    const last = certs[certs.length - 1];
    if (!last) return { code: null, reason: 'empty' };
    if (!eq(last.issuer, last.subject) || !last.isCa) return { code: null, reason: 'not-self-signed-ca' };
    const ok = await certSignedBy(last, last);
    if (ok === false) return { code: null, reason: 'bad-self-signature' };
    return { code: noticeCodeOfSpki(last.spki), selfSignatureChecked: ok === true };
  }

  /** 画像1枚の確かめ（頁とアプリ G-13 で同じ物を示す）。 */
  async function inspectImage(bytes) {
    const { format, jumbf } = extractManifestStore(bytes);
    const res = { format, hasManifest: !!jumbf, signer: null, noticeCode: null, noticeReason: null, rights: null, claimVersion: null };
    if (!jumbf) return res;
    const st = readStore(jumbf);
    res.claimVersion = st.claimVersion;
    res.title = st.title;
    res.generator = st.generator;
    const leaf = st.certs[0];
    res.signer = {
      handle: leaf.cn,
      accounts: leaf.san.slice(),
      serial: leaf.serial,
      notBefore: leaf.notBefore,
      notAfter: leaf.notAfter,
      chainLength: st.certs.length,
      rootSpkiSha256: hex(sha256(st.certs[st.certs.length - 1].spki)),
    };
    const nc = await expectedNoticeCode(st.certs);
    res.noticeCode = nc.code;
    res.noticeReason = nc.reason || null;
    res.selfSignatureChecked = nc.selfSignatureChecked === true;
    res.rights = st.rights;
    res.rootDer = st.certs[st.certs.length - 1].der;
    return res;
  }

  // ---- 同封文書（第5章 3.4。core-rights の verify.rs と同じ判定）
  function parseErrata(text) {
    const originals = [];
    const corrected = [];
    let file = '';
    for (let line of text.split('\n')) {
      line = line.replace(/\r$/, '');
      if (line.startsWith('file: ')) file = line.slice(6).trim();
      else if (line.startsWith('original-sha256: ')) originals.push([file, line.slice(17).trim()]);
      else if (line.startsWith('corrected-sha256: ')) corrected.push([file, line.slice(18).trim()]);
    }
    return { originals, corrected };
  }
  /** JWS（flattened・detached・ES256・x5c）。戻り：{ok, certs, reason} */
  async function verifyJws(jwsJson, payload) {
    let jws;
    try {
      jws = JSON.parse(td.decode(jwsJson));
    } catch (e) {
      void e;
      return { ok: false, reason: 'form' };
    }
    if (!jws || typeof jws.protected !== 'string' || typeof jws.signature !== 'string') return { ok: false, reason: 'form' };
    let header;
    try {
      header = JSON.parse(td.decode(b64decode(jws.protected)));
    } catch (e) {
      void e;
      return { ok: false, reason: 'form' };
    }
    // 署名の時刻は JAdES（ETSI TS 119 182-1 V1.2.1 5.1.11）の `iat`（整数）。無ければ形の誤り（第1章 8.3。core-store の `header()` と同じ）
    if (header.alg !== 'ES256' || !Array.isArray(header.x5c) || header.x5c.length < 2 || !Number.isInteger(header.iat)) return { ok: false, reason: 'form' };
    const certs = header.x5c.map((c) => parseCert(b64decode(c)));
    const s = subtle();
    if (!s) return { ok: null, certs, reason: 'no-webcrypto' };
    const input = te.encode(jws.protected + '.' + b64encode(payload, true));
    try {
      const key = await s.importKey('spki', certs[0].spki, { name: 'ECDSA', namedCurve: 'P-256' }, false, ['verify']);
      const sig = b64decode(jws.signature);
      const ok = await s.verify({ name: 'ECDSA', hash: 'SHA-256' }, key, sig, input);
      if (!ok) return { ok: false, certs, reason: 'signature' };
    } catch (e) {
      void e;
      return { ok: false, certs, reason: 'signature' };
    }
    const chainOk = await certSignedBy(certs[0], certs[1]);
    if (chainOk === false) return { ok: false, certs, reason: 'chain' };
    return { ok: true, certs };
  }
  // ---- 作り直しの宣言のたどり（第5章 3.4、第2章 3.6。core-rights の transition と同じ規則と理由）
  const TRANSITION_SCHEMA = 'nrsd.root_transition/1';
  const MAX_TRANSITIONS = 16;
  const TRANSITION_REASONS = ['twenty_years', 'lost_without_backup', 'suspected_leak'];
  const B64_STD = /^[A-Za-z0-9+/]+={0,2}$/;
  const B64_URL = /^[A-Za-z0-9_-]+$/;
  /** 1つの宣言：本文への署名と連なり、`x5c[1]` と本文の `before` が同じ、本文が形に合う。戻り：{before, after, hop} か null */
  async function openTransition(t) {
    if (!t || typeof t.payload !== 'string' || typeof t.protected !== 'string' || typeof t.signature !== 'string') return null;
    if (!B64_URL.test(t.payload)) return null;
    const payload = b64decode(t.payload);
    if (b64encode(payload, true) !== t.payload) return null; // 正規の形だけ（Rust の base64 と同じ）
    const v = await verifyJws(te.encode(JSON.stringify({ protected: t.protected, signature: t.signature })), payload);
    if (v.ok !== true) return null;
    let body;
    try {
      body = JSON.parse(td.decode(payload));
    } catch (e) {
      void e;
      return null;
    }
    if (!body || typeof body !== 'object' || Object.keys(body).sort().join(',') !== 'after,at,before,reason,schema') return null;
    if (body.schema !== TRANSITION_SCHEMA || !TRANSITION_REASONS.includes(body.reason) || typeof body.at !== 'string') return null;
    if (typeof body.before !== 'string' || typeof body.after !== 'string' || !B64_STD.test(body.before) || !B64_STD.test(body.after)) return null;
    const before = b64decode(body.before);
    const after = b64decode(body.after);
    if (!eq(v.certs[1].der, before)) return null;
    let oldCode, newCode;
    try {
      oldCode = noticeCodeOfSpki(parseCert(before).spki);
      newCode = noticeCodeOfSpki(parseCert(after).spki);
    } catch (e) {
      void e;
      return null;
    }
    return { before, after, hop: { old_code: oldCode, new_code: newCode, reason: body.reason, at: body.at } };
  }
  /** 個人のルートは公開鍵で見る（SubjectPublicKeyInfo の DER の一致。初めての時刻証明で延ばして証明書が変わっても同じ
   * ルート。core-store の B-033 の `same_root` と同じ。P-6 の段1設計 決め16）。読めなければ偽 */
  function sameRoot(aDer, bDer) {
    try {
      return eq(parseCert(aDer).spki, parseCert(bDer).spki);
    } catch (e) {
      void e;
      return false;
    }
  }
  /** 画像のルートから宣言を順にたどり、`targetRootDer` に着けば経た作り直し。戻り：{ok:true, hops} か {ok:false, reason} */
  async function followTransitions(imageRootDer, targetRootDer, list) {
    if (list.length > MAX_TRANSITIONS) return { ok: false, reason: 'transitions' };
    let cur = imageRootDer;
    const hops = [];
    for (let i = 0; i < list.length; i++) {
      const o = await openTransition(list[i]);
      if (!o) return { ok: false, reason: 'transition ' + i };
      if (!sameRoot(o.before, cur)) return { ok: false, reason: 'transition ' + i + ' root' };
      cur = o.after;
      hops.push(o.hop);
    }
    return sameRoot(cur, targetRootDer) ? { ok: true, hops } : { ok: false, reason: 'root' };
  }
  /** `.sig` の `transitions`：無ければ []、配列でなければ null（`.sig` ごと読めない扱い。core-rights の ErrataSigIn と同じ） */
  function transitionsOf(sigBytes) {
    try {
      const j = JSON.parse(td.decode(sigBytes));
      if (!j || typeof j !== 'object' || !('transitions' in j)) return [];
      return Array.isArray(j.transitions) ? j.transitions : null;
    } catch (e) {
      void e;
      return null;
    }
  }

  /**
   * files: [{name, bytes}]（フォルダーの中の `00_RIGHTS*`）。manifestHashes: [[name, hex]]。imageRootDer: 画像の個人のルート（DER）か null。
   * 戻り：{matched, mismatched, missing, extra, errata:[{name, verdict:'legitimate'|'unsigned'|'not-legitimate', reasons, hops}]}
   */
  async function verifyEnclosure(files, manifestHashes, imageRootDer) {
    const rep = { matched: [], mismatched: [], missing: [], extra: [], errata: [] };
    const byName = new Map();
    for (const f of files) if (f.name.startsWith('00_RIGHTS')) byName.set(f.name, f.bytes);
    const names = [...byName.keys()].sort();
    for (const [name, h] of manifestHashes) {
      const b = byName.get(name);
      if (!b) rep.missing.push(name);
      else if (hex(sha256(b)) === h) rep.matched.push(name);
      else rep.mismatched.push(name);
    }
    for (const name of names) {
      if (manifestHashes.some(([n]) => n === name)) continue;
      if (name.endsWith('.sig')) continue;
      if (name.startsWith('00_RIGHTS_ERRATA') && name.endsWith('.txt')) {
        const text = byName.get(name);
        const sig = byName.get(name + '.sig');
        if (!sig) {
          rep.errata.push({ name, verdict: 'unsigned', reasons: [], hops: [] });
          continue;
        }
        const reasons = [];
        let hops = [];
        const v = await verifyJws(sig, text);
        const ts = transitionsOf(sig);
        if (v.ok === false || ts === null) reasons.push('signature');
        else if (v.ok === null) reasons.push('no-webcrypto');
        else if (!imageRootDer) reasons.push('no image root');
        else if (!sameRoot(v.certs[1].der, imageRootDer)) {
          const f = await followTransitions(imageRootDer, v.certs[1].der, ts);
          if (f.ok) hops = f.hops;
          else reasons.push(f.reason);
        }
        const parsed = parseErrata(td.decode(text));
        if (!parsed.originals.length) reasons.push('no original hash');
        for (const [file, hx] of parsed.originals) {
          if (!manifestHashes.some(([n, h]) => n === file && h === hx)) reasons.push('original ' + file);
        }
        rep.errata.push({ name, verdict: reasons.length ? 'not-legitimate' : 'legitimate', reasons, hops: reasons.length ? [] : hops });
      } else rep.extra.push(name);
    }
    return rep;
  }

  // ---- Deed（第5章 3.1。core-rights の Deed::deed と同じ表）
  function sections(body) {
    const out = new Map();
    let key = null;
    let buf = [];
    const flush = () => {
      if (key !== null) {
        while (buf.length && buf[buf.length - 1].trim() === '') buf.pop();
        out.set(key, buf.join('\n'));
      }
      buf = [];
    };
    for (const line of body.split('\n')) {
      if (line.startsWith('## ')) {
        flush();
        key = line.slice(3).trim();
      } else if (key !== null) buf.push(line);
    }
    flush();
    return out;
  }
  function nameAndBody(section) {
    const lines = section.split('\n');
    const name = (lines.shift() || '').trim();
    return [name, lines.join('\n').trim()];
  }
  /** 前書き（`---`）を落とした本文。 */
  function stripFront(md) {
    if (!md.startsWith('---')) return md;
    const i = md.indexOf('\n---', 3);
    if (i < 0) return md;
    const rest = md.slice(i + 4);
    return rest.startsWith('\n') ? rest.slice(1) : rest;
  }
  function parseScope(short) {
    let base = null;
    const addons = new Set();
    for (const part of String(short).trim().split('+')) {
      const p = part.trim();
      if ((p === 'P1' || p === 'P2') && base === null) base = p;
      else if (p === 'A1' || p === 'A2' || p === 'A3') addons.add(p);
      else return null;
    }
    if (!base) return null;
    return { base, addons: [...addons].sort() };
  }
  const ALWAYS = ['cond.commercial', 'cond.transfer', 'cond.rights', 'cond.provenance'];
  function deed(short, scopeMd) {
    const sc = parseScope(short);
    if (!sc) return null;
    const secs = sections(stripFront(scopeMd));
    const t = { can: [], conditions: [], cannot: [] };
    for (const k of [sc.base, ...sc.addons]) if (secs.has(k)) t.can.push(nameAndBody(secs.get(k))[0]);
    for (const k of ALWAYS) if (secs.has(k)) t.conditions.push(secs.get(k).trim());
    for (const a of ['A1', 'A2', 'A3']) if (!sc.addons.includes(a) && secs.has('no.' + a)) t.cannot.push(secs.get('no.' + a).trim());
    return t;
  }
  /** ODRL の Offer から短い表記（`nrsd:scope`）。無ければ permission から組み立てる。 */
  function scopeOfOffer(offer) {
    if (offer && typeof offer['nrsd:scope'] === 'string') return offer['nrsd:scope'];
    if (!offer || !Array.isArray(offer.permission)) return null;
    const acts = new Set(offer.permission.map((p) => p.action));
    let s = acts.has('print') ? 'P2' : 'P1';
    if (acts.has('distribute')) s += '+A1';
    if (acts.has('modify')) s += '+A2';
    if (acts.has('nrsd:aiTraining')) s += '+A3';
    return s;
  }

  const api = {
    hex,
    fromHex,
    sha256,
    base32,
    b64decode,
    b64encode,
    noticeCodeOfSpki,
    parseCert,
    ecdsaDerToRaw,
    cborDecode,
    parseBoxes,
    parseSuperbox,
    fromJpeg,
    fromPng,
    fromWebp,
    fromTiff,
    extractManifestStore,
    readStore,
    expectedNoticeCode,
    inspectImage,
    parseErrata,
    verifyJws,
    openTransition,
    sameRoot,
    followTransitions,
    verifyEnclosure,
    sections,
    nameAndBody,
    stripFront,
    parseScope,
    deed,
    scopeOfOffer,
  };
  root.NrsdVerify = api;
  if (typeof module !== 'undefined' && module.exports) module.exports = api;
})(typeof globalThis !== 'undefined' ? globalThis : this);
