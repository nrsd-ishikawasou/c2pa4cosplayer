<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

<!-- M-02 リリースの電子署名（第1章 19 の表、第9章 6.1 の4・6.5。app-operator の段2設計 項8）：配布物のハッシュ、`.app.tar.gz`、
更新の電子署名、更新の案内の対、委任 release、root の初版と入れ替え、委任し直し、USB の持ち出し。合言葉の欄は送る前に空にする（決め18）。 -->
<script lang="ts">
  import { commands } from '../lib/bindings';
  import { Runner, lines } from '../lib/runner.svelte';
  import { TEXT } from '../lib/text';
  import Failure from '../components/Failure.svelte';

  const r = new Runner();
  let result = $state('');
  let password = $state('');

  let dir = $state('');
  let sums = $state('');
  let app = $state('');
  let out = $state('');
  let artifact = $state('');
  let version = $state('');
  let notes = $state('');
  let githubBase = $state('');
  let mirrorBase = $state('');
  let artifacts = $state('');
  let dist = $state('');
  let minimum = $state('');
  let tokenPub = $state('');
  let cosignOn = $state(false);
  let cosignSoftKey = $state('');
  let cosignSecret = $state('');
  let src = $state('');
  let dest = $state('');

  function takePassword(): string {
    const p = password;
    password = '';
    return p;
  }

  /** 共に署名する鍵（第1章 18.3 の4。app-operator の段1設計 決め33）。PIN・合言葉は送る前に空にする（決め18）。 */
  function takeCosign(): { soft_key: string | null; secret: string } | null {
    const secret = cosignSecret;
    cosignSecret = '';
    return cosignOn ? { soft_key: cosignSoftKey.trim() || null, secret } : null;
  }

  async function show(f: () => Promise<string | string[] | number | null>) {
    const res = await r.run(f);
    if (res !== undefined) {
      result = Array.isArray(res) ? res.join('\n') : res === null ? TEXT.m02.done : String(res);
    }
  }

  function parseArtifacts(): { platform: string; file: string }[] {
    return lines(artifacts).map((l) => {
      const [platform, ...rest] = l.split('=');
      return { platform: (platform ?? '').trim(), file: rest.join('=').trim() };
    });
  }
</script>

