// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-044：裏の処理の唯一の待ち行列（第1章 4.2、7、10.5）。1本のスレッドで優先の順に動く。

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, Weak};
use std::time::{Duration, Instant};

use core_common::error::{Category, Event};

use crate::limits::Target;
use crate::reach::Reachability;
use crate::retry::{DefaultRetry, RetryPolicy};

/// 第1章 7 の裏の順。小さいほど先。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum JobKind {
    CleanupAfterCrash,
    VerifyChains,
    PendingTimestamps,
    ChainHeadTimestamp,
    RefAndUpdate,
    VerifyOriginals,
    VerifyEvidence,
    Retention,
    Backup,
    DeviceSync,
    Alarms,
    Renewals,
}

impl JobKind {
    /// 網を要する処理：保留の時刻証明、連鎖の先端の時刻証明、更新の案内と参照情報の取得、端末の揃え（第1章 7 の
    /// 裏の順のうち。段1設計 16）。
    pub(crate) fn needs_network(self) -> bool {
        matches!(
            self,
            JobKind::PendingTimestamps
                | JobKind::ChainHeadTimestamp
                | JobKind::RefAndUpdate
                | JobKind::DeviceSync
        )
    }
}

/// 処理。NET の失敗は `RetryPolicy` で再び積む。他の失敗は記録して終わる。
pub type Job = Arc<dyn Fn() -> Result<(), Event> + Send + Sync>;

struct Entry {
    seq: u64,
    kind: JobKind,
    target: Target,
    job: Job,
    /// 何回目の再試行か。
    attempt: u8,
    not_before: Instant,
    /// 回線待ちから長い刻み（1時間）で戻した試みか。これだけは OS が切断と言っても走らせる（OS の判定の誤りで
    /// 止まらない。段1設計 D1・決め20）。刻みの処理（`every`）の実行は積んですぐの試みと同じ。
    tick: bool,
}

#[derive(Default)]
struct Queue {
    ready: BTreeMap<(JobKind, u64), Entry>,
    /// 回線待ち（3回の後）。復帰の事象か長い刻みで `ready` へ。
    waiting: Vec<Entry>,
    periodic: Vec<(Duration, Instant, JobKind, Target, Job)>,
    stop: bool,
}

pub struct Scheduler {
    inner: Arc<(Mutex<Queue>, Condvar)>,
    seq: AtomicU64,
    policy: Arc<dyn RetryPolicy>,
    running: Arc<AtomicBool>,
    /// `attach` した回線の状態。網を要する処理を OS が切断と言う間は走らせない（段1設計 16）。回線の側が
    /// 待ち行列への手続きを持つので、こちらは弱い参照（循環を作らない）。
    reach: Arc<Mutex<Option<Weak<Reachability>>>>,
}

impl Scheduler {
    pub fn new() -> Scheduler {
        Scheduler::with_policy(Arc::new(DefaultRetry))
    }
    pub(crate) fn with_policy(policy: Arc<dyn RetryPolicy>) -> Scheduler {
        Scheduler {
            inner: Arc::new((Mutex::new(Queue::default()), Condvar::new())),
            seq: AtomicU64::new(0),
            policy,
            running: Arc::new(AtomicBool::new(false)),
            reach: Arc::new(Mutex::new(None)),
        }
    }

    fn push(&self, kind: JobKind, target: Target, job: Job, attempt: u8, not_before: Instant) {
        let seq = self.seq.fetch_add(1, Ordering::SeqCst);
        let (q, cv) = &*self.inner;
        q.lock().unwrap().ready.insert(
            (kind, seq),
            Entry {
                seq,
                kind,
                target,
                job,
                attempt,
                not_before,
                tick: false,
            },
        );
        cv.notify_all();
    }

    /// 1回の処理を積む。
    pub fn schedule(&self, kind: JobKind, target: Target, job: Job) {
        self.push(kind, target, job, 0, Instant::now());
    }

    /// 刻みごとに積む（1時間ごと・24時間ごと・毎日）。最初は今。
    pub fn every(&self, interval: Duration, kind: JobKind, target: Target, job: Job) {
        let (q, cv) = &*self.inner;
        q.lock()
            .unwrap()
            .periodic
            .push((interval, Instant::now(), kind, target, job));
        cv.notify_all();
    }

    /// 回線の状態をつなぐ：切断の間は網を要する処理を回線待ちに置き、回線の復帰で待ちの処理を全部戻す。
    pub fn attach(&self, reach: &Arc<Reachability>) {
        *self.reach.lock().unwrap() = Some(Arc::downgrade(reach));
        let inner = self.inner.clone();
        reach.on_online(Box::new(move || {
            let (q, cv) = &*inner;
            let mut g = q.lock().unwrap();
            let waiting = std::mem::take(&mut g.waiting);
            for mut e in waiting {
                e.not_before = Instant::now();
                g.ready.insert((e.kind, e.seq), e);
            }
            cv.notify_all();
        }));
    }

    /// 積んだ処理を今のスレッドで、動かせるものが無くなるまで動かす（試験と「今すぐ」の操作）。
    pub fn run_pending(&self) -> u32 {
        let mut n = 0;
        while let Some(e) = self.take_ready(false) {
            self.run_one(e);
            n += 1;
        }
        n
    }

