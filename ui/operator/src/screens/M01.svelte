<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

<!-- M-01 参照情報（第1章 19 の表。app-operator の段2設計 項8）：原稿の編集、確かめ、IANA の差分、包みの作成と署名（前の版との違い・
予算の80%の警告）、訂正の印、コミットと引き込みの要求。PIN・合言葉の欄は送る前に空にし、どこにも残さない（決め18）。 -->
<script lang="ts">
  import { onMount } from 'svelte';
  import { commands } from '../lib/bindings';
  import type { T } from '../lib/bindings';
  import { Runner } from '../lib/runner.svelte';
  import { TEXT } from '../lib/text';
  import Failure from '../components/Failure.svelte';

  type SourceFile = T.app_operator.commands.SourceFile;
  type Row = { id: string; row: Record<string, unknown> };
  type Text3 = { ja: string; zh: string; en: string };

  const r = new Runner();
  let files = $state<SourceFile[]>([]);
  let selected = $state<SourceFile | null>(null);
  let rows = $state<Row[]>([]);
  let doc = $state<T.app_operator.commands.TextDoc | null>(null);
  let body = $state('');
  /** 前書きの項目（版・専門家の確認・規約の要旨等。第1章 19 の M-01「文言の版の編集」。app-operator の決め28）。 */
  let fields = $state<[string, string][]>([]);
  let newKey = $state('');
  let savedText = $state(false);
  let issues = $state<T.app_operator.commands.IssueView[] | null>(null);
  let iana = $state<T.app_operator.commands.IanaView | null>(null);
  let secret = $state('');
  let softKey = $state('');
  let built = $state<T.app_operator.commands.BuildView | null>(null);
  let errFile = $state('');
  let errSince = $state(1);
  let reason = $state<Text3>({ ja: '', zh: '', en: '' });
  let marked = $state<T.app_operator.commands.ErrataView | null>(null);
  let message = $state('');
  let sign = $state(true);
  let push = $state(false);
  let pr = $state(false);
  let committed = $state('');

  onMount(() => {
    void r.run(async () => {
      files = await commands.source_files();
    });
  });

  const KEYS = ['id', 'L', 'url'];

  function rowsOf(value: unknown): Row[] {
    const v = (value ?? {}) as Record<string, unknown>;
    if (Array.isArray(v.rows)) {
      return (v.rows as Record<string, unknown>[]).map((row) => ({
        id: String(row.id ?? row.L ?? row.url ?? ''),
        row,
      }));
    }
    return [{ id: '', row: v }];
  }

  function isText3(v: unknown): v is Text3 {
    return !!v && typeof v === 'object' && !Array.isArray(v) && 'ja' in v && 'zh' in v && 'en' in v;
  }

  function isScalar(v: unknown): v is string | number | boolean {
    return typeof v === 'string' || typeof v === 'number' || typeof v === 'boolean';
  }

  async function open(f: SourceFile) {
    selected = f;
    rows = [];
    doc = null;
    savedText = false;
    if (f.kind === 'table') {
      const t = await r.run(() => commands.read_table(f.path));
      if (t) rows = rowsOf(t.value);
    } else if (f.kind === 'markdown') {
      const d = await r.run(() => commands.read_text(f.path));
      if (d) {
        doc = d;
        body = d.body;
        fields = d.fields.map(([k, v]) => [k, v] as [string, string]);
      }
    }
  }

  async function editField(id: string, field: string, lang: string | null, value: string) {
    if (!selected) return;
    const path = selected.path;
    await r.run(() => commands.edit_table(path, id, field, lang, value));
  }

  /** 表に1行を足す（お知らせ等。app-operator の段1設計 決め34）。通れば欄を空にして表を読み直す。 */
  let newRow = $state('');
  async function addRow() {
    if (!selected) return;
    const f = selected;
    const row = newRow;
    const res = await r.run(() => commands.add_table_row(f.path, row));
    if (res !== undefined) {
      newRow = '';
      await open(f);
    }
  }

  async function saveText() {
    if (!selected) return;
    const path = selected.path;
    const front = fields.map(([k, v]) => [k, v] as [string, string]);
    const done = await r.run(async () => {
      // 前書きを先に、次に本文（前書きの書き直しは本文を今のまま残す。決め28）
      if (front.length) await commands.edit_front(path, front);
      await commands.edit_text(path, body);
      return true;
    });
    savedText = done === true;
  }

  function addField() {
    const k = newKey.trim();
    if (!/^[a-z_]+$/.test(k) || fields.some(([x]) => x === k)) return;
    fields = [...fields, [k, '']];
    newKey = '';
  }

  async function validate() {
    const res = await r.run(() => commands.validate());
    if (res) issues = res;
  }

  async function takeIana(accept: boolean) {
    const res = await r.run(() => commands.iana(accept, null));
    if (res) iana = res;
  }

  async function build() {
    const s = secret;
    secret = '';
    const res = await r.run(() => commands.build(s, softKey.trim() || null, null));
    if (res) built = res;
  }

  async function errata() {
    const s = secret;
    secret = '';
    const res = await r.run(() =>
      commands.errata(s, errFile.trim(), errSince, { ...reason }, softKey.trim() || null),
    );
    if (res) marked = res;
  }

  async function commit() {
    const res = await r.run(() => commands.commit(message, sign, push, pr));
    if (res) committed = res;
  }
