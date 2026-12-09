// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-006：時刻とずれ（第1章 10.7）。段1設計 2・9・17・20〜22・25、段2設計「2026-12-09 段2設計」。

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use serde_json::Value;
use time::{Duration, OffsetDateTime};

use crate::error::{Category, Event};
use crate::record_check::RecordCheck;
use crate::Rfc3339;

/// 記録の行に入れる値（core-store の Row、第6章 2.4 の clock）。
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ClockStamp {
    #[serde(with = "time::serde::rfc3339")]
    #[cfg_attr(feature = "specta", specta(type = String))]
    pub wall: Rfc3339,
    /// 分かっていた時計のずれ（符号つき。段1設計 18）。
    pub skew: Option<Duration>,
    /// 単調な番号（端末ごとの連番。`state/seq`）。
    #[cfg_attr(feature = "specta", specta(type = crate::specta::Num64))]
    pub mono: u64,
    pub estimated: bool,
    /// 「時計が変わった」印（飛び、ビルドの日時・前回の記録より前。段1設計 2・21）。
    pub jumped: bool,
}

/// ずれで補正した推定の時刻（印つき）。
#[derive(Clone, Debug, PartialEq)]
pub struct Estimated {
    pub at: Rfc3339,
    pub estimated: bool,
}

/// 壁の時計の巻き戻り・飛び（休止を含む単調な時計と比べた差。段1設計 21）。
#[derive(Clone, Debug, PartialEq)]
pub enum Jump {
    Backward(Duration),
    Forward(Duration),
}

/// 時計の異常（第1章 10.7「異常として記録する」。アプリの誤りではないので Fault にしない。段1設計 2）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WallAnomaly {
    BeforeBuild,
    BeforeLastRecord,
}

/// 1回の時刻証明（第3章 4 の TSA に並行）の応答の全部。core-sign が渡す（段1設計 17）。
#[derive(Clone, Debug, PartialEq)]
pub struct Round {
    pub requested_at: Rfc3339,
    pub received_at: Rfc3339,
    pub responses: Vec<TsaTime>,
}

/// 1つの TSA の応答の時刻。`accuracy` は TSTInfo の accuracy（RFC 3161 2.4.2。無ければ None）。
#[derive(Clone, Debug, PartialEq)]
pub struct TsaTime {
    pub tsa: String,
    pub gen_time: Rfc3339,
    pub accuracy: Option<Duration>,
}

/// ずれの推定（第1章 10.7）。選択は `algo.rs`。
pub trait SkewEstimator {
    fn estimate(&self, round: &Round) -> Option<Duration>;
}

/// 休止を含む単調な時計（段1設計 21。`Instant` は休止を数えるかを定めないので使わない）。
/// 読めなければ None（起きないはず。段2設計 M9）。
pub trait MonotonicSource: Send + Sync {
    fn now(&self) -> Option<Duration>;
}

/// OS の休止を含む単調な時計（Linux は CLOCK_BOOTTIME、macOS は CLOCK_MONOTONIC、Windows は QueryInterruptTime）。
pub struct OsMonotonic;

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
compile_error!("配布は Windows・macOS・Linux だけ（第9章）。休止を含む単調な時計をこの OS に足す");

#[cfg(any(target_os = "linux", target_os = "macos"))]
// libc の time_t・c_long の幅は OS と CPU で変わるので、i64 への変換は残す（x86_64 の Linux では同じ型）。
#[allow(clippy::unnecessary_cast)]
fn unix_clock(id: libc::clockid_t) -> Option<Duration> {
    let mut ts = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: `ts` は書ける記憶で、clock_gettime は失敗すれば -1 を返すだけ。
    let r = unsafe { libc::clock_gettime(id, &mut ts) };
    if r != 0 {
        return None;
    }
    Some(Duration::seconds(ts.tv_sec as i64) + Duration::nanoseconds(ts.tv_nsec as i64))
}

