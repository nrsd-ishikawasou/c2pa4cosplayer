<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

<script lang="ts">
  // G-01 ようこそ（第10章 3.5、6.1、第12章 6）。言語、3つの要点、原作の権利、OS の暗号化の勧め。
  import { commands, type T } from '$lib/bindings';
  import { asLang } from '$lib/i18n';
  import { AppError } from '$lib/runtime';
  import { store } from '$lib/store.svelte';
  import { t } from '$lib/t.svelte';
  import { announce } from '$lib/announce.svelte';
  import type { ScreenProps } from './index';
  import Button from '$components/Button.svelte';
  import Choice from '$components/Choice.svelte';
  import ErrorView from '$components/ErrorView.svelte';
  import Field from '$components/Field.svelte';
  import Mascot from '$components/Mascot.svelte';
  type QrView = T.app_client.commands.settings.QrView;
  let { router }: ScreenProps = $props();
  let lang = $state<string>(store.lang);
  let acknowledged = $state(false);
  const os = navigator.userAgent.includes('Windows')
    ? 'windows'
    : navigator.userAgent.includes('Mac')
      ? 'macos'
      : 'linux';

  async function changeLang(v: string | string[] | boolean) {
    const l = asLang(String(v));
    store.lang = l;
    await commands.set_language(l);
  }
  async function verifyOnly() {
    const st = await commands.verify_only();
    if (store.startup) store.startup = { ...store.startup, state: st };
    router.replace('G13');
  }

  // 別の端末とつなぐ（core-sync の段1設計 決め25。段1設計 決め29）：合言葉のファイルの鍵保管は先に作るか開き、
  // QR と合い言葉を出して待つ。身元を受けたら G-02「同意」へ（中心は同意まで初回の前のまま待つ）
  let linking = $state(false);
  let keystoreStep = $state<'none' | 'create' | 'unlock'>('none');
  let pp1 = $state('');
  let pp2 = $state('');
  let ppError = $state<string | null>(null);
  let linkQr = $state<QrView | null>(null);
  let linkPhrase = $state('');
  let linkFailure = $state<string | null>(null);
  let linked = false;
  // 段を開いた後に届いた端末の知らせだけを見る（store の配列は溜まる。段2設計 VA4）
  let seenPeerEvents = 0;

  async function startLink() {
    linking = true;
    linkFailure = null;
    seenPeerEvents = store.peerEvents.length;
    const ks = await commands.keystore_status().catch(() => 'os');
    keystoreStep = ks === 'file_unset' ? 'create' : ks === 'file_locked' ? 'unlock' : 'none';
    if (keystoreStep === 'none') await showQr();
  }
  async function keystoreNext() {
    ppError = null;
    try {
      if (keystoreStep === 'create') {
        if (pp1 !== pp2) {
          ppError = t('g03.passphrase_mismatch');
          return;
        }
        const s = await commands.set_keystore_passphrase(pp1);
        if (!s.accepted) {
          ppError = t('g03.passphrase_weak', { seconds: s.crack_time_secs });
          return;
        }
      } else {
        await commands.unlock_keystore(pp1);
      }
    } catch (e) {
      ppError = e instanceof AppError ? t(`err.${e.number}.what`) : String(e);
      return;
    }
    pp1 = '';
    pp2 = '';
    keystoreStep = 'none';
    await showQr();
  }
  async function showQr() {
    try {
      const [qr, phrase] = await commands.device_link_qr();
      linkQr = qr;
      linkPhrase = phrase;
    } catch (e) {
      linkFailure = e instanceof AppError ? e.number : 'SYN-000';
    }
  }
  $effect(() => {
    if (!linkQr || linked) return;
    if (store.peerEvents.slice(seenPeerEvents).some((e) => e.kind === 'peer_event' && e.peer === 'linked')) {
      linked = true;
      void commands.get_startup_state().then((st) => {
        store.startup = st;
        router.go('G02');
      });
    }
  });
</script>

