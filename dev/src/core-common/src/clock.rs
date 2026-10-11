// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-006：時刻とずれ（第1章 10.7）。

use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use time::{Duration, OffsetDateTime};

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
    /// 「時計が変わった」印。
    pub jumped: bool,
}

/// ずれで補正した推定の時刻（印つき）。
#[derive(Clone, Debug, PartialEq)]
pub struct Estimated {
    pub at: Rfc3339,
    pub estimated: bool,
}

/// 壁の時計の巻き戻り・飛び。
#[derive(Clone, Debug, PartialEq)]
pub enum Jump {
    Backward(Duration),
    Forward(Duration),
}

/// 時計の異常（第1章 10.7「異常として記録する」。アプリの誤りではないので Fault にしない。段1設計 2）。
#[derive(Clone, Debug, PartialEq)]
pub enum WallAnomaly {
    BeforeBuild,
    BeforeLastRecord,
}

/// ずれの推定（第1章 10.7：中央値、外れ値を捨てる）。選択は `algo.rs`。
pub trait SkewEstimator {
    fn estimate(&self, samples: &[Duration]) -> Option<Duration>;
}

/// `state/clock.json` の1標本（第1章 10.7）。
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Sample {
    #[serde(with = "time::serde::rfc3339")]
    pub requested_at: Rfc3339,
    #[serde(with = "time::serde::rfc3339")]
    pub gen_time: Rfc3339,
    pub tsa: String,
}

#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
struct ClockFile {
    schema: String,
    samples: Vec<Sample>,
}

const SCHEMA: &str = "nrsd.clock/1";
const SAMPLES_KEEP: usize = 10;
/// 前に飛んだと見なす差（第1章 10.7 に数は無い。段2設計）。
const FORWARD_JUMP: Duration = Duration::minutes(10);

struct State {
    samples: Vec<Sample>,
    skew: Option<Duration>,
    start_wall: OffsetDateTime,
    start_instant: Instant,
    jumped: bool,
    seq: u64,
}

pub struct Clock {
    state_dir: PathBuf,
    state: Mutex<State>,
}

static GLOBAL: OnceLock<Clock> = OnceLock::new();

/// 試験のための進み（秒）。本番は常に 0。L1 の試験は1本ごとに別の実行物なので他へ漏れない（第17稿 2.5）。
static TEST_OFFSET_SECS: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);

/// 今の日時（壁の時計＋試験の進み）。全 crate の `now()` はこれを読む（第17稿 2.5。2026-10-11）。
pub fn now() -> OffsetDateTime {
    OffsetDateTime::now_utc()
        + Duration::seconds(TEST_OFFSET_SECS.load(std::sync::atomic::Ordering::Relaxed))
}

/// 試験のために時を進める（累積）。記録の日時・24時間の判定・期限の知らせがこれに従う（T-L1-07）。
pub fn advance_for_test(by: Duration) {
    TEST_OFFSET_SECS.fetch_add(by.whole_seconds(), std::sync::atomic::Ordering::Relaxed);
}

/// ビルドの日時（build.rs が SOURCE_DATE_EPOCH、無ければビルドの時刻で埋める）。
pub fn build_time() -> OffsetDateTime {
    let secs: i64 = env!("BUILD_TIME_UNIX").parse().expect("BUILD_TIME_UNIX");
    OffsetDateTime::from_unix_timestamp(secs).expect("BUILD_TIME_UNIX の範囲")
}

