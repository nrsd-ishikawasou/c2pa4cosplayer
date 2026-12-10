// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 控えの処理の進み・取り消しと、作成を1つにする鍵（第1章 10.5。段1設計 決め43、段2設計 19）。

use std::sync::Arc;
use std::time::{Duration, Instant};

use core_common::error::{Category, Event};
use core_common::progress::{Cancel, Progress};
use core_store::session_lock::SessionLock;

use crate::{bak, BackupEnv};

/// 進みの受け口（app-client が `progress` の知らせに写す）。
pub type ProgressSink = Arc<dyn Fn(Progress) + Send + Sync>;

/// 処理ごとの進みと取り消しの受け口。無ければ渡さない・見ない。
#[derive(Clone)]
pub struct Job {
    pub progress: Option<ProgressSink>,
    pub cancel: Option<Cancel>,
    /// 作成の鍵が取れない時に待つか（利用者の作成）。待たなければ今回を飛ばす（裏の作成）。
    pub wait_for_lock: bool,
}

impl Default for Job {
    /// 受け口なし・待つ（忘れても飛ばさない側に倒す）。
    fn default() -> Job {
        Job {
            progress: None,
            cancel: None,
            wait_for_lock: true,
        }
    }
}

impl std::fmt::Debug for Job {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Job")
            .field("progress", &self.progress.is_some())
            .field("cancel", &self.cancel)
            .field("wait_for_lock", &self.wait_for_lock)
            .finish()
    }
}

impl Job {
    /// 取り消しが立っていれば BAK-015。
    pub fn check(&self) -> Result<(), Event> {
        match &self.cancel {
            Some(c) if c.is_requested() => Err(bak(15)),
            _ => Ok(()),
        }
    }
}

/// BAK-015（利用者の取り消し、または利用者の控えの処理のために裏の控えが止まった）か。
pub fn is_cancelled(e: &Event) -> bool {
    e.category == Category::BAK && e.number == 15
}

const MB: u64 = 1024 * 1024;

fn mb(bytes: u64) -> u32 {
    u32::try_from(bytes.div_ceil(MB)).unwrap_or(u32::MAX)
}

/// MB の進み。`work` は処理する量（作成は書く量と読み直す量の和）、`shown` は画面に示す全体（バイト）。
/// MB（切り上げ）が変わった時だけ受け口を呼ぶ。残りの見込みは済んだ量が処理する量の1%に届いてから。
pub(crate) struct Meter<'j> {
    job: &'j Job,
    work: u64,
    shown: u64,
    done: u64,
    started: Instant,
    last: Option<u32>,
}

impl<'j> Meter<'j> {
    pub(crate) fn new(job: &'j Job, work: u64, shown: u64) -> Meter<'j> {
        let mut m = Meter {
            job,
            work: work.max(1),
            shown,
            done: 0,
            started: Instant::now(),
            last: None,
        };
        m.emit();
        m
    }

    pub(crate) fn add(&mut self, bytes: u64) {
        self.done = self.done.saturating_add(bytes).min(self.work);
        self.emit();
    }

    pub(crate) fn finish(&mut self) {
        self.done = self.work;
        self.emit();
    }

    fn emit(&mut self) {
        let Some(sink) = &self.job.progress else {
            return;
        };
        let shown_done = ((self.done as u128 * self.shown as u128) / self.work as u128) as u64;
        let done = mb(shown_done);
        if self.last == Some(done) {
            return;
        }
        self.last = Some(done);
        let eta = if self.done > 0 && self.done.saturating_mul(100) >= self.work {
            let elapsed = self.started.elapsed().as_secs_f64();
            Some((elapsed * (self.work - self.done) as f64 / self.done as f64).ceil() as u64)
        } else {
            None
        };
        sink(Progress {
            done,
            total: mb(self.shown),
            eta,
        });
    }
}

/// 作成を1つにする鍵（`state/backup-create/lock`。core-store の B-030）。取れない時、待つなら1秒ごとに
/// 取り消しを見ながら取り直し、待たないなら `None`（呼ぶ側が今回を飛ばす）。
pub(crate) fn create_lock(env: &BackupEnv, job: &Job) -> Result<Option<SessionLock>, Event> {
    let dir = env.paths.state_dir().join("backup-create");
    loop {
        match SessionLock::acquire(&dir) {
            Ok(l) => return Ok(Some(l)),
            Err(e) if e.category == Category::STO && e.number == 9 => {
                if !job.wait_for_lock {
                    return Ok(None);
                }
                job.check()?;
                std::thread::sleep(Duration::from_secs(1));
            }
            Err(e) => return Err(e),
        }
    }
}
