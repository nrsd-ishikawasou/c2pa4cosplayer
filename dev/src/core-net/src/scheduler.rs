// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-044：裏の処理の唯一の待ち行列（第1章 4.2、7、10.5）。1本のスレッドで優先の順に動く。

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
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
}

impl Scheduler {
    pub fn new() -> Scheduler {
        Scheduler::with_policy(Arc::new(DefaultRetry))
    }
    pub fn with_policy(policy: Arc<dyn RetryPolicy>) -> Scheduler {
        Scheduler {
            inner: Arc::new((Mutex::new(Queue::default()), Condvar::new())),
            seq: AtomicU64::new(0),
            policy,
            running: Arc::new(AtomicBool::new(false)),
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

    /// 回線の復帰：待ちの処理を全部戻す。
    pub fn attach(&self, reach: &Reachability) {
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

    pub fn stop(&self) {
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

    fn run_one(&self, e: Entry) {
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
                    let (q, _) = &*self.inner;
                    q.lock().unwrap().waiting.push(Entry {
                        not_before: Instant::now(),
                        attempt: 0,
                        ..e
                    });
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