impl MonotonicSource for OsMonotonic {
    #[cfg(target_os = "linux")]
    fn now(&self) -> Option<Duration> {
        unix_clock(libc::CLOCK_BOOTTIME)
    }
    #[cfg(target_os = "macos")]
    fn now(&self) -> Option<Duration> {
        // Darwin の CLOCK_MONOTONIC は休止の間も進む（休止で止まるのは CLOCK_UPTIME_RAW）。
        unix_clock(libc::CLOCK_MONOTONIC)
    }
    #[cfg(windows)]
    fn now(&self) -> Option<Duration> {
        let mut t: u64 = 0;
        // SAFETY: QueryInterruptTime は与えた u64 に書くだけ。値は100ナノ秒の単位で休止を含む（Unbiased でない方）。
        unsafe { windows_sys::Win32::System::WindowsProgramming::QueryInterruptTime(&mut t) };
        Some(Duration::nanoseconds((t as i64).saturating_mul(100)))
    }
}

/// 起動の時の報告（段1設計 20・32）。新しい版の `clock.json` は書き換えず、app-client が更新を促す（第1章 8.3）。
/// 古い版は移行（第9章 4.4）が済んでいない印で、その起動の間は書かない。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InitReport {
    pub newer_clock_file: bool,
    pub older_clock_file: bool,
}

/// `state/clock.json` の版1→2の移行の関数（段1設計 32。純粋）。app-client が core-store の
/// `Schema::register_migration("nrsd.clock", 1, 2, ..)` で登録する。版1の標本（`requested_at`・`gen_time`・`tsa`）は
/// 受け取りの時刻を持たず、RFC 5905 の区間（algo の `NtpSelection`）を作れないので、版2の回には移さない。
pub fn migrate_clock_1_to_2(v: Value) -> Result<Value, Event> {
    let bad = || Event::new(Category::STO, 2);
    if v.get("schema").and_then(Value::as_str) != Some("nrsd.clock/1") {
        return Err(bad());
    }
    if !v.get("samples").is_some_and(Value::is_array) {
        return Err(bad());
    }
    // 版の数字は字句で（後で版3にしても、この関数は版2を返す）。
    Ok(serde_json::json!({"schema": "nrsd.clock/2", "rounds": []}))
}

/// `read_file` の結果。
struct FileRead {
    rounds: Vec<RoundRec>,
    /// `clock.json` を書かない（新しい版、古い版、受け口の誤り、読み出しの失敗、退けられなかった）。
    read_only: bool,
    newer: bool,
    older: bool,
}

impl FileRead {
    fn empty(read_only: bool) -> FileRead {
        FileRead {
            rounds: Vec::new(),
            read_only,
            newer: false,
            older: false,
        }
    }
}

const FILE_NAME: &str = "nrsd.clock";
/// `state/clock.json` の形の版（`dev/schemas/nrsd.clock.2.json`）。
pub const CLOCK_FILE_VERSION: u32 = 2;
const ROUNDS_KEEP: usize = 10;
/// RFC 5905 の STEPT（step のしきい値 125 ms）と PHI（周波数の許容 15 ppm）。段1設計 21。
const STEPT: Duration = Duration::milliseconds(125);
const PHI: f64 = 15e-6;

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct ResponseRec {
    tsa: String,
    #[serde(with = "time::serde::rfc3339")]
    gen_time: Rfc3339,
    accuracy_ms: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RoundRec {
    #[serde(with = "time::serde::rfc3339")]
    requested_at: Rfc3339,
    #[serde(with = "time::serde::rfc3339")]
    received_at: Rfc3339,
    responses: Vec<ResponseRec>,
    skew_ms: Option<i64>,
}

#[derive(Debug, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct ClockFile {
    schema: String,
    rounds: Vec<RoundRec>,
}

struct State {
    rounds: Vec<RoundRec>,
    /// 値の有る最新の回のずれ。
    skew: Option<Duration>,
    /// 前回の記録の壁の時刻（毎回の起動で `raise_floor` から受け、起動の間は stamp で進める。段1設計 2）。
    last_wall: Option<Rfc3339>,
    jumped: bool,
    seq: u64,
    /// 知らない新しい版か、受け口の設定の誤りで、`clock.json` を書かない。
    read_only: bool,
    /// 飛びの確かめの基準（前の確かめの壁と単調）。None は単調な時計が読めず止めた（M9）。
    jump_ref: Option<(OffsetDateTime, Duration)>,
    logged_before_build: bool,
    logged_before_last: bool,
}