    /// 裏のスレッドを始める。
    pub fn start(&self) {
        if self.running.swap(true, Ordering::SeqCst) {
            return;
        }
        let me = Scheduler {
            inner: self.inner.clone(),
            seq: AtomicU64::new(0),
            policy: self.policy.clone(),
            running: self.running.clone(),
            reach: self.reach.clone(),
        };
        std::thread::Builder::new()
            .name("net-scheduler".into())
            .spawn(move || {
                while !me.inner.0.lock().unwrap().stop {
                    match me.take_ready(true) {
                        Some(e) => me.run_one(e),
                        None => break,
                    }
                }
                me.running.store(false, Ordering::SeqCst);
            })
            .expect("scheduler thread");
    }

    pub(crate) fn stop(&self) {
        let (q, cv) = &*self.inner;
        q.lock().unwrap().stop = true;
        cv.notify_all();
    }

    fn promote_due(&self, g: &mut Queue, now: Instant) {
        let mut due = Vec::new();
        for (interval, next, kind, target, job) in g.periodic.iter_mut() {
            if *next <= now {
                due.push((*kind, *target, job.clone()));
                *next = now + *interval;
            }
        }
        for (kind, target, job) in due {
            let seq = self.seq.fetch_add(1, Ordering::SeqCst);
            g.ready.insert(
                (kind, seq),
                Entry {
                    seq,
                    kind,
                    target,
                    job,
                    attempt: 0,
                    not_before: now,
                    tick: false,
                },
            );
        }
        // 回線待ちの長い刻み
        let long = self.policy.long_interval();
        let waiting = std::mem::take(&mut g.waiting);
        for e in waiting {
            if now.duration_since(e.not_before) >= long {
                g.ready.insert(
                    (e.kind, e.seq),
                    Entry {
                        not_before: now,
                        tick: true,
                        ..e
                    },
                );
            } else {
                g.waiting.push(e);
            }
        }
    }

    /// 動かせる処理を1つ取る。`block` なら来るまで待つ（停止で None）。
    fn take_ready(&self, block: bool) -> Option<Entry> {
        let (q, cv) = &*self.inner;
        let mut g = q.lock().unwrap();
        loop {
            if g.stop {
                return None;
            }
            let now = Instant::now();
            self.promote_due(&mut g, now);
            let key = g
                .ready
                .iter()
                .find(|(_, e)| e.not_before <= now)
                .map(|(k, _)| *k);
            if let Some(k) = key {
                return g.ready.remove(&k);
            }
            if !block {
                return None;
            }
            let next = g
                .ready
                .values()
                .map(|e| e.not_before)
                .chain(g.periodic.iter().map(|p| p.1))
                .chain(
                    g.waiting
                        .iter()
                        .map(|e| e.not_before + self.policy.long_interval()),
                )
                .min();
            g = match next {
                Some(t) => {
                    cv.wait_timeout(
                        g,
                        t.saturating_duration_since(now)
                            .max(Duration::from_millis(1)),
                    )
                    .unwrap()
                    .0
                }
                None => cv.wait(g).unwrap(),
            };
        }
    }

    /// つないだ回線の状態が切断と言うか（つないでいなければ偽）。
    fn offline(&self) -> bool {
        let reach = self.reach.lock().unwrap().as_ref().and_then(Weak::upgrade);
        reach.is_some_and(|r| !r.is_online())
    }

    /// 回線待ちに置く（長い刻みは今から数える）。同じ刻みの処理（同じ種類で同じ処理の実体）が既に待っていれば
    /// 重ねない（決め20。刻みの処理は次の刻みでまた積まれる）。
    fn wait_for_online(&self, e: Entry) {
        let (q, _) = &*self.inner;
        let mut g = q.lock().unwrap();
        if g.waiting
            .iter()
            .any(|w| w.kind == e.kind && Arc::ptr_eq(&w.job, &e.job))
        {
            tracing::info!(kind = ?e.kind, "the same job is already waiting for the network; not adding again");
            return;
        }
        g.waiting.push(Entry {
            not_before: Instant::now(),
            attempt: 0,
            tick: false,
            ..e
        });
    }

    fn run_one(&self, e: Entry) {
        // 積んですぐ（刻みの処理の実行を含む）と 1・4・16 秒の試みは、OS が切断と言う間は走らせない（接続の時間切れを
        // 待たない。段1設計 16・決め20）。回線待ちから長い刻みで戻した試みは走らせる（D1）。
        if e.kind.needs_network() && !e.tick && self.offline() {
            tracing::info!(kind = ?e.kind, error_number = "NET-009", "no network; waiting for the network");
            self.wait_for_online(e);
            return;
        }
        match (e.job)() {
            Ok(()) => {}
            Err(err) if err.category == Category::NET => {
                let delays = self.policy.delays(e.target);
                let attempt = e.attempt as usize;
                if attempt < delays.len() {
                    tracing::info!(kind = ?e.kind, attempt, "net retry");
                    self.push(
                        e.kind,
                        e.target,
                        e.job,
                        e.attempt + 1,
                        Instant::now() + delays[attempt],
                    );
                } else if self.policy.keeps_waiting(e.target) {
                    tracing::info!(kind = ?e.kind, "net waiting for online");
                    self.wait_for_online(e);
                }
            }
            Err(err) => {
                tracing::warn!(kind = ?e.kind, error_number = %err.number_text(), "job failed");
            }
        }
    }

    pub fn pending_count(&self) -> usize {
        let g = self.inner.0.lock().unwrap();
        g.ready.len() + g.waiting.len()
    }
}

impl Default for Scheduler {
    fn default() -> Self {
        Scheduler::new()
    }
}

impl Drop for Scheduler {
    fn drop(&mut self) {
        if Arc::strong_count(&self.inner) == 1 {
            self.stop();
        }
    }
}
