<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

<script lang="ts">
  // G-14 転載の登録（第10章 3.3・3.5、第6章 2・3.2・4、第12章 6）。URL、転載画像、画面の画像、ページの記録、証拠の入力欄、照合。
  import { onMount, untrack } from 'svelte';
  import { commands } from '$lib/bindings';
  import { AppError } from '$lib/runtime';
  import { store } from '$lib/store.svelte';
  import { err, sep, t } from '$lib/t.svelte';
  import { announce } from '$lib/announce.svelte';
  import type { T } from '$lib/bindings';
  type CaseInput = T.core_case.model.CaseInput_Deserialize;
  type CommercialKind = T.core_case.model.CommercialKind;
  type Hint = T.core_case.model.Hint;
  type MatchResult = T.core_case.matcher.MatchResult;
  type TsaAccount = T.app_client.commands.settings.TsaAccount;
  import type { ScreenProps } from './index';
  import Button from '$components/Button.svelte';
  import Choice from '$components/Choice.svelte';
  import ConfirmDialog from '$components/ConfirmDialog.svelte';
  import ErrorView from '$components/ErrorView.svelte';
  import Field from '$components/Field.svelte';
  import MatchGroups from '$components/MatchGroups.svelte';
  import StageMark from '$components/StageMark.svelte';
  import StageLegend from '$components/StageLegend.svelte';
  let { router }: ScreenProps = $props();
  const openedAt = new Date().toISOString();
  let url = $state('');
  let hint = $state<Hint | null>(null);
  let imageKind = $state<string>('file');
  let imageFile = $state((router.params.image as string | undefined) ?? '');
  let imageUrl = $state('');
  let screenshots = $state<string[]>([]);
  let wacz = $state('');
  let capture = $state(true);
  let askCapture = $state(false);
  let tsa = $state<string>('free');
  let accounts = $state<TsaAccount[]>([]);
  let match = $state<MatchResult | null>(null);
  let notes = $state({
    account: '',
    posted_at_shown: '',
    counts: '',
    commercial: [] as string[],
    other_posts: '',
    free_text: '',
  });
  let open = $state(false);
  let failure = $state<string | null>(null);
  let busy = $state(false);
  let cancelled = $state(false);
  /** 登録の段（core-case の `Step` の順。進みの `done` が済んだ段の数。ui の段2設計 UF3）。 */
  const step = $derived(store.progress?.op === 'register' ? Math.min(store.progress.done + 1, 5) : 1);
  async function cancelRegister() {
    await commands.cancel_register();
  }

  onMount(async () => {
    accounts = await commands.tsa_accounts().catch(() => []);
    if (imageFile) await doMatch();
  });
  // 届いた拡張の記録（帯・G-21 の知らせから。P-14 の段1設計 決め16、ui の段1設計 決め73）：記録は中心が確かめ済みで
  // 入れ（登録の時にもう一度確かめる）、URL は欄が空の時だけ入れる。`pick` はページの記録のファイルを選ばせる
  // （受け取れなかった時。第6章 2.2.2）。画面を開いたまま次の記録が届いた時も引数の変化で入る。
  $effect(() => {
    const w = router.params.wacz as string | undefined;
    const u = router.params.url as string | undefined;
    const pick = router.params.pick === true;
    untrack(() => {
      if (w) wacz = w;
      if (u && !url) {
        url = u;
        onUrl();
      }
      if (pick) pickWacz();
    });
  });
  $effect(() => {
    const d = store.dropped;
    if (d && (d.screen === null || d.screen === 'G14') && d.paths[0]) {
      store.dropped = null;
      if (!imageFile) {
        imageFile = d.paths[0];
        doMatch();
      } else screenshots = addShots(d.paths);
    }
  });
  /** 転載の URL の欄の下の理由（台帳 INP-006「欄の下に理由を示す」。ui の決め105 (c)）。 */
  let urlError = $state<string | null>(null);
  async function onUrl() {
    urlError = null;
    if (!url) {
      hint = null;
      return;
    }
    try {
      hint = await commands.normalize_url(url);
    } catch (e) {
      hint = null;
      if (e instanceof AppError) urlError = err(e.number).what;
    }
  }
  async function pickImage() {
    const f = await commands.pick_files(['jpg', 'jpeg', 'png', 'webp']);
    if (f[0]) {
      imageFile = f[0];
      await doMatch();
    }
  }
  async function doMatch() {
    match = imageFile ? await commands.match_image(imageFile).catch(() => null) : null;
  }
  /** 画面の写しを足す。同じ道は2度入れない（証拠は増えず、並びの鍵が重なる。ui の段1設計 決め81）。 */
  function addShots(paths: string[]): string[] {
    return [...new Set([...screenshots, ...paths])];
  }
  async function pickShots() {
    const f = await commands.pick_files(['png', 'jpg', 'jpeg']);
    screenshots = addShots(f);
  }
  async function pickWacz() {
    const f = await commands.pick_files(['wacz']);
    if (f[0]) {
      try {
        const cap = await commands.import_capture(f[0]);
        wacz = f[0];
        // 記録の頁の URL を、欄が空なら入れる（知らせから開く道と同じ。第6章 2.2.2。決め129）
        if (cap.page_url && !url) {
          url = cap.page_url;
          void onUrl();
        }
      } catch (e) {
        failure = e instanceof AppError ? e.number : 'CAS-000';
      }
    }
  }
  const evidenceThin = $derived(!imageFile && !imageUrl && screenshots.length === 0);
  function register() {
    if (
      capture &&
      !store.setting<boolean>('cases.capture_confirmed') &&
      !sessionStorage.getItem('capture_confirmed')
    ) {
      askCapture = true;
      return;
    }
    submit();
  }
  async function submit() {
    failure = null;
    busy = true;
    try {
      const input: CaseInput = {
        url,
        image:
          imageKind === 'file'
            ? imageFile
              ? { file: imageFile }
              : null
            : imageUrl
              ? { url: imageUrl }
              : null,
        screenshots,
        wacz: wacz || null,
        capture_page: capture,
        notes: {
          account: notes.account || null,
          posted_at_shown: notes.posted_at_shown || null,
          counts: notes.counts || null,
          commercial: notes.commercial as CommercialKind[],
          other_posts: notes.other_posts
            .split('\n')
            .map((s) => s.trim())
            .filter(Boolean),
          free_text: notes.free_text || null,
        },
        tsa: tsa === 'free' ? 'free' : { paid: tsa },
        screen_opened_at: openedAt,
      };
      store.busy = 'register';
      cancelled = false;
      const r = await commands.register_case(input);
      // 画面の画像の撮った日時が登録と24時間以上違う時は、G-16 で確かめを求める（第6章 2.2.2。ui の決め103 (b)）
      router.replace('G16', {
        case: r.case.case_id,
        pending: r.timestamp_pending,
        dateCheck: r.date_confirm_needed,
      });
    } catch (e) {
      // 取り消しは利用者の操作の結果で、失敗の色で出さない（ui の段1設計 UE2）
      if (e instanceof AppError && e.number === 'CAS-007') cancelled = true;
      else if (e instanceof AppError && e.number === 'INP-006') urlError = err(e.number).what;
      else failure = e instanceof AppError ? e.number : 'CAS-000';
    } finally {
      store.busy = null;
      busy = false;
    }
  }