<section aria-labelledby="m02-title">
  <h2 id="m02-title">{TEXT.tabs.m02}</h2>
  <Failure failure={r.failure} />
  {#if r.busy}<p aria-live="polite">{TEXT.busy}</p>{/if}
  {#if result}<pre data-testid="op-result">{result}</pre>{/if}

  <label
    >{TEXT.m02.password}
    <input type="password" autocomplete="off" data-testid="op-password" bind:value={password} /></label
  >

  <h3>{TEXT.m02.hashes}</h3>
  <label>{TEXT.m02.dir} <input data-testid="op-dir" bind:value={dir} /></label>
  <label>{TEXT.m02.sums} <input data-testid="op-sums" bind:value={sums} /></label>
  <button
    type="button"
    data-testid="op-verify-hashes"
    disabled={r.busy}
    onclick={() => show(() => commands.verify_hashes(dir, sums))}>{TEXT.m02.hashes}</button
  >

  <h3>{TEXT.m02.appTar}</h3>
  <label>{TEXT.m02.app} <input bind:value={app} /></label>
  <label>{TEXT.m02.out} <input bind:value={out} /></label>
  <button type="button" disabled={r.busy} onclick={() => show(() => commands.app_tar(app, out))}
    >{TEXT.m02.appTar}</button
  >

  <h3>{TEXT.m02.signUpdate}</h3>
  <label>{TEXT.m02.artifact} <input data-testid="op-artifact" bind:value={artifact} /></label>
  <label>{TEXT.m02.version} <input data-testid="op-version" bind:value={version} /></label>
  <button
    type="button"
    data-testid="op-sign-update"
    disabled={r.busy}
    onclick={() => {
      const p = takePassword();
      void show(() => commands.sign_update(p, artifact, version));
    }}>{TEXT.m02.signUpdate}</button
  >

  <h3>{TEXT.m02.updateJson}</h3>
  <label>{TEXT.m02.notes} <textarea rows="4" bind:value={notes}></textarea></label>
  <label>{TEXT.m02.githubBase} <input bind:value={githubBase} /></label>
  <label>{TEXT.m02.mirrorBase} <input bind:value={mirrorBase} /></label>
  <label>{TEXT.m02.artifacts} <textarea rows="3" bind:value={artifacts}></textarea></label>
  <button
    type="button"
    disabled={r.busy}
    onclick={() =>
      show(() => commands.update_json(version, notes, githubBase, mirrorBase, parseArtifacts(), dir))}
    >{TEXT.m02.updateJson}</button
  >

  <h3>{TEXT.m02.release}</h3>
  <label>{TEXT.m02.dist} <textarea rows="3" bind:value={dist}></textarea></label>
  <label>{TEXT.m02.minimum} <input bind:value={minimum} /></label>
  <button
    type="button"
    disabled={r.busy}
    onclick={() => {
      const p = takePassword();
      void show(() => commands.tuf_release(p, lines(dist), version, minimum.trim() || null));
    }}>{TEXT.m02.release}</button
  >

  <h3>root・targets</h3>
  <label>{TEXT.m02.tokenPub} <textarea rows="2" bind:value={tokenPub}></textarea></label>
  <button
    type="button"
    disabled={r.busy}
    onclick={() => {
      const p = takePassword();
      void show(() => commands.tuf_init(lines(tokenPub), p));
    }}>{TEXT.m02.init}</button
  >
  <label><input type="checkbox" bind:checked={cosignOn} /> {TEXT.m02.cosign}</label>
  {#if cosignOn}
    <label>{TEXT.m02.cosignSoftKey} <input bind:value={cosignSoftKey} /></label>
    <label>{TEXT.m02.cosignSecret} <input type="password" bind:value={cosignSecret} /></label>
  {/if}
  <button
    type="button"
    disabled={r.busy}
    onclick={() => {
      if (!confirm(TEXT.m02.rotateConfirm)) return;
      const p = takePassword();
      const co = takeCosign();
      void show(() => commands.tuf_rotate(lines(tokenPub), p, co, false));
    }}>{TEXT.m02.rotate}</button
  >
  <button
    type="button"
    disabled={r.busy}
    onclick={() => {
      if (!confirm(TEXT.m02.newChainConfirm)) return;
      const p = takePassword();
      const co = takeCosign();
      void show(() => commands.tuf_rotate(lines(tokenPub), p, co, true));
    }}>{TEXT.m02.newChain}</button
  >
  <button
    type="button"
    disabled={r.busy}
    onclick={() => {
      const p = takePassword();
      void show(() => commands.tuf_targets(lines(tokenPub), p));
    }}>{TEXT.m02.targets}</button
  >

  <h3>USB</h3>
  <label>{TEXT.m02.src} <input data-testid="op-usb-src" bind:value={src} /></label>
  <label>{TEXT.m02.dest} <input data-testid="op-usb-dest" bind:value={dest} /></label>
  <button
    type="button"
    data-testid="op-usb-export"
    disabled={r.busy}
    onclick={() => show(() => commands.usb_export(src, dest))}>{TEXT.m02.usbExport}</button
  >
  <button
    type="button"
    data-testid="op-usb-verify"
    disabled={r.busy}
    onclick={() => show(() => commands.usb_verify(dest))}>{TEXT.m02.usbVerify}</button
  >
  <button
    type="button"
    data-testid="op-usb-clear"
    disabled={r.busy}
    onclick={() => show(() => commands.usb_clear(dest))}>{TEXT.m02.usbClear}</button
  >
</section>

<style>
  label {
    display: block;
    margin: 0.25rem 0;
  }
  textarea {
    width: 100%;
  }
</style>