pub struct Clock {
    state_dir: PathBuf,
    check: Arc<dyn RecordCheck>,
    mono: Box<dyn MonotonicSource>,
    report: InitReport,
    state: Mutex<State>,
}

/// 単調な時計が読めなかった異常検出は起動の間に1回（M9）。
static MONO_FAULT_RAISED: AtomicBool = AtomicBool::new(false);

/// 試験のための進み（秒）。本番は常に 0。L1 の試験は1本ごとに別の実行物なので他へ漏れない（第17稿 2.5）。
static TEST_OFFSET_SECS: AtomicI64 = AtomicI64::new(0);

/// 今の日時（壁の時計＋試験の進み）。全 crate の `now()` はこれを読む（第17稿 2.5）。
pub fn now() -> OffsetDateTime {
    OffsetDateTime::now_utc() + Duration::seconds(TEST_OFFSET_SECS.load(Ordering::Relaxed))
}

/// 試験のために時を進める（累積）。記録の日時・24時間の判定・期限の知らせがこれに従う（T-L1-07）。
/// 本番の殻からは呼べない（feature test-support。段1設計 25）。
#[cfg(any(test, feature = "test-support"))]
pub fn advance_for_test(by: Duration) {
    TEST_OFFSET_SECS.fetch_add(by.whole_seconds(), Ordering::Relaxed);
}

/// ビルドの日時（build.rs が SOURCE_DATE_EPOCH、無ければビルドの時刻で埋める）。
pub fn build_time() -> OffsetDateTime {
    let secs: i64 = env!("BUILD_TIME_UNIX").parse().expect("BUILD_TIME_UNIX");
    OffsetDateTime::from_unix_timestamp(secs).expect("BUILD_TIME_UNIX の範囲")
}

/// ビルドの日時より前、前回の記録より前（第1章 10.7）。
pub(crate) fn wall_anomaly(
    wall: Rfc3339,
    last_wall: Option<Rfc3339>,
    build: Rfc3339,
) -> Option<WallAnomaly> {
    if wall < build {
        Some(WallAnomaly::BeforeBuild)
    } else if last_wall.is_some_and(|l| wall < l) {
        Some(WallAnomaly::BeforeLastRecord)
    } else {
        None
    }
}

fn mono_fault_once() {
    if !MONO_FAULT_RAISED.swap(true, Ordering::Relaxed) {
        crate::fault_here!(Category::STO, "休止を含む単調な時計が読めない").raise();
    }
}

fn latest_skew(rounds: &[RoundRec]) -> Option<Duration> {
    rounds
        .iter()
        .rev()
        .find_map(|r| r.skew_ms)
        .map(Duration::milliseconds)
}

impl Clock {
    /// App ごとに1つ（段1設計 決め31）：app-client が `Arc<Clock>` で開き、身元・連鎖・時刻証明・起動に同じ1つを配る。
    /// プロセスの global は持たない（1つのプロセスで複数の App を作る試験と両立させるため）。
    /// 使い捨ての写しの確かめ（core-backup）も、その写しの `state/` で別に開く。
    pub fn open(
        state_dir: &Path,
        check: Arc<dyn RecordCheck>,
        mono: Box<dyn MonotonicSource>,
    ) -> Clock {
        let FileRead {
            rounds,
            read_only,
            newer,
            older,
        } = Self::read_file(state_dir, check.as_ref());
        let seq = Self::read_seq(state_dir);
        let skew = latest_skew(&rounds);
        let jump_ref = match mono.now() {
            Some(m) => Some((OffsetDateTime::now_utc(), m)),
            None => {
                mono_fault_once();
                None
            }
        };
        Clock {
            state_dir: state_dir.to_path_buf(),
            check,
            mono,
            report: InitReport {
                newer_clock_file: newer,
                older_clock_file: older,
            },
            state: Mutex::new(State {
                rounds,
                skew,
                last_wall: None,
                jumped: false,
                seq,
                read_only,
                jump_ref,
                logged_before_build: false,
                logged_before_last: false,
            }),
        }
    }
    /// 試験用（feature test-support）：形の版だけを見る受け口と OS の単調な時計。
    #[cfg(any(test, feature = "test-support"))]
    pub fn open_for_test(state_dir: &Path) -> Clock {
        Clock::open(
            state_dir,
            Arc::new(crate::record_check::TestCheck::default()),
            Box::new(OsMonotonic),
        )
    }

