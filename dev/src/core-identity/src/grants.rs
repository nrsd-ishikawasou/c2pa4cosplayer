// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-088：承認書・取り消し書・共同の権利の書面（第2章 5.1〜5.4）。

use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::PathBuf;

use core_common::error::Event;
use core_common::hash;
use core_common::ids::NoticeCode;
use core_store::jws::CertDer;
use serde_json::{json, Value};
use time::format_description::well_known::{Iso8601, Rfc3339};
use time::{Date, Duration, OffsetDateTime};
use unicode_normalization::UnicodeNormalization;

use crate::aut;
use crate::identity::IdentityStore;
use crate::validator::Role;

pub(crate) const SCHEMA_GRANT: &str = "nrsd.grant/1";
pub(crate) const SCHEMA_APPROVAL: &str = "nrsd.approval/1";
pub(crate) const DEFAULT_TERM_DAYS: i64 = 90;
pub(crate) const RENEW_BEFORE_DAYS: i64 = 30;
pub(crate) const TEXT_MAX_CHARS: usize = 500;
pub(crate) const FILE_EXT: &str = "nrsdgrant";

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum GrantKind {
    Grant,
    Revoke,
    CoRights,
}

/// 発行者（共同の権利の書面は2人）。
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct GrantParty {
    pub handle: String,
    /// DER の base64。
    pub signing_cert: String,
    pub root_cert: String,
    pub notice_code: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<Role>,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Counterparty {
    pub handle: String,
    pub notice_code: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Scope {
    pub all: bool,
    #[serde(default)]
    pub shoots: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub period: Option<Term>,
}

/// `YYYY-MM-DD`、両端を含む暦の日。
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Term {
    pub start: String,
    pub end: String,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Document {
    pub schema: String,
    pub kind: GrantKind,
    pub id: String,
    pub issuer: GrantParty,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub co_party: Option<GrantParty>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub counterparty: Option<Counterparty>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<Scope>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub term: Option<Term>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effective_date: Option<String>,
    pub text: String,
    pub created_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub renews: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "specta", specta(type = Vec<core_common::specta::Unknown>))]
    pub signatures: Vec<Value>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum ImportResult {
    Imported(Document),
    /// あなた宛てではない（AUT-008）。
    NotForMe,
    /// 形式・署名・告知コード（AUT-005〜007）。
    Invalid(Event),
    /// 取り込んだが期限の外（AUT-009）。
    OutOfTerm(Document),
    /// 漏れの疑いの印のある古いコード宛て（利用者が確かめる）。
    SuspectedLeakCode(Document),
}

fn b64(b: &[u8]) -> String {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD.encode(b)
}
fn unb64(s: &str) -> Result<Vec<u8>, Event> {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD
        .decode(s)
        .map_err(|_| aut(5))
}
fn date(s: &str) -> Result<Date, Event> {
    Date::parse(s, &Iso8601::DATE).map_err(|_| aut(5))
}
fn fmt_date(d: Date) -> String {
    d.format(&Iso8601::DATE).unwrap()
}
/// 写真の撮影日（第2章 5.3：EXIF の日付。時差なし）。EXIF の `YYYY:MM:DD HH:MM:SS` と作業の `YYYY-MM-DD` の
/// どちらも先頭10字で読む。字の境で切れない・読めない（EXIF の `0000:00:00` も）は `None`（段1設計 決め30）。
pub fn shot_day(s: &str) -> Option<Date> {
    let head = s.get(..10)?.replace(':', "-");
    date(&head).ok()
}
/// 書類のファイルの名（第2章 5.3 の `<kind>-<id>.nrsdgrant`。置き場も app-client の書き出しもこれを使う。決め31）。
pub fn file_name(doc: &Document) -> String {
    format!("{}-{}.{FILE_EXT}", kind_name(doc.kind), doc.id)
}
/// 承認書の今日（端末の地方時の暦の日。第2章 5.3。既定の期限の始まり、更新の30日前、撮影日の無い写真の代わりの日）。
fn grant_today() -> Date {
    core_common::clock::local_today()
}
/// 撮影の名前の比べ方（第2章 5.3）：NFC、前後の空白、大文字小文字を区別しない。
pub(crate) fn shoot_key(s: &str) -> String {
    s.nfc().collect::<String>().trim().to_lowercase()
}

pub struct Grants<'a> {
    store: &'a IdentityStore,
}

impl<'a> Grants<'a> {
    pub fn new(store: &'a IdentityStore) -> Grants<'a> {
        Grants { store }
    }
    fn docs_dir(&self) -> PathBuf {
        self.store
            .chain()
            .paths()
            .data_dir()
            .join("approvals")
            .join("docs")
    }
    fn approvals_stream(&self) -> Result<String, Event> {
        Ok(format!(
            "approvals/{}",
            self.store.signer().keystore.device_id()?.display()
        ))
    }
    fn me(&self) -> Result<GrantParty, Event> {
        let id = self.store.current().ok_or_else(|| aut(2))?;
        Ok(GrantParty {
            handle: id.handle,
            signing_cert: b64(&id.signing_cert),
            root_cert: b64(&id.root_cert),
            notice_code: id.notice_code.display(),
            role: Some(id.role),
        })
    }
    fn now(&self) -> OffsetDateTime {
        core_common::clock::now().replace_nanosecond(0).unwrap()
    }
    fn sign(&self, mut doc: Document) -> Result<Document, Event> {
        let v = serde_json::to_value(&doc).map_err(|_| aut(5))?;
        let signed = self.store.chain().sign_embedded(v)?;
        doc.signatures = signed
            .get("signatures")
            .and_then(|s| s.as_array())
            .cloned()
            .unwrap_or_default();
        Ok(doc)
    }
    fn validate(&self, doc: &Document) -> Result<(), Event> {
        if doc.text.chars().count() > TEXT_MAX_CHARS {
            return Err(aut(5));
        }
        let v = serde_json::to_value(doc).map_err(|_| aut(5))?;
        self.store.chain().schema().validate(SCHEMA_GRANT, &v)
    }
    /// 書類を置く（記録の書き口。段1設計 決め13）。読み取り専用は STO-013、書けなければ STO-006。
    fn save(&self, doc: &Document) -> Result<PathBuf, Event> {
        let p = self.docs_dir().join(file_name(doc));
        self.store.write_rec(&p, SCHEMA_GRANT, doc)?;
        Ok(p)
    }

    /// 承認書（第2章 5.1、5.3）。期限の既定90日、文は500文字まで。
    pub fn create_grant(
        &self,
        to: &Counterparty,
        scope: Scope,
        term: Option<Term>,
        text: &str,
        renews: Option<&str>,
    ) -> Result<Document, Event> {
        let today = grant_today();
        let term = term.unwrap_or(Term {
            start: fmt_date(today),
            end: fmt_date(today + Duration::days(DEFAULT_TERM_DAYS)),
        });
        date(&term.start)?;
        date(&term.end)?;
        let doc = Document {
            schema: SCHEMA_GRANT.to_string(),
            kind: GrantKind::Grant,
            id: uuid::Uuid::now_v7().to_string(),
            issuer: self.me()?,
            co_party: None,
            counterparty: Some(to.clone()),
            target_id: None,
            scope: Some(scope),
            term: Some(term),
            effective_date: None,
            text: text.to_string(),
            created_at: self.now().format(&Rfc3339).unwrap(),
            renews: renews.map(str::to_string),
            signatures: Vec::new(),
        };
        self.validate(&doc)?;
        let doc = self.sign(doc)?;
        self.save(&doc)?;
        Ok(doc)
    }

    /// 取り消し書。対象は承認書か共同の権利の書面の `id`。
    pub fn create_revoke(&self, target_id: &str, reason: &str) -> Result<Document, Event> {
        let doc = Document {
            schema: SCHEMA_GRANT.to_string(),
            kind: GrantKind::Revoke,
            id: uuid::Uuid::now_v7().to_string(),
            issuer: self.me()?,
            co_party: None,
            counterparty: None,
            target_id: Some(target_id.to_string()),
            scope: None,
            term: None,
            // 効力の日は暦の日（端末の地方時。第2章 5.3、第1章 10.7。段1設計 決め32）
            effective_date: Some(fmt_date(grant_today())),
            text: reason.to_string(),
            created_at: self.now().format(&Rfc3339).unwrap(),
            renews: None,
            signatures: Vec::new(),
        };
        self.validate(&doc)?;
        let doc = self.sign(doc)?;
        self.save(&doc)?;
        Ok(doc)
    }

    /// 共同の権利の書面の下書き（一方が作って署名）。
    pub fn co_rights_draft(
        &self,
        other: &GrantParty,
        scope: Scope,
        term: Option<Term>,
        text: &str,
    ) -> Result<Document, Event> {
        let doc = Document {
            schema: SCHEMA_GRANT.to_string(),
            kind: GrantKind::CoRights,
            id: uuid::Uuid::now_v7().to_string(),
            issuer: self.me()?,
            co_party: Some(other.clone()),
            counterparty: None,
            target_id: None,
            scope: Some(scope),
            term,
            effective_date: None,
            text: text.to_string(),
            created_at: self.now().format(&Rfc3339).unwrap(),
            renews: None,
            signatures: Vec::new(),
        };
        self.validate(&doc)?;
        self.sign(doc)
    }

    /// 相手が中身を確かめて2つ目の署名を加える。下書きの2人目が自分（個人のルートと告知コード）でなければ AUT-008。本文は変えない（1つ目の署名が本文に掛かっている）。
    pub fn co_rights_countersign(&self, doc: &Document) -> Result<Document, Event> {
        let me = self.me()?;
        let names_me = doc
            .co_party
            .as_ref()
            .map(|p| {
                p.notice_code == me.notice_code && same_party_root(&p.root_cert, &me.root_cert)
            })
            .unwrap_or(false);
        if doc.kind != GrantKind::CoRights || !names_me {
            return Err(aut(8));
        }
        self.verify_signatures(doc)?;
        let signed = self.sign(doc.clone())?;
        self.save(&signed)?;
        Ok(signed)
    }

    fn verify_signatures(&self, doc: &Document) -> Result<(), Event> {
        let v = serde_json::to_value(doc).map_err(|_| aut(5))?;
        self.store
            .chain()
            .verify_embedded(&v)
            .map(|_| ())
            .map_err(|_| aut(6))
    }

    /// 第2章 5.4 の5つの確かめ。結果を `approvals/<端末>` に記録する。
    pub fn import(&self, bytes: &[u8]) -> Result<ImportResult, Event> {
        let v: Value = match serde_json::from_slice(bytes) {
            Ok(v) => v,
            Err(_) => return Ok(ImportResult::Invalid(aut(5))),
        };
        if self
            .store
            .chain()
            .schema()
            .validate(SCHEMA_GRANT, &v)
            .is_err()
        {
            return Ok(ImportResult::Invalid(aut(5)));
        }
        let doc: Document = match serde_json::from_value(v.clone()) {
            Ok(d) => d,
            Err(_) => return Ok(ImportResult::Invalid(aut(5))),
        };
        if self.verify_signatures(&doc).is_err() {
            return self
                .record(&doc, "invalid_signature", false)
                .map(|_| ImportResult::Invalid(aut(6)));
        }
        // 告知コード：発行者（と2人目）の個人のルートから計算して一致
        for p in std::iter::once(&doc.issuer).chain(doc.co_party.iter()) {
            let root = unb64(&p.root_cert)?;
            let spki = core_store::jws::spki_der_of(&root).map_err(|_| aut(7))?;
            if NoticeCode::from_spki_der(&spki).display() != p.notice_code {
                return self
                    .record(&doc, "notice_code_mismatch", false)
                    .map(|_| ImportResult::Invalid(aut(7)));
            }
        }
        // 相手
        let mine = self.store.own_notice_codes();
        let is_mine = |code: &str| {
            mine.iter()
                .find(|(c, _)| c.display() == code)
                .map(|(_, leak)| *leak)
        };
        let leak_flag = match doc.kind {
            GrantKind::Grant => match doc
                .counterparty
                .as_ref()
                .and_then(|c| is_mine(&c.notice_code))
            {
                Some(l) => l,
                None => {
                    return self
                        .record(&doc, "not_for_me", false)
                        .map(|_| ImportResult::NotForMe)
                }
            },
            GrantKind::Revoke => {
                let target = doc.target_id.as_deref().and_then(|t| self.by_id(t));
                match target {
                    // 取り消せるのは元の書類の発行者か2人目（同じ鍵。延ばした後の証明書でも同じ人。段1設計 決め23）
                    Some(t)
                        if same_party_root(&t.issuer.root_cert, &doc.issuer.root_cert)
                            || t.co_party
                                .as_ref()
                                .map(|p| same_party_root(&p.root_cert, &doc.issuer.root_cert))
                                .unwrap_or(false) =>
                    {
                        false
                    }
                    _ => {
                        return self
                            .record(&doc, "not_for_me", false)
                            .map(|_| ImportResult::NotForMe)
                    }
                }
            }
            GrantKind::CoRights => {
                let a = is_mine(&doc.issuer.notice_code);
                let b = doc.co_party.as_ref().and_then(|p| is_mine(&p.notice_code));
                match a.or(b) {
                    Some(l) => l,
                    None => {
                        return self
                            .record(&doc, "not_for_me", false)
                            .map(|_| ImportResult::NotForMe)
                    }
                }
            }
        };
        let out_of_term = doc
            .term
            .as_ref()
            // 期限は作った時と同じ承認書の今日（地方時の暦の日）で見る。協定世界時の日で見ると、日本時間の朝に
            // 作った承認書が作った直後に期限の前になる（段1設計 決め32）
            .map(|t| !self.in_term(t, grant_today()))
            .unwrap_or(false);
        self.save(&doc)?;
        self.record(&doc, "imported", out_of_term)?;
        if leak_flag {
            return Ok(ImportResult::SuspectedLeakCode(doc));
        }
        if out_of_term {
            return Ok(ImportResult::OutOfTerm(doc));
        }
        Ok(ImportResult::Imported(doc))
    }

    fn record(&self, doc: &Document, result: &str, out_of_term: bool) -> Result<(), Event> {
        let row = json!({
            "schema": SCHEMA_APPROVAL,
            "doc_id": doc.id,
            "kind": doc.kind,
            "imported_at": self.now().format(&Rfc3339).unwrap(),
            "result": result,
            "out_of_term": out_of_term,
        });
        self.store
            .chain()
            .append(&self.approvals_stream()?, row)
            .map(|_| ())
    }

    fn in_term(&self, t: &Term, day: Date) -> bool {
        match (date(&t.start), date(&t.end)) {
            (Ok(s), Ok(e)) => s <= day && day <= e,
            _ => false,
        }
    }

    /// 書類のファイル（拡張子 `.nrsdgrant`。`.bad` に退けた物は入らない）。
    fn doc_paths(&self) -> Vec<PathBuf> {
        let Ok(rd) = std::fs::read_dir(self.docs_dir()) else {
            return Vec::new();
        };
        rd.flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == FILE_EXT))
            .collect()
    }
    /// 取り込んだ・作った書類（記録の読み口。読めない物は core-store が `.bad` に退ける）。
    pub fn list(&self) -> Vec<Document> {
        let mut v: Vec<Document> = self
            .doc_paths()
            .iter()
            .filter_map(|p| self.store.read_rec(p, SCHEMA_GRANT))
            .collect();
        v.sort_by(|a, b| a.created_at.cmp(&b.created_at));
        v
    }
    pub fn by_id(&self, id: &str) -> Option<Document> {
        self.list().into_iter().find(|d| d.id == id)
    }
    /// マニフェストに載せる承認書のハッシュ（ファイルの SHA-256。core-common の B-003）から引く。
    pub fn by_hash(&self, sha256_hex: &str) -> Option<Document> {
        self.doc_paths().into_iter().find_map(|p| {
            let bytes = std::fs::read(&p).ok()?;
            if hash::hex(&hash::sha256(&bytes)) != sha256_hex {
                return None;
            }
            self.store.read_rec(&p, SCHEMA_GRANT)
        })
    }
    /// 書類のファイルのバイト（`by_hash` が SHA-256 を取るのと同じ物）。書き出しがマニフェストに要旨のハッシュを載せ、
    /// 承認書を素材として添えるのに使う（第2章 5.1。core-sign の段1設計 決め23）。
    pub fn bytes_of(&self, id: &str) -> Option<Vec<u8>> {
        self.doc_paths().into_iter().find_map(|p| {
            let d = self.store.read_rec::<Document>(&p, SCHEMA_GRANT)?;
            (d.id == id).then(|| std::fs::read(&p).ok()).flatten()
        })
    }
    pub fn is_revoked(&self, grant_id: &str) -> bool {
        revoked_ids(&self.list()).contains(grant_id)
    }
    /// 期限の30日前に入った承認書（自分が発行したもの）。一覧は1度だけ読む（段2設計の内側14）。
    pub fn renewals_due(&self) -> Vec<Document> {
        let today = grant_today();
        let me = self
            .store
            .current()
            .map(|i| i.notice_code.display())
            .unwrap_or_default();
        let all = self.list();
        let revoked = revoked_ids(&all);
        let renewed: HashSet<&str> = all.iter().filter_map(|n| n.renews.as_deref()).collect();
        all.iter()
            .filter(|d| {
                d.kind == GrantKind::Grant
                    && d.issuer.notice_code == me
                    && !revoked.contains(d.id.as_str())
                    && !renewed.contains(d.id.as_str())
            })
            .filter(|d| {
                d.term
                    .as_ref()
                    .and_then(|t| date(&t.end).ok())
                    .map(|end| end - Duration::days(RENEW_BEFORE_DAYS) <= today && today <= end)
                    .unwrap_or(false)
            })
            .cloned()
            .collect()
    }
    /// 1つの承認書を利用者の操作で更新する（第2章 5.1。段1設計 決め31）：相手・範囲・条件の文は前の物、期限は前の終わりの
    /// 次の日から既定の日数、`renews` に前の `id`。期限の30日前の自分の物（`renewals_due`）でなければ AUT-017。
    /// 本人の確かめは呼ぶ側（app-client の書類の作成。第2章 7.4）。
    pub fn renew(&self, id: &str) -> Result<Document, Event> {
        let d = self
            .renewals_due()
            .into_iter()
            .find(|d| d.id == id)
            .ok_or_else(|| aut(17))?;
        let (Some(to), Some(scope), Some(term)) = (d.counterparty, d.scope, d.term) else {
            return Err(aut(17));
        };
        let old_end = date(&term.end)?;
        let new_term = Term {
            start: fmt_date(old_end + Duration::days(1)),
            end: fmt_date(old_end + Duration::days(1 + DEFAULT_TERM_DAYS)),
        };
        self.create_grant(&to, scope, Some(new_term), &d.text, Some(&d.id))
    }
    /// 承認書の種類・発行者の個人のルート（指紋の16進。core-store の `root_fingerprint`。同じ鍵で延ばした証明書も同じ。
    /// 段1設計 決め23）・期限・範囲（撮影の名前・期間）が合うか。取り消しは見ない（段1設計 決め30）。
    fn matches(&self, d: &Document, issuer_root_sha256: &str, key: &str, day: Date) -> bool {
        if d.kind != GrantKind::Grant {
            return false;
        }
        let issuer_ok = unb64(&d.issuer.root_cert)
            .ok()
            .and_then(|r| core_store::jws::root_fingerprint(&r).ok())
            .is_some_and(|f| hash::hex(&f) == issuer_root_sha256);
        let term_ok = d
            .term
            .as_ref()
            .map(|t| self.in_term(t, day))
            .unwrap_or(false);
        let scope_ok = match &d.scope {
            None => false,
            Some(s) if s.all => true,
            Some(s) => {
                let shoot_ok = s.shoots.iter().any(|x| shoot_key(x) == key);
                let period_ok = s
                    .period
                    .as_ref()
                    .map(|p| self.in_term(p, day))
                    .unwrap_or(true);
                shoot_ok && period_ok
            }
        };
        issuer_ok && term_ok && scope_ok
    }
    /// 作業の承認書（`id`）が、発行者・撮影の名前・写真の撮影日に合うか（第2章 5.4 の写真ごとの比べ）。撮影日が無ければ
    /// 承認書の今日（書き出しの日）と比べる（第2章 5.3。第13章 H-51）。取り消しは見ない：取り消しは一括の開始の前に
    /// 呼ぶ側が `is_revoked` で見る（途中で届いた取り消しは次の書き出しから効く。第2章 5.4）。
    pub fn fits(
        &self,
        id: &str,
        issuer_root_sha256: &str,
        shoot: &str,
        shot: Option<Date>,
    ) -> bool {
        let day = shot.unwrap_or_else(grant_today);
        self.by_id(id)
            .is_some_and(|d| self.matches(&d, issuer_root_sha256, &shoot_key(shoot), day))
    }
}

/// 取り消し書が対象にした `id`。
fn revoked_ids(all: &[Document]) -> HashSet<String> {
    all.iter()
        .filter(|d| d.kind == GrantKind::Revoke)
        .filter_map(|d| d.target_id.clone())
        .collect()
}

pub(crate) fn kind_name(k: GrantKind) -> &'static str {
    match k {
        GrantKind::Grant => "grant",
        GrantKind::Revoke => "revoke",
        GrantKind::CoRights => "co_rights",
    }
}

/// 書類の発行者の証明書の DER（取り込みの後に素材として添える時）。
/// 書類の2人の個人のルート（base64 の DER）が同じ鍵か（段1設計 決め23。読めなければ偽）。
fn same_party_root(a_b64: &str, b_b64: &str) -> bool {
    match (unb64(a_b64), unb64(b_b64)) {
        (Ok(a), Ok(b)) => core_store::jws::same_root(&a, &b),
        _ => false,
    }
}

pub fn party_certs(p: &GrantParty) -> Result<(CertDer, CertDer), Event> {
    Ok((unb64(&p.signing_cert)?, unb64(&p.root_cert)?))
}
