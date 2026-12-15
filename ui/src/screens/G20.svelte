<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

<script lang="ts">
  // G-20 設定（第10章 10）。項目は core-store の KEYS（値は get_settings）。端末・データ・TSA・持ち出しキット・記録の消去。
  import { onMount } from 'svelte';
  import { commands } from '$lib/bindings';
  import { AppError } from '$lib/runtime';
  import { store } from '$lib/store.svelte';
  import { READ_ONLY_STATES } from '$lib/router.svelte';
  import { t, presetLabel } from '$lib/t.svelte';
  import { announce } from '$lib/announce.svelte';
  import { asLang } from '$lib/i18n';
  import { formatDate } from '$lib/format';
  import type { T } from '$lib/bindings';
  type Device = T.core_sync.peers.Device;
  type RetentionNotice = T.app_client.wipe.WipeNotice;
  type SettingView = T.app_client.commands.settings.SettingView;
  type TsaAccount = T.app_client.commands.settings.TsaAccount;
  type PresetId = T.core_work.presets.PresetId;
  import type { ScreenProps } from './index';
  import Button from '$components/Button.svelte';
  import Choice from '$components/Choice.svelte';
  import ConfirmDialog from '$components/ConfirmDialog.svelte';
  import ErrorView from '$components/ErrorView.svelte';
  import Field from '$components/Field.svelte';
  import NoticeTexts from '$components/NoticeTexts.svelte';
  let { router }: ScreenProps = $props();
  const readOnly = $derived(READ_ONLY_STATES.includes(store.appState));
  const GROUPS: Record<string, string[]> = {
    display: [
      'device.display.language',
      'device.display.theme',
      'device.display.font_size',
      'device.display.reduce_motion',
      'device.display.privacy_mask',
      // 知らせの帯（WCAG 2.2.4。第10章 10。決め219）
      'device.display.notice_banners',
    ],
    export: [
      'device.export.output_dir',
      'export.default_template',
      'export.default_preset',
      'export.id_in_filename',
      'export.ai_training',
      // 撮影日時・機種名を残すか（第3章 8.4、第10章 10。決め140）
      'export.keep_capture_date',
      'export.keep_camera_model',
    ],
    edit: ['edit.undo_steps', 'edit.show_save_state'],
    rights: ['rights.countries', 'rights.default_scope'],
    identity: ['identity.notice_posted', 'device.identity.os_auth'],
    // 拡張の保存の場所（第10章 10 の登録の区分。P-14 の段1設計 決め14、ui の段1設計 決め73）
    registration: ['device.registration.watch_folder'],
    update: ['device.update.skip_on_metered'],
    data: ['backup.include_originals', 'device.sync.use_relay'],
  };
  const CHOICES: Record<string, string[]> = {
    'device.display.language': ['ja', 'zh', 'en'],
    'device.display.theme': ['system', 'light', 'dark'],
    'device.display.font_size': ['small', 'standard', 'large', 'xlarge', 'max'],
    'device.display.reduce_motion': ['system', 'on', 'off'],
    'rights.default_scope': ['P1', 'P2'],
  };
  /** 既定の型の選び（ui の段1設計 決め63 の(d)、段2設計 項15）：`list_presets()` の受け渡し用でない型。値は線上の
   *  綴り（同梱は小文字の id、自前は `{custom: 名}`）で書く（中心の `export.default_preset` の読みと同じ形）。 */
  let presetChoices = $state<PresetId[]>([]);
  let templateChoices = $state<{ id: string; name: string }[]>([]);
  /** 同封文書の国の選び（参照情報が文書を用意している国。G-10 と同じ。第1章 10.8、第5章 5。ui の段1設計 決め157）。 */
  let countryChoices = $state<string[]>([]);
  function presetKey(p: unknown): string {
    if (typeof p === 'string') return p;
    if (p && typeof p === 'object' && 'custom' in p)
      return `custom:${String((p as { custom: unknown }).custom)}`;
    return '';
  }
  let settings = $state<SettingView[]>([]);
  let devices = $state<Device[]>([]);
  let tsa = $state<TsaAccount[]>([]);
  let linkSource = $state('');
  let tsaForm = $state({ id: '', name: '', url: '', user: '', passphrase: '' });
  let retention = $state<RetentionNotice | null>(null);
  let askWipe = $state(false);
  let wipeWord = $state('');
  let removeDev = $state<Device | null>(null);
  let failure = $state<string | null>(null);
  let done = $state('');
  let consented = $state<boolean>(store.appState !== 'no_consent');
  // 回復の鍵を作り直す（第8章 5.1、第10章 10。core-backup の段1設計 決め36）
  let recreating = $state(false);
  let newPass = $state('');
  let newPass2 = $state('');
  let newSecret = $state<string | null>(null);
  /** 新しい合言葉の強さ（理由と解読の時間の目安。第8章 5.2 の1、台帳 BAK-002。ui の決め108 (b)）。G-05 と同じく打つたびに確かめる。 */
  let newStrength = $state<T.core_backup.passphrase.Strength | null>(null);
  async function checkNewPass() {
    newStrength = newPass ? await commands.check_passphrase(newPass).catch(() => null) : null;
  }
  async function recreateRecovery() {
    failure = null;
    if (newPass !== newPass2) {
      failure = 'BAK-002';
      return;
    }
    try {
      newSecret = await commands.recreate_recovery_key(newPass);
      newPass = '';
      newPass2 = '';
      recreating = false;
    } catch (e) {
      failure = e instanceof AppError ? e.number : 'BAK-000';
    }
  }
  async function printKit() {
    const p = await commands.emergency_kit();
    await commands.open_url(p);
  }

  async function load() {
    settings = await commands.get_settings();
    store.settings = settings;
    devices = await commands.devices().catch(() => []);
    tsa = await commands.tsa_accounts().catch(() => []);
    presetChoices = ((await commands.list_presets().catch(() => [])) as { id: PresetId }[])
      .map((p) => p.id)
      .filter((id) => id !== 'delivery');
    templateChoices = (await commands.templates_list().catch(() => [])).map((tp) => ({
      id: tp.id,
      name: tp.name,
    }));
    countryChoices = await commands.available_countries().catch(() => []);
  }
  onMount(load);
  function value(key: string): unknown {
    return settings.find((s) => s.key === key)?.value;
  }
  async function set(key: string, v: unknown) {
    failure = null;
    try {
      await commands.set_setting(key, v);
      if (key === 'device.display.language') {
        store.lang = asLang(String(v));
        await commands.set_language(String(v));
      }
      await load();
      if (key.startsWith('device.display.')) {
        document.documentElement.dataset.theme = String(value('device.display.theme') ?? 'system');
        const scale: Record<string, number> = { small: 0.9, standard: 1, large: 1.2, xlarge: 1.4, max: 2.0 };
        document.documentElement.style.setProperty(
          '--scale',
          String(scale[String(value('device.display.font_size'))] ?? 1),
        );
        document.documentElement.dataset.reduceMotion = String(
          value('device.display.reduce_motion') ?? 'system',
        );
      }
    } catch (e) {
      failure = e instanceof AppError ? e.number : 'STO-000';
    }
  }
  async function pickWatchDir() {
    const d = await commands.pick_folder();
    if (d) await set('device.registration.watch_folder', d);
  }
  async function pickOutputDir() {
    const d = await commands.pick_folder();
    if (d) await set('device.export.output_dir', d);
  }
  /** 相手の QR の画像を読んで欄に入れる（中身の確かめはつなぐ命令。ui の段1設計 決め67、段2設計 項19）。 */
  async function readLinkQr() {
    const f = await commands.pick_files(['png', 'jpg', 'jpeg']);
    if (!f[0]) return;
    try {
      linkSource = await commands.decode_qr_image(f[0]);
    } catch (e) {
      failure = e instanceof AppError ? e.number : 'INP-000';
    }
  }
  async function link() {
    try {
      await commands.link_device(linkSource);
      linkSource = '';
      await load();
    } catch (e) {
      failure = e instanceof AppError ? e.number : 'SYN-000';
    }
  }
  async function kit() {
    const d = await commands.pick_folder();
    if (!d) return;
    const r = await commands.portable_kit(d);
    done = t('g20.kit_done', { path: r.root });
  }
  async function importUpdate() {
    const f = await commands.pick_files(['exe', 'AppImage', 'tar.gz', 'zip']);
    if (!f[0]) return;
    try {
      const s = await commands.import_update_file(f[0]);
      done = t('g20.update_imported', { version: s.version });
    } catch (e) {
      failure = e instanceof AppError ? e.number : 'UPD-000';
    }
  }
  async function importReference() {
    const f = await commands.pick_files(['zip']);
    if (!f[0]) return;
    try {
      const v = await commands.import_reference_file(f[0]);
      done = t('g20.reference_imported', { version: v });
    } catch (e) {
      failure = e instanceof AppError ? e.number : 'REF-000';
    }
  }
  async function saveTsa() {
    await commands.set_tsa_account(
      tsaForm.id || tsaForm.name.toLowerCase().replace(/\s+/g, '-'),
      tsaForm.name,
      tsaForm.url,
      tsaForm.user,
      tsaForm.passphrase,
    );
    tsaForm = { id: '', name: '', url: '', user: '', passphrase: '' };
    await load();
  }
  async function openWipe() {
    retention = await commands.retention_notice();
    wipeWord = '';
    askWipe = true;
  }
  async function wipe(v: string | null) {
    askWipe = false;
    // 控えを勧める時は、消すより先に控えを作る道（第9章 2.3 の2。決め143）
    if (v === 'backup') {
      router.go('G05');
      return;
    }
    if (v !== 'wipe') return;
    try {
      // 消せなかった物が無ければ殻がそのまま終える。答えが返るのは消せなかった物がある時で、App が一覧と「終了する」だけを
      // 描く（第9章 2.3 の4・5。決め148）
      const r = await commands.wipe_device(wipeWord);
      store.wipeFailed = r.failed;
    } catch (e) {
      failure = e instanceof AppError ? e.number : 'STO-000';
    }
  }
  async function toggleConsent(v: string | string[] | boolean) {
    const st = await commands.consent(!!v);
    consented = !!v;
    if (store.startup) store.startup = { ...store.startup, state: st };
  }
  async function doRemoveDevice(v: string | null) {
    if (v === 'remove' && removeDev) await commands.remove_device(removeDev.id);
    removeDev = null;
    await load();
  }
