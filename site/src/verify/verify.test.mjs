// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 手順9：verify.js の試験（node --test）。既知の値（FIPS 180-4、RFC 8949 付録 A）と、組み立てた容れ物、
// Rust が書いた試験ベクトル（dev/schemas/vectors、site/vectors）で確かめる。
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import { readFileSync, existsSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const require = createRequire(import.meta.url);
const V = require('./verify.js');
const here = dirname(fileURLToPath(import.meta.url));
const SITE = join(here, '..', '..');
const VECTORS = join(SITE, '..', 'dev', 'schemas', 'vectors');
const te = new TextEncoder();

function be32(n) {
  return [(n >>> 24) & 255, (n >>> 16) & 255, (n >>> 8) & 255, n & 255];
}
function le32(n) {
  return [n & 255, (n >>> 8) & 255, (n >>> 16) & 255, (n >>> 24) & 255];
}
function box(type, payload) {
  return [...be32(8 + payload.length), ...te.encode(type), ...payload];
}
function jumd(uuidHex, label) {
  return box('jumd', [...V.fromHex(uuidHex), 0x03, ...te.encode(label), 0]);
}
const UUID_C2PA = '6332706100110010800000AA00389B71';
const UUID_MANIFEST = '6332706100110010800000AA00389B72';
const UUID_JSON = '6A736F6E00110010800000AA00389B71';
/** 試験用の manifest store：c2pa > manifest > (c2pa.assertions > jp.nrsd.rights(json)), c2pa.claim.v2(cbor), c2pa.signature(cbor) */
function storeBytes(sigCbor, rightsJson, claimCbor) {
  const rights = box('jumb', [...jumd(UUID_JSON, 'jp.nrsd.rights'), ...box('json', [...te.encode(rightsJson)])]);
  const assertions = box('jumb', [...jumd(UUID_MANIFEST, 'c2pa.assertions'), ...rights]);
  const claim = box('jumb', [...jumd(UUID_MANIFEST, 'c2pa.claim.v2'), ...box('cbor', claimCbor)]);
  const sig = box('jumb', [...jumd(UUID_MANIFEST, 'c2pa.signature'), ...box('cbor', sigCbor)]);
  const manifest = box('jumb', [...jumd(UUID_MANIFEST, 'urn:c2pa:0000'), ...assertions, ...claim, ...sig]);
  return new Uint8Array(box('jumb', [...jumd(UUID_C2PA, 'c2pa'), ...manifest]));
}

test('sha256 known values', () => {
  assert.equal(V.hex(V.sha256(new Uint8Array(0))), 'e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855');
  assert.equal(V.hex(V.sha256(te.encode('abc'))), 'ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad');
  assert.equal(
    V.hex(V.sha256(te.encode('abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq'))),
    '248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1',
  );
  // 64 バイト境界（詰め物が次のブロックへ）
  assert.equal(V.hex(V.sha256(new Uint8Array(64))), 'f5a5fd42d16a20302798ef6ed309979b43003d2320d9f0e8ea9831a92759fb4b');
});

test('base64 keeps trailing bytes, url-safe round trip', () => {
  for (const n of [0, 1, 2, 3, 4, 31, 32, 33, 100]) {
    const b = new Uint8Array(n).map((_, i) => (i * 37 + 11) & 255);
    assert.deepEqual(V.b64decode(V.b64encode(b, false)), b);
    assert.deepEqual(V.b64decode(V.b64encode(b, true)), b);
  }
  assert.equal(V.b64encode(te.encode('IETF'), false), 'SUVURg==');
});

test('crockford base32 and the notice code shape', () => {
  assert.equal(V.base32(new Uint8Array(13), 100), '00000000000000000000');
  assert.equal(V.base32(new Uint8Array(13).fill(0xff), 100), 'ZZZZZZZZZZZZZZZZZZZZ');
  const c = V.noticeCodeOfSpki(te.encode('x'));
  assert.match(c, /^NRSD-[0-9A-HJKMNP-TV-Z]{5}-[0-9A-HJKMNP-TV-Z]{5}-[0-9A-HJKMNP-TV-Z]{5}-[0-9A-HJKMNP-TV-Z]{5}$/);
  assert.equal(c.length, 28);
});

test('cbor decodes the RFC 8949 appendix A examples', () => {
  const d = (h) => V.cborDecode(V.fromHex(h), 0).v;
  assert.equal(d('1864'), 100);
  assert.equal(d('3903e7'), -1000);
  assert.equal(d('6161'), 'a');
  assert.deepEqual(d('83010203'), [1, 2, 3]);
  assert.deepEqual([...d('a201020304')], [
    [1, 2],
    [3, 4],
  ]);
  const t = d('d818456449455446');
  assert.equal(t.tag, 24);
  assert.deepEqual(t.value, V.fromHex('6449455446'));
  assert.equal(d('f5'), true);
  assert.equal(d('f93c00'), 1.0);
  assert.equal(d('fa47c35000'), 100000.0);
  assert.deepEqual(d('9f0102ff'), [1, 2]);
});

test('der: certificate, times before and after 2050, ecdsa signature to raw', () => {
  const fx = JSON.parse(readFileSync(join(VECTORS, 'certs.json'), 'utf8'));
  const root = V.parseCert(V.fromHex(fx.root.der));
  const leaf = V.parseCert(V.fromHex(fx.signing.der));
  assert.equal(root.cn, fx.root.cn);
  assert.equal(root.isCa, true);
  assert.equal(root.notAfter, fx.root.not_after);
  assert.equal(root.notBefore, fx.root.not_before);
  assert.equal(leaf.cn, fx.signing.cn);
  assert.deepEqual(leaf.san, fx.signing.san);
  assert.equal(leaf.isCa, false);
  assert.equal(V.noticeCodeOfSpki(root.spki), fx.notice_code);
  assert.equal(V.hex(root.spki), fx.root.spki_der);
  assert.equal(V.ecdsaDerToRaw(root.sig).length, 64);
});

test('roots compare by key: a root extended with the same key is the same root (P-6 決め16)', async () => {
  const fx = JSON.parse(readFileSync(join(VECTORS, 'certs.json'), 'utf8'));
  const root = V.fromHex(fx.root.der);
  const leaf = V.fromHex(fx.signing.der);
  // 同じ鍵で notAfter だけ違う証明書：GeneralizedTime の年の1字を替える（比べは署名を見ないので足りる）
  const ext = Uint8Array.from(root);
  const time = te.encode(fx.root.not_after.replace(/[-:T]/g, ''));
  let at = -1;
  for (let i = 0; i + 2 + time.length <= ext.length; i++) {
    if (ext[i] === 0x18 && ext[i + 1] === time.length && time.every((b, j) => ext[i + 2 + j] === b)) {
      at = i + 2;
      break;
    }
  }
  assert.ok(at > 0, 'notAfter の GeneralizedTime');
  ext[at + 2] = 0x38; // 2066 → 2086
  assert.equal(V.parseCert(ext).notAfter, fx.root.not_after.replace('2066', '2086'));
  assert.ok(V.sameRoot(root, ext));
  assert.ok(!V.sameRoot(root, leaf));
  assert.ok(!V.sameRoot(root, new Uint8Array([1, 2, 3])));
  assert.deepEqual(await V.followTransitions(root, ext, []), { ok: true, hops: [] });
  assert.deepEqual(await V.followTransitions(root, leaf, []), { ok: false, reason: 'root' });
});

test('der: self-signed root verifies with WebCrypto, leaf is signed by root', async () => {
  const fx = JSON.parse(readFileSync(join(VECTORS, 'certs.json'), 'utf8'));
  const root = V.parseCert(V.fromHex(fx.root.der));
  const leaf = V.parseCert(V.fromHex(fx.signing.der));
  const r = await V.expectedNoticeCode([leaf, root]);
  assert.equal(r.code, fx.notice_code);
  assert.equal(r.selfSignatureChecked, true);
  const only = await V.expectedNoticeCode([leaf]);
  assert.equal(only.code, null);
  assert.equal(only.reason, 'not-self-signed-ca');
});

test('notice-code vectors agree with Rust', () => {
  const vs = JSON.parse(readFileSync(join(VECTORS, 'notice-code.json'), 'utf8'));
  assert.ok(vs.length >= 3);
  for (const v of vs) assert.equal(V.noticeCodeOfSpki(V.fromHex(v.spki_der)), v.notice_code, v.name);
});

function fakeSign1(certsHex) {
  // COSE_Sign1 = 18([protected(bstr: {1: -7, 33: [certs]}), {}, null, sig])
  const certs = certsHex.map((h) => V.fromHex(h));
  const bstr = (b) => [0x58, b.length, ...b]; // 256 未満
  const bstrLong = (b) => (b.length < 256 ? bstr(b) : [0x59, b.length >> 8, b.length & 255, ...b]);
  const prot = [0xa2, 0x01, 0x26, 0x18, 0x21, 0x80 | certs.length, ...certs.flatMap((c) => bstrLong(c))];
  return new Uint8Array([0xd2, 0x84, ...bstrLong(new Uint8Array(prot)), 0xa0, 0xf6, 0x41, 0x00]);
}

test('store: x5chain from the protected header, claim v2, rights assertion', async () => {
  const fx = JSON.parse(readFileSync(join(VECTORS, 'certs.json'), 'utf8'));
  const sig = fakeSign1([fx.signing.der, fx.root.der]);
  const rights = JSON.stringify({ scope_id: 'P2+A1', enclosure_sha256: [['00_RIGHTS_README.txt', 'ab'.repeat(32)]] });
  const claim = new Uint8Array([0xa1, 0x68, ...te.encode('dc:title'), 0x61, 0x78]); // {"dc:title":"x"}
  const store = storeBytes(sig, rights, claim);
  const st = V.readStore(store);
  assert.equal(st.claimVersion, 2);
  assert.equal(st.title, 'x');
  assert.equal(st.certs.length, 2);
  assert.equal(st.rights.scope_id, 'P2+A1');
  const png = new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, ...be32(store.length), ...te.encode('caBX'), ...store, 0, 0, 0, 0, ...be32(0), ...te.encode('IEND'), 0, 0, 0, 0]);
  const r = await V.inspectImage(png);
  assert.equal(r.format, 'png');
  assert.equal(r.noticeCode, fx.notice_code);
  assert.equal(r.signer.handle, fx.signing.cn);
  assert.deepEqual(r.rights.enclosure_sha256[0][0], '00_RIGHTS_README.txt');
});

