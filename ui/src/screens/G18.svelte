<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

<script lang="ts">
  // G-18 承認と共同の権利（第10章 3.5、第2章 5・5.5）。作る・取り込む・取り消し、相手の追加（QR・合い言葉・安全番号）。
  import { onMount } from 'svelte';
  import { commands } from '$lib/bindings';
  import { AppError, eventNumber } from '$lib/runtime';
  import { store } from '$lib/store.svelte';
  import { err, sep, t } from '$lib/t.svelte';
  import { announce } from '$lib/announce.svelte';
  import { formatDate, formatDateRange } from '$lib/format';
  import type { T } from '$lib/bindings';
  type ContactQr = T.app_client.commands.grants.ContactQr;
  type GrantDocument = T.core_identity.grants.Document;
  type GrantParty = T.core_identity.grants.GrantParty;
  type Peer = T.core_sync.peers.Peer;
  import type { ScreenProps } from './index';
  import Button from '$components/Button.svelte';
  import Choice from '$components/Choice.svelte';
  import ConfirmDialog from '$components/ConfirmDialog.svelte';
  import ErrorView from '$components/ErrorView.svelte';
  import Field from '$components/Field.svelte';
  let { router }: ScreenProps = $props();
  let docs = $state<GrantDocument[]>([]);
  let peers = $state<Peer[]>([]);
  let renewals = $state<GrantDocument[]>([]);
  let tab = $state<string>('grants');
  let gHandle = $state('');
  let gCode = $state('');
  /** 確認済みの相手の選び（未選択から始める。欄を打つと未選択に戻す。ui の段1設計 決め105 の UD4）。 */
  let pick = $state('');
  /** 相手の告知コードの欄の下の理由（台帳 INP-003・005「欄の下に理由を示す」）。 */
  let codeError = $state<string | null>(null);
  let gAll = $state(true);
  let gShoots = $state('');
  /** 範囲の撮影日の期間（任意。撮影の名前に重ねて狭める。第2章 5.3。決め132）。 */
  let gPStart = $state('');
  let gPEnd = $state('');
  let gStart = $state('');
  let gEnd = $state('');
  let gText = $state('');
  let coPeer = $state('');
  let coText = $state('');
  let coAll = $state(true);
  let coShoots = $state('');
  let coPStart = $state('');
  let coPEnd = $state('');
  let coStart = $state('');
  let coEnd = $state('');
  /** 書類の範囲（全作品、または撮影の名前と任意の撮影日の期間。第2章 5.3。決め132）。 */
  function scopeOf(all: boolean, shoots: string, start: string, end: string) {
    return {
      all,
      shoots: all
        ? []
        : shoots
            .split(',')
            .map((s) => s.trim())
            .filter(Boolean),
      period: !all && start && end ? { start, end } : null,
    };
  }
  /** 全作品でなく撮影の名前が空の書類は、どの写真にも当たらないので作れない。 */
  const noShoots = (all: boolean, shoots: string) => !all && shoots.split(',').every((s) => !s.trim());
  let qr = $state<ContactQr | null>(null);
  let phrase = $state('');
  let source = $state('');
  let pendingSafety = $state<{ peer: Peer; number: string } | null>(null);
  let revokeTarget = $state<GrantDocument | null>(null);
  let revokeReason = $state('');
  let removePeer = $state<Peer | null>(null);
  let failure = $state<string | null>(null);
  let done = $state('');
  /** 漏れの疑いのある古いコード宛ての書類を取り込んだ時の注意（利用者が確かめる。第2章 5.4。決め161） */
  let leak = $state('');

  async function load() {
    docs = await commands.list_grants();
    peers = await commands.peers().catch(() => []);
    renewals = await commands.renewals_due().catch(() => []);
  }
  onMount(load);
  $effect(() => {
    if (store.peerEvents.length) {
      store.peerEvents = [];
      load();
    }
  });
  function docState(d: GrantDocument): string {
    const now = new Date().toISOString().slice(0, 10);
    if (docs.some((r) => r.kind === 'revoke' && r.target_id === d.id)) return 'revoked';
    if (d.term && (d.term.end < now || d.term.start > now)) return 'out_of_term';
    return 'valid';
  }
  const confirmed = $derived(peers.filter((p) => p.state === 'confirmed'));
  function choosePartner(id: string) {
    pick = id;
    codeError = null;
    const p = confirmed.find((x) => x.id === id);
    if (p) {
      gHandle = p.name;
      gCode = p.notice_code;
    }
  }
  async function createGrant() {
    failure = null;
    codeError = null;
    try {
      const out = await commands.pick_folder();
      await commands.create_grant(
        {
          to: { handle: gHandle, notice_code: gCode },
          scope: scopeOf(gAll, gShoots, gPStart, gPEnd),
          term: gStart && gEnd ? { start: gStart, end: gEnd } : null,
          text: gText,
          renews: null,
        },
        out,
      );
      done = t('g18.created');
      await load();
    } catch (e) {
      // 告知コードの形の誤りは欄の下に（台帳 INP-003・005）
      if (e instanceof AppError && (e.number === 'INP-003' || e.number === 'INP-005')) {
        const x = err(e.number);
        codeError = `${x.what} ${x.next}`;
      } else failure = e instanceof AppError ? e.number : 'AUT-000';
    }
  }
  /** 署名を加える共同の権利の書面（相手が作った下書き。第2章 5.2。決め130）。 */
  let countersigning = $state<GrantDocument | null>(null);
  async function countersign(v: string | null) {
    const d = countersigning;
    countersigning = null;
    if (v !== 'sign' || !d) return;
    failure = null;
    try {
      const signed = await commands.co_rights_countersign(d as never, null);
      const peer = confirmed.find((p) => p.notice_code === d.issuer.notice_code);
      if (peer) await commands.send_document(peer.id, signed as never);
      done = t('g18.co_countersigned');
      await load();
    } catch (e) {
      failure = e instanceof AppError ? e.number : 'AUT-000';
    }
  }
  async function revoke(v: string | null) {
    if (v === 'revoke' && revokeTarget) {
      const out = await commands.pick_folder();
      await commands.create_revoke(revokeTarget.id, revokeReason, out);
      await load();
    }
    revokeTarget = null;
  }
  async function importDoc() {
    // 書類は `.nrsdgrant`（第2章 5.3。ui の段1設計 決め32）
    const f = await commands.pick_files(['nrsdgrant']);
    if (!f[0]) return;
    failure = null;
    leak = '';
    done = '';
    try {
      const r = await commands.import_grant(f[0]);
      // 答えの種類ごとに示す（第2章 5.4。取り込まなかった書類を「取り込みました」と言わない。ui の段1設計 決め161）
      if (typeof r === 'string') done = t(`g18.import_${r.toLowerCase()}`);
      else if ('Invalid' in r && r.Invalid) failure = eventNumber(r.Invalid);
      else if ('SuspectedLeakCode' in r && r.SuspectedLeakCode) leak = t('g18.import_suspectedleakcode');
      else if ('OutOfTerm' in r && r.OutOfTerm) done = t('g18.import_outofterm');
      else done = t('g18.imported');
      await load();
    } catch (e) {
      failure = e instanceof AppError ? e.number : 'AUT-000';
    }
  }
  async function coRights() {
    const p = peers.find((x) => x.id === coPeer);
    if (!p) return;
    const other: GrantParty = {
      handle: p.name,
      signing_cert: '',
      root_cert: p.root_cert,
      notice_code: p.notice_code,
      role: null,
    };
    try {
      const d = await commands.co_rights_draft(
        other,
        scopeOf(coAll, coShoots, coPStart, coPEnd),
        coStart && coEnd ? { start: coStart, end: coEnd } : null,
        coText,
        null,
      );
      await commands.send_document(p.id, d);
      done = t('g18.co_sent');
      await load();
    } catch (e) {
      failure = e instanceof AppError ? e.number : 'AUT-000';
    }
  }
  async function showQr() {
    qr = await commands.contact_qr();
    phrase = await commands.contact_passphrase();
  }
  /** 相手の QR の画像を読んで欄に入れる（中身の確かめは追加の命令。ui の段1設計 決め67、段2設計 項19）。 */
  async function readQr() {
    failure = null;
    const f = await commands.pick_files(['png', 'jpg', 'jpeg']);
    if (!f[0]) return;
    try {
      source = await commands.decode_qr_image(f[0]);
    } catch (e) {
      failure = e instanceof AppError ? e.number : 'INP-000';
    }
  }
  async function add() {
    failure = null;
    try {
      const [peer, number] = await commands.add_contact(source);
      pendingSafety = { peer, number };
      source = '';
      await load();
    } catch (e) {
      failure = e instanceof AppError ? e.number : 'SYN-000';
    }
  }
  async function confirm(p: Peer) {
    await commands.confirm_contact(p.id);
    pendingSafety = null;
    await load();
  }
  async function safety(p: Peer) {
    pendingSafety = { peer: p, number: await commands.safety_number(p.id) };
  }
  async function doRemove(v: string | null) {
    if (v === 'remove' && removePeer) {
      await commands.remove_contact(removePeer.id);
      await load();
    }
    removePeer = null;
  }
  async function send(d: GrantDocument, peerId: string) {
    await commands.send_document(peerId, d);
    done = t('g18.sent');
  }
  /** 承認書の更新（第2章 5.1）：相手が確認済みなら作って送り、そうでなければ先に場所を選んで作る（UC1・UF1）。 */
  async function renew(d: GrantDocument) {
    failure = null;
    try {
      const peer = peers.find(
        (p) => p.state === 'confirmed' && p.notice_code === d.counterparty?.notice_code,
      );
      if (peer) {
        const doc = await commands.renew_grant(d.id, null);
        await commands.send_document(peer.id, doc);
        done = t('g18.sent');
      } else {
        const dir = await commands.pick_folder();
        if (!dir) return;
        await commands.renew_grant(d.id, dir);
        done = t('g18.created');
      }
      await load();
    } catch (e) {
      failure = e instanceof AppError ? e.number : 'AUT-000';
    }
  }
