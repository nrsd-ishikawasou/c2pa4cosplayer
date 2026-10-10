// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 見やすさの自動の検査（第10章 2.7「CI で自動の検査（axe-core の系統）を全画面に回し、違反があれば止める」、第11章 8.1）。
// jsdom で全画面を mount して axe-core を回す。中心の代わりは setInvoke。jsdom では配置と色が無いので、その規則は除く（下の DISABLED）。
// 実機のブラウザでの検査は未確認（P-10 段1設計 11）。
import axe from 'axe-core';
import { mount, unmount, flushSync } from 'svelte';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { setInvoke, type CommandName } from '../src/lib/api';
import { Router, SCREENS } from '../src/lib/router.svelte';
import { store } from '../src/lib/store.svelte';
import { screens } from '../src/screens';
import type * as T from '../src/lib/types';

/** jsdom では判定できない規則（色の対比・大きさ・位置）。ui/tests/a11y.test.ts が色の対比を式で確かめる。 */
const DISABLED = [
  'color-contrast',
  'color-contrast-enhanced',
  'target-size',
  'scrollable-region-focusable',
  'region',
  'page-has-heading-one',
  'landmark-one-main',
  'bypass',
];

// 中心の代わりの返り値。命令ごとに api.ts の戻りの型（types.ts）どおりの「空の記録」を返す。
// `{}` や `[]` を一律に返すと、画面が型どおりに読む欄（`accounts.length` 等）が undefined になり、
// mount の後の非同期の処理で例外が出る（vitest は未処理の例外で終了コード 1 になる）。
const NOW = '2026-10-10T00:00:00Z';
const CODE = 'NRSD-00000-00000-00000-00000';
const SVG = '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1 1" aria-hidden="true"></svg>';