test('containers: jpeg app11 split, webp chunk, tiff both endians and last-ifd rule', () => {
  const payload = new Uint8Array(70000).map((_, i) => (i * 7) & 255);
  const store = new Uint8Array([...be32(payload.length + 8), ...te.encode('jumb'), ...payload]);
  // jumd の UUID の先頭4バイト（`c2pa`）が 24〜28 バイト目に来るよう中身を作る
  store.set([...be32(30), ...te.encode('jumd'), ...te.encode('c2pa')], 8);
  const max = 65535 - 2 - 16;
  const segs = [];
  let z = 1;
  for (let p = 0; p < store.length; ) {
    const n = Math.min(max, store.length - p);
    const head = z === 1 ? [0x4a, 0x50, 0x02, 0x11, ...be32(z)] : [0x4a, 0x50, 0x02, 0x11, ...be32(z), ...store.subarray(0, 8)];
    const body = [...head, ...store.subarray(p, p + n)];
    segs.push(0xff, 0xeb, ((body.length + 2) >> 8) & 255, (body.length + 2) & 255, ...body);
    p += n;
    z++;
  }
  const jpeg = new Uint8Array([0xff, 0xd8, 0xff, 0xe0, 0, 4, 0, 0, ...segs, 0xff, 0xda, 0, 2, 0xff, 0xd9]);
  assert.ok(z > 2, 'two or more segments');
  assert.deepEqual(V.fromJpeg(jpeg), store);

  const odd = new Uint8Array([1, 2, 3]);
  const webp = new Uint8Array([...te.encode('RIFF'), ...le32(4 + 8 + 4 + 8 + 4), ...te.encode('WEBP'), ...te.encode('VP8X'), ...le32(4), 0, 0, 0, 0, ...te.encode('C2PA'), ...le32(3), ...odd, 0]);
  assert.deepEqual(V.fromWebp(webp), odd);

  const data = new Uint8Array([9, 8, 7, 6, 5]);
  const tiffLE = new Uint8Array([0x49, 0x49, 42, 0, ...le32(8), 1, 0, 0x41, 0xcd, 7, 0, ...le32(5), ...le32(26), ...le32(0), ...data]);
  assert.deepEqual(V.fromTiff(tiffLE), data);
  const tiffBE = new Uint8Array([0x4d, 0x4d, 0, 42, ...be32(8), 0, 1, 0xcd, 0x41, 0, 7, ...be32(5), ...be32(26), ...be32(0), ...data]);
  assert.deepEqual(V.fromTiff(tiffBE), data);
  // 2つの IFD：最後の IFD に無ければ最初の IFD を見る
  // IFD0（8〜25）→ IFD1（26〜31、項目なし）→ データ（32〜）
  const two = new Uint8Array([0x49, 0x49, 42, 0, ...le32(8), 1, 0, 0x41, 0xcd, 7, 0, ...le32(5), ...le32(32), ...le32(26), 0, 0, ...le32(0), ...data]);
  assert.deepEqual(V.fromTiff(two), data);
  assert.equal(V.fromTiff(new Uint8Array([0x49, 0x49, 42, 0, ...le32(8), 0, 0, ...le32(0)])), null);
});

