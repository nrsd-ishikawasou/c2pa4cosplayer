<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

<script lang="ts">
  // G-13 確かめる（第10章 3.5、第3章 10.2、第2章 4.1、第5章 DD-5-4）。記録を残さない検査。
  import { commands } from '$lib/bindings';
  import { AppError } from '$lib/runtime';
  import { store } from '$lib/store.svelte';
  import { sep, t } from '$lib/t.svelte';
  import { announce } from '$lib/announce.svelte';
  import { maskUrl } from '$lib/privacy';
  import { formatDate, formatList } from '$lib/format';
  import type { T } from '$lib/bindings';
  type FolderVerify = T.app_client.commands.works.FolderVerify;
  type Inspection = T.core_sign.inspector.Inspection;
  type MatchResult = T.core_case.matcher.MatchResult;
  import type { ScreenProps } from './index';
  import Button from '$components/Button.svelte';
  import TimeMark from '$components/TimeMark.svelte';
  import ErrorView from '$components/ErrorView.svelte';
  import MatchGroups from '$components/MatchGroups.svelte';
  import StageMark from '$components/StageMark.svelte';
  import StageLegend from '$components/StageLegend.svelte';
  let { router }: ScreenProps = $props();
  let path = $state('');
  let insp = $state<Inspection | null>(null);
  let match = $state<MatchResult | null>(null);
  let folder = $state<FolderVerify | null>(null);
  let failure = $state<string | null>(null);
  const hasIdentity = $derived(store.startup?.has_identity && store.appState !== 'verify_only');

  $effect(() => {
    const d = store.dropped;
    if (d && (d.screen === null || d.screen === 'G13') && d.paths[0]) {
      store.dropped = null;
      inspect(d.paths[0]);
    }
  });
  async function pickImage() {
    const f = await commands.pick_files(['jpg', 'jpeg', 'png', 'tif', 'tiff', 'webp']);
    if (f[0]) await inspect(f[0]);
  }
  async function pickFolder() {
    const d = await commands.pick_folder();
    if (d) await inspect(d);
  }
  async function inspect(p: string) {
    path = p;
    failure = null;
    insp = null;
    match = null;
    folder = null;
    try {
      if (/\.(jpe?g|png|tiff?|webp)$/i.test(p)) {
        insp = await commands.inspect_image(p);
        match = await commands.match_image(p).catch(() => null);
      } else {
        folder = await commands.verify_enclosure_folder(p);
      }
    } catch (e) {
      failure = e instanceof AppError ? e.number : 'SIG-000';
    }
  }
  const strangerWithOwnTrace = $derived(
    insp !== null &&
      (insp.existing === 'Stranger' || insp.existing === 'KnownParty') &&
      (!!insp.watermark_id || (match?.work_refs.length ?? 0) > 0),
  );
  /** G-24 への道：他人の C2PA署名に自分の痕跡がある時と、他の人の番号の透かし（第6章 4.1。決め100 (b)）。 */
  const toClues = $derived(strangerWithOwnTrace || match?.level === 'other_owner');
  function accountUrl(a: string) {
    return a.startsWith('http') ? a : `https://${a}`;
  }
</script>