const STARTUP: T.StartupState = {
  state: 'normal',
  lang: 'ja',
  app_version: '0.1.0',
  consented_version: '1',
  terms_changed: false,
  keystore_locked: false,
  last_exit_was_clean: true,
  has_identity: true,
};
const TERMS: T.TermsView = { version: '1', effective_date: '2026-10-10', text: 'x', summary: 'x' };
const STRENGTH: T.Strength = { accepted: true, reasons: [], score: 4, crack_time_secs: 1e9 };
const DEST: T.Dest = { kind: 'removable', label: 'x', id: 'd', path: '/x', added_at: NOW };
const SESSION: T.SessionView = {
  id: 's',
  name: 'x',
  stage: 'photos',
  photo_count: 0,
  presets: [],
  rights: null,
  template_id: 't',
  template_version: 1,
  template_newer: false,
};
const TEMPLATE: T.Template = {
  schema: 'nrsd.template.1',
  id: 't',
  name: 'x',
  version: 1,
  created_at: NOW,
  updated_at: NOW,
  delivery_too: false,
  blocks: [],
  assets: [],
};
const PEER: T.Peer = {
  id: 'p',
  notice_code: CODE,
  root_sha256: '',
  root_cert: '',
  name: 'x',
  state: 'pending',
  confirmed_at: null,
  devices: [],
};
const DEVICE: T.Device = { id: 'd', node: '', name: 'x', linked_at: NOW, last_synced: null };
const PAST_ROOT: T.PastRoot = {
  schema: 'nrsd.past_root.1',
  cert: '',
  notice_code: CODE,
  period_start: NOW,
  period_end: NOW,
  reason: 'twenty_years',
  suspected_leak: false,
  unverifiable: false,
};
const IDENTITY: T.IdentityStatus = {
  handle: 'x',
  notice_code: CODE,
  role: 'cosplayer',
  accounts: [],
  signing_serial: '',
  expiry: NOW,
  epoch: null,
  past_roots: [],
};
const PARTY: T.GrantParty = { handle: 'x', signing_cert: '', root_cert: '', notice_code: CODE, role: null };
const GRANT: T.GrantDocument = {
  schema: 'nrsd.grant.1',
  kind: 'grant',
  id: 'g',
  issuer: PARTY,
  co_party: null,
  counterparty: null,
  target_id: null,
  scope: null,
  term: null,
  effective_date: null,
  text: '',
  created_at: NOW,
  renews: null,
  signatures: [],
};
const CASE: T.CaseRecord = {
  schema: 'nrsd.case.1',
  case_id: 'c',
  source: 'user',
  url: 'https://example.com/',
  url_normalized: 'https://example.com/',
  host: 'example.com',
  final_url: null,
  platform: null,
  fetch_outcome: 'not_fetched',
  page_capture_declined: false,
  match_level: 'unconfirmed',
  work_refs: [],
  evidence: [],
  whois: null,
  user_notes: {
    account: null,
    posted_at_shown: null,
    counts: null,
    commercial: [],
    other_posts: [],
    free_text: null,
  },
  rights_ref: null,
  violations: [],
  signer: { cert_serial: '', notice_code: CODE },
  collection: null,
  icp: null,
};
const STATUS_ROW: T.StatusRow = {
  schema: 'nrsd.status.1',
  kind: 'registered',
  at: NOW,
  filing: null,
  response: null,
  check: null,
  timestamps: [],
  reason: null,
  memo: null,
};
const CASE_VIEW: T.CaseView = {
  case: CASE,
  seq: 1,
  device: 'd',
  status: [{ row: STATUS_ROW, device: 'd', seq: 1 }],
  withdrawn: false,
  timestamp_pending: false,
  last_checked: null,
  latest_kind: 'registered',
  chain_broken: false,
};
const INSPECTION: T.Inspection = {
  existing: 'None',
  validation_codes: [],
  state: null,
  signer: null,
  expected_notice_code: null,
  own_root: null,
  ingredients: [],
  watermark_id: null,
  pdq: null,
  similar_handle: false,
  has_identity_assertion: false,
  soft_binding_value: null,
};
const MATCH: T.MatchResult = {
  level: 'unconfirmed',
  work_refs: [],
  groups: [],
  watermark_id: null,
  pdq: '',
  iscc: '',
  width: 0,
  height: 0,
};
const CLUES: T.Clues = {
  watermark_id: null,
  watermark_in_works: false,
  soft_binding_mismatch: null,
  work_timestamp: null,
  image_signature_time: null,
  ingredients_with_own_signature: false,
  original_sha256: null,
  pdq_distance: null,
  signer_handle: null,
  signer_accounts: [],
  expected_notice_code: null,
  own_notice_code: null,
  existing: 'None',
};
const HINT: T.Hint = {
  url_normalized: '',
  url_as_entered: '',
  host_unicode: '',
  mixed_script: false,
  platform: null,
  same_domain: 0,
  same_url: 0,
  ip_visible: false,
};
const QR: T.QrView = { url: '', svg: SVG };

