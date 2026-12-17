<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

<script lang="ts">
  // G-12 作品（第10章 3.5、第3章 7・7.2、第5章 2.4・4、第6章 2.1）。一覧・検索・詳細、同封文書の再生成、訂正版、元の投稿、原本。
  import { onMount } from 'svelte';
  import { commands } from '$lib/bindings';
  import { store } from '$lib/store.svelte';
  import { READ_ONLY_STATES } from '$lib/router.svelte';
  import { AppError } from '$lib/runtime';
  import { err, sep, t } from '$lib/t.svelte';
  import { announce } from '$lib/announce.svelte';
  import { formatDate, formatList } from '$lib/format';
  import type { T } from '$lib/bindings';
  type PendingCorrection = T.app_client.commands.works.PendingCorrection;
  import type { ScreenProps } from './index';
  import Button from '$components/Button.svelte';
  import Field from '$components/Field.svelte';
  import VirtualList from '$components/VirtualList.svelte';
  import StageMark from '$components/StageMark.svelte';
  import StageLegend from '$components/StageLegend.svelte';
  import Thumb from '$components/Thumb.svelte';
  import TimeMark from '$components/TimeMark.svelte';
  let { router }: ScreenProps = $props();
  /** 一覧は作品データの索引の要約（決め75。連鎖の行を読まず、作品データを丸ごと受けない）。 */
  type WorkSummary = T.core_sign.model.WorkSummary;
  type WorkDetail = T.core_sign.model.WorkView_Serialize;
  // 作った日時（第1章 10.7。ui の段1設計 決め112）：時刻証明の保留の間は推定の時刻（印「推定」）、ほかは端末の時刻
  function createdAt(v: WorkDetail): { at: string; estimated: boolean } {
    return v.data.tsa.state === 'pending' && v.created_estimated
      ? { at: v.created_estimated, estimated: true }
      : { at: v.data.created_at, estimated: false };
  }
  const readOnly = $derived(READ_ONLY_STATES.includes(store.appState));
  let works = $state<WorkSummary[]>([]);
  let q = $state('');
  let shoot = $state('');
  let from = $state('');
  let to = $state('');
  let detail = $state<WorkDetail | null>(null);
  /** 書き出した作業が消されていた作品（識別番号）。 */
  let noSession = $state<string | null>(null);
  let pending = $state<PendingCorrection[]>([]);
  /** 原本の確かめの記録（この端末の番号と問題の行。決め79）。 */
  let checks = $state<T.app_client.commands.works.OriginalChecks>({ device: '', issues: [] });
  /** 作品ごとの最初の原本の問題（一覧の行の印）。 */
  const issueByWork = $derived(new Map(checks.issues.map((i) => [i.work_id, i] as const).reverse()));
  /** 原本に問題がある作品だけに絞る（第2章 4.2。原本の知らせの帯から開くと入れて開く。ui の決め115）。 */
  let onlyIssues = $state(false);
  // 帯から移るたびに入れる（G-12 を開いている間に押しても。App は同じ画面を据え直さず、引数だけが変わる）
  $effect(() => {
    if (router.params.originals === true) onlyIssues = true;
  });
  /** 原本を探した結果と、探している間の印（決め80）。 */
  let findResult = $state<T.app_client.commands.works.FoundOriginals | null>(null);
  let finding = $state(false);
  /** 原本を探す（第2章 4.2。決め80）：フォルダーを選ぶ（始めは記録した場所の親）→ 探す → 印と詳細を読み直す。 */
  async function findOriginals(recorded: string) {
    if (!detail) return;
    const start = recorded.replace(/[\\/][^\\/]*$/, '');
    const dir = await commands.pick_folder_from(start);
    if (!dir) return;
    finding = true;
    findResult = null;
    try {
      findResult = await commands.find_originals(dir);
    } finally {
      finding = false;
    }
    checks = (await commands.original_issues().catch(() => null)) ?? { device: '', issues: [] };
    await open(detail.data.id.display);
  }
  let pubUrl = $state('');
  /** 元の投稿の日（任意。`YYYY-MM-DD`。空なら送らない。ui の決め163） */
  let pubDate = $state('');
  let newShoot = $state('');
  let newCoholder = $state('');
  let urls = $state<string[]>([]);
  let done = $state('');
  // 訂正版に作り直しの宣言を添えられなかった（第5章 2.4）
  let untraceable = $state(false);
  // 作り直した同封文書で記録のハッシュと合わなかったファイルの名（第5章 4「固定と再現」。決め138）
  let regenDiffers = $state<string[]>([]);
  // 識別番号を写した（第3章 7.1「G-11、G-12 が番号を示し写せる」。決め100 (a)）
  let copiedId = $state(false);
  async function copyId(id: string) {
    await navigator.clipboard.writeText(id);
    copiedId = true;
  }

  // 識別番号の欄（第10章 3.5 の検索の1つ）：中心が読み（小文字・区切り無しも読む）、正規の表記で絞る。読めない時は欄の
  // 下に何が起きたかと次にすること（台帳 INP-001・002 の「打ち間違いの可能性」。ui の決め105 (b)）
  let wid = $state('');
  let widFilter = $state<string | null>(null);
  let widError = $state<string | null>(null);
  async function checkWid() {
    widError = null;
    if (!wid.trim()) {
      widFilter = null;
      return;
    }
    try {
      widFilter = await commands.check_work_id(wid);
    } catch (e) {
      widFilter = null;
      if (e instanceof AppError) {
        const x = err(e.number);
        widError = `${x.what} ${x.next}`;
      }
    }
  }
  const filtered = $derived(
    works.filter(
      (w) =>
        (!widFilter || w.id === widFilter) &&
        (!onlyIssues || issueByWork.has(w.id)) &&
        (!q || `${w.id} ${w.shoot ?? ''} ${w.file_name}`.toLowerCase().includes(q.toLowerCase())),
    ),
  );

  async function load() {
    works = await commands.list_works({
      work_id: null,
      original_sha256: null,
      shoot: shoot || null,
      from: from || null,
      to: to || null,
    });
    pending = await commands.corrections_pending().catch(() => []);
    checks = (await commands.original_issues().catch(() => null)) ?? { device: '', issues: [] };
    urls = await commands.search_urls().catch(() => []);
    const id = router.params.work as string | undefined;
    if (id) await open(id);
  }
  onMount(load);
  async function open(id: string) {
    detail = (await commands.work_detail(id)) as unknown as WorkDetail | null;
    // 表示の訂正の後の撮影の名前・共同の権利者の名から（第3章 7.2。決め75・76）
    newShoot = detail?.shoot_now ?? '';
    newCoholder = detail?.coholder_now ?? '';
    untraceable = false;
    regenDiffers = [];
  }
  /** 作品から作業へ（決め68）：見つかれば写真1枚なら G-25、そうでなければ G-09。 */
  async function openSession() {
    if (!detail) return;
    const id = detail.data.id.display;
    const s = await commands.session_of_work(id);
    if (!s) {
      noSession = id;
      return;
    }
    const v = await commands.open_session(s);
    if (v.photo_count === 1) router.go('G25', { target: { kind: 'session', id: s, photo: 0 }, from: 'G12' });
    else router.go('G09', { session: s });
  }
  async function regenerate() {
    if (!detail) return;
    const d = await commands.pick_folder();
    if (!d) return;
    const [, differs] = await commands.regenerate_enclosure(detail.data.id.display, d);
    regenDiffers = differs;
    done = t('g12.regenerated');
  }
  /** 訂正版（第5章 2.4）：作品の出力の場所に作り、無い時だけ既定の場所（消えた場所の親）から選ばせる（ui の段1設計 決め33）。 */
  async function errata() {
    if (!detail) return;
    const id = detail.data.id.display;
    let made = await commands.errata(id, null);
    if (made.needs_dest) {
      const d = made.default_dest
        ? await commands.pick_folder_from(made.default_dest)
        : await commands.pick_folder();
      if (!d) return;
      made = await commands.errata(id, d);
    }
    done = t('g12.errata_done', { n: made.files.length });
    untraceable = made.untraceable;
    await load();
  }
  async function correct() {
    if (!detail || newShoot === (detail.shoot_now ?? '')) return;
    await commands.correct_work(detail.data.id.display, [
      { field: 'shoot', before: detail.shoot_now, after: newShoot },
    ]);
    await open(detail.data.id.display);
  }
  /** 共同の権利者の名の表示の訂正（共同の権利の書面がある作品だけ。決め76）。 */
  async function correctCoholder() {
    if (!detail || newCoholder === (detail.coholder_now ?? '')) return;
    await commands.correct_work(detail.data.id.display, [
      { field: 'coholder', before: detail.coholder_now, after: newCoholder },
    ]);
    await open(detail.data.id.display);
  }
  /** 表示の訂正の履歴（撮影の名前・共同の権利者の名。訂正版の版や出力の場所の記録は並べない。決め76）。 */
  function displayHistory(d: WorkDetail) {
    return d.corrections.flatMap((c) =>
      c.changed
        .filter((ch) => ch.field === 'shoot' || ch.field === 'coholder')
        .map((ch) => ({ field: ch.field, before: shown(ch.before), after: shown(ch.after), when: c.when })),
    );
  }
  const shown = (v: unknown) => (typeof v === 'string' ? v : v == null ? '—' : JSON.stringify(v));
  async function addPublished() {
    if (!detail || !pubUrl) return;
    // 投稿の日は利用者が入れた時だけ（記録する日でない）。投稿先は中心が URL から補う（第3章 7.2。ui の決め163）
    await commands.record_published(detail.data.id.display, {
      url: pubUrl,
      platform: null,
      posted_on: pubDate || null,
    });
    pubUrl = '';
    pubDate = '';
    await open(detail.data.id.display);
  }
  /** 投稿先の名（G-04 と同じ書き出しの型の名。文言の無い投稿先は番号のまま）。 */
  function platformName(id: string): string {
    const key = `preset.${id}`;
    const name = t(key);
    return name === key ? id : name;
  }
  async function linkOriginal() {
    if (!detail) return;
    const f = await commands.pick_files(['jpg', 'jpeg', 'png', 'tif', 'tiff', 'webp']);
    if (f[0]) {
      await commands.link_original(detail.data.id.display, f[0]);
      await open(detail.data.id.display);
    }
  }
  const pendingForDetail = $derived(
    detail ? pending.filter((p) => p.work_id === detail!.data.id.display) : [],
  );
  /** 訂正が効く作品（作品ごとに1つ。`pending` はファイルごとの行。第10章 3.7「参照情報の訂正」。決め136）。 */
  const pendingWorks = $derived([...new Set(pending.map((p) => p.work_id))]);
  let erratingAll = $state(false);
  let allDone = $state<{ made: number; untraceable: number; needsDest: number; failed: number } | null>(null);
  /** 影響する作品の訂正版をまとめて作る（第5章 2.4。出力の場所が無い作品は書かずに残し、詳細の窓で選ばせる）。 */
  async function errataAll() {
    erratingAll = true;
    const r = { made: 0, untraceable: 0, needsDest: 0, failed: 0 };
    try {
      for (const id of pendingWorks) {
        try {
          const m = await commands.errata(id, null);
          if (m.needs_dest) r.needsDest += 1;
          else {
            r.made += 1;
            if (m.untraceable) r.untraceable += 1;
          }
        } catch {
          r.failed += 1;
        }
      }
    } finally {
      erratingAll = false;
    }
    allDone = r;
    await load();
  }
  function reasonsOf(id: string): string {
    return [...new Set(pending.filter((p) => p.work_id === id).map((p) => p.reason))].join(sep());
  }
