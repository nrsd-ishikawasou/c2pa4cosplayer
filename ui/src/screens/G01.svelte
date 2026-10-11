<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

<script lang="ts">
  // G-01 ようこそ（第10章 3.5、6.1、第12章 6）。言語、3つの要点、原作の権利、OS の暗号化の勧め。
  import { commands } from '$lib/bindings';
  import { asLang } from '$lib/i18n';
  import { store } from '$lib/store.svelte';
  import { t } from '$lib/t.svelte';
  import type { ScreenProps } from './index';
  import Button from '$components/Button.svelte';
  import Choice from '$components/Choice.svelte';
  import Mascot from '$components/Mascot.svelte';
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
</script>

<section aria-labelledby="g01-title">
  <Mascot mood="happy" line={t('g01.mascot')} />
  <h1 id="g01-title">{t('g01.title')}</h1>
  <Choice
    kind="radio"
    name="lang"
    legend={t('g01.language')}
    options={[
      { value: 'ja', label: '日本語' },
      { value: 'zh', label: '简体中文' },
      { value: 'en', label: 'English' },
    ]}
    bind:value={lang}
    onchange={changeLang}
  />
  <ul class="points">
    <li>{t('g01.point_no_collect')}</li>
    <li>{t('g01.point_no_matching')}</li>
    <li>{t('g01.point_no_original_rights')}</li>
  </ul>
  <div class="card">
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
    <Button variant="primary" testid="g01-start" disabled={!acknowledged} onclick={() => router.go('G02')}
      >{t('g01.start')}</Button
    >
    <Button onclick={verifyOnly}>{t('g01.verify_only')}</Button>
    <Button onclick={() => router.go('G06')}>{t('g01.restore')}</Button>
  </div>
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
</style>
