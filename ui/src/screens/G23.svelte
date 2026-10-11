<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

<script lang="ts">
  // G-23 このアプリについて（第10章 3.5、第9章 3、第12章 6、第11章 9）。版、コード署名、見分け方、立場、規約の全文、ライセンス、記録の場所。
  import { onMount } from 'svelte';
  import { commands } from '$lib/bindings';
  import { t } from '$lib/t.svelte';
  import type { T } from '$lib/bindings';
  type About = T.app_client.commands.notices.About;
  type NoticeItem = T.app_client.notices.NoticeItem;
  import type { ScreenProps } from './index';
  import Button from '$components/Button.svelte';
  let { router }: ScreenProps = $props();
  let about = $state<About | null>(null);
  let show = $state<string>((router.params.show as string | undefined) ?? '');
  let licenses = $state('');
  let terms = $state('');
  let vex = $state<NoticeItem[]>([]);
  onMount(async () => {
    about = await commands.about();
    vex = (await commands.notices().catch(() => [])).filter((n) => n.kind === 'vex');
  });
  async function open(what: string) {
    show = what;
    if (what === 'licenses' && !licenses) licenses = await commands.licenses();
    if (what === 'terms' && !terms) terms = (await commands.terms_full()) ?? t('g02.no_text');
  }
</script>

<section aria-labelledby="g23-title">
  <h1 id="g23-title">{t('g23.title')}</h1>
  {#if about}
    <dl>
      <dt>{t('g23.version')}</dt>
      <dd lang="en">{about.app_version}</dd>
      <dt>{t('g23.identifier')}</dt>
      <dd lang="en">{about.identifier}</dd>
      <dt>{t('g23.code_signer')}</dt>
      <dd>{about.code_signer ?? t('g23.code_signer_unknown')}</dd>
      <dt>{t('g23.reference_version')}</dt>
      <dd>{about.reference_version}</dd>
      <dt>{t('g04.code')}</dt>
      <dd lang="en">{about.notice_code ?? '—'}</dd>
    </dl>
  {/if}
  <div class="card">
    <h2>{t('g23.official')}</h2>
    <p>{t('g23.official_howto')}</p>
    <p class="note">{t('g23.sha_howto')}</p>
  </div>
  <div class="card">
    <h2>{t('g23.stance')}</h2>
    <ul>
      <li>{t('g01.point_no_original_rights')}</li>
      <li>{t('g01.point_no_collect')}</li>
      <li>{t('g23.records_stay')}</li>
    </ul>
  </div>
  {#if vex.length}
    <div class="card">
      <h2>{t('g23.vex')}</h2>
      <ul>
        {#each vex as v (v.id)}<li>
            {t('notice.vex.text', (v.detail ?? {}) as Record<string, unknown>)}
          </li>{/each}
      </ul>
    </div>
  {/if}
  <div class="row">
    <Button onclick={() => open('terms')}>{t('g23.terms')}</Button>
    <Button onclick={() => open('licenses')}>{t('g23.licenses')}</Button>
    <Button onclick={() => commands.open_log_dir()}>{t('g20.open_logs')}</Button>
    <Button onclick={() => commands.open_url('https://c2pa4cosplayer.nrsd.jp/terms/')}
      >{t('g23.past_terms')}</Button
    >
  </div>
  {#if show === 'terms'}
    <div class="card">
      <h2>{t('g23.terms')}</h2>
      <pre>{terms}</pre>
    </div>
  {:else if show === 'licenses'}
    <div class="card">
      <h2>{t('g23.licenses')}</h2>
      <p class="note">{t('g23.own_license')}</p>
      <pre lang="en">{licenses}</pre>
    </div>
  {/if}
  <Button variant="link" onclick={() => router.back()}>{t('common.back')}</Button>
</section>

<style>
  dl {
    display: grid;
    grid-template-columns: max-content 1fr;
    gap: var(--sp-1) var(--sp-3);
  }
  dd {
    margin: 0;
  }
  pre {
    white-space: pre-wrap;
    font: inherit;
    max-height: 480px;
    overflow: auto;
  }
</style>
