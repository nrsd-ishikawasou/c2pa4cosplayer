<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

<script lang="ts">
  // G-16 事件の詳細（第10章 3.3・3.5、第6章 3〜7、第7章 6.3、第12章 6）。
  import { onMount } from 'svelte';
  import { commands } from '$lib/bindings';
  import { AppError } from '$lib/runtime';
  import { store } from '$lib/store.svelte';
  import { READ_ONLY_STATES } from '$lib/router.svelte';
  import { colon, err, sep, t } from '$lib/t.svelte';
  import { announce } from '$lib/announce.svelte';
  import { LOCALE } from '$lib/i18n';
  import { formatBytes, formatDate } from '$lib/format';
  import { maskUrl } from '$lib/privacy';
  import type { T } from '$lib/bindings';
  type CaseDetail = T.app_client.commands.cases.CaseDetail;
  type StatusInput = T.app_client.commands.cases.StatusInput;
  type StatusEntry = T.core_case.cases.StatusEntry;
  /** 抵触の候補の文言の鍵の名（中心の報告書と同じ `core.case.violation.<名>`。A1 を許す時は確かめの案内つき。決め160）。 */
  function violationKey(v: T.core_case.model.Violation): string {
    if (typeof v === 'string') return v;
    return v.out_of_scope_publication.a1_check ? 'out_of_scope_publication_a1' : 'out_of_scope_publication';
  }
  // 行の時刻と印（第1章 10.7。ui の段1設計 決め112）：時刻証明の行は時刻証明の時刻（確認済み）、時刻証明の保留の間の
  // 登録の行は推定の時刻（推定）、ほかは端末の時刻（印なし）
  function rowTime(s: StatusEntry, pending: boolean): { at: string; mark: 'verified' | 'estimated' | null } {
    const ts = s.row.timestamps?.[0];
    if (s.row.kind === 'timestamped' && ts) return { at: ts.gen_time, mark: 'verified' };
    if (s.row.kind === 'registered' && pending && s.estimated_at)
      return { at: s.estimated_at, mark: 'estimated' };
    return { at: s.row.at, mark: null };
  }
  import type { ScreenProps } from './index';
  import Button from '$components/Button.svelte';
  import TimeMark from '$components/TimeMark.svelte';
  import Choice from '$components/Choice.svelte';
  import ConfirmDialog from '$components/ConfirmDialog.svelte';
  import MatchGroups from '$components/MatchGroups.svelte';
  import StageMark from '$components/StageMark.svelte';
  import StageLegend from '$components/StageLegend.svelte';
  import ErrorView from '$components/ErrorView.svelte';
  import Field from '$components/Field.svelte';
  let { router }: ScreenProps = $props();
  const caseId = $derived(router.params.case as string);
  const readOnly = $derived(READ_ONLY_STATES.includes(store.appState));
  let d = $state<CaseDetail | null>(null);
  let failure = $state<string | null>(null);
  let askWithdraw = $state(false);
  let withdrawReason = $state<string>('mistaken');
  let statusKind = $state<string>('response');
  let statusResult = $state('accepted');
  let statusMemo = $state('');
  let statusDate = $state(localDate(new Date()));
  let statusVenue = $state('');
  let done = $state('');
  // 応答の結果は5つの値（第6章 6.1）
  const RESULTS = ['accepted', 'removed', 'rejected', 'counter_forwarded', 'other'] as const;
  // この事件で申し立てた窓口（応答はどの申立てへの物かを選ぶ。既定は最後の申立て）
  const filedVenues = $derived.by(() => {
    const out: string[] = [];
    for (const s of d?.view.status ?? []) {
      const v = s.row.filing?.venue;
      if (v && !out.includes(v)) out.push(v);
    }
    return out;
  });
  $effect(() => {
    if (!statusVenue && filedVenues.length) statusVenue = filedVenues[filedVenues.length - 1]!;
  });

  function localDate(x: Date): string {
    const p = (n: number) => String(n).padStart(2, '0');
    return `${x.getFullYear()}-${p(x.getMonth() + 1)}-${p(x.getDate())}`;
  }

  async function load() {
    try {
      d = await commands.case_detail(caseId);
    } catch (e) {
      // 読めない事件は失敗を出す（「読み込んでいます」のままにしない。L4 で露見）
      failure = e instanceof AppError ? e.number : 'CAS-000';
    }
  }
  onMount(load);
  // 「期限まで〇日」は地方時の暦の日どうしで数える（期限の日も地方時の日。core-guidance の段1設計 決め31）
  function daysLeft(due: string): number {
    const [y, m, day] = due.split('-').map(Number);
    const end = new Date(y!, m! - 1, day!);
    const now = new Date();
    const today = new Date(now.getFullYear(), now.getMonth(), now.getDate());
    return Math.round((end.getTime() - today.getTime()) / 86400000);
  }
  async function checkNow() {
    failure = null;
    try {
      await commands.check_now(caseId);
      await load();
    } catch (e) {
      failure = e instanceof AppError ? e.number : 'CAS-000';
    }
  }
  /** 報告書に書き足す欄（氏名・収集の端末の IP アドレス・備考。どれも任意で、アプリに保存しない。第6章 2.5・3.4。
   *  決め133）。 */
  let askFields = $state(false);
  let fieldName = $state('');
  let fieldIp = $state('');
  let fieldNote = $state('');
  async function exportBundle() {
    askFields = true;
  }
  async function doExportBundle(v: string | null) {
    askFields = false;
    const userFields: Record<string, string> = {};
    if (fieldName.trim()) userFields.name = fieldName.trim();
    if (fieldIp.trim()) userFields.collector_ip = fieldIp.trim();
    if (fieldNote.trim()) userFields.note = fieldNote.trim();
    fieldName = '';
    fieldIp = '';
    fieldNote = '';
    if (v !== 'export') return;
    const dir = await commands.pick_folder();
    if (!dir) return;
    const p = await commands.export_bundle(caseId, dir, userFields, true);
    done = t('g16.bundle_done', { path: p });
  }
  async function exportIcs() {
    const dir = await commands.pick_folder();
    if (!dir) return;
    const p = await commands.export_ics(caseId, dir);
    done = t('g16.ics_done', { path: p });
  }
  async function withdraw(v: string | null) {
    if (v === 'export') {
      await exportBundle();
      return;
    }
    askWithdraw = false;
    if (v === 'withdraw') {
      await commands.withdraw_case(caseId, withdrawReason as 'mistaken' | 'already_licensed' | 'other');
      router.replace('G15');
    }
  }
  async function recordStatus() {
    const response = statusKind === 'response';
    // 記録は UTC の日時（第1章 10.7）。今日以外を選んだ時は、その日の地方時の正午を送る（地方時の日に戻すと選んだ日）
    const [y, m, day] = statusDate.split('-').map(Number);
    const at = statusDate === localDate(new Date()) ? new Date() : new Date(y!, m! - 1, day!, 12);
    const input: StatusInput = {
      kind: statusKind as StatusInput['kind'],
      responded_at: response ? at.toISOString() : null,
      result: response ? statusResult : null,
      memo: statusMemo || null,
      venue: response && statusVenue ? statusVenue : null,
    };
    await commands.record_status(caseId, input);
    statusMemo = '';
    await load();
  }
  const whois = $derived((d?.view.case.whois ?? null) as T.core_case.model.WhoisResult | null);
  /** ファイルの無い証拠（台帳 CAS-005。ui の決め106 (a)）。 */
  const missing = $derived(new Set(d?.missing_evidence ?? []));
  /** 取れなかった問い合わせ（core-case の whois.rs の `<種類> [<相手>] <番号|no-bootstrap>`）を、重ねずに文に。 */
  const whoisFailures = $derived(
    Array.from(
      new Set(
        (whois?.failures ?? []).map((f) => {
          const last = f.split(' ').at(-1) ?? '';
          return /^[A-Z]{3}-\d{3}$/.test(last) ? err(last).what : t('g16.whois_no_bootstrap');
        }),
      ),
    ),
  );
  /** 窓口のメールと電話を画面の言語の並べ方で（G-05 の置き場の並べと同じ `Intl.ListFormat`）。 */
  const contacts = (emails?: string[], tels?: string[]) =>
    new Intl.ListFormat(LOCALE[store.lang], { type: 'unit' }).format([...(emails ?? []), ...(tels ?? [])]);