<section aria-labelledby="g01-title">
  <Mascot mood="happy" line={t('g01.mascot')} />
  <h1 id="g01-title">{t('g01.title')}</h1>
  <Choice
    kind="radio"
    name="lang"
    legend={t('g01.language')}
    options={[
      { value: 'ja', label: '日本語', lang: 'ja' },
      { value: 'zh', label: '简体中文', lang: 'zh' },
      { value: 'en', label: 'English', lang: 'en' },
    ]}
    bind:value={lang}
    onchange={changeLang}
  />
  <ul class="points" data-testid="g01-points">
    <li>{t('g01.point_no_collect')}</li>
    <li>{t('g01.point_no_matching')}</li>
    <li>{t('g01.point_no_original_rights')}</li>
  </ul>
  <!-- 導入前の写真の手がかりと原本を残す方法（R-2-3-2、第13章 H-25。G-22 と同じ文。ui の決め229） -->
  <p class="note" data-testid="g01-pre-app">{t('common.pre_app_photos')}</p>
  <div class="card" data-testid="g01-original">
    <h2>{t('g01.original_title')}</h2>
    <p>{t('g01.original_line1')}</p>
    <p>{t('g01.original_line2')}</p>
    <label class="ack"
      ><input type="checkbox" data-testid="g01-understood" bind:checked={acknowledged} />
      {t('g01.understood')}</label
    >
  </div>
  <p class="note">{t('g01.pc_encryption')} {t(`g01.pc_encryption_${os}`)}</p>
  <p class="note">{t('g01.records_on_pc')}</p>
  <div class="row">
    <!-- リンクの途中は区画の「次へ」が主（第10章 2.6。ui の決め93） -->
    <Button
      variant={linking ? 'secondary' : 'primary'}
      testid="g01-start"
      disabled={!acknowledged}
      onclick={() => router.go('G02')}>{t('g01.start')}</Button
    >
    <Button onclick={verifyOnly}>{t('g01.verify_only')}</Button>
    <Button onclick={() => router.go('G06')}>{t('g01.restore')}</Button>
    <Button testid="g01-link" onclick={startLink}>{t('g01.link')}</Button>
  </div>
  {#if linking}
    <div class="card" aria-labelledby="g01-link-title" role="region">
      <h2 id="g01-link-title">{t('g01.link')}</h2>
      {#if keystoreStep !== 'none'}
        <Field
          id="g01-pp1"
          testid="g01-pp1"
          type="password"
          autocomplete="new-password"
          label={keystoreStep === 'create' ? t('g03.passphrase.label') : t('dialog.passphrase.field')}
          help={keystoreStep === 'create' ? t('g03.passphrase.help') : ''}
          required
          bind:value={pp1}
          error={ppError}
        />
        {#if keystoreStep === 'create'}
          <Field
            id="g01-pp2"
            testid="g01-pp2"
            type="password"
            autocomplete="new-password"
            label={t('g03.passphrase2.label')}
            required
            bind:value={pp2}
          />
        {/if}
        <Button variant="primary" disabled={!pp1} onclick={keystoreNext}>{t('common.next')}</Button>
      {:else if linkFailure}
        <ErrorView number={linkFailure} />
      {:else if linkQr}
        <p>{t('g01.link_body')}</p>
        <img
          class="qr"
          data-testid="g01-link-qr"
          alt={t('g01.link_qr')}
          src={`data:image/svg+xml;utf8,${encodeURIComponent(linkQr.svg)}`}
        />
        <p>{t('g01.link_phrase', { phrase: linkPhrase })}</p>
        <p use:announce>{t('g01.link_waiting')}</p>
      {/if}
    </div>
  {/if}
</section>

<style>
  .points {
    padding-left: var(--sp-6);
  }
  .ack {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    min-height: var(--target);
  }
  .ack input {
    width: 24px;
    height: 24px;
  }
  .qr {
    width: 200px;
    height: 200px;
  }
</style>