/** 命令ごとの返り値（api.ts の `api` の戻りの型と1対1。欠けると `satisfies` で型検査が落ちる）。 */
const DEFAULTS = {
  // B-295・B-280
  webview_info: undefined,
  get_startup_state: STARTUP,
  set_language: undefined,
  get_terms: TERMS,
  record_consent: 'normal' satisfies T.AppState,
  verify_only: 'verify_only' satisfies T.AppState,
  // B-281
  validate_identity_input: { ok: true, handle: null, accounts: [], errors: [] } satisfies T.Validated,
  identity_draft_save: undefined,
  identity_draft_load: null,
  create_identity: {},
  keystore_status: 'os',
  set_keystore_passphrase: STRENGTH,
  unlock_keystore: undefined,
  notice_code: CODE,
  notice_texts: {},
  // B-282
  backup_destinations: {
    configured: [],
    detected: [],
    has_recovery_key: false,
    has_kit: false,
  } satisfies T.DestinationsView,
  add_destination: { dest: DEST, recovery_secret: null } satisfies T.AddedDestination,
  remove_destination: undefined,
  check_passphrase: STRENGTH,
  set_backup_options: undefined,
  create_backup: {},
  set_backup_schedule: false,
  emergency_kit: '',
  restore_backup: {},
  decode_recovery_qr: '',
  open_as_successor: {},
  // B-283
  home_summary: {
    recent_works: [],
    sessions_in_progress: [],
    cases: [],
    unread_notices: 0,
    pending_timestamps: 0,
    last_backup_at: null,
    last_exit_was_clean: true,
  } satisfies T.HomeSummary,
  recover_after_crash: [] satisfies T.SessionBrief[],
  pending_timestamps: 0,
  session_rename: undefined,
  session_delete: undefined,
  // B-284
  probe_photos: [] satisfies T.PhotoProbe[],
  create_session: SESSION,
  open_session: SESSION,
  list_presets: [],
  session_grid: { schema: 'nrsd.session.snapshot.1', photos: [] } satisfies T.SessionSnapshot,
  auto_place_all: undefined,
  adopt_template_version: SESSION,
  get_scope_options: { bases: [], addons: [], countries: [], current_countries: [] } satisfies T.ScopeOptions,
  available_countries: [] satisfies string[],
  set_scope: {},
  preview_enclosure: [] satisfies [string, string][],
  precheck: { issues: [], stop20: false, grant_revoked: false, can_start: true } satisfies T.PrecheckView,
  start_export: undefined,
  cancel_export: undefined,
  export_result: {
    exported: [],
    failures: [],
    pending_timestamps: 0,
    output_dirs: [],
    running: false,
  } satisfies T.ExportResult,
  platform_residual: null,
  open_output_folder: undefined,
  // B-285
  list_works: [] satisfies Record<string, unknown>[],
  work_detail: null,
  regenerate_enclosure: {},
  corrections_pending: [] satisfies T.PendingCorrection[],
  errata: [] satisfies string[],
  correct_work: undefined,
  record_published: undefined,
  link_original: undefined,
  search_urls: [] satisfies string[],
  inspect_image: INSPECTION,
  match_image: MATCH,
  verify_enclosure_folder: {
    images: [],
    matched: [],
    mismatched: [],
    missing: [],
    extra: [],
    errata: null,
  } satisfies T.FolderVerify,
  clues: CLUES,
  export_clues: ['', ''] satisfies [string, string],
  // B-286
  normalize_url: HINT,
  import_capture: {},
  register_case: {
    case: CASE,
    seq: 1,
    timestamp_pending: false,
    date_confirm_needed: false,
  } satisfies T.RegisterResult,
  tsa_accounts: [] satisfies T.TsaAccount[],
  list_cases: [] satisfies T.DomainSummary[],
  case_detail: { view: CASE_VIEW, deadlines: [], evidence_size: 0 } satisfies T.CaseDetail,
  check_now: STATUS_ROW,
  record_status: STATUS_ROW,
  export_bundle: '',
  withdraw_case: {},
  case_deadlines: [] satisfies T.DeadlineDue[],
  export_ics: '',
  // B-287
  guidance_options: { venues: [], operator_steps: [], standing_choices: [] } satisfies T.GuidanceOptions,
  guidance_draft: { draft: null, consent_texts: [], attachments: [] } satisfies T.DraftView,
  record_filing: [] satisfies T.DeadlineDue[],
  references: { laws: [], further_steps: [] } satisfies T.References,
  operator_steps: [] satisfies string[],
  // B-288
  list_grants: [] satisfies T.GrantDocument[],
  create_grant: GRANT,
  create_revoke: GRANT,
  co_rights_draft: GRANT,
  co_rights_countersign: GRANT,
  import_grant: {},
  renewals_due: [] satisfies T.GrantDocument[],
  send_document: {},
  contact_qr: QR satisfies T.ContactQr,
  contact_passphrase: '',
  add_contact: [PEER, ''] satisfies [T.Peer, string],
  safety_number: '',
  confirm_contact: undefined,
  remove_contact: undefined,
  send_template: {},
  peers: [] satisfies T.Peer[],
  // B-289
  identity_status: IDENTITY,
  update_identity: IDENTITY,
  rotate_root: IDENTITY,
  identity_history: [] satisfies T.Change[],
  add_past_root_from_image: PAST_ROOT,
  // B-290
  get_settings: [] satisfies T.SettingView[],
  set_setting: undefined,
  open_log_dir: undefined,
  device_link_qr: [QR, ''] satisfies [T.QrView, string],
  link_device: DEVICE,
  devices: [] satisfies T.Device[],
  remove_device: true,
  portable_kit: { root: '', dist_files: [], reference_files: 0, sums: '' } satisfies T.KitReport,
  import_update_file: {
    version: '0.1.0',
    path: '',
    sha256: '',
    signature: '',
    verified: false,
  } satisfies T.Staged,
  import_reference_file: 0,
  set_tsa_account: undefined,
  remove_tsa_account: undefined,
  retention_notice: {
    last_backup_at: null,
    backup_recommended: false,
    retention_keys: [],
    filed_cases: 0,
    confirm_word: 'x',
  } satisfies T.RetentionNotice,
  wipe_device: { announced_to: [], keys_wiped: false, removed: [], failed: [] } satisfies T.WipeReport,
  consent: 'normal' satisfies T.AppState,
  // B-291
  notices: [] satisfies T.NoticeItem[],
  mark_read: undefined,
  help: '',
  compose_feedback: { to: '', subject: '', body: '', mailto: null, privacy_key: '' } satisfies T.Feedback,
  open_mailto: undefined,
  crash_reports: [] satisfies T.CrashReportView[],
  send_crash_report: null,
  about: {
    app_version: '0.1.0',
    identifier: 'jp.nrsd.c2pa4cosplayer',
    code_signer: null,
    reference_version: 0,
    notice_code: null,
    keys: [],
  } satisfies T.About,
  licenses: '',
  terms_full: null,
  // B-292
  templates_list: [] satisfies T.Template[],
  templates_create: TEMPLATE,
  templates_duplicate: TEMPLATE,
  templates_rename: undefined,
  templates_delete: undefined,
  templates_reorder: undefined,
  templates_export: '',
  templates_import: '',
  open_edit: undefined,
  preview: { photo_preview: null, blocks: [], issues: [] } satisfies T.PreviewOut,
  apply_edit: undefined,
  bulk_edit: undefined,
  undo: null,
  redo: null,
  history: [] satisfies [T.HistoryStep, boolean][],
  goto: false,
  import_layer_image: '',
  import_font: '',
  missing_glyphs: [] satisfies string[],
  set_sample_photo: undefined,
  save_template: TEMPLATE,
  // B-293
  open_url: undefined,
  pick_files: [] satisfies string[],
  pick_folder: null,
  dropped: undefined,
} satisfies Record<CommandName, unknown>;

beforeEach(() => {
  setInvoke(async (cmd: string) => {
    if (!(cmd in DEFAULTS)) throw new Error(`axe.test: no default for command ${cmd}`);
    return DEFAULTS[cmd as CommandName] as never;
  });
  store.startup = STARTUP;
  store.lang = 'ja';
});

afterEach(() => {
  document.body.innerHTML = '';
});

describe('axe-core on every screen (jsdom)', () => {
  for (const id of SCREENS) {
    it(`${id} has no axe violations`, async () => {
      const target = document.createElement('main');
      document.body.append(target);
      const router = new Router(() => 'normal');
      router.current = id;
      const app = mount(screens[id], { target, props: { router } });
      flushSync();
      // 中心の代わりの応答が描かれるのを待つ
      await new Promise((r) => setTimeout(r, 30));
      const results = await axe.run(target, {
        rules: Object.fromEntries(DISABLED.map((r) => [r, { enabled: false }])),
        resultTypes: ['violations'],
      });
      const text = results.violations
        .map((v) => `${v.id}: ${v.help}\n  ${v.nodes.map((n) => n.html.slice(0, 120)).join('\n  ')}`)
        .join('\n');
      expect(results.violations, text).toEqual([]);
      unmount(app);
    });
  }
});