</script>

<section aria-labelledby="g14-title">
  <h1 id="g14-title">{t('g14.title')}</h1>
  <p class="note">{t('g13.probability')}</p>
  <Field
    id="url"
    testid="g14-url"
    type="url"
    label={t('g14.url')}
    required
    bind:value={url}
    error={urlError}
    onblur={onUrl}
  />
  <!-- 常に1行分の場所を取る：欄を離れた時に行が増えて下の押す物がずれ、押し始めと押し終わりの要素が変わって押せない（L4 で露見） -->
  <p class="note hint" use:announce>
    {#if hint}
      {hint.platform ? t('g14.platform', { platform: hint.platform }) : t('g14.platform_unknown')}
      {#if hint.same_domain}{sep()}{t('g14.same_domain', { n: hint.same_domain })}{/if}
      <!-- 同じ URL を既に登録していれば知らせる（第6章 2.1 の段1。決め127） -->
      {#if hint.same_url}{sep()}<span class="warn" data-testid="g14-same-url"
          >{t('g14.same_url', { n: hint.same_url })}</span
        >{/if}
      {#if hint.mixed_script}{sep()}<span class="warn"
          >{t('g14.mixed_script', { host: hint.host_unicode })}</span
        >{/if}
    {/if}
  </p>
  <div class="grid">
    <div class="card">
      <h2>{t('g14.image')}</h2>
      <Choice
        kind="radio"
        name="imgkind"
        legend={t('g14.image_kind')}
        options={[
          { value: 'file', label: t('g14.image_file') },
          { value: 'url', label: t('g14.image_url') },
        ]}
        bind:value={imageKind}
      />
      {#if imageKind === 'file'}
        <div class="row">
          <Button onclick={pickImage}>{t('common.choose_file')}</Button><span
            class="note path"
            data-testid="g14-image-file">{imageFile}</span
          >
        </div>
      {:else}
        <Field id="imgurl" type="url" label={t('g14.image_url')} bind:value={imageUrl} />
      {/if}
      {#if match}
        <p>
          <!-- 太字だけの段落は見出しに見える（axe の p-as-heading。G-13 と同じ形。決め243） -->
          <StageMark family="match" stage={match.level} />
          {t(`match_level.${match.level}`)}
        </p>
        {#if match.pdq_unusable}<p class="note">{t('match.pdq_unusable')}</p>{/if}
        <MatchGroups groups={match.groups} refs={match.work_refs} distance />
        <StageLegend family="match" />
        <!-- 他の人の番号の透かしは G-24 へ案内する（第6章 4.1。登録の前の入力は残らない。決め100 (b)） -->
        {#if match.level === 'other_owner' && imageFile}
          <p class="note">{t('g14.other_owner_hint')}</p>
          <Button onclick={() => router.go('G24', { path: imageFile })}>{t('g13.to_clues')}</Button>
        {/if}
      {/if}
    </div>
    <div class="card">
      <h2>
        {t('g14.screenshots')}
        {#if hint?.platform}<span class="note">({t('g14.screenshots_required_login')})</span>{/if}
      </h2>
      <!-- 撮り方の3つ（第6章 2.2.2 の1〜3。ui の決め103 (b)） -->
      <ol class="note">
        {#each [1, 2, 3] as i (i)}<li>{t(`g14.shot_howto_${i}`)}</li>{/each}
      </ol>
      <Button onclick={pickShots}>{t('common.choose_file')}</Button>
      <ul>
        {#each screenshots as s (s)}<li class="note path" data-testid="g14-shot">{s}</li>{/each}
      </ul>
      <h2>{t('g14.capture')}</h2>
      <Choice kind="switch" name="capture" legend={t('g14.capture_switch')} bind:value={capture} />
      <p class="note">{t('g14.capture_ip')} {t('g14.capture_vpn')} {t('g14.capture_only_page')}</p>
      <div class="row">
        <Button onclick={pickWacz}>{t('g14.wacz')}</Button><span class="note path">{wacz}</span>
      </div>
      <Choice
        kind="radio"
        name="tsa"
        legend={t('g14.tsa')}
        options={[
          { value: 'free', label: t('g14.tsa_free') },
          ...accounts.map((a) => ({ value: a.id, label: a.name })),
        ]}
        bind:value={tsa}
      />
    </div>
  </div>
  <details bind:open>
    <summary>{t('g14.notes')} <span class="note">{t('g14.notes_hint')}</span></summary>
    <Field id="n-account" label={t('g14.n_account')} bind:value={notes.account} />
    <Field id="n-posted" label={t('g14.n_posted')} bind:value={notes.posted_at_shown} />
    <Field id="n-counts" label={t('g14.n_counts')} bind:value={notes.counts} />
    <Choice
      kind="checkbox"
      name="commercial"
      legend={t('g14.n_commercial')}
      options={['paid_distribution', 'advertising', 'merchandise', 'ai_training'].map((c) => ({
        value: c,
        label: t(`commercial.${c}`),
      }))}
      bind:value={notes.commercial}
    />
    <Field id="n-other" label={t('g14.n_other_posts')} multiline bind:value={notes.other_posts} />
    <Field id="n-free" label={t('g14.n_free')} multiline bind:value={notes.free_text} />
  </details>
  <p class="note">{t('g14.save_warning')}</p>
  {#if failure}<ErrorView number={failure} />{/if}
  {#if cancelled}<p class="note" use:announce>{t('g14.cancelled')}</p>{/if}
  {#if busy}<div class="row">
      <span class="note" use:announce>{t(`g14.step.${step}`)}</span>
      <Button testid="g14-cancel" onclick={cancelRegister}>{t('g14.cancel')}</Button>
    </div>{/if}
  <div class="row">
    {#if evidenceThin}<span class="note">{t('g14.thin_evidence')}</span>{/if}
    <Button variant="primary" testid="g14-register" {busy} disabled={!url} onclick={register}
      >{t('g14.register')}</Button
    >
    <Button variant="link" onclick={() => router.back()}>{t('common.back')}</Button>
  </div>
  <ConfirmDialog
    open={askCapture}
    title={t('dialog.first_capture.title')}
    body={t('dialog.first_capture.body')}
    cancelLabel={t('dialog.first_capture.skip')}
    actions={[{ value: 'capture', label: t('dialog.first_capture.capture') }]}
    onchoose={(v) => {
      askCapture = false;
      sessionStorage.setItem('capture_confirmed', '1');
      if (v !== 'capture') capture = false;
      submit();
    }}
  />
</section>

<style>
  .hint {
    min-height: 1.6em;
  }
  .grid {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: var(--sp-4);
    margin-bottom: var(--sp-3);
  }
  .warn {
    color: var(--c-warn);
  }
  details {
    margin-bottom: var(--sp-3);
  }
  summary {
    min-height: var(--target);
    display: flex;
    align-items: center;
    cursor: pointer;
    font-weight: 700;
  }
</style>