</script>

<section aria-labelledby="g20-title">
  <h1 id="g20-title">{t('g20.title')}</h1>
  {#if failure}<ErrorView number={failure} />{/if}
  {#if done}<p use:announce>{done}</p>{/if}
  {#each Object.entries(GROUPS) as [group, keys] (group)}
    <div class="card">
      <h2>{t(`g20.group.${group}`)}</h2>
      {#each keys as key (key)}
        {@const v = value(key)}
        <div class="setting">
          {#if key === 'export.default_preset'}
            <label class="sel"
              ><strong>{t(`settings.${key}.label`)}</strong>
              <select
                data-testid="g20-default-preset"
                disabled={readOnly}
                value={presetKey(v ?? 'x')}
                onchange={(e) => {
                  const k = (e.currentTarget as HTMLSelectElement).value;
                  const p = presetChoices.find((x) => presetKey(x) === k);
                  if (p !== undefined) void set(key, p);
                }}
              >
                {#each presetChoices as p (presetKey(p))}<option value={presetKey(p)}>{presetLabel(p)}</option
                  >{/each}
              </select></label
            >
          {:else if key === 'export.default_template'}
            <!-- 無い・null は「最後に使ったテンプレート」（決め63 の(c)。中心の `default_template_id`） -->
            <label class="sel"
              ><strong>{t(`settings.${key}.label`)}</strong>
              <select
                data-testid="g20-default-template"
                disabled={readOnly}
                value={typeof v === 'string' ? v : ''}
                onchange={(e) => void set(key, (e.currentTarget as HTMLSelectElement).value || null)}
              >
                <option value="">{t('settings.export.default_template.last_used')}</option>
                {#each templateChoices as tp (tp.id)}<option value={tp.id}>{tp.name}</option>{/each}
              </select></label
            >
          {:else if CHOICES[key]}
            <Choice
              kind="radio"
              name={key}
              legend={t(`settings.${key}.label`)}
              options={CHOICES[key]!.map((c) => ({
                value: c,
                label: t(`settings.${key}.${c}`),
                // 言語の選択肢は自称の名なので、その言語の lang（WCAG 3.1.2。ui の段1設計 決め176）
                lang: key === 'device.display.language' ? asLang(c) : undefined,
              }))}
              value={String(v ?? '')}
              disabled={readOnly}
              onchange={(x) => set(key, x)}
            />
          {:else if typeof v === 'boolean'}
            <Choice
              kind="switch"
              name={key}
              legend={t(`settings.${key}.label`)}
              value={v}
              disabled={readOnly}
              onchange={(x) => set(key, x)}
            />
          {:else if key === 'device.export.output_dir'}
            <div class="row">
              <span class="grow"
                ><strong>{t(`settings.${key}.label`)}</strong>
                <span class="note">{String(v ?? t('g08.dest_default'))}</span></span
              ><Button disabled={readOnly} onclick={pickOutputDir}>{t('common.choose_folder')}</Button>
            </div>
          {:else if key === 'device.registration.watch_folder'}
            <div class="row">
              <span class="grow"
                ><strong>{t(`settings.${key}.label`)}</strong>
                <span class="note">{String(v ?? t('g20.watch_default'))}</span>
                <span class="note">{t(`settings.${key}.help`)}</span></span
              ><Button disabled={readOnly} onclick={pickWatchDir} testid="g20-watch-folder"
                >{t('common.choose_folder')}</Button
              >
            </div>
          {:else if key === 'rights.countries' && countryChoices.length}
            <Choice
              kind="checkbox"
              name={key}
              legend={t(`settings.${key}.label`)}
              options={countryChoices.map((c) => ({ value: c, label: t(`country.${c}`) }))}
              value={Array.isArray(v) ? v.map(String) : []}
              disabled={readOnly}
              onchange={(x) => set(key, x)}
            />
            <p class="note">{t(`settings.${key}.help`)}</p>
          {:else if key === 'rights.countries'}
            <div>
              <strong>{t(`settings.${key}.label`)}</strong>
              <span class="note">{Array.isArray(v) ? v.join(', ') : '—'}</span>
            </div>
          {:else if typeof v === 'number'}
            <Field
              id={key}
              type="number"
              label={t(`settings.${key}.label`)}
              value={String(v)}
              disabled={readOnly}
              onblur={() => undefined}
              oninput={(x) => Number(x) >= 50 && Number(x) <= 1000 && set(key, Number(x))}
            />
          {:else}
            <!-- 名と値の行（段落でない。値が空の時に見出しに見える段落にしない。決め225） -->
            <div>
              <strong>{t(`settings.${key}.label`)}</strong>
              <span class="note">{typeof v === 'string' ? v : JSON.stringify(v ?? null)}</span>
            </div>
          {/if}
          <p class="note">{t(`settings.${key}.help`)}</p>
        </div>
      {/each}
      {#if group === 'rights' && !readOnly}
        <!-- 告知の文例（第10章 10「3段の写し（G-04 と同じ）」。ui の決め104 (a)）。門（guard.rs の check_state）は文例の命令
             （B-281）を、G-20 の開ける状態のうち読み取り専用でない状態（通常・同意なし）でだけ通す。断られる状態では置かない
             （台帳の INP-019「画面はその入口を押せなくする」）。 -->
        <div class="setting" data-testid="g20-notice-texts">
          <h3>{t('g20.notice_texts')}</h3>
          <p class="note">{t('g20.notice_texts_help')}</p>
          <NoticeTexts />
        </div>
      {/if}
    </div>
  {/each}
  <div class="card">
    <h2>{t('g20.group.identity_links')}</h2>
    <div class="row">
      <Button testid="g20-open-g18" onclick={() => router.go('G18')}>{t('g18.title')}</Button>
      <Button testid="g20-open-g19" onclick={() => router.go('G19')}>{t('g19.title')}</Button>
      <Button testid="g20-open-g23" onclick={() => router.go('G23')}>{t('g23.title')}</Button>
    </div>
    <h3>{t('g20.terms')}</h3>
    <Choice
      kind="switch"
      name="consent"
      legend={t('g20.consent')}
      value={consented}
      disabled={readOnly}
      onchange={toggleConsent}
    />
    <p class="note">{t('g02.decline_note')}</p>
  </div>
  <div class="card">
    <h2>{t('g20.group.tsa')}</h2>
    <ul>
      {#each tsa as a (a.id)}<li class="row">
          <span class="grow">{a.name} <span class="note" lang="en">{a.url}</span></span
          ><!-- 入れ直せば戻せるので従のボタン（危ない操作の色は確かめの窓を通る取り消せない操作だけ。第10章 2.6・3.6。ui の決め93） --><Button
            disabled={readOnly}
            onclick={async () => {
              await commands.remove_tsa_account(a.id);
              await load();
            }}>{t('common.remove')}</Button
          >
        </li>{/each}
    </ul>
    <Field id="tsa-name" label={t('g20.tsa_name')} bind:value={tsaForm.name} />
    <Field id="tsa-url" type="url" label={t('g20.tsa_url')} bind:value={tsaForm.url} />
    <Field id="tsa-user" autocomplete="username" label={t('g20.tsa_user')} bind:value={tsaForm.user} />
    <Field
      id="tsa-pass"
      type="password"
      autocomplete="current-password"
      label={t('g20.tsa_pass')}
      help={t('g20.tsa_pass_help')}
      bind:value={tsaForm.passphrase}
    />
    <Button disabled={readOnly || !tsaForm.name || !tsaForm.url} onclick={saveTsa}>{t('common.add')}</Button>
  </div>
  <div class="card">
    <h2>{t('g20.group.backup')}</h2>
    <div class="row">
      <Button testid="g20-open-g05" onclick={() => router.go('G05')}>{t('g05.title')}</Button>
      <Button testid="g20-open-g06" onclick={() => router.go('G06')}>{t('g06.title')}</Button>
      <Button disabled={readOnly} onclick={() => (recreating = true)}>{t('g20.recreate_recovery')}</Button>
    </div>
    {#if recreating}
      <p class="warn">{t('g20.recreate_recovery_warning')}</p>
      <Field
        id="rk-pp"
        type="password"
        autocomplete="new-password"
        label={t('g05.passphrase')}
        help={t('g05.passphrase_help')}
        bind:value={newPass}
        oninput={checkNewPass}
        error={newStrength && !newStrength.accepted
          ? t(`g05.weak_${newStrength.reasons[0] ?? 'weak'}`)
          : null}
      />
      {#if newStrength && newStrength.crack_time_secs > 0}<p class="note" data-testid="g20-crack-time">
          {t('g05.crack_time', { seconds: newStrength.crack_time_secs })}
        </p>{/if}
      <Field
        id="rk-pp2"
        type="password"
        autocomplete="new-password"
        label={t('g05.passphrase2')}
        bind:value={newPass2}
      />
      <div class="row">
        <Button
          variant="primary"
          disabled={!newPass || newStrength?.accepted === false}
          onclick={recreateRecovery}>{t('g20.recreate_recovery_confirm')}</Button
        >
        <Button variant="link" onclick={() => (recreating = false)}>{t('common.cancel')}</Button>
      </div>
    {/if}
    {#if newSecret}
      <p class="warn" use:announce>{t('g20.recreate_recovery_done')}</p>
      <p class="code" lang="en">{newSecret}</p>
      <Button variant="primary" onclick={printKit}>{t('g05.print_kit')}</Button>
    {/if}
    <h3>{t('g20.devices')}</h3>
    <ul>
      {#each devices as d (d.id)}<li class="row">
          <span class="grow"
            >{d.name}
            <span class="note"
              >{t('g20.last_synced', { date: formatDate(store.lang, d.last_synced) || '—' })}</span
            ></span
          ><Button variant="danger" disabled={readOnly} onclick={() => (removeDev = d)}
            >{t('g20.remove_device')}</Button
          >
        </li>{/each}
    </ul>
    <!-- 新しい端末の QR は新しい端末の G-01 が出す（身元のある端末は SYN-008。段1設計 決め29） -->
    <Field id="linksrc" label={t('g20.link_source')} help={t('g18.source_help')} bind:value={linkSource} />
    <div class="row">
      <Button testid="g20-read-qr" disabled={readOnly} onclick={readLinkQr}>{t('g06.read_qr')}</Button>
      <Button disabled={readOnly || !linkSource} onclick={link}>{t('g20.link')}</Button>
    </div>
    <h3>{t('g20.kit')}</h3>
    <div class="row">
      <Button onclick={kit}>{t('g20.kit_make')}</Button>
      <Button onclick={importUpdate}>{t('g20.import_update')}</Button>
      <Button onclick={importReference}>{t('g20.import_reference')}</Button>
      <!-- データと操作の記録の置き場（第8章 2.1「配置」。第10章 4 の R-8-2-1。決め95） -->
      <Button onclick={() => commands.open_data_dir()}>{t('g20.open_data')}</Button>
      <Button onclick={() => commands.open_log_dir()}>{t('g20.open_logs')}</Button>
    </div>
  </div>
  <div class="card danger-zone">
    <h2>{t('g20.wipe')}</h2>
    <p class="note">{t('g20.wipe_help')}</p>
    <Button variant="danger" testid="g20-wipe" disabled={readOnly} onclick={openWipe}>{t('g20.wipe')}</Button>
  </div>
  <ConfirmDialog
    open={askWipe}
    title={t('dialog.wipe.title')}
    body={t('dialog.wipe.body')}
    actions={[
      ...(retention?.backup_recommended
        ? [{ value: 'backup', label: t('dialog.wipe.backup_first'), kind: 'primary' as const }]
        : []),
      {
        value: 'wipe',
        label: t('dialog.wipe.wipe'),
        kind: 'danger',
        enabled: retention !== null && wipeWord === retention.confirm_word,
      },
    ]}
    onchoose={wipe}
  >
    {#if retention}
      <!-- 消えるもの・消えないもの・最後の控えの日時（第9章 2.3 の2。決め143） -->
      <p data-testid="g20-wipe-removed">{t('dialog.wipe.removed')}</p>
      <p data-testid="g20-wipe-kept">{t('dialog.wipe.kept')}</p>
      <p data-testid="g20-wipe-last-backup">
        {retention.last_backup_at
          ? t('dialog.wipe.last_backup', { date: formatDate(store.lang, retention.last_backup_at) })
          : t('dialog.wipe.never_backed_up')}
      </p>
      {#if retention.backup_recommended}<p class="warn">{t('dialog.wipe.no_backup')}</p>{/if}
      {#if retention.filed_cases}<p class="warn">
          {t('dialog.wipe.filed_cases', { n: retention.filed_cases })}
        </p>{/if}
      <!-- 損害賠償の請求の期間と書き出しの勧め（第1章 8.4。中心の鍵。決め128） -->
      {#each retention.retention_keys as k (k)}<p class="warn" data-testid="g20-retention">{t(k)}</p>{/each}
      <Field
        id="wipe-word"
        label={t('dialog.wipe.word', { word: retention.confirm_word })}
        bind:value={wipeWord}
      />
    {/if}
  </ConfirmDialog>
  <ConfirmDialog
    open={removeDev !== null}
    title={t('dialog.remove_device.title')}
    body={t('dialog.remove_device.body')}
    actions={[{ value: 'remove', label: t('dialog.remove_device.remove'), kind: 'danger' }]}
    onchoose={doRemoveDevice}
  />
</section>

<style>
  .sel {
    display: flex;
    flex-direction: column;
    gap: var(--sp-1);
  }
  .sel select {
    font: inherit;
    min-height: var(--target);
    border: 2px solid var(--c-border);
    border-radius: var(--radius-sm);
    background: var(--c-surface);
    color: var(--c-text);
  }
  .setting {
    margin-bottom: var(--sp-2);
  }
  ul {
    list-style: none;
    padding: 0;
  }
  .warn {
    color: var(--c-warn);
  }
  .code {
    font-family: ui-monospace, monospace;
    user-select: all;
  }
  .danger-zone {
    border: 2px solid var(--c-danger);
  }
</style>
