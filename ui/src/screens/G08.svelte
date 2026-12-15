<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

<script lang="ts">
  // G-08 書き出し：写真と用途（第10章 3.5、第4章 12.1・14.1、第3章 7.1）。
  import { onMount } from 'svelte';
  import { commands } from '$lib/bindings';
  import { AppError } from '$lib/runtime';
  import { store } from '$lib/store.svelte';
  import { paren, sep, t, presetLabel } from '$lib/t.svelte';
  import { announce } from '$lib/announce.svelte';
  import { formatDate } from '$lib/format';
  import type { T } from '$lib/bindings';
  type CreateSessionInput = T.app_client.commands.exporting.CreateSessionInput;
  type GrantDocument = T.core_identity.grants.Document;
  type UsableGrant = T.app_client.commands.grants.UsableGrant;
  type Party = T.core_work.model.WorkParty;
  type PhotoProbe = T.app_client.commands.exporting.PhotoProbe;
  type PresetId = T.core_work.presets.PresetId;
  type OutputFormat = T.core_work.presets.OutputFormat;
  type Purpose = T.app_client.commands.exporting.Purpose;
  type Role = T.core_identity.validator.Role;
  type SessionView = T.app_client.commands.exporting.SessionView;
  type SnapshotRow = T.core_work.model.SnapshotRow;
  type Template = T.core_work.model.Template;
  import type { ScreenProps } from './index';
  import Button from '$components/Button.svelte';
  import Choice from '$components/Choice.svelte';
  import ErrorView from '$components/ErrorView.svelte';
  import Field from '$components/Field.svelte';
  let { router }: ScreenProps = $props();
  const fromTemplate = $derived((router.params.template as string | undefined) ?? null);
  /** 1枚の書き出し（G-25 の「この写真だけ書き出す」の `{session}`。ui の段1設計 決め62・63・72、段2設計 項14・25）：
   *  写真は作業の1枚で、写真の選びを出さない。選びは `configure_session` で作業に入れる。 */
  const sessionTarget = $derived((router.params.session as string | undefined) ?? null);
  const single = $derived(sessionTarget !== null);
  let singleView = $state<SessionView | null>(null);
  let singleRows = $state<SnapshotRow[]>([]);

  let photos = $state<string[]>([]);
  let probes = $state<PhotoProbe[]>([]);
  /** 読める写真の数（1枚の書き出しは作業の行から。UG12）。 */
  const readable = $derived(
    single
      ? singleRows.filter((r) => r.status !== 'unreadable').length
      : probes.filter((p) => p.ok && !p.blocked).length,
  );
  let purpose = $state<string>('sns');
  let presets = $state<string[]>([]);
  let presetList = $state<{ id: PresetId; label: string }[]>([]);
  let shoot = $state('');
  let idInFilename = $state<boolean>(store.setting<boolean>('export.id_in_filename') ?? true);
  let templates = $state<Template[]>([]);
  let templateId = $state('');
  // 書き出しに使える承認書と合う枚数（第2章 5.4。app-client の段1設計 決め49。ui の段1設計 決め31）
  let grants = $state<UsableGrant[]>([]);
  let grantId = $state('');
  let exts = $state<string[]>([]);
  const selectedGrant = $derived(grants.find((g) => g.doc.id === grantId));
  const grantMismatch = $derived(selectedGrant ? Math.max(0, readable - selectedGrant.fits) : 0);
  /** 自分で決める型（第4章 14.1。ui の段1設計 決め64、段2設計 項14）。長辺が空なら原寸。 */
  let customOpen = $state(false);
  let customName = $state('');
  let customSize = $state<string>('original');
  let customEdge = $state('');
  let customFormat = $state<string>('jpeg');
  let coholders = $state<Party[]>([]);
  let coholder = $state('');
  let dest = $state('');
  /** 書き出し先：選んだ物 → 設定の既定の出力フォルダー → 写真のフォルダーの隣（第10章 10 の表の既定。親のフォルダー）。 */
  const effectiveDest = $derived.by(() => {
    if (dest) return dest;
    const configured = store.setting<string>('device.export.output_dir');
    if (configured) return configured;
    // 1枚の書き出しは作業に記録した書き出し先（作った時の写真の既定。決め71）
    if (singleView?.dest) return singleView.dest;
    const first = photos[0];
    if (!first) return '';
    const folder = first.replace(/[\\/][^\\/]*$/, '');
    const parent = folder.replace(/[\\/][^\\/]*$/, '');
    return parent && parent !== folder ? parent : '';
  });
  let error = $state<string | null>(null);
  let failure = $state<string | null>(null);
  let busy = $state(false);

  const unreadable = $derived(probes.filter((p) => !p.ok).length);
  // 原本の指紋だけの写真の案内（第3章 2、第10章 G-08 の R-3-1-1。ui の段1設計 決め111）
  const formatOnly = $derived(probes.some((p) => p.unusable === 'format'));
  const cmykOnly = $derived(probes.some((p) => p.unusable === 'cmyk'));
  const blocked = $derived(probes.filter((p) => p.blocked).length);
  const needsGrant = $derived(
    store.startup?.has_identity && grants.length > 0 && grantId === '' && roleAuthorized(),
  );

  /** この作業の役割（第2章 2.3。既定は署名の情報の役割。マニフェストの CAWG の役割になる。決め88）。 */
  const ROLES: Role[] = ['cosplayer', 'photographer', 'authorized'];
  let role = $state<Role | ''>('');
  function roleAuthorized(): boolean {
    return role === 'authorized';
  }

  function setPresetList(list: { id: PresetId }[]) {
    presetList = list.filter((p) => p.id !== 'delivery').map((p) => ({ id: p.id, label: presetLabel(p.id) }));
  }
  onMount(async () => {
    const dropped = (router.params.paths as string[] | undefined) ?? [];
    if (sessionTarget) {
      singleView = await commands.open_session(sessionTarget);
      singleRows = (await commands.session_grid(sessionTarget)).photos;
    } else if (dropped.length) await setPhotos(dropped);
    templates = await commands.templates_list();
    // 既定のテンプレートは中心が決める（設定 → 最後に使った物 → 一覧の先頭。決め64）
    templateId =
      fromTemplate ?? (await commands.default_template_id().catch(() => null)) ?? templates[0]?.id ?? '';
    setPresetList((await commands.list_presets()) as { id: PresetId }[]);
    const def = store.setting<string>('export.default_preset');
    presets = def ? [def] : ['x'];
    exts = await commands.photo_extensions().catch(() => []);
    const docs: GrantDocument[] = await commands.list_grants().catch(() => []);
    coholders = docs
      .filter((d) => d.kind === 'co_rights' && d.co_party)
      .map((d) => ({ handle: d.co_party!.handle, notice_code: d.co_party!.notice_code }));
    const st = await commands.identity_status().catch(() => null);
    if (st && ROLES.includes(st.role as Role)) role = st.role as Role;
    if (sessionTarget) await refreshGrants();
  });

  $effect(() => {
    const d = store.dropped;
    if (d && (d.screen === null || d.screen === 'G08') && d.paths.length) {
      store.dropped = null;
      setPhotos([...photos, ...d.paths]);
    }
  });

  async function setPhotos(paths: string[]) {
    photos = Array.from(new Set(paths));
    probes = await commands.probe_photos(photos);
    await refreshGrants();
  }
  /** 撮影の名前と写真の撮影日で引き直す（写真が0枚の間は引かない。選んでいた物が無くなれば選びを空にする。UB1〜UB3）。 */
  async function refreshGrants() {
    // 1枚の書き出しは作業の写真の記録の撮影日（格子の行。決め72、項25）
    const dates = single
      ? singleRows.filter((r) => r.status !== 'unreadable').map((r) => r.taken_at ?? null)
      : probes.filter((p) => p.ok && !p.blocked).map((p) => p.taken_at ?? null);
    if (!dates.length) return;
    grants = await commands.usable_grants(shoot || null, dates).catch(() => []);
    if (grantId && !grants.some((g) => g.doc.id === grantId)) grantId = '';
  }
  async function pickPhotos() {
    // 選べる種類は中心の `photo_extensions`（フォルダーを広げる時と同じ並び。app-client の段1設計 決め52）
    const f = await commands.pick_files(exts);
    if (f.length) await setPhotos([...photos, ...f]);
  }
  async function pickFolder() {
    const d = await commands.pick_folder();
    if (d) await setPhotos([...photos, d]);
  }
  async function pickDest() {
    const d = await commands.pick_folder();
    if (!d) return;
    const dirs = new Set(photos.map((p) => p.replace(/[\\/][^\\/]*$/, '')));
    if (dirs.has(d)) {
      error = t('g08.same_folder');
      return;
    }
    error = null;
    dest = d;
  }
  function presetIds(): PresetId[] {
    return presets.map(
      (p) => presetList.find((x) => (typeof x.id === 'string' ? x.id : x.id.custom) === p)?.id ?? 'x',
    );
  }
  /** 自分で決める型を足して一覧を引き直し、それを選ぶ（中心が名・長辺・形式を確かめる。app-client の段2設計 項12）。 */
  async function saveCustom() {
    failure = null;
    const name = customName.trim();
    const edge = customSize === 'edge' ? Number.parseInt(customEdge, 10) : null;
    if (edge !== null && !Number.isInteger(edge)) {
      failure = 'INP-024';
      return;
    }
    try {
      const list = await commands.save_custom_preset({
        id: { custom: name },
        long_edge: edge,
        format: customFormat as OutputFormat,
      });
      setPresetList(list as { id: PresetId }[]);
      if (!presets.includes(name)) presets = [...presets, name];
      customOpen = false;
      customName = '';
      customEdge = '';
    } catch (e) {
      failure = e instanceof AppError ? e.number : 'INP-024';
    }
  }
  async function next() {
    failure = null;
    const dest = effectiveDest;
    if (!readable || !dest || (!single && !templateId)) return;
    busy = true;
    try {
      const input: CreateSessionInput = {
        name: single ? (singleView?.name ?? '') : shoot || new Date().toISOString().slice(0, 10),
        photos: single ? [] : probes.filter((p) => p.ok && !p.blocked).map((p) => p.path),
        template_id: single ? (singleView?.template_id ?? templateId) : templateId,
        purpose: purpose as Purpose,
        shoot: shoot || null,
        id_in_filename: idInFilename,
        presets: purpose === 'delivery' ? [] : presetIds(),
        coholder: coholders.find((c) => c.notice_code === coholder) ?? null,
        // 承認書は承認を受けた者の作業だけ（役割を戻した時に選んだ承認書を残さない。決め88）
        grant_id: roleAuthorized() ? grantId || null : null,
        dest,
        editing: false,
        role: role || null,
      };
      // 1枚の書き出しは選びを作業に入れる（写真とテンプレートは替えない。段は一括適用へ。項14、決め71）
      const s = sessionTarget
        ? await commands.configure_session(sessionTarget, input)
        : await commands.create_session(input);
      await commands.set_setting('export.id_in_filename', idInFilename);
      const delivery = purpose !== 'sns';
      if (single) router.replace(delivery ? 'G10' : 'G11', { session: s.id, dest, single: true });
      else router.replace('G09', { session: s.id, dest, delivery });
    } catch (e) {
      failure = e instanceof AppError ? e.number : 'SIG-000';
    } finally {
      busy = false;
    }
  }
