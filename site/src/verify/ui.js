// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

/* 「確かめる」頁の画面の部分。verify.js の後に同じ頁に埋め込む。文言は #nrsd-config（refbuild が入れる）。 */
(function () {
  'use strict';
  const V = globalThis.NrsdVerify;
  const cfg = JSON.parse(document.getElementById('nrsd-config').textContent);
  const S = (k) => cfg.strings['verify.' + k] || cfg.strings['deed.' + k] || k;
  const result = document.getElementById('result');
  const drop = document.getElementById('drop');
  const imageInput = document.getElementById('image');
  const folderInput = document.getElementById('folder');
  let current = null; // {name, inspection}

  function el(tag, attrs, children) {
    const e = document.createElement(tag);
    if (attrs) for (const [k, v] of Object.entries(attrs)) e.setAttribute(k, v);
    for (const c of children || []) e.append(typeof c === 'string' ? document.createTextNode(c) : c);
    return e;
  }
  function dl(pairs) {
    const d = el('dl');
    for (const [k, v] of pairs) {
      d.append(el('dt', null, [k]));
      d.append(el('dd', null, Array.isArray(v) ? v : [v]));
    }
    return d;
  }
  function clear() {
    result.replaceChildren();
  }
  function isImage(name) {
    return /\.(jpe?g|png|webp|tiff?)$/i.test(name);
  }

  async function showImage(file) {
    clear();
    result.append(el('p', { class: 'note' }, [S('reading').replace('{name}', file.name)]));
    let insp;
    try {
      insp = await V.inspectImage(new Uint8Array(await file.arrayBuffer()));
    } catch (e) {
      clear();
      result.append(el('p', { class: 'bad' }, [S('unreadable').replace('{error}', String(e && e.message ? e.message : e))]));
      return;
    }
    current = { name: file.name, insp };
    clear();
    const h = el('h3', null, [file.name]);
    result.append(h);
    if (!insp.format) {
      result.append(el('p', { class: 'bad' }, [S('not_image')]));
      return;
    }
    if (!insp.hasManifest) {
      result.append(el('p', { class: 'warn' }, [S('no_manifest')]));
      result.append(el('p', null, [S('no_manifest_hint')]));
      return;
    }
    const sec = el('section', { 'aria-labelledby': 'signer-h' });
    sec.append(el('h4', { id: 'signer-h' }, [S('signer')]));
    const accounts = el('ul');
    for (const a of insp.signer.accounts) {
      const li = el('li');
      if (/^https?:\/\//i.test(a)) li.append(el('a', { href: a, rel: 'external noopener noreferrer', target: '_blank' }, [a]));
      else li.append(a);
      accounts.append(li);
    }
    if (!insp.signer.accounts.length) accounts.append(el('li', null, [S('no_accounts')]));
    const codeNode = insp.noticeCode
      ? el('span', { class: 'code', lang: 'en' }, [insp.noticeCode])
      : el('span', { class: 'warn' }, [S('no_code')]);
    sec.append(
      dl([
        [S('handle'), insp.signer.handle || '—'],
        [S('accounts'), [accounts]],
        [S('expected_code'), [codeNode]],
        [S('cert_period'), insp.signer.notBefore + ' – ' + insp.signer.notAfter],
        [S('serial'), el('span', { lang: 'en' }, [insp.signer.serial])],
      ]),
    );
    if (insp.noticeCode) {
      sec.append(el('p', null, [S('compare_code')]));
      if (!insp.selfSignatureChecked) sec.append(el('p', { class: 'note' }, [S('no_webcrypto')]));
    }
    sec.append(el('p', { class: 'note' }, [S('verifier_note')]));
    result.append(sec);
    if (insp.rights) {
      const r = insp.rights;
      const rs = el('section', { 'aria-labelledby': 'rights-h' });
      rs.append(el('h4', { id: 'rights-h' }, [S('rights')]));
      const pairs = [];
      if (r.work_id) pairs.push([S('work_id'), el('span', { lang: 'en' }, [String(r.work_id)])]);
      if (r.scope_id) pairs.push([S('scope'), el('span', { lang: 'en' }, [String(r.scope_id)])]);
      if (r.grantor) pairs.push([S('grantor'), String(r.grantor)]);
      if (r.co_rights_holder) pairs.push([S('co_rights_holder'), String(r.co_rights_holder)]);
      if (r.ref_version !== undefined) pairs.push([S('ref_version'), String(r.ref_version)]);
      rs.append(dl(pairs));
      if (r.grantor) rs.append(el('p', { class: 'note' }, [S('grantor_hint')]));
      const t = r.scope_id ? V.deed(String(r.scope_id), cfg.scopeMd) : null;
      if (t) rs.append(deedTable(t));
      const hashes = Array.isArray(r.enclosure_sha256) ? r.enclosure_sha256 : [];
      if (hashes.length) {
        rs.append(el('p', null, [S('enclosure_listed').replace('{n}', String(hashes.length))]));
        const ul = el('ul');
        for (const [n, hx] of hashes) ul.append(el('li', { lang: 'en' }, [n + ' · ' + hx]));
        rs.append(ul);
        rs.append(el('p', null, [S('enclosure_hint')]));
      } else rs.append(el('p', { class: 'note' }, [S('enclosure_none')]));
      result.append(rs);
    }
  }

  function deedTable(t) {
    const table = el('table');
    table.append(el('caption', null, [S('deed_caption')]));
    const tr = el('tr');
    for (const k of ['can', 'conditions', 'cannot']) tr.append(el('th', { scope: 'col' }, [S(k)]));
    table.append(el('thead', null, [tr]));
    const body = el('tr');
    for (const k of ['can', 'conditions', 'cannot']) {
      const ul = el('ul');
      for (const x of t[k]) ul.append(el('li', null, [x]));
      if (!t[k].length) ul.append(el('li', null, ['—']));
      body.append(el('td', null, [ul]));
    }
    table.append(el('tbody', null, [body]));
    return table;
  }

  async function showFolder(fileList) {
    const files = [];
    let image = null;
    for (const f of fileList) {
      const name = f.name;
      if (name.startsWith('00_RIGHTS')) files.push({ name, bytes: new Uint8Array(await f.arrayBuffer()) });
      else if (!image && isImage(name)) image = f;
    }
    if (!current && image) await showImage(image);
    if (!current) {
      clear();
      result.append(el('p', { class: 'bad' }, [S('no_image_in_folder')]));
      return;
    }
    const insp = current.insp;
    const hashes = (insp.rights && insp.rights.enclosure_sha256) || [];
    const rep = await V.verifyEnclosure(files, hashes, insp.rootDer || null);
    const sec = el('section', { 'aria-labelledby': 'enc-h' });
    sec.append(el('h4', { id: 'enc-h' }, [S('enclosure')]));
    sec.append(
      el('p', null, [
        S('enclosure_result')
          .replace('{matched}', String(rep.matched.length))
          .replace('{mismatched}', String(rep.mismatched.length))
          .replace('{missing}', String(rep.missing.length))
          .replace('{extra}', String(rep.extra.length)),
      ]),
    );
    const list = el('ul');
    for (const n of rep.matched) list.append(el('li', { class: 'ok', lang: 'en' }, [n + ' · ' + S('matched')]));
    for (const n of rep.mismatched) list.append(el('li', { class: 'bad', lang: 'en' }, [n + ' · ' + S('mismatched')]));
    for (const n of rep.missing) list.append(el('li', { class: 'warn', lang: 'en' }, [n + ' · ' + S('missing')]));
    for (const n of rep.extra) list.append(el('li', { class: 'warn', lang: 'en' }, [n + ' · ' + S('extra')]));
    for (const e of rep.errata) {
      const word = e.verdict === 'legitimate' ? S('errata_legitimate') : e.verdict === 'unsigned' ? S('errata_unsigned') : S('errata_not_legitimate');
      const cls = e.verdict === 'legitimate' ? 'ok' : 'bad';
      const hops = e.hops || [];
      const via = hops.length ? ' (' + S('errata_via') + ')' : '';
      list.append(el('li', { class: cls, lang: 'en' }, [e.name + ' · ' + word + via + (e.reasons.length ? ' (' + e.reasons.join(', ') + ')' : '')]));
      // 経た作り直し（第5章 3.4）：旧コード → 新コード、理由、日付。漏れの疑いは目立たせる
      for (const h of hops) {
        const line = S('errata_hop')
          .replace('{old}', h.old_code)
          .replace('{new}', h.new_code)
          .replace('{reason}', S('rotate_' + h.reason))
          .replace('{date}', String(h.at).slice(0, 10));
        list.append(el('li', { class: h.reason === 'suspected_leak' ? 'bad' : 'ok' }, [line]));
      }
      if (hops.some((h) => h.reason === 'suspected_leak')) list.append(el('li', { class: 'bad' }, [S('errata_leak')]));
    }
    sec.append(list);
    const odrl = files.find((f) => f.name === '00_RIGHTS.json');
    if (odrl) {
      try {
        const offer = JSON.parse(new TextDecoder().decode(odrl.bytes));
        const short = V.scopeOfOffer(offer);
        const t = short ? V.deed(short, cfg.scopeMd) : null;
        if (t) {
          sec.append(el('p', null, [S('deed_from_odrl').replace('{scope}', short)]));
          sec.append(deedTable(t));
        }
      } catch (e) {
        sec.append(el('p', { class: 'bad' }, [S('odrl_unreadable')]));
        void e;
      }
    }
    const old = document.getElementById('enc-h');
    if (old && old.parentNode) old.parentNode.remove();
    result.append(sec);
  }

  imageInput.addEventListener('change', () => {
    if (imageInput.files && imageInput.files[0]) showImage(imageInput.files[0]);
  });
  folderInput.addEventListener('change', () => {
    if (folderInput.files && folderInput.files.length) showFolder(folderInput.files);
  });
  for (const ev of ['dragenter', 'dragover']) {
    drop.addEventListener(ev, (e) => {
      e.preventDefault();
      drop.classList.add('over');
    });
  }
  drop.addEventListener('dragleave', () => drop.classList.remove('over'));
  drop.addEventListener('drop', async (e) => {
    e.preventDefault();
    drop.classList.remove('over');
    const items = e.dataTransfer && e.dataTransfer.items ? [...e.dataTransfer.items] : [];
    const entries = items.map((i) => (i.webkitGetAsEntry ? i.webkitGetAsEntry() : null));
    const dirEntry = entries.find((x) => x && x.isDirectory);
    if (dirEntry) {
      const files = await readDir(dirEntry);
      await showFolder(files);
      return;
    }
    const files = e.dataTransfer ? [...e.dataTransfer.files] : [];
    const img = files.find((f) => isImage(f.name));
    if (img) await showImage(img);
    const rights = files.filter((f) => f.name.startsWith('00_RIGHTS'));
    if (rights.length) await showFolder(rights);
  });
  function readDir(entry) {
    return new Promise((resolve) => {
      const reader = entry.createReader();
      const out = [];
      const next = () =>
        reader.readEntries(async (ents) => {
          if (!ents.length) return resolve(out);
          for (const en of ents) if (en.isFile) out.push(await new Promise((r) => en.file(r)));
          next();
        });
      next();
    });
  }
})();