<section aria-labelledby="g13-title">
  <h1 id="g13-title">{t('g13.title')}</h1>
  <p class="note">{t('g13.stateless')} {t('g13.probability')}</p>
  <div class="drop card">
    <p>{t('g13.drop_hint')}</p>
    <div class="row">
      <Button testid="g13-choose-image" onclick={pickImage}>{t('g13.choose_image')}</Button>
      <Button onclick={pickFolder}>{t('g13.choose_folder')}</Button>
      <span class="note path">{path}</span>
    </div>
  </div>
  {#if failure}<ErrorView number={failure} />{/if}
  {#if insp}
    <div class="card">
      <h2>{t('g13.signature')}</h2>
      <p>
        <strong data-testid="g13-existing" data-value={insp.existing}>{t(`existing.${insp.existing}`)}</strong
        >
      </p>
      <p class="note">{t('g13.verifier_note')}</p>
      <ul>
        <!-- 同じ検証コードが複数回出る（c2pa の検証の記録）ので鍵は順番 -->
        {#each insp.validation_codes as [code, ok], i (i)}
          <li>
            <span aria-label={ok ? t('common.ok') : t('common.ng')}>{ok ? '✓' : '✕'}</span>
            <!-- 第3章 10.2：番号は言葉で示し、番号を添える（core-sign の段1設計 決め33） -->
            {t(insp.status_words[code] ?? 'core.sign.status.other')}
            <span class="note" lang="en">{code}</span>
            <!-- 表にない番号は英語の説明も（第3章 10.2。決め142） -->
            {#if insp.explanations?.[code]}<span class="note" lang="en" data-testid="g13-explanation"
                >{sep()}{insp.explanations[code]}</span
              >{/if}
          </li>
        {/each}
      </ul>
      {#if insp.signer}
        <h2>{t('g13.signer')}</h2>
        <dl>
          <dt>{t('g13.handle')}</dt>
          <dd>
            {insp.signer.handle}{#if insp.similar_handle}
              <span class="warn">{t('g13.similar_handle')}</span>{/if}
          </dd>
          <dt>{t('g13.accounts')}</dt>
          <dd>
            <!-- 外の画像の値は重なりうるので番号を鍵にする（ui の段1設計 決め81） -->
            {#each insp.signer.accounts as a, i (i)}
              <!-- 表示の配慮は表示だけ伏せる（開くのは元の値。ui の段1設計 決め47） -->
              <Button variant="link" onclick={() => commands.open_url(accountUrl(a))}>{maskUrl(a)}</Button>
            {/each}
          </dd>
          <dt>{t('g13.expected_code')}</dt>
          <dd lang="en" data-testid="g13-expected-code">{insp.expected_notice_code ?? '—'}</dd>
          <dt>{t('g13.signed_at')}</dt>
          <!-- 署名の時刻は時刻証明の genTime（c2pa の SignatureInfo.time）で、あれば「確認済み」（第1章 10.7。決め112） -->
          <dd>
            {formatDate(store.lang, insp.signer.time, { withOffset: true }) ||
              '—'}{#if insp.signer.time}<TimeMark kind="verified" />{/if}
          </dd>
        </dl>
        <p class="note">{t('g13.compare_code')}</p>
        <!-- 第2章 3.6：署名者が自分の時の示し方（段1設計 決め26）。期間が空なら今のルート -->
        {#if insp.own_root}
          <p class="note" data-testid="g13-own">
            {#if insp.own_root[0] === '' && insp.own_root[1] === ''}
              {t('g13.own_current')}
            {:else}
              {t('g13.own_past', {
                from: formatDate(store.lang, insp.own_root[0], { dateOnly: true }) || '—',
                to: formatDate(store.lang, insp.own_root[1], { dateOnly: true }) || '—',
              })}
            {/if}
          </p>
        {/if}
        {#if insp.own_cert && !insp.own_cert.current}
          <p class="note" data-testid="g13-own-cert">
            {t('g13.own_former_cert', {
              from: formatDate(store.lang, insp.own_cert.from, { dateOnly: true }) || '—',
              to: formatDate(store.lang, insp.own_cert.to, { dateOnly: true }) || '—',
              accounts:
                formatList(
                  store.lang,
                  insp.signer.accounts.map((a) => maskUrl(a)),
                ) || '—',
            })}
          </p>
        {/if}
      {/if}
      <h2>{t('g13.watermark')}</h2>
      <p lang="en">{insp.watermark_id ?? t('g13.no_watermark')}</p>
      {#if match}
        <p><StageMark family="match" stage={match.level} /> {t(`match_level.${match.level}`)}</p>
        {#if match.pdq_unusable}<p class="note">{t('match.pdq_unusable')}</p>{/if}
        <MatchGroups groups={match.groups} refs={match.work_refs} />
        <StageLegend family="match" />
      {/if}
      {#if insp.ingredients.length}
        <h2>{t('g13.ingredients')}</h2>
        <ul>
          {#each insp.ingredients as g, i (i)}<li>
              {g.title}
              {sep()}
              {t(`ingredient_relationship.${g.relationship}`)}{g.has_identity
                ? ` ${sep()} ${t('g13.has_identity')}`
                : ''}
            </li>{/each}
        </ul>
      {/if}
      {#if insp.existing === 'Tampered'}<p class="warn">{t('g13.tampered')}</p>{/if}
      <!-- 第2章 5.1：手元の承認書による出力（core-sign の段1設計 決め23） -->
      <!-- 取り消した自分の承認書で作られた出力（第13章 H-23。ui の段1設計 決め65） -->
      {#if insp.own_grant_revoked}<p class="warn" use:announce data-testid="g13-own-grant-revoked">
          {t('g13.own_grant_revoked')}
        </p>
      {:else if insp.own_grant}<p class="note" data-testid="g13-own-grant">{t('g13.own_grant')}</p>{/if}
    </div>
    <div class="row">
      {#if toClues}<Button variant="primary" testid="g13-to-clues" onclick={() => router.go('G24', { path })}
          >{t('g13.to_clues')}</Button
        >{/if}
      {#if hasIdentity}
        <Button onclick={() => router.go('G14', { image: path })}>{t('g13.register')}</Button>
      {:else}
        <span class="note">{t('g13.need_identity')}</span>
        {#if store.appState === 'before_first_run'}<Button onclick={() => router.go('G03')}
            >{t('g13.go_identity')}</Button
          >{/if}
      {/if}
    </div>
  {/if}
  {#if folder && folder.images.length === 0}
    <!-- フォルダーだけを入れて画像が1枚も無い（第5章 4 の DD-5-4 の項。決め100 (c)） -->
    <div class="card">
      <h2>{t('g13.enclosure')}</h2>
      <p class="warn">{t('g13.no_images')}</p>
    </div>
  {:else if folder}
    <div class="card">
      <h2>{t('g13.enclosure')}</h2>
      <p
        data-testid="g13-folder-counts"
        data-matched={folder.matched.length}
        data-mismatched={folder.mismatched.length}
        data-missing={folder.missing.length}
        data-extra={folder.extra.length}
      >
        {t('g13.enclosure_result', {
          matched: folder.matched.length,
          mismatched: folder.mismatched.length,
          missing: folder.missing.length,
          extra: folder.extra.length,
        })}
      </p>
      {#each folder.errata as er (er.name)}
        {#if er.judgement === 'legitimate'}
          <p>
            {t(er.hops.length ? 'g13.errata_legitimate_via' : 'g13.errata_legitimate', { name: er.name })}
          </p>
          {#if er.hops.length}
            <ul>
              {#each er.hops as h, i (i)}
                <li class={h.reason === 'suspected_leak' ? 'warn' : ''}>
                  {t('g13.errata_hop', {
                    old: h.old_code,
                    new: h.new_code,
                    reason: t(`rotate.${h.reason}`),
                    date: formatDate(store.lang, h.at, { dateOnly: true }),
                  })}
                </li>
              {/each}
            </ul>
            {#if er.hops.some((h) => h.reason === 'suspected_leak')}<p class="warn">
                {t('g13.errata_hop_leak')}
              </p>{/if}
          {/if}
        {:else if er.judgement === 'unsigned'}
          <p class="warn">{t('g13.errata_unsigned', { name: er.name })}</p>
        {:else}
          <p class="warn">
            {t('g13.errata_not_legitimate', { name: er.name, reasons: er.reasons.join(', ') })}
          </p>
        {/if}
      {/each}
      <ul>
        {#each folder.mismatched as m, i (i)}<li class="warn">✕ {m}</li>{/each}
        {#each folder.missing as m, i (i)}<li class="warn">? {m}</li>{/each}
      </ul>
    </div>
  {/if}
</section>

<style>
  .drop {
    border: 2px dashed var(--c-border);
    margin-bottom: var(--sp-4);
  }
  .warn {
    color: var(--c-warn);
  }
  dl {
    display: grid;
    grid-template-columns: max-content 1fr;
    gap: var(--sp-1) var(--sp-3);
  }
  dd {
    margin: 0;
  }
</style>