</script>

<section aria-labelledby="m01-title">
  <h2 id="m01-title">{TEXT.tabs.m01}</h2>
  <Failure failure={r.failure} />
  {#if r.busy}<p aria-live="polite">{TEXT.busy}</p>{/if}

  <div class="cols">
    <nav aria-label={TEXT.m01.files}>
      <h3>{TEXT.m01.files}</h3>
      <ul>
        {#each files as f (f.path)}
          <li>
            <button
              type="button"
              data-testid="op-file"
              aria-current={selected?.path === f.path}
              onclick={() => open(f)}>{f.path}</button
            >
          </li>
        {/each}
      </ul>
      <button type="button" data-testid="op-validate" disabled={r.busy} onclick={validate}
        >{TEXT.m01.validate}</button
      >
      {#if issues}
        {#if issues.length === 0}
          <p data-testid="op-valid">{TEXT.m01.valid}</p>
        {:else}
          <h4>{TEXT.m01.issues}</h4>
          <ul data-testid="op-issues">
            {#each issues as i, n (n)}<li>{i.file}：{i.what}</li>{/each}
          </ul>
        {/if}
      {/if}
    </nav>

    <div class="editor">
      {#if selected?.kind === 'table'}
        {#each rows as row, n (n)}
          <fieldset>
            <legend>{selected.path}{row.id ? `：${row.id}` : ''}</legend>
            {#each Object.entries(row.row) as [key, value] (key)}
              {#if KEYS.includes(key)}
                <p><span class="k">{key}</span> {String(value)}</p>
              {:else if isText3(value)}
                {#each ['ja', 'zh', 'en'] as lang (lang)}
                  <label
                    >{key}（{lang}）
                    <input
                      data-testid={`op-cell-${row.id}-${key}-${lang}`}
                      value={value[lang as keyof Text3]}
                      disabled={r.busy}
                      onchange={(e) => editField(row.id, key, lang, e.currentTarget.value)}
                    /></label
                  >
                {/each}
              {:else if isScalar(value)}
                <label
                  >{key}
                  <input
                    data-testid={`op-cell-${row.id}-${key}`}
                    value={String(value)}
                    disabled={r.busy}
                    onchange={(e) => editField(row.id, key, null, e.currentTarget.value)}
                  /></label
                >
              {:else}
                <p><span class="k">{key}</span> <code>{JSON.stringify(value)}</code></p>
              {/if}
            {/each}
          </fieldset>
        {/each}
        <label
          >{TEXT.m01.newRow}
          <textarea data-testid="op-new-row" rows="8" bind:value={newRow}></textarea></label
        >
        <button type="button" data-testid="op-add-row" disabled={r.busy || !newRow.trim()} onclick={addRow}
          >{TEXT.m01.addRow}</button
        >
      {:else if selected?.kind === 'markdown' && doc}
        <!-- 前書きの項目の欄（決め28） -->
        <fieldset data-testid="op-front">
          <legend>{TEXT.m01.front}</legend>
          {#each fields as f, i (f[0])}
            <label
              ><span class="k">{f[0]}</span>
              <input data-testid={`op-front-${f[0]}`} bind:value={fields[i]![1]} /></label
            >
          {/each}
          <label
            >{TEXT.m01.fieldKey}
            <input data-testid="op-front-new-key" bind:value={newKey} /></label
          >
          <button type="button" data-testid="op-front-add" onclick={addField}>{TEXT.m01.addField}</button>
        </fieldset>
        <label
          >{selected.path}
          <textarea data-testid="op-body" rows="18" bind:value={body}></textarea></label
        >
        <button type="button" data-testid="op-save-text" disabled={r.busy} onclick={saveText}
          >{TEXT.m01.saveText}</button
        >
        {#if savedText}<p>{TEXT.m01.saved}</p>{/if}
      {:else if selected?.kind === 'verbatim'}
        <p>{TEXT.m01.verbatim}</p>
      {:else if selected?.kind === 'unknown'}
        <p>{TEXT.m01.unknown}</p>
      {/if}
    </div>
  </div>

  <h3>{TEXT.m01.iana}</h3>
  <button type="button" data-testid="op-iana" disabled={r.busy} onclick={() => takeIana(false)}
    >{TEXT.m01.iana}</button
  >
  {#if iana}
    <ul data-testid="op-iana-diff">
      {#each iana.diffs as d (d.name)}
        <li>{d.name}：+{d.added.length} −{d.removed.length} ~{d.changed.length}</li>
      {/each}
    </ul>
    <button type="button" data-testid="op-iana-accept" disabled={r.busy} onclick={() => takeIana(true)}
      >{TEXT.m01.ianaAccept}</button
    >
    {#if iana.written.length > 0}
      <p>{TEXT.m01.ianaWritten}：{iana.written.join('、')}</p>
    {/if}
  {/if}

  <h3>{TEXT.m01.build}</h3>
  <label
    >{TEXT.m01.secret}
    <input type="password" autocomplete="off" data-testid="op-secret" bind:value={secret} /></label
  >
  <label>{TEXT.m01.softKey} <input data-testid="op-soft-key" bind:value={softKey} /></label>
  <button type="button" data-testid="op-build" disabled={r.busy} onclick={build}>{TEXT.m01.build}</button>
  {#if built}
    <dl data-testid="op-built">
      <dt>{TEXT.m01.version}</dt>
      <dd>{built.version}</dd>
      <dt>{TEXT.m01.previous}</dt>
      <dd>{built.previous ?? '—'}</dd>
      <dt>{TEXT.m01.added}</dt>
      <dd>{built.added.join('、') || '—'}</dd>
      <dt>{TEXT.m01.removed}</dt>
      <dd>{built.removed.join('、') || '—'}</dd>
      <dt>{TEXT.m01.changed}</dt>
      <dd>{built.changed.join('、') || '—'}</dd>
    </dl>
    {#if built.warnings.length > 0}
      <h4>{TEXT.m01.budget}</h4>
      <ul data-testid="op-budget">
        {#each built.warnings as w (w.path)}<li>{w.path}：{w.used} / {w.budget}</li>{/each}
      </ul>
    {/if}
  {/if}

  <h3>{TEXT.m01.errata}</h3>
  <label>{TEXT.m01.errataFile} <input data-testid="op-errata-file" bind:value={errFile} /></label>
  <label
    >{TEXT.m01.errataSince}
    <input type="number" min="1" data-testid="op-errata-since" bind:value={errSince} /></label
  >
  <label>{TEXT.m01.reasonJa} <input bind:value={reason.ja} /></label>
  <label>{TEXT.m01.reasonZh} <input bind:value={reason.zh} /></label>
  <label>{TEXT.m01.reasonEn} <input bind:value={reason.en} /></label>
  <button type="button" data-testid="op-errata" disabled={r.busy} onclick={errata}>{TEXT.m01.errata}</button>
  {#if marked}<p>{TEXT.m01.version} {marked.version}・{TEXT.m01.corrections} {marked.corrections}</p>{/if}

  <h3>{TEXT.m01.commit}</h3>
  <label>{TEXT.m01.message} <input data-testid="op-message" bind:value={message} /></label>
  <label><input type="checkbox" bind:checked={sign} /> {TEXT.m01.sign}</label>
  <label><input type="checkbox" bind:checked={push} /> {TEXT.m01.push}</label>
  <label><input type="checkbox" bind:checked={pr} /> {TEXT.m01.pr}</label>
  <button type="button" data-testid="op-commit" disabled={r.busy || !message.trim()} onclick={commit}
    >{TEXT.m01.commit}</button
  >
  {#if committed}<p>{TEXT.m01.committed}：<code>{committed}</code></p>{/if}
</section>

<style>
  .cols {
    display: grid;
    grid-template-columns: minmax(12rem, 18rem) 1fr;
    gap: 1rem;
  }
  .k {
    font-weight: bold;
  }
  label {
    display: block;
    margin: 0.25rem 0;
  }
  textarea {
    width: 100%;
  }
</style>