</script>

<section aria-labelledby="g16-title">
  <!-- 登録の直後だけ：画面の画像の撮った日時が登録と24時間以上違う（第6章 2.2.2 の「確かめを求める」。ui の決め103 (b)） -->
  {#if router.params.dateCheck}<p class="warn" use:announce={'alert'}>{t('g16.date_check')}</p>{/if}
  {#if d}
    {@const c = d.view.case}
    <div class="top row">
      <h1 id="g16-title" class="grow">
        {t('g16.title')} <span class="note" lang="en" data-testid="g16-case-id">{c.case_id}</span>
      </h1>
      <span class="kind"
        ><StageMark family="status" stage={d.view.latest_kind} /> {t(`status.${d.view.latest_kind}`)}</span
      >
      {#if (c.user_notes?.commercial ?? []).some((k) => k !== 'none_or_unknown')}<span class="badge"
          >{t('status.priority')}</span
        >{/if}
    </div>
    <p lang="en">{c.host} {sep()} {maskUrl(c.url)}</p>
    {#if d.view.chain_broken}<p class="warn">{t('notice.chain_broken.text')}</p>{/if}
    {#if d.view.timestamp_pending}<p class="note">{t('g15.timestamp_pending')}</p>{/if}
    <div class="grid">
      <div class="card">
        <h2>{t('g16.evidence')} <span class="note">{formatBytes(store.lang, d.evidence_size)}</span></h2>
        <!-- 証拠のファイルが無い（台帳 CAS-005「事件の画面に…示し、控えから戻すよう案内する」。ui の決め106 (a)） -->
        {#if missing.size}<p class="warn" use:announce data-testid="g16-evidence-missing">
            {err('CAS-005').what}
            {err('CAS-005').next}
          </p>{/if}
        <ul>
          {#each c.evidence as e (e.sha256)}
            <li data-testid="g16-evidence" data-kind={e.kind}>
              {t(`evidence.${e.kind}`)}
              {sep()}
              {e.original_name}
              <span class="note"
                >{formatBytes(store.lang, e.size)}{e.truncated ? ` ${sep()} ${t('g16.truncated')}` : ''}</span
              >
              {#if missing.has(e.sha256)}<span class="warn">{t('g16.evidence_file_missing')}</span>{/if}
            </li>
          {/each}
        </ul>
        <p class="note">
          {t('g16.fetch_outcome')}{colon()}{t(`fetch_outcome.${c.fetch_outcome}`)}{c.page_capture_declined
            ? ` ${sep()} ${t('g16.capture_declined')}`
            : ''}
        </p>
      </div>
      <div class="card">
        <h2>{t('g16.match')}</h2>
        <!-- 状態の行（段落でない。見出しに見える段落にしない。axe の p-as-heading。ui の段1設計 決め225） -->
        <div>
          <StageMark family="match" stage={c.match_level} />
          <strong>{t(`match_level.${c.match_level}`)}</strong>
        </div>
        <MatchGroups groups={d.view.groups} refs={c.work_refs} />
        <StageLegend family="match" />
        {#if c.rights_ref}<p class="note">{t('g16.scope', { scope: c.rights_ref.scope_id })}</p>{/if}
        {#if c.violations?.length}<p>{t('g16.violations', { n: c.violations.length })}</p>
          <!-- 何に抵触しているか（第5章 2.3、R-6-4-1。ui の決め160） -->
          <ul data-testid="g16-violations">
            {#each c.violations as v, i (i)}<li>{t(`core.case.violation.${violationKey(v)}`)}</li>{/each}
          </ul>{/if}
        <h2>{t('g16.who_where')}</h2>
        {#if whois}
          <!-- 第6章 5：IP の国・組織と不正利用の窓口、ドメインの登録事業者と窓口、ICP、取れなかった問い合わせと手で
               調べる一言（台帳 NET-007・008。ui の決め106 (b)） -->
          <ul>
            {#each whois.ip_rdap ?? [] as ip, i (i)}<li>
                <span lang="en">{ip.ip}</span>
                {sep()}
                {ip.country ?? '—'}
                {sep()}
                {ip.org ?? '—'}
                <!-- ASN は RIR が応答に含めた時だけ（第6章 3.1 の④。ui の決め162） -->
                {#if ip.asn?.length}{sep()}<span lang="en">{ip.asn.map((n) => `AS${n}`).join(', ')}</span
                  >{/if}
                {#if contacts(ip.abuse_email, ip.abuse_tel)}<br /><span class="note"
                    >{t('g16.whois_abuse', { contacts: contacts(ip.abuse_email, ip.abuse_tel) })}</span
                  >{/if}
              </li>{/each}
            {#if whois.domain_rdap}<li>
                {t('g16.whois_registrar', { name: whois.domain_rdap.registrar ?? '—' })}
                {#if contacts(whois.domain_rdap.abuse_email, whois.domain_rdap.abuse_tel)}<br /><span
                    class="note"
                    >{t('g16.whois_abuse', {
                      contacts: contacts(whois.domain_rdap.abuse_email, whois.domain_rdap.abuse_tel),
                    })}</span
                  >{/if}
              </li>{/if}
            {#if whois.icp}<li>ICP {whois.icp}</li>{/if}
          </ul>
          {#if whoisFailures.length}
            <ul class="note" data-testid="g16-whois-failures">
              {#each whoisFailures as f, i (i)}<li>{f}</li>{/each}
            </ul>
            <p class="note">{t('g16.whois_manual')}</p>
          {/if}
        {:else}
          <p class="note">{t('g16.whois_none')}</p>
        {/if}
      </div>
    </div>
    <div class="card">
      <h2>{t('g16.deadlines')}</h2>
      {#if d.deadlines.length === 0}<p class="note">{t('g16.no_deadline')}</p>{/if}
      <ul>
        {#each d.deadlines as dl (dl.key)}
          {@const left = daysLeft(dl.due)}
          <li>
            {dl.text[store.lang]}
            {sep()}
            {formatDate(store.lang, dl.due, { dateOnly: true })}
            {sep()}
            <strong class:warn={left <= 3}
              >{left >= 0 ? t('g16.days_left', { n: left }) : t('g16.overdue')}</strong
            > <span class="note">({dl.basis})</span>
          </li>
        {/each}
      </ul>
      <Button onclick={exportIcs}>{t('g16.ics')}</Button>
    </div>
    <div class="card">
      <h2>{t('g16.history')}</h2>
      <ol>
        {#each d.view.status as s (`${s.device}:${s.seq}`)}
          {@const rt = rowTime(s, d.view.timestamp_pending)}
          <li>
            {formatDate(store.lang, rt.at, { withOffset: true })}{#if rt.mark}<TimeMark
                kind={rt.mark}
              />{/if}{#if s.clock.jumped}<TimeMark kind="jumped" />{/if}
            {sep()}
            <StageMark family="status" stage={s.row.kind} />
            {t(`status.${s.row.kind}`)}{s.row.filing ? ` ${sep()} ${s.row.filing.venue}` : ''}{s.row.response
              ? ` ${sep()} ${t(`status.result.${s.row.response.result}`)}`
              : ''}{s.row.memo ? ` ${sep()} ${s.row.memo}` : ''}
            <!-- 確かめた結果（第6章 6.2。「削除を確認」を選ぶ手がかり。決め145） -->
            {#if s.row.check}<span class="note" data-testid="g16-check"
                >{sep()}{t(`fetch_outcome.${s.row.check.outcome}`)}{s.row.check.http_status
                  ? ` ${sep()} HTTP ${s.row.check.http_status}`
                  : ''}{sep()}{t(s.row.check.has_images ? 'g16.check_images' : 'g16.check_no_images')}{s.row
                  .check.truncated
                  ? ` ${sep()} ${t('g16.truncated')}`
                  : ''}</span
              >{/if}
          </li>
        {/each}
      </ol>
      <StageLegend family="status" />
      <h3>{t('g16.record_status')}</h3>
      <Choice
        kind="radio"
        name="skind"
        legend={t('g16.status_kind')}
        options={[
          { value: 'response', label: t('status.response') },
          { value: 'removed', label: t('status.removed') },
          { value: 'reposted', label: t('status.reposted') },
        ]}
        bind:value={statusKind}
      />
      {#if statusKind === 'response'}
        <Choice
          kind="radio"
          name="sresult"
          legend={t('g16.status_result')}
          options={RESULTS.map((r) => ({ value: r, label: t(`status.result.${r}`) }))}
          bind:value={statusResult}
        />
        <Field id="sdate" type="date" label={t('g16.response_date')} bind:value={statusDate} />
        {#if filedVenues.length}
          <Choice
            kind="radio"
            name="svenue"
            legend={t('g16.response_venue')}
            options={filedVenues.map((v) => ({ value: v, label: v }))}
            bind:value={statusVenue}
          />
        {/if}
      {/if}
      <Field id="smemo" label={t('g16.status_memo')} bind:value={statusMemo} />
      <Button disabled={readOnly} onclick={recordStatus}>{t('common.save')}</Button>
    </div>
    {#if failure}<ErrorView number={failure} />{/if}
    {#if done}<p use:announce>{done}</p>{/if}
    <div class="row">
      <Button disabled={readOnly || d.view.withdrawn} onclick={checkNow}>{t('g16.check_now')}</Button>
      <Button
        variant="primary"
        testid="g16-act"
        disabled={readOnly || d.view.withdrawn}
        onclick={() => router.go('G17', { case: caseId })}>{t('g16.act')}</Button
      >
      <Button onclick={exportBundle}>{t('g16.export_bundle')}</Button>
      <Button variant="danger" disabled={readOnly || d.view.withdrawn} onclick={() => (askWithdraw = true)}
        >{t('g16.withdraw')}</Button
      >
      <Button variant="link" onclick={() => router.back()}>{t('common.back')}</Button>
    </div>
    <!-- 報告書に書き足す欄（任意。保存しない。第6章 2.5・3.4。決め133） -->
    <ConfirmDialog
      open={askFields}
      title={t('g16.bundle_fields_title')}
      body={t('g16.bundle_fields_note')}
      actions={[{ value: 'export', label: t('g16.export_bundle'), kind: 'primary' }]}
      onchoose={doExportBundle}
    >
      <Field
        id="bf-name"
        autocomplete="name"
        label={t('core.case.report.field_name')}
        bind:value={fieldName}
      />
      <Field id="bf-ip" label={t('core.case.report.field_collector_ip')} bind:value={fieldIp} />
      <Field id="bf-note" label={t('core.case.report.field_note')} multiline bind:value={fieldNote} />
    </ConfirmDialog>
    <ConfirmDialog
      open={askWithdraw}
      title={t('dialog.withdraw.title')}
      body={t('dialog.withdraw.body')}
      actions={[
        { value: 'export', label: t('g16.export_bundle'), kind: 'secondary' },
        { value: 'withdraw', label: t('dialog.withdraw.withdraw'), kind: 'danger' },
      ]}
      onchoose={withdraw}
    >
      <!-- 損害賠償の請求の期間と書き出しの勧め（第1章 8.4。中心の取り下げの戻りと同じ鍵を、消す前に出す。決め128） -->
      <p class="warn" data-testid="g16-retention-jp-cn">{t('case.retention.jp_cn')}</p>
      <p class="warn">{t('case.retention.us')}</p>
      <p class="warn">{t('case.retention.export')}</p>
      <Choice
        kind="radio"
        name="wreason"
        legend={t('dialog.withdraw.reason')}
        options={[
          { value: 'mistaken', label: t('withdraw.mistaken') },
          { value: 'already_licensed', label: t('withdraw.already_licensed') },
          { value: 'other', label: t('withdraw.other') },
        ]}
        bind:value={withdrawReason}
      />
    </ConfirmDialog>
  {:else if failure}
    <ErrorView number={failure} />
  {:else}
    <p use:announce>{t('common.loading')}</p>
  {/if}
  <!-- 読み込みの状態に依らず最下部に常に示す（第10章 6.2。決め97） -->
  <p class="note disclaimer">{t('legal.disclaimer')}</p>
</section>

<style>
  .grid {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: var(--sp-4);
    margin-bottom: var(--sp-4);
  }
  .kind {
    font-weight: 700;
  }
  .badge {
    background: var(--c-warn);
    color: var(--c-on-warn);
    border-radius: 999px;
    padding: 0 var(--sp-2);
  }
  .warn {
    color: var(--c-warn);
  }
  .disclaimer {
    margin-top: var(--sp-6);
    border-top: 1px solid var(--c-border);
    padding-top: var(--sp-2);
  }
</style>
