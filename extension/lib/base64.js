// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// base64（RFC 4648 §4）。service worker には FileReader が無いので自前。Node の試験では module.exports。
(function (root) {
  const NrsdCapture = root.NrsdCapture || (root.NrsdCapture = {});
  const T = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/';

  function encode(bytes) {
    let out = '';
    const n = bytes.length;
    let i = 0;
    for (; i + 2 < n; i += 3) {
      const v = (bytes[i] << 16) | (bytes[i + 1] << 8) | bytes[i + 2];
      out += T[v >> 18] + T[(v >> 12) & 63] + T[(v >> 6) & 63] + T[v & 63];
    }
    if (i < n) {
      const v = (bytes[i] << 16) | ((i + 1 < n ? bytes[i + 1] : 0) << 8);
      out += T[v >> 18] + T[(v >> 12) & 63] + (i + 1 < n ? T[(v >> 6) & 63] : '=') + '=';
    }
    return out;
  }

  function decode(text) {
    const clean = text.replace(/[^A-Za-z0-9+/]/g, '');
    const len = clean.length;
    const out = new Uint8Array(Math.floor((len * 3) / 4));
    let o = 0;
    for (let i = 0; i < len; i += 4) {
      const a = T.indexOf(clean[i]);
      const b = i + 1 < len ? T.indexOf(clean[i + 1]) : -1;
      const c = i + 2 < len ? T.indexOf(clean[i + 2]) : -1;
      const d = i + 3 < len ? T.indexOf(clean[i + 3]) : -1;
      if (b < 0) break;
      out[o++] = (a << 2) | (b >> 4);
      if (c >= 0) out[o++] = ((b & 15) << 4) | (c >> 2);
      if (d >= 0) out[o++] = ((c & 3) << 6) | d;
    }
    return out.subarray(0, o);
  }

  NrsdCapture.base64 = { encode, decode };
  if (typeof module !== 'undefined' && module.exports) module.exports = NrsdCapture.base64;
})(globalThis);
