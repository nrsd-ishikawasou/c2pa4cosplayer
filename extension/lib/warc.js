// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// WARC 1.1 の記録（ISO 28500:2017。第6章 2.2.1）。見出しは core-case の warc.rs と同じ。ブロックのハッシュは sha256:<16進>。
(function (root) {
  const NrsdCapture = root.NrsdCapture || (root.NrsdCapture = {});
  const enc = new TextEncoder();

  async function sha256Hex(bytes) {
    const h = await crypto.subtle.digest('SHA-256', bytes);
    return Array.from(new Uint8Array(h), (b) => b.toString(16).padStart(2, '0')).join('');
  }

  function uuidUrn() {
    return '<urn:uuid:' + crypto.randomUUID() + '>';
  }

  /**
   * 1つの記録のバイト列（見出し CRLF CRLF ブロック CRLF CRLF）。
   * fields は [[name, value]]。WARC-Type・WARC-Date・WARC-Record-ID・Content-Type・Content-Length・WARC-Block-Digest は本関数が置く。
   */
  async function record(type, date, contentType, body, fields) {
    const id = uuidUrn();
    const digest = 'sha256:' + (await sha256Hex(body));
    const lines = [
      'WARC/1.1',
      'WARC-Type: ' + type,
      'WARC-Date: ' + date,
      'WARC-Record-ID: ' + id,
      ...fields.map(([k, v]) => k + ': ' + v),
      'Content-Type: ' + contentType,
      'Content-Length: ' + body.length,
      'WARC-Block-Digest: ' + digest,
    ];
    const head = enc.encode(lines.join('\r\n') + '\r\n\r\n');
    const tail = enc.encode('\r\n\r\n');
    return { id, digest, bytes: NrsdCapture.zip.concat([head, body, tail]) };
  }

  function warcFields(pairs) {
    return enc.encode(
      pairs.map(([k, v]) => k + ': ' + String(v).replace(/\r?\n/g, ' ')).join('\r\n') + '\r\n',
    );
  }

  async function warcinfo(date, software) {
    const body = warcFields([
      ['software', software],
      ['format', 'WARC File Format 1.1'],
      ['conformsTo', 'https://iipc.github.io/warc-specifications/specifications/warc-format/warc-1.1/'],
    ]);
    return record('warcinfo', date, 'application/warc-fields', body, []);
  }

  async function resource(date, infoId, uri, contentType, body) {
    return record('resource', date, contentType, body, [
      ['WARC-Target-URI', uri],
      ['WARC-Warcinfo-ID', infoId],
    ]);
  }

  async function metadata(date, infoId, uri, pairs) {
    return record('metadata', date, 'application/warc-fields', warcFields(pairs), [
      ['WARC-Target-URI', uri],
      ['WARC-Warcinfo-ID', infoId],
    ]);
  }

  /** 記録の見出しを読む（試験と確かめ）。 */
  function parseHeaders(recordBytes) {
    const dec = new TextDecoder();
    const text = dec.decode(recordBytes);
    const end = text.indexOf('\r\n\r\n');
    const head = text.slice(0, end).split('\r\n');
    const out = { version: head[0] };
    for (const line of head.slice(1)) {
      const i = line.indexOf(': ');
      out[line.slice(0, i)] = line.slice(i + 2);
    }
    return out;
  }

  NrsdCapture.warc = { record, warcinfo, resource, metadata, warcFields, sha256Hex, parseHeaders };
  if (typeof module !== 'undefined' && module.exports) module.exports = NrsdCapture.warc;
})(globalThis);
