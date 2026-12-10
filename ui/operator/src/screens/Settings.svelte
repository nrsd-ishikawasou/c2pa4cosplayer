<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

<!-- 設定（`operator.json`。app-operator の段1設計 決め11）と鍵のファイルを作る（決め21：既にあれば置き換えの指定と確かめの窓の後だけ）。
合言葉は設定に残さない（決め18）。 -->
<script lang="ts">
  import { onMount } from 'svelte';
  import { commands } from '../lib/bindings';
  import type { T } from '../lib/bindings';
  import { Runner } from '../lib/runner.svelte';
  import { TEXT } from '../lib/text';
  import Failure from '../components/Failure.svelte';

  type Config = T.app_operator.config.OperatorConfig;

  const r = new Runner();
  let cfg = $state<Config | null>(null);
  let saved = $state(false);
  let keyOut = $state('');
  let keyPassword = $state('');
  let keyComment = $state('nrsd key');
  let force = $state(false);
  let publicKey = $state('');

  onMount(() => {
    void r.run(async () => {
      cfg = await commands.get_config();
    });
  });

  function path(v: string): string | null {
    return v.trim() || null;
  }

  function serial(v: string): number | null {
    const n = Number.parseInt(v, 10);
    return Number.isFinite(n) ? n : null;
  }

  /** 製造番号（主・予備）。`operator.json` に無ければ両方とも無し（serde の既定と同じ）。 */
  function serials(c: Config): [number | null, number | null] {
    const s = c.token_serial ?? [null, null];
    return [s[0] ?? null, s[1] ?? null];
  }

  function setSerial(i: 0 | 1, v: string): void {
    if (!cfg) return;
    const s = serials(cfg);
    s[i] = serial(v);
    cfg.token_serial = s;
  }

  async function save() {
    if (!cfg) return;
    const c: Config = { ...cfg, token_serial: serials(cfg) };
    const done = await r.run(async () => {
      await commands.set_config(c);
      return true;
    });
    saved = done === true;
  }

  async function keygen() {
    if (force && !confirm(TEXT.settings.forceConfirm)) return;
    const p = keyPassword;
    keyPassword = '';
    const res = await r.run(() => commands.keygen(keyOut, p, keyComment, force));
    if (res) publicKey = res;
  }
</script>

<section aria-labelledby="settings-title">
  <h2 id="settings-title">{TEXT.tabs.settings}</h2>
  <Failure failure={r.failure} />
  {#if cfg}
    <label
      >{TEXT.settings.clone}
      <input
        data-testid="op-clone"
        value={cfg.clone ?? ''}
        oninput={(e) => cfg && (cfg.clone = path(e.currentTarget.value))}
      /></label
    >
    <fieldset>
      <legend>{TEXT.settings.token}</legend>
      <label><input type="radio" value="primary" bind:group={cfg.token} /> {TEXT.settings.primary}</label>
      <label><input type="radio" value="backup" bind:group={cfg.token} /> {TEXT.settings.backup}</label>
    </fieldset>
    <label
      >{TEXT.settings.serialPrimary}
      <input value={serials(cfg)[0] ?? ''} oninput={(e) => setSerial(0, e.currentTarget.value)} /></label
    >
    <label
      >{TEXT.settings.serialBackup}
      <input value={serials(cfg)[1] ?? ''} oninput={(e) => setSerial(1, e.currentTarget.value)} /></label
    >
    <label
      >{TEXT.settings.updateKey}
      <input
        value={cfg.update_key ?? ''}
        oninput={(e) => cfg && (cfg.update_key = path(e.currentTarget.value))}
      /></label
    >
    <label
      >{TEXT.settings.offlineKey}
      <input
        value={cfg.offline_key ?? ''}
        oninput={(e) => cfg && (cfg.offline_key = path(e.currentTarget.value))}
      /></label
    >
    <label
      >{TEXT.settings.onlineKey}
      <input
        value={cfg.online_key ?? ''}
        oninput={(e) => cfg && (cfg.online_key = path(e.currentTarget.value))}
      /></label
    >
    <button type="button" data-testid="op-save-config" disabled={r.busy} onclick={save}
      >{TEXT.settings.save}</button
    >
    {#if saved}<p>{TEXT.settings.saved}</p>{/if}
  {/if}

  <h3>{TEXT.settings.keygen}</h3>
  <label>{TEXT.settings.keyOut} <input data-testid="op-key-out" bind:value={keyOut} /></label>
  <label
    >{TEXT.m02.password}
    <input type="password" autocomplete="off" data-testid="op-key-password" bind:value={keyPassword} /></label
  >
  <label>{TEXT.settings.keyComment} <input bind:value={keyComment} /></label>
  <label><input type="checkbox" data-testid="op-force" bind:checked={force} /> {TEXT.settings.force}</label>
  <button type="button" data-testid="op-keygen" disabled={r.busy || !keyOut.trim()} onclick={keygen}
    >{TEXT.settings.keygen}</button
  >
  {#if publicKey}<p>{TEXT.settings.publicKey}：<code data-testid="op-public-key">{publicKey}</code></p>{/if}
</section>

<style>
  label {
    display: block;
    margin: 0.25rem 0;
  }
</style>
