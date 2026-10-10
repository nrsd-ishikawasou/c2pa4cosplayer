// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 命令の引数・戻りの型（app-client の serde の形を写す。生成は P-13。段1設計 2）。
// Rust の Option は `| null`、PathBuf は string、Uuid は string。

export type AppState =
  | 'before_first_run'
  | 'verify_only'
  | 'no_consent'
  | 'normal'
  | 'over_20_years'
  | 'below_minimum_version'
  | 'migration_failed'
  | 'successor';

export const APP_STATES: readonly AppState[] = [
  'before_first_run',
  'verify_only',
  'no_consent',
  'normal',
  'over_20_years',
  'below_minimum_version',
  'migration_failed',
  'successor',
];

export type Lang = 'ja' | 'zh' | 'en';

export interface StartupState {
  state: AppState;
  lang: string;
  app_version: string;
  consented_version: string | null;
  terms_changed: boolean;
  keystore_locked: boolean;
  last_exit_was_clean: boolean;
  has_identity: boolean;
}

export interface TermsView {
  version: string | null;
  effective_date: string | null;
  text: string | null;
  summary: string | null;
}

export type Role = 'cosplayer' | 'photographer' | 'authorized';

export interface IdentityInput {
  handle: string;
  role: Role | null;
  accounts: string[];
}

export interface FieldErrorView {
  field: string;
  number: string;
}

export interface Validated {
  ok: boolean;
  handle: string | null;
  accounts: string[];
  errors: FieldErrorView[];
}

export interface Strength {
  accepted: boolean;
  reasons: ('too_short' | 'common' | 'weak')[];
  score: number;
  crack_time_secs: number;
}

export type DestKind =
  | { kind: 'removable'; label: string }
  | { kind: 'cloud_folder'; provider: string }
  | { kind: 'device'; device_id: string };

export type Dest = DestKind & { id: string; path: string; added_at: string };

export interface BackupName {
  path: string;
  stamp: string;
  seq: number;
  size: number;
}

export interface DestStatus {
  dest: Dest;
  reachable: boolean;
  last_verified: string | null;
  backups: BackupName[];
}

export type Detected = DestKind & { path: string };

export interface DestinationsView {
  configured: DestStatus[];
  detected: Detected[];
  has_recovery_key: boolean;
  has_kit: boolean;
}

export interface AddedDestination {
  dest: Dest;
  recovery_secret: string | null;
}

export type SecretInput = { kind: 'passphrase'; value: string } | { kind: 'recovery_key'; value: string };
export type MergePolicy = 'fresh' | 'same_root' | 'replace_after_backup' | 'cancel';

export type Stage = 'photos' | 'apply' | 'rights' | 'export' | 'exported';

export interface SessionBrief {
  id: string;
  name: string;
  stage: Stage;
  updated_at: string;
  photos: number;
  exported: number;
}

export type StatusKind =
  'registered' | 'filed' | 'response' | 'removed' | 'reposted' | 'checked' | 'timestamped' | 'withdrawn';

export interface CaseSummary {
  case_id: string;
  url: string;
  registered_at: string;
  latest_kind: StatusKind;
  last_checked: string | null;
  priority: boolean;
  unconfirmed: boolean;
  withdrawn: boolean;
  timestamp_pending: boolean;
}

export interface DomainSummary {
  host: string;
  count: number;
  first_registered: string;
  last_checked: string | null;
  priority: boolean;
  unconfirmed: boolean;
  cases: CaseSummary[];
}

export interface HomeSummary {
  recent_works: Record<string, unknown>[];
  sessions_in_progress: SessionBrief[];
  cases: DomainSummary[];
  unread_notices: number;
  pending_timestamps: number;
  last_backup_at: string | null;
  last_exit_was_clean: boolean;
}

export interface PhotoProbe {
  path: string;
  ok: boolean;
  width: number;
  height: number;
  format: string | null;
  bytes: number;
  taken_at: string | null;
  sha256: string | null;
  existing: string;
  blocked: boolean;
  error: string | null;
}