impl Clock {
    /// `clock.json` と `seq` の置き場（`state/`）。app-client が渡す。アプリで1つ（段1設計 11）。
    pub fn init(state_dir: &Path) {
        let _ = GLOBAL.set(Clock::open(state_dir));
    }
    pub fn global() -> &'static Clock {
        GLOBAL.get().expect("Clock::init が先")
    }
    /// 試験と、アプリで1つにしない使い方のため。
    pub fn open(state_dir: &Path) -> Clock {
        let file: ClockFile = std::fs::read_to_string(state_dir.join("clock.json"))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        let seq: u64 = std::fs::read_to_string(state_dir.join("seq"))
            .ok()
            .and_then(|s| s.trim().parse().ok())
            .unwrap_or(0);
        let estimator = crate::algo::skew_estimator();
        let skew = estimator.estimate(&Self::diffs(&file.samples));
        Clock {
            state_dir: state_dir.to_path_buf(),
            state: Mutex::new(State {
                samples: file.samples,
                skew,
                start_wall: OffsetDateTime::now_utc(),
                start_instant: Instant::now(),
                jumped: false,
                seq,
            }),
        }
    }

    fn diffs(samples: &[Sample]) -> Vec<Duration> {
        samples
            .iter()
            .map(|s| s.gen_time - s.requested_at)
            .collect()
    }

    pub fn now_utc(&self) -> Rfc3339 {
        now()
    }

    pub fn now_estimated(&self) -> Estimated {
        let st = self.state.lock().unwrap();
        match st.skew {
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

    pub fn stamp(&self) -> ClockStamp {
        let mono = self.monotonic_seq();
        let jumped = self.detect_jump().is_some() || self.state.lock().unwrap().jumped;
        let st = self.state.lock().unwrap();
        ClockStamp {
            wall: now(),
            skew: st.skew,
            mono,
            estimated: st.skew.is_some(),
            jumped,
        }
    }

    /// TSA の genTime と要求の時刻。直近10回を `state/clock.json` に（段1設計 17）。
    pub fn set_skew(&self, requested_at: Rfc3339, gen_time: Rfc3339, tsa: &str) {
        let mut st = self.state.lock().unwrap();
        st.samples.push(Sample {
            requested_at,
            gen_time,
            tsa: tsa.to_string(),
        });
        if st.samples.len() > SAMPLES_KEEP {
            let drop = st.samples.len() - SAMPLES_KEEP;
            st.samples.drain(..drop);
        }
        st.skew = crate::algo::skew_estimator().estimate(&Self::diffs(&st.samples));
        let file = ClockFile {
            schema: SCHEMA.to_string(),
            samples: st.samples.clone(),
        };
        let bytes = serde_json::to_vec_pretty(&file).expect("clock.json");
        if let Err(e) = crate::atomic::replace_file(&self.state_dir.join("clock.json"), &bytes) {
            tracing::warn!(error = %e, "clock.json");
        }
    }

    pub fn monotonic_seq(&self) -> u64 {
        let mut st = self.state.lock().unwrap();
        st.seq += 1;
        if let Err(e) =
            crate::atomic::replace_file(&self.state_dir.join("seq"), st.seq.to_string().as_bytes())
        {
            tracing::warn!(error = %e, "seq");
        }
        st.seq
    }

    /// 壁の時計の巻き戻り・前への飛び（単調な時計との差）。見つけたら以後の stamp に印。
    pub fn detect_jump(&self) -> Option<Jump> {
        let mut st = self.state.lock().unwrap();
        let elapsed = Duration::try_from(st.start_instant.elapsed()).unwrap_or(Duration::ZERO);
        let expected = st.start_wall + elapsed;
        let actual = OffsetDateTime::now_utc();
        let diff = actual - expected;
        let jump = if diff < Duration::ZERO {
            Some(Jump::Backward(-diff))
        } else if diff > FORWARD_JUMP {
            Some(Jump::Forward(diff))
        } else {
            None
        };
        if jump.is_some() {
            st.jumped = true;
            st.start_wall = actual;
            st.start_instant = Instant::now();
        }
        jump
    }

    /// ビルドの日時より前、前回の記録より前。
    pub fn check_wall(&self, last_record_at: Rfc3339) -> Option<WallAnomaly> {
        let now = now();
        if now < build_time() {
            Some(WallAnomaly::BeforeBuild)
        } else if now < last_record_at {
            Some(WallAnomaly::BeforeLastRecord)
        } else {
            None
        }
    }
}