</script>

<section aria-labelledby="g12-title" class="layout">
  <div class="list">
    <h1 id="g12-title">{t('g12.title')}</h1>
    <div class="row">
      <Field id="q" label={t('g12.search')} bind:value={q} />
      <Field
        id="wid"
        label={t('g12.search_id')}
        lang="en"
        bind:value={wid}
        error={widError}
        onblur={checkWid}
      />
      <Field id="shoot" label={t('g12.shoot')} bind:value={shoot} onblur={load} />
      <Field id="from" type="date" label={t('g12.from')} bind:value={from} onblur={load} />
      <Field id="to" type="date" label={t('g12.to')} bind:value={to} onblur={load} />
      <label class="chk"
        ><input type="checkbox" data-testid="g12-only-original-issues" bind:checked={onlyIssues} />
        {t('g12.only_original_issues')}</label
      >
    </div>
    <StageLegend family="original" />
    {#if pending.length}
      <div class="card">
        <p use:announce>{t('notice.reference_corrections.text', { n: pendingWorks.length })}</p>
        <!-- 影響する販売の一覧と1ボタン（第10章 3.7「参照情報の訂正」。決め136） -->
        <ul data-testid="g12-errata-list">
          {#each pendingWorks as id (id)}
            {@const shootName = works.find((w) => w.id === id)?.shoot}
            <li>
              <span lang="en">{id}</span>{#if shootName}{sep()}{shootName}{/if}
              <span class="note">{sep()}{reasonsOf(id)}</span>
            </li>
          {/each}
        </ul>
        <Button testid="g12-errata-all" disabled={readOnly || erratingAll} onclick={errataAll}
          >{t('g12.errata_all', { n: pendingWorks.length })}</Button
        >
      </div>
    {/if}
    {#if allDone}
      <div class="card" data-testid="g12-errata-all-done">
        <p use:announce>{t('g12.errata_all_done', { n: allDone.made })}</p>
        {#if allDone.untraceable}<p class="warn">
            {t('g12.errata_all_untraceable', { n: allDone.untraceable })}
          </p>{/if}
        {#if allDone.needsDest}<p class="warn">
            {t('g12.errata_all_needs_dest', { n: allDone.needsDest })}
          </p>{/if}
        {#if allDone.failed}<p class="warn">{t('g12.errata_all_failed', { n: allDone.failed })}</p>{/if}
      </div>
    {/if}
    {#if works.length === 0}
      <p class="note">
        {t('g12.empty')}
        <Button variant="link" disabled={readOnly} onclick={() => router.go('G08')}>{t('g07.export')}</Button>
      </p>
    {:else}
      <VirtualList items={filtered} rowHeight={72} height={520} ariaLabel={t('g12.title')}>
        {#snippet row(w, _i)}
          <button
            class="work"
            class:active={detail?.data.id.display === w.id}
            aria-current={detail?.data.id.display === w.id ? 'true' : undefined}
            onclick={() => open(w.id)}
          >
            <Thumb key={`work:${w.id}`} load={() => commands.work_thumbnail(w.id)} alt="" size={56} />
            <span class="col">
              <span lang="en">{w.id}</span>
              <span class="note"
                >{w.shoot ?? ''}
                {sep()}
                {formatDate(store.lang, w.created_at, { dateOnly: true })}
                {sep()}
                {t(`timestamp_state.${w.tsa_state}`)}</span
              >
              {#if issueByWork.get(w.id)}
                <span class="note" data-testid="g12-original-mark"
                  ><StageMark family="original" stage={issueByWork.get(w.id)!.kind} />
                  {t(`g12.original_${issueByWork.get(w.id)!.kind}`)}</span
                >
              {/if}
            </span>
          </button>
        {/snippet}
      </VirtualList>
    {/if}
  </div>
  <section class="detail card" aria-label={t('g12.detail_label')}>
    {#if detail}
      {@const d = detail.data}
      {@const ca = createdAt(detail)}
      <div class="row">
        <h2 lang="en">{d.id.display}</h2>
        <Button testid="g12-copy-id" onclick={() => copyId(d.id.display)}>{t('common.copy')}</Button>
        {#if copiedId}<span use:announce>{t('common.copied')}</span>{/if}
      </div>
      <dl>
        <dt>{t('g12.d_shoot')}</dt>
        <dd>{detail.shoot_now ?? '—'}</dd>
        {#if detail.data.co_rights}
          <dt>{t('g12.d_coholder')}</dt>
          <dd>{detail.coholder_now ?? '—'}</dd>
        {/if}
        <dt>{t('g12.d_created')}</dt>
        <dd>
          <!-- 時計が変わった後の作品にも印（第1章 10.7。ui の段1設計 決め112） -->
          {formatDate(store.lang, ca.at, { withOffset: true })}{#if ca.estimated}<TimeMark
              kind="estimated"
            />{/if}{#if detail.clock_jumped}<TimeMark kind="jumped" />{/if}
        </dd>
        <dt>{t('g12.d_signature')}</dt>
        <dd lang="en">{d.manifest.slice(0, 32)}…</dd>
        <dt>{t('g12.d_timestamp')}</dt>
        <dd>
          {t(`timestamp_state.${d.tsa.state}`)}{#each d.tsa.responses as r (r.tsa_id)}
            {sep()}
            {r.tsa_id}
            {formatDate(store.lang, r.gen_time, { withOffset: true })}<TimeMark kind="verified" />{/each}
        </dd>
        <dt>{t('g12.d_scope')}</dt>
        <dd>
          {d.rights.scope_id} <span class="note">{t('g12.scope_fixed')}</span>
          <!-- 読めない許可範囲（新しい版のアプリが書いた等。台帳 INP-013。ui の決め108 (c)） -->
          {#if detail.scope_unreadable}<br /><span class="warn" data-testid="g12-scope-unreadable"
              >{t('g12.scope_unreadable')}</span
            >{/if}
        </dd>
        <!-- 同封文書を作った参照情報の版（第10章 4 の R-5-3-1。決め95） -->
        <dt>{t('g12.d_enclosure_version')}</dt>
        <dd>{t('common.reference_version_value', { n: d.rights.ref_version })}</dd>
        <dt>{t('g12.d_outputs')}</dt>
        <dd>{d.output.file_name}</dd>
        <dt>{t('g12.d_watermark')}</dt>
        <dd lang="en">{d.id.display}</dd>
        <dt>{t('g12.d_original')}</dt>
        <dd lang="en">{d.original.sha256}</dd>
      </dl>
      {#if detail.originals?.length}
        <!-- 原本のファイルごとの今の場所と状態（第2章 4.2。決め79） -->
        <h3>{t('g12.originals')}</h3>
        <ul>
          {#each detail.originals as f, i (i)}
            {@const issue = checks.issues.find((x) => x.work_id === d.id.display && x.sha256 === f.sha256)}
            <li data-testid="g12-original">
              {t(`g12.original_kind_${f.kind}`)}
              {sep()} <span lang="en" class="path">{f.path}</span>
              {#if f.device !== checks.device}
                {sep()} {t('g12.original_other_device')}
              {:else if issue}
                {sep()} <StageMark family="original" stage={issue.kind} /> {t(`g12.original_${issue.kind}`)}
              {/if}
            </li>
          {/each}
        </ul>
        {@const firstIssue = checks.issues.find((x) => x.work_id === d.id.display)}
        {#if firstIssue}
          <Button
            disabled={readOnly || finding}
            busy={finding}
            testid="g12-find-originals"
            onclick={() => findOriginals(firstIssue.recorded_path)}>{t('g12.find_originals')}</Button
          >
          {#if finding}
            <Button onclick={() => commands.cancel_find_originals()}>{t('g12.find_cancel')}</Button>
          {/if}
        {/if}
        {#if findResult}
          <div data-testid="g12-find-result">
            <p>{t('g12.find_linked', { n: findResult.linked })}</p>
            {#each findResult.missing as m, i (i)}
              <p>
                {t(`g12.original_kind_${m.file_kind}`)}
                {sep()}
                {#if m.in_backups.length}
                  {t('g12.find_in_backup', {
                    path: formatList(
                      store.lang,
                      m.in_backups.map((b) => b.path),
                    ),
                  })}
                  <Button variant="link" onclick={() => router.go('G06')}>{t('g12.find_restore')}</Button>
                {:else}
                  {t('g12.find_none')}
                {/if}
              </p>
            {/each}
          </div>
        {/if}
      {/if}
      <div class="row">
        <!-- 書き出した作業を開く（第4章 11.9。押した時だけ引く。決め68） -->
        <Button
          testid="g12-open-session"
          disabled={readOnly || noSession === d.id.display}
          onclick={openSession}>{t('g12.open_session')}</Button
        >
        {#if noSession === d.id.display}<span class="note" use:announce>{t('g12.session_gone')}</span>{/if}
        <Button disabled={readOnly} onclick={regenerate}>{t('g12.regenerate')}</Button>
        {#if pendingForDetail.length}<Button variant="primary" disabled={readOnly} onclick={errata}
            >{t('g12.errata')}</Button
          >{/if}
        <Button onclick={linkOriginal} disabled={readOnly}>{t('g12.link_original')}</Button>
      </div>
      <h3>{t('g12.correct')}</h3>
      <Field id="newshoot" label={t('g12.d_shoot')} bind:value={newShoot} />
      <Button disabled={readOnly} onclick={correct}>{t('g12.correct_save')}</Button>
      {#if detail.data.co_rights}
        <Field id="newcoholder" label={t('g12.d_coholder')} bind:value={newCoholder} />
        <Button disabled={readOnly} onclick={correctCoholder} testid="g12-correct-coholder"
          >{t('g12.correct_save')}</Button
        >
      {/if}
      {@const history = displayHistory(detail)}
      {#if history.length}
        <h3>{t('g12.history')}</h3>
        <ul data-testid="g12-history">
          {#each history as h, i (i)}
            <li>
              {t('g12.history_row', {
                field: h.field === 'shoot' ? t('g12.d_shoot') : t('g12.d_coholder'),
                before: h.before,
                after: h.after,
                when: formatDate(store.lang, h.when, { withOffset: true }),
              })}
            </li>
          {/each}
        </ul>
      {/if}
      <h3>{t('g12.published')}</h3>
      <ul>
        <!-- 2つの端末が同じ URL を記録すると重なるので番号を鍵にする（ui の段1設計 決め81） -->
        {#each detail.published as p, i (i)}<li>
            <span lang="en">{p.url}</span>
            {#if p.platform}{sep()}{platformName(p.platform)}{/if}
            {#if p.posted_on}{sep()}{formatDate(store.lang, p.posted_on, { dateOnly: true })}{/if}
          </li>{/each}
      </ul>
      <Field id="puburl" type="url" label={t('g12.published_url')} bind:value={pubUrl} />
      <Field id="pubdate" type="date" label={t('g12.published_date')} bind:value={pubDate} />
      <Button testid="g12-add-published" disabled={readOnly || !pubUrl} onclick={addPublished}
        >{t('common.add')}</Button
      >
      <h3>{t('g12.search_image')}</h3>
      <p class="note">{t('g12.search_image_help')}</p>
      <div class="row">
        {#each urls as u (u)}<Button onclick={() => commands.open_url(u)}>{new URL(u).host}</Button>{/each}
      </div>
      <Button disabled={readOnly} onclick={() => router.go('G14', { work: d.id.display })}
        >{t('g12.register_repost')}</Button
      >
      {#if done}<p use:announce>{done}</p>{/if}
      {#if regenDiffers.length}<p class="warn" data-testid="g12-regenerated-differs">
          {t('g12.regenerated_differs', { names: regenDiffers.join(sep()) })}
        </p>{/if}
      {#if untraceable}<p class="warn" use:announce>{t('g12.errata_untraceable')}</p>{/if}
    {:else}
      <p class="note">{t('g12.select')}</p>
    {/if}
  </section>
</section>

<style>
  .layout {
    display: grid;
    grid-template-columns: 1fr 380px;
    gap: var(--sp-4);
  }
  /* 選びの欄は押せる大きさ（G-17 と同じ。第10章 2.6 の「選択」、2.7 の的の大きさ） */
  .chk {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    min-height: var(--target);
  }
  .chk input {
    width: 24px;
    height: 24px;
  }
  .work {
    display: flex;
    gap: var(--sp-3);
    align-items: center;
    width: 100%;
    min-height: 64px;
    background: none;
    border: 2px solid transparent;
    border-radius: var(--radius-sm);
    color: inherit;
    font: inherit;
    cursor: pointer;
    text-align: left;
  }
  .active {
    border-color: var(--c-primary);
  }
  dl {
    display: grid;
    grid-template-columns: max-content 1fr;
    gap: var(--sp-1) var(--sp-3);
  }
  dd {
    margin: 0;
    word-break: break-all;
  }
</style>