export type Purpose = 'sns' | 'delivery' | 'both';
export type PresetId =
  'X' | 'Instagram' | 'Weibo' | 'Xiaohongshu' | 'Pixiv' | 'Patreon' | 'Delivery' | { Custom: string };

export interface Party {
  handle: string;
  notice_code: string;
}

export interface CreateSessionInput {
  name: string;
  photos: string[];
  template_id: string;
  purpose: Purpose;
  shoot: string | null;
  id_in_filename: boolean;
  presets: PresetId[];
  coholder: Party | null;
  grant_id: string | null;
  dest: string | null;
}

export interface SessionView {
  id: string;
  name: string;
  stage: Stage;
  photo_count: number;
  presets: PresetId[];
  rights: string | null;
  template_id: string;
  template_version: number;
  template_newer: boolean;
}

export type PhotoStatus = 'auto' | 'edited' | 'needs-fix' | 'reposition' | 'unreadable';

export interface SnapshotRow {
  index: number;
  name: string;
  status: PhotoStatus;
  exported: PresetId[];
}

export interface SessionSnapshot {
  schema: string;
  photos: SnapshotRow[];
}

export interface ScopeOption {
  id: string;
  deed: string[];
  cannot: string[];
}

export interface ScopeOptions {
  bases: ScopeOption[];
  addons: ScopeOption[];
  countries: string[];
  current_countries: string[];
}

export interface ExportFailureView {
  session: string;
  photo: number;
  preset: string;
  stage: string;
  number: string;
}

export interface ExportResult {
  exported: [number, string, string][];
  failures: ExportFailureView[];
  pending_timestamps: number;
  output_dirs: string[];
  running: boolean;
}

export interface PrecheckView {
  issues: string[];
  stop20: boolean;
  grant_revoked: boolean;
  can_start: boolean;
}

export interface Template {
  schema: string;
  id: string;
  name: string;
  version: number;
  created_at: string;
  updated_at: string;
  delivery_too: boolean;
  blocks: Block[];
  assets: { sha256: string; kind: 'image' | 'font'; name?: string | null }[];
}

export type Anchor =
  'top-left' | 'top' | 'top-right' | 'left' | 'center' | 'right' | 'bottom-left' | 'bottom' | 'bottom-right';

export const ANCHORS: readonly Anchor[] = [
  'top-left',
  'top',
  'top-right',
  'left',
  'center',
  'right',
  'bottom-left',
  'bottom',
  'bottom-right',
];

export interface Color {
  r: number;
  g: number;
  b: number;
}
export type ColorSpec = { Fixed: Color } | 'Auto';

export interface TextStyle {
  fonts: { name: string; sha256?: string | null }[];
  weight?: number | null;
  size_ratio: number;
  color: ColorSpec;
  align: 'start' | 'center' | 'end';
  line_height: number;
  letter_spacing: number;
  outline?: { width: number; color?: Color | null } | null;
  shadow?: { angle: number; distance: number; blur: number; color: Color; opacity: number } | null;
  plate?: { color: Color; opacity: number; radius: number; padding: number } | null;
  direction: 'horizontal' | 'vertical';
  tcy: boolean;
  rotation: number;
  opacity: number;
}

export type LayerKind =
  | {
      kind: 'text';
      content: string;
      style: TextStyle;
      date_format: 'iso' | 'ja' | 'en';
      account_url?: string | null;
    }
  | {
      kind: 'image';
      asset: string;
      width: number;
      recolor: 'none' | 'white' | 'black' | 'auto' | { color: Color };
    };

export type Layer = {
  id: string;
  name: string;
  visible: boolean;
  locked: boolean;
  opacity: number;
  offset: [number, number];
  rotation: number;
} & LayerKind;

export interface Block {
  id: string;
  name: string;
  anchor: Anchor;
  inset: [number, number];
  rotation: number;
  auto_place: boolean;
  placement: 'single' | 'tile';
  tile?: { pattern: 'grid' | 'diagonal'; angle: number; spacing: [number, number]; opacity: number } | null;
  layers: Layer[];
  scale: number;
}

export type EditTarget =
  { kind: 'template'; id: string } | { kind: 'session'; id: string; photo: number | null };