    pub fn report(&self) -> InitReport {
        self.report
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn read_seq(state_dir: &Path) -> u64 {
        match std::fs::read_to_string(state_dir.join("seq")) {
            Ok(s) => s.trim().parse().unwrap_or_else(|_| {
                tracing::warn!(
                    op = "seq",
                    "state/seq が数字でない。0 から（起動の raise_floor で連鎖の最大に上げる）"
                );
                0
            }),
            Err(_) => 0,
        }
    }

    /// 読めない `clock.json` を `.bad` に退ける（第1章 8.3。段1設計 35）。書けない・退けられないなら書かない。
    fn set_aside_unreadable(path: &Path, check: &dyn RecordCheck, why: &str) -> FileRead {
        if !check.writable() {
            tracing::warn!(
                op = "clock_file",
                why,
                "読めない。読み取り専用の間は退けずに書かない"
            );
            return FileRead::empty(true);
        }
        match crate::atomic::set_aside(path) {
            Ok(to) => {
                tracing::warn!(op = "clock_file", why, to = %to.display(), "読めないので退けて空から学び直す");
                FileRead::empty(false)
            }
            Err(e) => {
                tracing::warn!(op = "clock_file", why, error = %e, "退けられない。書かない");
                FileRead::empty(true)
            }
        }
    }

    /// `state/clock.json` を読む（段2設計 2回目：受け口の版 → 読み出し → JSON → 名と版 → 新しい版・古い版 → 版2の形）。
    fn read_file(state_dir: &Path, check: &dyn RecordCheck) -> FileRead {
        match check.latest(FILE_NAME) {
            Some(v) if v >= CLOCK_FILE_VERSION => {}
            _ => {
                // 受け口が本ブロックの書く版を知らない：設定の誤り（M1）。書けば毎回検証に落ちるので書かない。
                crate::fault_here!(
                    Category::STO,
                    "検証の受け口が nrsd.clock の今の版を知らない"
                )
                .raise();
                return FileRead::empty(true);
            }
        }
        let path = state_dir.join("clock.json");
        let text = match std::fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return FileRead::empty(false),
            Err(e) => {
                // 鍵が掛かっている等。中身を消さないため、この起動の間は書かない。
                tracing::warn!(op = "clock_file", error = %e, "read。書かない");
                return FileRead::empty(true);
            }
        };
        let value: Value = match serde_json::from_str(&text) {
            Ok(v) => v,
            Err(_) => return Self::set_aside_unreadable(&path, check, "JSON でない"),
        };
        let version = value
            .get("schema")
            .and_then(Value::as_str)
            .and_then(|s| s.rsplit_once('/'))
            .filter(|(name, _)| *name == FILE_NAME)
            .and_then(|(_, v)| v.parse::<u32>().ok());
        let Some(version) = version else {
            return Self::set_aside_unreadable(&path, check, "schema の欄が nrsd.clock でない");
        };
        if version > CLOCK_FILE_VERSION {
            tracing::warn!(
                op = "clock_file",
                version,
                "知らない新しい版。読むだけにして書かない"
            );
            return FileRead {
                newer: true,
                ..FileRead::empty(true)
            };
        }
        if version < CLOCK_FILE_VERSION {
            // 移行（第9章 4.4。core-store の migrate_all）が済んでいない。写しを取る前に書き換えないよう、
            // この起動の間は書かない。版1は移行の関数で記憶の上だけ上げる（回は空。段1設計 32）。
            if version == 1 {
                if let Err(e) = migrate_clock_1_to_2(value) {
                    tracing::warn!(op = "clock_file", error = %e.number_text(), "版1の形でない。移行に任せる");
                }
            }
            tracing::info!(op = "clock_file", version, "古い版。移行の前なので書かない");
            return FileRead {
                older: true,
                ..FileRead::empty(true)
            };
        }
        let schema_id = format!("{FILE_NAME}/{CLOCK_FILE_VERSION}");
        if let Err(e) = check.validate(&schema_id, &value) {
            tracing::warn!(op = "clock_file", error = %e.number_text(), "形が合わない");
            return Self::set_aside_unreadable(&path, check, "版2の形に合わない");
        }
        match serde_json::from_value::<ClockFile>(value) {
            Ok(mut f) => {
                if f.rounds.len() > ROUNDS_KEEP {
                    let drop = f.rounds.len() - ROUNDS_KEEP;
                    f.rounds.drain(..drop);
                }
                FileRead {
                    rounds: f.rounds,
                    ..FileRead::empty(false)
                }
            }
            Err(e) => {
                // 形の検証に通って struct に読めない：本ブロックの形と struct の食い違い（異常検出）。消さない。
                crate::fault_here!(Category::STO, "clock.json が形に通ったのに読めない").raise();
                tracing::warn!(op = "clock_file", error = %e, "decode。書かない");
                FileRead::empty(true)
            }
        }
    }

