<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

<script lang="ts">
  // G-04 告知の掲示（第10章 3.5、6.1、第2章 2.2、第5章 6）。告知コード、文例の3段×3言語、投稿先ごとの手順、「掲げた」。
  import { onMount } from 'svelte';
  import { commands, type T } from '$lib/bindings';
  import { store } from '$lib/store.svelte';
  import { t, presetLabel } from '$lib/t.svelte';
  import { announce } from '$lib/announce.svelte';
  import type { ScreenProps } from './index';
  import Button from '$components/Button.svelte';
  import Choice from '$components/Choice.svelte';
  import NoticeTexts from '$components/NoticeTexts.svelte';
  let { router }: ScreenProps = $props();
  /** 投稿先（名は組み込みの書き出しの型と同じ。名付けは presetLabel の1つの口。決め87）。 */
  const PLATFORMS: T.core_work.presets.PresetId[] = ['x', 'instagram', 'weibo', 'xiaohongshu'];
  let code = $state('');
  /** 掲げ方の欄の投稿先。文例の部品にも渡し、変えると文例を引き直す（ui の決め104 (a)）。 */
  let platform = $state('x');
  let posted = $state(!!store.setting<boolean>('identity.notice_posted'));
  let copied = $state(false);

  onMount(async () => {
    code = await commands.notice_code();
  });
  async function copy() {
    await navigator.clipboard.writeText(code);
    copied = true;
  }
  async function setPosted(v: string | string[] | boolean) {
    posted = !!v;
    await commands.set_setting('identity.notice_posted', posted);
  }
</script>

<section aria-labelledby="g04-title">
  <h1 id="g04-title">{t('g04.title')}</h1>
  <p>{t('g04.intro')}</p>
  <div class="card">
    <h2>{t('g04.code')}</h2>
    <p class="code" lang="en" data-testid="g04-code">{code}</p>
    <Button onclick={copy}>{t('common.copy')}</Button>
    {#if copied}<span use:announce>{t('common.copied')}</span>{/if}
  </div>
  <div class="card">
    <h2>{t('g04.texts')}</h2>
    <NoticeTexts {platform} />
  </div>
  <div class="card">
    <h2>{t('g04.howto')}</h2>
    <Choice
      kind="radio"
      name="platform"
      legend={t('g04.platform')}
      options={PLATFORMS.map((p) => ({ value: p as string, label: presetLabel(p) }))}
      bind:value={platform}
    />
    <ol>
      {#each [1, 2, 3] as i (i)}
        <li>{t(`g04.howto_${platform}_${i}`)}</li>
      {/each}
    </ol>
    <figure
      class="howto-image"
      role="img"
      aria-label={t('g04.howto_image_alt', {
        platform: presetLabel(platform as T.core_work.presets.PresetId),
      })}
    ></figure>
    <p class="note">{t('g04.pinned_post')}</p>
    <p class="note">{t('g04.keep_posted')}</p>
  </div>
  <Choice kind="switch" name="posted" legend={t('g04.posted')} bind:value={posted} onchange={setPosted} />
  <div class="row">
    <Button variant="primary" onclick={() => router.replace('G05')}>{t('g04.next_backup')}</Button>
    <Button testid="g04-skip-home" onclick={() => router.replace('G07')}>{t('g04.skip_to_home')}</Button>
    <Button variant="link" onclick={() => router.back()}>{t('common.back')}</Button>
  </div>
</section>

<style>
  .code {
    font-family: ui-monospace, monospace;
    font-size: var(--fs-h2);
    letter-spacing: 0.05em;
    user-select: all;
  }
  .howto-image {
    width: 100%;
    max-width: 480px;
    height: 160px;
    margin: var(--sp-2) 0;
    border-radius: var(--radius-sm);
    background: repeating-linear-gradient(
      45deg,
      var(--c-surface),
      var(--c-surface) 10px,
      var(--c-bg) 10px,
      var(--c-bg) 20px
    );
    border: 1px dashed var(--c-border);
  }
</style>