export interface PreviewOut {
  photo_preview: string | null;
  /** (まとまりの番号, x, y, 幅, 高さ)。表示の座標。 */
  blocks: [string, number, number, number, number][];
  issues: string[];
}

export interface HistoryStep {
  seq: number;
  at: string;
  label: string;
}

export interface NoticeItem {
  id: string;
  kind: string;
  key: string;
  date: string | null;
  number: string | null;
  detail: unknown;
  read: boolean;
}

export interface SettingView {
  key: string;
  value: unknown;
  is_default: boolean;
  device_scoped: boolean;
}

export interface QrView {
  url: string;
  svg: string;
}

export interface TsaAccount {
  id: string;
  name: string;
  url: string;
}

export interface Device {
  id: string;
  node: string;
  name: string;
  linked_at: string;
  last_synced: string | null;
}

export interface Peer {
  id: string;
  notice_code: string;
  root_sha256: string;
  root_cert: string;
  name: string;
  state: 'pending' | 'confirmed';
  confirmed_at: string | null;
  devices: { id: string; node: string }[];
}

export interface Feedback {
  to: string;
  subject: string;
  body: string;
  mailto: string | null;
  privacy_key: string;
}

export interface CrashReportView {
  id: string;
  dir: string;
  app_version: string;
  os: string;
  error_number: string | null;
  last_operation: string;
}

export interface About {
  app_version: string;
  identifier: string;
  code_signer: string | null;
  reference_version: number;
  notice_code: string | null;
  keys: string[];
}

export interface RetentionNotice {
  last_backup_at: string | null;
  backup_recommended: boolean;
  retention_keys: string[];
  filed_cases: number;
  confirm_word: string;
}

export interface WipeReport {
  announced_to: string[];
  keys_wiped: boolean;
  removed: string[];
  failed: [string, string][];
}

export interface IdentityStatus {
  handle: string;
  notice_code: string;
  role: string;
  accounts: string[];
  signing_serial: string;
  expiry: string;
  epoch: { schema: string; first_timestamp_date: string | null; root_created_at: string } | null;
  past_roots: PastRoot[];
}

export interface PastRoot {
  schema: string;
  cert: string;
  notice_code: string;
  period_start: string;
  period_end: string;
  reason: RotateReason;
  suspected_leak: boolean;
  unverifiable: boolean;
}

export type RotateReason = 'twenty_years' | 'lost_without_backup' | 'suspected_leak';

export interface Change {
  at: string;
  field: string;
  before: unknown;
  after: unknown;
  cert_serial: string;
}

export type Standing = 'copyright_holder' | 'subject' | 'agent';
export type MatchLevel = 'watermark' | 'pdq_near' | 'pdq_similar' | 'iscc' | 'other_owner' | 'unconfirmed';

export interface Hint {
  url_normalized: string;
  url_as_entered: string;
  host_unicode: string;
  mixed_script: boolean;
  platform: string | null;
  same_domain: number;
  same_url: number;
  ip_visible: boolean;
}

export interface WorkRef {
  work_id: string;
  original_sha256: string;
  level: MatchLevel;
  pdq_distance?: number | null;
  created_at: string;
}

export interface MatchResult {
  level: MatchLevel;
  work_refs: WorkRef[];
  groups: unknown[];
  watermark_id?: string | null;
  pdq: string;
  iscc: string;
  width: number;
  height: number;
}

export type CommercialKind =
  'paid_distribution' | 'advertising' | 'merchandise' | 'ai_training' | 'none_or_unknown';

export interface UserNotes {
  account?: string | null;
  posted_at_shown?: string | null;
  counts?: string | null;
  commercial: CommercialKind[];
  other_posts: string[];
  free_text?: string | null;
}

export type TsaChoice = 'free' | { paid: string };

export interface CaseInput {
  url: string;
  image?: { file: string } | { url: string } | null;
  screenshots: string[];
  wacz?: string | null;
  capture_page: boolean;
  notes: UserNotes;
  tsa: TsaChoice;
  screen_opened_at: string;
}

export interface RegisterResult {
  case: CaseRecord;
  seq: number;
  timestamp_pending: boolean;
  date_confirm_needed: boolean;
}