    pub fn now_utc(&self) -> Rfc3339 {
        now()
    }

    pub fn now_estimated(&self) -> Estimated {
        let skew = self.lock().skew;
        match skew {
            Some(d) => Estimated {
                at: now() + d,
                estimated: true,
            },
            None => Estimated {
                at: now(),
                estimated: false,
            },
        }
    }

    /// 記録の行に入れる値。①飛びの確かめ ②ビルドの日時・前回の記録より前 ③番号 ④前回の記録を進める ⑤値。
    /// 全部を1回のロックの中で（M3）。番号を残せなければ STO-006、読み取り専用なら STO-013 で、
    /// 呼び手はその行を書かない（段1設計 22・33）。
    pub fn stamp(&self) -> Result<ClockStamp, Event> {
        let mut st = self.lock();
        let _ = self.detect_jump_locked(&mut st);
        let wall = now();
        if let Some(a) = wall_anomaly(wall, st.last_wall, build_time()) {
            let logged = match a {
                WallAnomaly::BeforeBuild => &mut st.logged_before_build,
                WallAnomaly::BeforeLastRecord => &mut st.logged_before_last,
            };
            if !*logged {
                *logged = true;
                tracing::warn!(op = "clock_anomaly", kind = ?a, "壁の時計の異常（第1章 10.7）");
            }
            st.jumped = true;
        }
        let mono = self.next_seq_locked(&mut st)?;
        st.last_wall = Some(st.last_wall.map_or(wall, |l| l.max(wall)));
        Ok(ClockStamp {
            wall,
            skew: st.skew,
            mono,
            estimated: st.skew.is_some(),
            jumped: st.jumped,
        })
    }