</script>

<section aria-labelledby="g08-title">
  <h1 id="g08-title">{t('g08.title')}</h1>
  {#if single}
    <!-- 1枚の書き出し：写真は作業の1枚（写真を選ぶ部品は出さない。UG13） -->
    <div class="card" data-testid="g08-single">
      <p>{t('g08.single_photo', { name: singleRows[0]?.name ?? '' })}</p>
      {#if singleRows.length && !readable}<p class="note">{t('g08.unreadable_note')}</p>{/if}
      <p class="note">{t('g08.originals_untouched')} {t('g08.exif_removed')}</p>
    </div>
  {:else}
    <div class="drop card">
      <p>{t('g08.drop_hint')}</p>
      <div class="row">
        <Button testid="g08-choose-folder" onclick={pickFolder}>{t('g08.choose_folder')}</Button>
        <Button onclick={pickPhotos}>{t('g08.choose_photos')}</Button>
      </div>
      {#if photos.length}
        <p use:announce>{t('g08.counts', { ok: readable, unreadable, blocked })}</p>
        {#if blocked}<p class="note">{t('g08.blocked_note')}</p>{/if}
        {#if formatOnly}<p class="note">{t('g08.unreadable_note')}</p>{/if}
        {#if cmykOnly}<p class="note">{t('g08.cmyk_note')}</p>{/if}
      {/if}
      <p class="note">{t('g08.originals_untouched')} {t('g08.exif_removed')}</p>
    </div>
  {/if}
  <Choice
    kind="radio"
    name="purpose"
    testid="g08-purpose"
    legend={t('g08.purpose')}
    options={[
      { value: 'sns', label: t('g08.purpose_sns') },
      { value: 'delivery', label: t('g08.purpose_delivery') },
      { value: 'both', label: t('g08.purpose_both') },
    ]}
    bind:value={purpose}
  />
  {#if purpose !== 'delivery'}
    <Choice
      kind="checkbox"
      name="presets"
      legend={t('g08.presets')}
      options={presetList.map((p) => ({
        value: typeof p.id === 'string' ? p.id : p.id.custom,
        label: p.label,
      }))}
      bind:value={presets}
    />
    {#if !customOpen}<Button testid="g08-custom-open" onclick={() => (customOpen = true)}
        >{t('g08.custom_preset')}</Button
      >
    {:else}
      <fieldset class="custom card" data-testid="g08-custom">
        <legend>{t('g08.custom_preset')}</legend>
        <Field id="custom-name" label={t('g08.custom_name')} bind:value={customName} />
        <Choice
          kind="radio"
          name="custom-size"
          legend={t('g08.custom_size')}
          options={[
            { value: 'original', label: t('g08.custom_original') },
            { value: 'edge', label: t('g08.custom_edge') },
          ]}
          bind:value={customSize}
        />
        {#if customSize === 'edge'}<Field
            id="custom-edge"
            type="number"
            label={t('g08.custom_edge_px')}
            bind:value={customEdge}
          />{/if}
        <Choice
          kind="radio"
          name="custom-format"
          legend={t('g08.custom_format')}
          options={[
            { value: 'jpeg', label: 'JPEG' },
            { value: 'png', label: 'PNG' },
          ]}
          bind:value={customFormat}
        />
        <div class="row">
          <!-- 区画の中の保存は従のボタン（主は「次へ」の1つ。第10章 2.6。ui の決め93） -->
          <Button testid="g08-custom-save" disabled={!customName.trim()} onclick={saveCustom}
            >{t('common.save')}</Button
          >
          <Button variant="link" onclick={() => (customOpen = false)}>{t('common.cancel')}</Button>
        </div>
      </fieldset>
    {/if}
  {/if}
  <Field
    id="shoot"
    label={t('g08.shoot')}
    help={t('g08.shoot_help')}
    bind:value={shoot}
    onblur={refreshGrants}
  />
  <Choice kind="switch" name="idfn" legend={t('g08.id_in_filename')} bind:value={idInFilename} />
  {#if !single}
    <label class="sel"
      >{t('g08.template')}
      <select bind:value={templateId} data-testid="g08-template">
        {#each templates as tp (tp.id)}<option value={tp.id}>{tp.name}</option>{/each}
      </select>
    </label>
  {/if}
  <Choice
    kind="radio"
    name="role"
    legend={t('g08.role')}
    options={ROLES.map((r) => ({ value: r, label: t(`role.${r}`) }))}
    bind:value={role}
  />
  <p class="note">{t('g08.role_help')}</p>
  {#if roleAuthorized()}
    <label class="sel"
      >{t('g08.grant')}{paren(t('common.required'))}
      <select bind:value={grantId}>
        <option value="">—</option>
        {#each grants as g (g.doc.id)}<option value={g.doc.id}
            >{g.doc.issuer.handle}{g.doc.term?.end
              ? ` ${sep()} ${formatDate(store.lang, g.doc.term.end, { dateOnly: true })}`
              : ''}</option
          >{/each}
      </select>
    </label>
    {#if grantMismatch > 0}<p class="note" use:announce>
        {t('g08.grant_mismatch', { n: grantMismatch })}
      </p>{/if}
    {#if grants.length === 0}<p class="note">
        {t('g08.no_grant')}
        <Button variant="link" onclick={() => router.go('G18')}>{t('nav.grants')}</Button>
      </p>{/if}
  {/if}
  <label class="sel"
    >{t('g08.coholder')}
    <select bind:value={coholder}>
      <option value="">{t('g08.coholder_none')}</option>
      {#each coholders as c (c.notice_code)}<option value={c.notice_code}>{c.handle}</option>{/each}
    </select>
  </label>
  <div class="row">
    <Button onclick={pickDest}>{t('g08.dest')}</Button>
    <span class="note" data-testid="g08-dest"
      >{dest ||
        (effectiveDest ? `${t('g08.dest_default')}${paren(effectiveDest)}` : t('g08.dest_default'))}</span
    >
  </div>
  {#if error}<p class="error" use:announce={'alert'}>{error}</p>{/if}
  {#if failure}<ErrorView number={failure} />{/if}
  <div class="row">
    <Button
      variant="primary"
      testid="g08-next"
      {busy}
      disabled={!readable ||
        !effectiveDest ||
        (roleAuthorized() && !grantId) ||
        (needsGrant === true && false)}
      onclick={next}>{t('common.next')}</Button
    >
    <Button variant="link" onclick={() => router.back()}>{t('common.back')}</Button>
  </div>
</section>

<style>
  .drop {
    border: 2px dashed var(--c-border);
    margin-bottom: var(--sp-4);
  }
  .sel {
    display: flex;
    flex-direction: column;
    gap: var(--sp-1);
    margin-bottom: var(--sp-3);
    font-weight: 700;
  }
  select {
    font: inherit;
    min-height: var(--target);
    border: 2px solid var(--c-border);
    border-radius: var(--radius-sm);
    background: var(--c-surface);
    color: var(--c-text);
  }
  .error {
    color: var(--c-danger);
  }
</style>