export interface CaseRecord {
  schema: string;
  case_id: string;
  source: string;
  url: string;
  url_normalized: string;
  host: string;
  final_url?: string | null;
  platform?: string | null;
  fetch_outcome: 'ok' | 'gone' | 'login_redirect' | 'unreachable' | 'too_large' | 'not_fetched';
  page_capture_declined: boolean;
  match_level: MatchLevel;
  work_refs: WorkRef[];
  evidence: EvidenceRec[];
  whois?: Record<string, unknown> | null;
  user_notes: UserNotes;
  rights_ref?: { work_id: string; scope_id: string; scope_version: number; ref_version: number } | null;
  violations: unknown[];
  signer: { cert_serial: string; notice_code: string };
  collection: unknown;
  icp?: string | null;
}

export interface EvidenceRec {
  original_name: string;
  kind: string;
  sha256: string;
  size: number;
  provenance: unknown;
  taken_at?: string | null;
  truncated: boolean;
}

export interface StatusRow {
  schema: string;
  kind: StatusKind;
  at: string;
  filing?: {
    venue: string;
    method: 'form' | 'email';
    sent_at: string;
    receipt_no?: string | null;
    standing: Standing;
  } | null;
  response?: { responded_at: string; result: string; memo?: string | null } | null;
  check?: { outcome: string; http_status?: number | null; has_images: boolean; truncated: boolean } | null;
  timestamps: { tsa_id: string; gen_time: string }[];
  reason?: 'mistaken' | 'already_licensed' | 'other' | null;
  memo?: string | null;
}

export interface CaseView {
  case: CaseRecord;
  seq: number;
  device: string;
  status: { row: StatusRow; device: string; seq: number }[];
  withdrawn: boolean;
  timestamp_pending: boolean;
  last_checked: string | null;
  latest_kind: StatusKind;
  chain_broken: boolean;
}

export interface Text3 {
  ja: string;
  zh: string;
  en: string;
}

export interface DeadlineDue {
  id: string;
  due: string;
  trigger: 'filed' | 'counter_notice' | 'response';
  country: string;
  days: number;
  unit: string;
  basis: string;
  text: Text3;
  overdue_advice_key: string;
}

export interface CaseDetail {
  view: CaseView;
  deadlines: DeadlineDue[];
  evidence_size: number;
}

export interface StatusInput {
  kind: 'response' | 'removed' | 'reposted';
  responded_at?: string | null;
  result?: string | null;
  memo?: string | null;
}

export interface Venue {
  id: string;
  name: Text3;
  kind: 'platform' | 'cdn' | 'hosting' | 'generic';
  notice: 'copyright' | 'portrait';
  country: string | null;
  method: { web_form: string } | { email: string } | 'app' | 'none';
  jp_article22: boolean;
  note?: string | null;
  sources: string[];
}

export type OperatorStep =
  | {
      show_whois: {
        ips: string[];
        countries: string[];
        orgs: string[];
        abuse_contacts: string[];
        registrar: string | null;
      };
    }
  | { cdn: { venues: Venue[] } }
  | { icp: { number: string } }
  | 'give_up';

export interface GuidanceOptions {
  venues: Venue[];
  operator_steps: OperatorStep[];
  standing_choices: Standing[];
}

export interface DraftRequest {
  case_id: string | null;
  venue_id: string;
  standing: Standing;
  user_fields: Record<string, string>;
  consented: boolean;
}

export interface DraftField {
  name: string;
  kind: 'text' | { choice: string[] };
  required: boolean;
}

export interface Draft {
  text: string;
  translation: string;
  warnings: unknown[];
  consent_texts: string[];
  user_fields: DraftField[];
  attachments: string[];
  redacted_copy: string;
  template_kind: string;
  template_version: string;
  lang: string;
}

export interface DraftView {
  draft: Draft | null;
  consent_texts: string[];
  attachments: string[];
}

export interface FilingInput {
  case_id: string;
  venue: string;
  method: 'form' | 'email';
  sent_at: string | null;
  receipt_no: string | null;
  standing: Standing;
  filing_copy: string | null;
}