test('errata header and scope parsing', () => {
  const p = V.parseErrata('c2pa4cosplayer errata\r\nfile: 00_RIGHTS_JP.txt\r\noriginal-sha256: aa\r\ncorrected-sha256: bb\r\n');
  assert.deepEqual(p.originals, [['00_RIGHTS_JP.txt', 'aa']]);
  assert.deepEqual(p.corrected, [['00_RIGHTS_JP.txt', 'bb']]);
  assert.deepEqual(V.parseScope('A1+P2+A1'), { base: 'P2', addons: ['A1'] });
  assert.equal(V.parseScope('P1+P2'), null);
  assert.equal(V.parseScope('X'), null);
  assert.equal(V.scopeOfOffer({ permission: [{ action: 'display' }, { action: 'print' }, { action: 'modify' }] }), 'P2+A2');
});

test('deed vectors agree with Rust for every scope and language', () => {
  const p = join(SITE, 'vectors', 'deed.json');
  assert.ok(existsSync(p), 'site/vectors/deed.json は refbuild が書く');
  const vs = JSON.parse(readFileSync(p, 'utf8'));
  assert.ok(vs.cases.length >= 12);
  for (const c of vs.cases) {
    for (const lang of ['ja', 'zh', 'en']) {
      const md = readFileSync(join(SITE, '..', 'reference', 'src', 'texts', `scope.${lang}.md`), 'utf8');
      assert.deepEqual(V.deed(c.scope, md), c.deed[lang], `${c.scope} ${lang}`);
      assert.equal(V.scopeOfOffer(c.offer), c.scope);
    }
  }
});