</script>

<section aria-labelledby="g18-title">
  <h1 id="g18-title">{t('g18.title')}</h1>
  <Choice
    kind="radio"
    name="tab"
    legend={t('g18.section')}
    options={[
      { value: 'grants', label: t('g18.tab_grants') },
      { value: 'co', label: t('g18.tab_co') },
      { value: 'peers', label: t('g18.tab_peers') },
    ]}
    bind:value={tab}
  />
  {#if failure}<ErrorView number={failure} />{/if}
  {#if done}<p use:announce>{done}</p>{/if}
  {#if leak}<p class="warn" use:announce={'alert'}>{leak}</p>{/if}
  {#if renewals.length}
    <div class="card">
      <span use:announce>{t('g18.renewals', { n: renewals.length })}</span>
      <ul>
        {#each renewals as r (r.id)}<li class="row">
            <span class="grow"
              >{r.counterparty?.handle ?? ''}{r.term?.end
                ? ` ${sep()} ${formatDate(store.lang, r.term.end, { dateOnly: true })}`
                : ''}</span
            >
            <Button testid="g18-renew" onclick={() => renew(r)}>{t('g18.renew')}</Button>
          </li>{/each}
      </ul>
    </div>
  {/if}
  {#if tab === 'grants'}
    <div class="card">
      <h2>{t('g18.list')}</h2>
      <ul>
        {#each docs.filter((d) => d.kind !== 'co_rights') as d (d.id)}
          <li class="row">
            <span class="grow"
              >{t(`doc_kind.${d.kind}`)}
              {sep()}
              {d.counterparty?.handle ?? d.issuer.handle}
              {sep()}
              {t(`doc_state.${docState(d)}`)}
              <span class="note"
                >{d.term
                  ? `${formatDateRange(store.lang, d.term.start, d.term.end)} ${sep()} `
                  : ''}{formatDate(store.lang, d.created_at, { dateOnly: true })}</span
              ></span
            >
            {#if d.kind === 'grant' && docState(d) === 'valid'}<Button
                variant="danger"
                onclick={() => (revokeTarget = d)}>{t('g18.revoke')}</Button
              >{/if}
            {#each peers.filter((p) => p.state === 'confirmed') as p (p.id)}<Button
                onclick={() => send(d, p.id)}>{t('g18.send_to', { name: p.name })}</Button
              >{/each}
          </li>
        {/each}
      </ul>
      <Button onclick={importDoc}>{t('g18.import')}</Button>
    </div>
    <div class="card">
      <h2>{t('g18.create')}</h2>
      <!-- 相手は確認済みの相手から選ぶのが既定の道（第2章 5.5「告知コードの手入力は残すが、既定は QR か合い言葉」）。
           選ぶと欄に入り、欄は打っても直してもよい（ui の決め105 (a)） -->
      {#if confirmed.length}
        <label class="sel"
          >{t('g18.pick_partner')}
          <select
            data-testid="g18-pick-partner"
            value={pick}
            onchange={(e) => choosePartner((e.currentTarget as HTMLSelectElement).value)}
          >
            <option value="">{t('g18.pick_none')}</option>
            {#each confirmed as p (p.id)}<option value={p.id}>{p.name} {sep()} {p.notice_code}</option>{/each}
          </select></label
        >
      {/if}
      <Field
        id="g-handle"
        label={t('g18.to_handle')}
        required
        bind:value={gHandle}
        oninput={() => (pick = '')}
      />
      <Field
        id="g-code"
        label={t('g18.to_code')}
        required
        bind:value={gCode}
        lang="en"
        error={codeError}
        oninput={() => {
          pick = '';
          codeError = null;
        }}
      />
      <Choice kind="switch" name="g-all" legend={t('g18.scope_all')} bind:value={gAll} />
      {#if !gAll}<Field
          id="g-shoots"
          label={t('g18.scope_shoots')}
          help={t('g18.scope_shoots_help')}
          bind:value={gShoots}
        />
        <div class="row">
          <Field id="g-pstart" type="date" label={t('g18.scope_period_start')} bind:value={gPStart} /><Field
            id="g-pend"
            type="date"
            label={t('g18.scope_period_end')}
            bind:value={gPEnd}
          />
        </div>{/if}
      <div class="row">
        <Field id="g-start" type="date" label={t('g18.term_start')} bind:value={gStart} /><Field
          id="g-end"
          type="date"
          label={t('g18.term_end')}
          bind:value={gEnd}
        />
      </div>
      <Field id="g-text" label={t('g18.conditions')} multiline bind:value={gText} />
      <Button variant="primary" disabled={!gHandle || !gCode || noShoots(gAll, gShoots)} onclick={createGrant}
        >{t('g18.create')}</Button
      >
    </div>
  {:else if tab === 'co'}
    <div class="card">
      <h2>{t('g18.co_list')}</h2>
      <ul>
        {#each docs.filter((d) => d.kind === 'co_rights') as d (d.id)}
          {@const fromPeer = confirmed.find((p) => p.notice_code === d.issuer.notice_code)}
          <li>
            {d.issuer.handle}
            {sep()}
            {d.co_party?.handle ?? ''}
            {sep()}
            {#if (d.signatures?.length ?? 0) === 2}{t('g18.co_signed')}
            {:else if fromPeer}
              <!-- 相手が作った下書きに署名を加えて戻す（第2章 5.2。決め130） -->
              {t('g18.co_mine')}
              <Button testid="g18-co-countersign" onclick={() => (countersigning = d)}
                >{t('g18.co_countersign')}</Button
              >
            {:else}{t('g18.co_pending')}{/if}
          </li>{/each}
      </ul>
      <Button onclick={importDoc}>{t('g18.import')}</Button>
      <h2>{t('g18.co_create')}</h2>
      <p class="note">{t('g18.co_help')}</p>
      <!-- 相手が本システムを使わない場合は書面を作れない（第2章 5。決め99 (b)） -->
      <p class="note">{t('g18.co_needs_app')}</p>
      <label class="sel"
        >{t('g18.co_partner')}
        <select bind:value={coPeer}
          ><option value="">—</option>{#each peers.filter((p) => p.state === 'confirmed') as p (p.id)}<option
              value={p.id}>{p.name}</option
            >{/each}</select
        >
      </label>
      <!-- 範囲と期限（第2章 5.3 の表の共同の権利の書面。期限は無しも選べる。決め132） -->
      <Choice
        kind="switch"
        name="co-all"
        testid="g18-co-all"
        legend={t('g18.scope_all')}
        bind:value={coAll}
      />
      {#if !coAll}<Field
          id="co-shoots"
          label={t('g18.scope_shoots')}
          help={t('g18.scope_shoots_help')}
          bind:value={coShoots}
        />
        <div class="row">
          <Field id="co-pstart" type="date" label={t('g18.scope_period_start')} bind:value={coPStart} /><Field
            id="co-pend"
            type="date"
            label={t('g18.scope_period_end')}
            bind:value={coPEnd}
          />
        </div>{/if}
      <div class="row">
        <Field id="co-start" type="date" label={t('g18.term_start')} bind:value={coStart} /><Field
          id="co-end"
          type="date"
          label={t('g18.term_end')}
          bind:value={coEnd}
        />
      </div>
      <Field id="co-text" label={t('g18.conditions')} multiline bind:value={coText} />
      <Button variant="primary" disabled={!coPeer || noShoots(coAll, coShoots)} onclick={coRights}
        >{t('g18.co_send')}</Button
      >
    </div>
  {:else}
    <div class="card">
      <h2>{t('g18.peers')}</h2>
      <p class="note">{t('g18.peers_help')}</p>
      <ul>
        {#each peers as p (p.id)}
          <li class="row">
            <span class="grow"
              >{p.name} <span lang="en" class="note">{p.notice_code}</span>
              {sep()}
              {t(`peer_state.${p.state}`)}</span
            >
            {#if p.state === 'pending'}<Button onclick={() => safety(p)}>{t('g18.show_safety')}</Button>{/if}
            <Button variant="danger" onclick={() => (removePeer = p)}>{t('g18.remove_peer')}</Button>
          </li>
        {/each}
      </ul>
      <h3>{t('g18.add_peer')}</h3>
      <div class="row">
        <Button onclick={showQr}>{t('g18.show_my_qr')}</Button>
        {#if qr}<img
            class="qr"
            alt={t('g18.my_qr')}
            src={`data:image/svg+xml;utf8,${encodeURIComponent(qr.svg)}`}
          />
          <p lang="en">{phrase}</p>{/if}
      </div>
      <Field id="src" label={t('g18.source')} help={t('g18.source_help')} bind:value={source} />
      <div class="row">
        <Button testid="g18-read-qr" onclick={readQr}>{t('g06.read_qr')}</Button>
        <!-- 安全番号の確かめ待ちの間は「確かめた」が主（第10章 2.6。ui の決め93） -->
        <Button variant={pendingSafety ? 'secondary' : 'primary'} disabled={!source} onclick={add}
          >{t('common.add')}</Button
        >
      </div>
      {#if pendingSafety}
        <div class="card">
          <!-- 照合の番号の知らせ（見出し・案内・番号）だけを告げ、ボタンは読ませない（決め199 の LR2） -->
          <div use:announce>
            <h3>{t('g18.safety_number')}</h3>
            <p class="note">{t('g18.safety_help')}</p>
            <p class="safety" lang="en">{pendingSafety.number}</p>
          </div>
          <Button variant="primary" onclick={() => confirm(pendingSafety!.peer)}
            >{t('g18.mark_confirmed')}</Button
          >
        </div>
      {/if}
    </div>
  {/if}
  <Button variant="link" onclick={() => router.back()}>{t('common.back')}</Button>
  <ConfirmDialog
    open={revokeTarget !== null}
    title={t('dialog.revoke.title')}
    body={t('dialog.revoke.body')}
    actions={[{ value: 'revoke', label: t('dialog.revoke.revoke'), kind: 'danger' }]}
    onchoose={revoke}
  >
    <Field id="rv-reason" label={t('g18.revoke_reason')} bind:value={revokeReason} />
  </ConfirmDialog>
  <ConfirmDialog
    open={countersigning !== null}
    title={t('g18.co_countersign_title')}
    body={t('g18.co_countersign_body', { issuer: countersigning?.issuer.handle ?? '' })}
    actions={[{ value: 'sign', label: t('g18.co_countersign_send'), kind: 'primary' }]}
    onchoose={countersign}
  >
    {#if countersigning}<p class="note" data-testid="g18-co-text">{countersigning.text}</p>{/if}
  </ConfirmDialog>
  <ConfirmDialog
    open={removePeer !== null}
    title={t('dialog.remove_peer.title')}
    body={t('dialog.remove_peer.body')}
    actions={[{ value: 'remove', label: t('dialog.remove_peer.remove'), kind: 'danger' }]}
    onchoose={doRemove}
  />
</section>

<style>
  ul {
    list-style: none;
    padding: 0;
  }
  li {
    min-height: var(--target);
  }
  .qr {
    width: 200px;
    height: 200px;
  }
  .safety {
    font-family: ui-monospace, monospace;
    font-size: var(--fs-h2);
    letter-spacing: 0.1em;
  }
  .sel {
    display: flex;
    flex-direction: column;
  }
  select {
    font: inherit;
    min-height: var(--target);
  }
</style>