export interface Law {
  country: string;
  area: string;
  L: string;
  summary: Text3;
  note: Text3 | null;
  url: string;
  official: boolean;
  checked_at: string;
}

export interface References {
  laws: Law[];
  further_steps: {
    id: string;
    country: string;
    basis: string;
    summary_key: string;
    note_key: string | null;
  }[];
}

export interface GrantParty {
  handle: string;
  signing_cert: string;
  root_cert: string;
  notice_code: string;
  role?: Role | null;
}

export interface Term {
  start: string;
  end: string;
}

export interface GrantScope {
  all: boolean;
  shoots: string[];
  period?: Term | null;
}

export interface GrantDocument {
  schema: string;
  kind: string;
  id: string;
  issuer: GrantParty;
  co_party?: GrantParty | null;
  counterparty?: Party | null;
  target_id?: string | null;
  scope?: GrantScope | null;
  term?: Term | null;
  effective_date?: string | null;
  text: string;
  created_at: string;
  renews?: string | null;
  signatures: unknown[];
}

export interface GrantInput {
  to: Party;
  scope: GrantScope;
  term: Term | null;
  text: string;
  renews: string | null;
}

export interface ContactQr {
  url: string;
  svg: string;
}

export interface Inspection {
  existing: 'None' | 'OwnRoot' | 'ToolOnly' | 'KnownParty' | 'Stranger' | 'Tampered';
  validation_codes: [string, boolean][];
  state: string | null;
  signer: {
    handle: string;
    accounts: string[];
    serial: string;
    time: string | null;
    root_sha256: string | null;
  } | null;
  expected_notice_code: string | null;
  own_root: [string, string] | null;
  ingredients: {
    title: string;
    relationship: string;
    has_identity: boolean;
    signer_root_sha256: string | null;
  }[];
  watermark_id: string | null;
  pdq: string | null;
  similar_handle: boolean;
  has_identity_assertion: boolean;
  soft_binding_value: string | null;
}

export interface FolderVerify {
  images: string[];
  matched: string[];
  mismatched: string[];
  missing: string[];
  extra: string[];
  errata: string | null;
}

export interface Clues {
  watermark_id: string | null;
  watermark_in_works: boolean;
  soft_binding_mismatch: boolean | null;
  work_timestamp: string | null;
  image_signature_time: string | null;
  ingredients_with_own_signature: boolean;
  original_sha256: string | null;
  pdq_distance: number | null;
  signer_handle: string | null;
  signer_accounts: string[];
  expected_notice_code: string | null;
  own_notice_code: string | null;
  existing: string;
}

export interface PendingCorrection {
  work_id: string;
  file: string;
  since: number;
}

export interface Published {
  url: string;
  platform?: string | null;
  posted_on?: string | null;
}

export interface Changed {
  field: string;
  before: unknown;
  after: unknown;
}

export interface KitReport {
  root: string;
  dist_files: string[];
  reference_files: number;
  sums: string;
}

export interface Staged {
  version: string;
  path: string;
  sha256: string;
  signature: string;
  verified: boolean;
}

export type Arg = { Text: string } | { Number: number };

/** B-294 の知らせ（app-client の `Event`。`kind` の付いた serde）。 */
export type AppEvent =
  | { kind: 'progress'; op: string; done: number; total: number; eta_secs: number | null }
  | { kind: 'notice'; key: string; number: string | null; args: Arg[] }
  | { kind: 'save_state'; session: string; saved_at: string; ok: boolean }
  | { kind: 'update_ready'; version: string }
  | { kind: 'startup_prompt'; prompt: 'passphrase' }
  | { kind: 'dropped_files'; paths: string[]; screen: string | null }
  | {
      kind: 'peer_event';
      peer:
        | 'inbound_document'
        | 'inbound_template'
        | 'contact_pending'
        | 'linked'
        | 'removed'
        | 'bundle_offered'
        | 'synced';
      detail: unknown;
    };

export const EVENT_NAMES = [
  'progress',
  'notice',
  'save_state',
  'update_ready',
  'startup_prompt',
  'dropped_files',
  'peer_event',
] as const;
export type EventName = (typeof EVENT_NAMES)[number];
