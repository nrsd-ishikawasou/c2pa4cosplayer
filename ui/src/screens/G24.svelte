<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

<script lang="ts">
  // G-24 手がかりの比較（第10章 3.5、第2章 4.4）。5つの手がかりを並べて見る。判定しない。
  import { onMount } from 'svelte';
  import { commands } from '$lib/bindings';
  import { store } from '$lib/store.svelte';
  import { colon, t } from '$lib/t.svelte';
  import { announce } from '$lib/announce.svelte';
  import { maskUrl } from '$lib/privacy';
  import { formatDate } from '$lib/format';
  import type { T } from '$lib/bindings';
  type Clues = T.core_case.matcher.Clues;
  import type { ScreenProps } from './index';
  import Button from '$components/Button.svelte';
  import TimeMark from '$components/TimeMark.svelte';
  let { router }: ScreenProps = $props();
  const path = $derived(router.params.path as string);
  let c = $state<Clues | null>(null);
  let done = $state('');
  onMount(async () => {
    c = await commands.clues(path);
  });
  async function exportClues() {
    const d = await commands.pick_folder();
    if (!d) return;
    const [pdf, json] = await commands.export_clues(path, d);
    done = t('g24.exported', { pdf, json });
  }
  function yn(v: boolean | null | undefined): string {
    return v === true ? t('common.yes') : v === false ? t('common.no') : t('common.unknown');
  }
</script>

<section aria-labelledby="g24-title">
  <h1 id="g24-title">{t('g24.title')}</h1>
  <p class="note">{t('g24.no_judgement')} {t('g13.probability')}</p>
  {#if c}
    <div class="grid">
      <div class="card">
        <h2>1. {t('g24.watermark')}</h2>
        <p lang="en">{c.watermark_id ?? '—'}</p>
        <p>{t('g24.watermark_in_works')}{colon()}{yn(c.watermark_in_works)}</p>
        <p>{t('g24.soft_binding_mismatch')}{colon()}{yn(c.soft_binding_mismatch)}</p>
      </div>
      <div class="card">
        <h2>2. {t('g24.timestamp')}</h2>
        <p>
          {t('g24.work_timestamp')}{colon()}{formatDate(store.lang, c.work_timestamp, { withOffset: true }) ||
            '—'}{#if c.work_timestamp}<TimeMark kind="verified" />{/if}
        </p>
        <!-- どちらも時刻証明の genTime（作品の時刻証明、c2pa の署名の時刻証明）で、あれば「確認済み」（第1章 10.7。決め112） -->
        <p>
          {t('g24.image_signature_time')}{colon()}{formatDate(store.lang, c.image_signature_time, {
            withOffset: true,
          }) || '—'}{#if c.image_signature_time}<TimeMark kind="verified" />{/if}
        </p>
      </div>
      <div class="card">
        <h2>3. {t('g24.ingredients')}</h2>
        <p>{t('g24.ingredients_own')}{colon()}{yn(c.ingredients_with_own_signature)}</p>
      </div>
      <div class="card">
        <h2>4. {t('g24.original')}</h2>
        <p lang="en">{c.original_sha256 ?? '—'}</p>
        <!-- 画質が低い画像は「照合に向かない画像」（第3章 6。G-13・G-14 と同じ文言。決め144） -->
        <p data-testid="g24-pdq">
          {t('g24.pdq_distance')}{colon()}{c.pdq_unusable ? t('match.pdq_unusable') : (c.pdq_distance ?? '—')}
        </p>
      </div>
      <div class="card">
        <h2>5. {t('g24.notice')}</h2>
        <p>
          {t('g24.signer')}{colon()}{c.signer_handle ?? '—'}
          <!-- 似た名前の別の署名者の注意（第2章 4。G-13 と同じ文。決め99 (a)） -->
          {#if c.similar_handle}<span class="warn">{t('g13.similar_handle')}</span>{/if}
        </p>
        <p>{t('g24.expected_code')}{colon()}<span lang="en">{c.expected_notice_code ?? '—'}</span></p>
        <p>{t('g24.own_code')}{colon()}<span lang="en">{c.own_notice_code ?? '—'}</span></p>
        <!-- 外の画像の値は重なりうるので番号を鍵にする（ui の段1設計 決め81） -->
        {#each c.signer_accounts as a, i (i)}<Button
            variant="link"
            onclick={() => commands.open_url(a.startsWith('http') ? a : `https://${a}`)}>{maskUrl(a)}</Button
          >{/each}
      </div>
    </div>
  {/if}
  {#if done}<p use:announce>{done}</p>{/if}
  <div class="row">
    <Button onclick={exportClues}>{t('g24.export')}</Button>
    <Button variant="primary" onclick={() => router.go('G17')}>{t('g24.means')}</Button>
    <Button variant="link" onclick={() => router.back()}>{t('common.back')}</Button>
  </div>
</section>

<style>
  .grid {
    display: grid;
    grid-template-columns: repeat(2, 1fr);
    gap: var(--sp-3);
  }
  .warn {
    color: var(--c-warn);
  }
</style>