    /// 1回の時刻証明の応答の全部（段1設計 17）。ずれを学び、直近10回を `state/clock.json` に書く。
    pub fn record_round(&self, round: &Round) {
        let skew = crate::algo::skew_estimator().estimate(round);
        let rec = RoundRec {
            requested_at: round.requested_at,
            received_at: round.received_at,
            responses: round
                .responses
                .iter()
                .map(|r| ResponseRec {
                    tsa: r.tsa.clone(),
                    gen_time: r.gen_time,
                    accuracy_ms: r.accuracy.map(|a| a.whole_milliseconds() as i64),
                })
                .collect(),
            skew_ms: skew.map(|d| d.whole_milliseconds() as i64),
        };
        let mut st = self.lock();
        st.rounds.push(rec);
        if st.rounds.len() > ROUNDS_KEEP {
            let drop = st.rounds.len() - ROUNDS_KEEP;
            st.rounds.drain(..drop);
        }
        st.skew = skew.or_else(|| latest_skew(&st.rounds));
        // 新しい版・古い版・読めなかった物の上には書かない。移行の失敗の後の読み取り専用でも書かない（段1設計 33）。
        if st.read_only || !self.check.writable() {
            return;
        }
        let file = ClockFile {
            schema: format!("{FILE_NAME}/{CLOCK_FILE_VERSION}"),
            rounds: st.rounds.clone(),
        };
        let value = match serde_json::to_value(&file) {
            Ok(v) => v,
            Err(_) => {
                crate::fault_here!(Category::STO, "clock.json を JSON にできない").raise();
                return;
            }
        };
        if self.check.validate(&file.schema, &value).is_err() {
            // 自分の出力の形の誤り（異常検出）。書かない。覚えたずれは記憶に残る。
            crate::fault_here!(Category::STO, "clock.json の形が nrsd.clock/2 に合わない").raise();
            return;
        }
        let bytes = serde_json::to_vec_pretty(&value).unwrap_or_default();
        if let Err(e) = crate::atomic::replace_file(&self.state_dir.join("clock.json"), &bytes) {
            tracing::warn!(op = "clock_file", error = %e, "write");
        }
    }

    /// 単調な番号（端末ごとの連番）。`state/seq` に書けてから進める。書けなければ STO-006（段1設計 22）、
    /// 移行の失敗の後の読み取り専用なら STO-013（番号を進めない。段1設計 33）。
    pub fn monotonic_seq(&self) -> Result<u64, Event> {
        let mut st = self.lock();
        self.next_seq_locked(&mut st)
    }

    fn next_seq_locked(&self, st: &mut State) -> Result<u64, Event> {
        if !self.check.writable() {
            return Err(Event::new(Category::STO, 13));
        }
        let next = st.seq + 1;
        crate::atomic::replace_file(&self.state_dir.join("seq"), next.to_string().as_bytes())
            .map_err(|e| {
                tracing::warn!(op = "seq", error = %e, "write");
                Event::new(Category::STO, 6)
            })?;
        st.seq = next;
        Ok(next)
    }

    /// 毎回の起動で、連鎖に行を書く前に app-client が連鎖のこの端末の最大の番号と最新の壁の時刻を渡す。
    /// 番号と前回の記録を戻さない（`state/` は控えに含まれない。段1設計 22）。読み取り専用の間は記憶だけ（段1設計 33）。
    pub fn raise_floor(&self, seq: u64, last_wall: Option<Rfc3339>) {
        let mut st = self.lock();
        if seq > st.seq {
            st.seq = seq;
            if self.check.writable() {
                if let Err(e) = crate::atomic::replace_file(
                    &self.state_dir.join("seq"),
                    seq.to_string().as_bytes(),
                ) {
                    tracing::warn!(op = "seq", error = %e, "raise_floor の write");
                }
            }
        }
        if let Some(w) = last_wall {
            st.last_wall = Some(st.last_wall.map_or(w, |l| l.max(w)));
        }
    }

    /// 壁の時計の巻き戻り・飛び（段1設計 21）。見つけたら以後の stamp に印。
    pub fn detect_jump(&self) -> Option<Jump> {
        let mut st = self.lock();
        self.detect_jump_locked(&mut st)
    }

    fn detect_jump_locked(&self, st: &mut State) -> Option<Jump> {
        let (ref_wall, ref_mono) = st.jump_ref?;
        let Some(mono) = self.mono.now() else {
            st.jump_ref = None;
            mono_fault_once();
            return None;
        };
        // 生の壁の時計（試験の進みは入れない）。
        let wall = OffsetDateTime::now_utc();
        let elapsed = mono - ref_mono;
        let delta = (wall - ref_wall) - elapsed;
        st.jump_ref = Some((wall, mono));
        let slew = Duration::nanoseconds((elapsed.whole_nanoseconds().max(0) as f64 * PHI) as i64);
        if delta.abs() > STEPT + slew {
            st.jumped = true;
            Some(if delta.is_negative() {
                Jump::Backward(-delta)
            } else {
                Jump::Forward(delta)
            })
        } else {
            None
        }
    }
}
