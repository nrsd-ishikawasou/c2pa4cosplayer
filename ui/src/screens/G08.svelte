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
  import { t } from '$lib/t.svelte';
  import type { T } from '$lib/bindings';
  type CreateSessionInput = T.app_client.commands.exporting.CreateSessionInput;
  type GrantDocument = T.core_identity.grants.Document;
  type UsableGrant = T.app_client.commands.grants.UsableGrant;
  type Party = T.core_work.model.WorkParty;
  type PhotoProbe = T.app_client.commands.exporting.PhotoProbe;
  type PresetId = T.core_work.presets.PresetId;
  type Purpose = T.app_client.commands.exporting.Purpose;
  type Template = T.core_work.model.Template;
  import type { ScreenProps } from './index';
  import Button from '$components/Button.svelte';
  import Choice from '$components/Choice.svelte';
  import ErrorView from '$components/ErrorView.svelte';
  import Field from '$components/Field.svelte';
  let { router }: ScreenProps = $props();
  const single = $derived((router.params.photo as string | undefined) ?? null);
  const fromTemplate = $derived((router.params.template as string | undefined) ?? null);
  const sessionTarget = $derived((router.params.session as string | undefined) ?? null);

  let photos = $state<string[]>([]);
  let probes = $state<PhotoProbe[]>([]);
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
  const grantMismatch = $derived(
    selectedGrant ? Math.max(0, probes.filter((p) => p.ok && !p.blocked).length - selectedGrant.fits) : 0,
  );
  let coholders = $state<Party[]>([]);
  let coholder = $state('');
  let dest = $state('');
  /** 書き出し先：選んだ物 → 設定の既定の出力フォルダー → 写真のフォルダーの隣（第10章 10 の表の既定。親のフォルダー）。 */
  const effectiveDest = $derived.by(() => {
    if (dest) return dest;
    const configured = store.setting<string>('device.export.output_dir');
    if (configured) return configured;
    const first = photos[0];
    if (!first) return '';
    const folder = first.replace(/[\\/][^\\/]*$/, '');
    const parent = folder.replace(/[\\/][^\\/]*$/, '');
    return parent && parent !== folder ? parent : '';
  });
  let error = $state<string | null>(null);
  let failure = $state<string | null>(null);
  let busy = $state(false);

  const readable = $derived(probes.filter((p) => p.ok && !p.blocked).length);
  const unreadable = $derived(probes.filter((p) => !p.ok).length);
  const blocked = $derived(probes.filter((p) => p.blocked).length);
  const needsGrant = $derived(
    store.startup?.has_identity && grants.length > 0 && grantId === '' && roleAuthorized(),
  );

  function roleAuthorized(): boolean {
    return (store.screens['identity_role'] as { role?: string } | undefined)?.role === 'authorized';
  }

  onMount(async () => {
    const dropped = (router.params.paths as string[] | undefined) ?? [];
    if (single) await setPhotos([single]);
    else if (dropped.length) await setPhotos(dropped);
    templates = await commands.templates_list();
    templateId =
      fromTemplate ?? (store.setting<string>('export.default_template') as string) ?? templates[0]?.id ?? '';
    const list = (await commands.list_presets()) as { id: PresetId }[];
    presetList = list
      .filter((p) => p.id !== 'delivery')
      .map((p) => ({ id: p.id, label: typeof p.id === 'string' ? p.id : p.id.custom }));
    const def = store.setting<string>('export.default_preset');
    presets = def ? [def] : ['x'];
    exts = await commands.photo_extensions().catch(() => []);
    const docs: GrantDocument[] = await commands.list_grants().catch(() => []);
    coholders = docs
      .filter((d) => d.kind === 'co_rights' && d.co_party)
      .map((d) => ({ handle: d.co_party!.handle, notice_code: d.co_party!.notice_code }));
    const st = await commands.identity_status().catch(() => null);
    if (st) store.screens['identity_role'] = { role: st.role };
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
    const ok = probes.filter((p) => p.ok && !p.blocked);
    if (!ok.length) return;
    grants = await commands
      .usable_grants(
        shoot || null,
        ok.map((p) => p.taken_at ?? null),
      )
      .catch(() => []);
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
  async function next() {
    failure = null;
    const dest = effectiveDest;
    if (!readable || !templateId || !dest) return;
    busy = true;
    try {
      const input: CreateSessionInput = {
        name: shoot || new Date().toISOString().slice(0, 10),
        photos: probes.filter((p) => p.ok && !p.blocked).map((p) => p.path),
        template_id: templateId,
        purpose: purpose as Purpose,
        shoot: shoot || null,
        id_in_filename: idInFilename,
        presets: purpose === 'delivery' ? [] : presetIds(),
        coholder: coholders.find((c) => c.notice_code === coholder) ?? null,
        grant_id: grantId || null,
        dest,
      };
      const s = sessionTarget
        ? await commands.open_session(sessionTarget)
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
  <div class="drop card">
    <p>{t('g08.drop_hint')}</p>
    <div class="row">
      <Button testid="g08-choose-folder" onclick={pickFolder}>{t('g08.choose_folder')}</Button>
      <Button onclick={pickPhotos}>{t('g08.choose_photos')}</Button>
    </div>
    {#if photos.length}
      <p role="status">{t('g08.counts', { ok: readable, unreadable, blocked })}</p>
      {#if blocked}<p class="note">{t('g08.blocked_note')}</p>{/if}
      {#if unreadable}<p class="note">{t('g08.unreadable_note')}</p>{/if}
    {/if}
    <p class="note">{t('g08.originals_untouched')} {t('g08.exif_removed')}</p>
  </div>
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
      <select bind:value={templateId}>
        {#each templates as tp (tp.id)}<option value={tp.id}>{tp.name}</option>{/each}
      </select>
    </label>
  {/if}
  {#if roleAuthorized()}
    <label class="sel"
      >{t('g08.grant')}（{t('common.required')}）
      <select bind:value={grantId}>
        <option value="">—</option>
        {#each grants as g (g.doc.id)}<option value={g.doc.id}
            >{g.doc.issuer.handle} ・ {g.doc.term?.end ?? ''}</option
          >{/each}
      </select>
    </label>
    {#if grantMismatch > 0}<p class="note" role="status">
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
        (effectiveDest ? `${t('g08.dest_default')}（${effectiveDest}）` : t('g08.dest_default'))}</span
    >
  </div>
  {#if error}<p class="error" role="alert">{error}</p>{/if}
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