test('enclosure: match, mismatch, missing, extra and an unsigned errata', async () => {
  const a = te.encode('A');
  const rep = await V.verifyEnclosure(
    [
      { name: '00_RIGHTS_README.txt', bytes: a },
      { name: '00_RIGHTS_JP.txt', bytes: te.encode('B') },
      { name: '00_RIGHTS_ERRATA.txt', bytes: te.encode('file: x') },
      { name: '00_RIGHTS_US.txt', bytes: a },
      { name: 'photo.jpg', bytes: a },
    ],
    [
      ['00_RIGHTS_README.txt', V.hex(V.sha256(a))],
      ['00_RIGHTS_JP.txt', V.hex(V.sha256(a))],
      ['00_RIGHTS.json', V.hex(V.sha256(a))],
    ],
    null,
  );
  assert.deepEqual(rep.matched, ['00_RIGHTS_README.txt']);
  assert.deepEqual(rep.mismatched, ['00_RIGHTS_JP.txt']);
  assert.deepEqual(rep.missing, ['00_RIGHTS.json']);
  assert.deepEqual(rep.extra, ['00_RIGHTS_US.txt']);
  assert.deepEqual(rep.errata, [{ name: '00_RIGHTS_ERRATA.txt', verdict: 'unsigned', reasons: [], hops: [] }]);
});
