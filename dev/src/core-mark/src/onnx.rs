// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-102・B-103：ONNX ランタイムの読み込みと共有（第3章 5、第4章 14.4、DD-11-14）。

use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant};

use core_common::error::{Category, Event, Fault};

use crate::codesign;
use crate::manifest::{self, Manifest};
use crate::sig;
use crate::watermark::TrustMark;

/// 同時の推論の上限（第3章 5）。
pub(crate) const MAX_CONCURRENT: usize = 2;
/// 最後の使用からモデルを落とすまで（第3章 5）。
pub(crate) const IDLE_RELEASE: Duration = Duration::from_secs(5 * 60);
const REAPER_TICK: Duration = Duration::from_secs(30);
/// u2netp の intra-op のスレッド数の上限（第3章 5。TrustMark は crate が8に固定）。
pub(crate) const INTRA_THREADS_MAX: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelName {
    /// 符号器と復号器の2本（crate が一緒に読む）。
    TrustMark,
    U2netp,
}

impl ModelName {
    fn files(&self) -> &'static [&'static str] {
        match self {
            ModelName::TrustMark => &["models/encoder_Q.onnx", "models/decoder_Q.onnx"],
            ModelName::U2netp => &["models/u2netp.onnx"],
        }
    }
}

/// 同時の推論の数を抑える札（透かしと自動配置で共有）。
pub(crate) struct Slots {
    free: Mutex<usize>,
    cv: Condvar,
    #[cfg(test)]
    pub(crate) max_seen: Mutex<usize>,
}

impl Slots {
    fn new(n: usize) -> Slots {
        Slots {
            free: Mutex::new(n),
            cv: Condvar::new(),
            #[cfg(test)]
            max_seen: Mutex::new(0),
        }
    }
    pub fn acquire(self: &Arc<Self>) -> SlotGuard {
        let mut free = self.free.lock().unwrap();
        while *free == 0 {
            free = self.cv.wait(free).unwrap();
        }
        *free -= 1;
        #[cfg(test)]
        {
            let used = MAX_CONCURRENT - *free;
            let mut m = self.max_seen.lock().unwrap();
            if used > *m {
                *m = used;
            }
        }
        SlotGuard(self.clone())
    }
}

pub(crate) struct SlotGuard(Arc<Slots>);

impl Drop for SlotGuard {
    fn drop(&mut self) {
        *self.0.free.lock().unwrap() += 1;
        self.0.cv.notify_one();
    }
}

/// ort の Session の包み（同時数の札つき）。u2netp 等、本ブロック以外のモデルの実行に使う。
pub struct Session {
    inner: Mutex<ort::session::Session>,
    slots: Arc<Slots>,
    pub bytes: u64,
}

/// 入力・出力の1つ：名前、形、f32 の値（行の順）。
pub type TensorF32 = (String, Vec<usize>, Vec<f32>);

impl Session {
    /// f32 のテンソルを入れて f32 のテンソルを全部返す。
    pub fn run_f32(&self, inputs: &[(&str, &[usize], &[f32])]) -> Result<Vec<TensorF32>, Event> {
        let _slot = self.slots.acquire();
        let mut values: Vec<(
            std::borrow::Cow<'_, str>,
            ort::session::SessionInputValue<'_>,
        )> = Vec::with_capacity(inputs.len());
        for (name, shape, data) in inputs {
            let shape: Vec<i64> = shape.iter().map(|&d| d as i64).collect();
            let t = ort::value::Tensor::<f32>::from_array((shape, data.to_vec()))
                .map_err(|e| run_err(&e))?;
            values.push((std::borrow::Cow::Borrowed(*name), t.into()));
        }
        let mut s = self.inner.lock().unwrap();
        let outputs = s.run(values).map_err(|e| run_err(&e))?;
        let mut out = Vec::new();
        for (name, value) in outputs.iter() {
            let (shape, data) = value.try_extract_tensor::<f32>().map_err(|e| run_err(&e))?;
            out.push((
                name.to_string(),
                shape.iter().map(|&d| d as usize).collect(),
                data.to_vec(),
            ));
        }
        Ok(out)
    }
}

fn run_err(e: &ort::Error) -> Event {
    tracing::warn!(error = %e, "onnx run");
    sig(1)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Usage {
    pub watermark_loaded: bool,
    pub u2netp_loaded: bool,
    /// 読んでいるモデルのファイルの大きさの合計。
    pub bytes: u64,
    pub idle: Option<Duration>,
}

struct State {
    watermark: Option<Arc<TrustMark>>,
    u2netp: Option<Arc<Session>>,
    last_used: Option<Instant>,
    reaper_started: bool,
}

struct Inner {
    assets_dir: PathBuf,
    manifest: Manifest,
    state: Mutex<State>,
    slots: Arc<Slots>,
    verified: OnceLock<Result<(), Fault>>,
}

/// ONNX ランタイムとモデルの持ち主。アプリに1つ（`install`／`global`）。試験は `new`。
#[derive(Clone)]
pub struct Onnx(Arc<Inner>);

static GLOBAL: OnceLock<Onnx> = OnceLock::new();
static ORT_INIT: OnceLock<Result<(), String>> = OnceLock::new();

impl Onnx {
    /// `assets_dir` は同梱の素材の置き場（`models/`・`runtime/` を持つ）。
    pub fn new(assets_dir: &Path) -> Onnx {
        Onnx(Arc::new(Inner {
            assets_dir: assets_dir.to_path_buf(),
            manifest: Manifest::embedded(),
            state: Mutex::new(State {
                watermark: None,
                u2netp: None,
                last_used: None,
                reaper_started: false,
            }),
            slots: Arc::new(Slots::new(MAX_CONCURRENT)),
            verified: OnceLock::new(),
        }))
    }
    pub fn install(assets_dir: &Path) -> &'static Onnx {
        GLOBAL.get_or_init(|| Onnx::new(assets_dir))
    }
    pub fn global() -> Option<&'static Onnx> {
        GLOBAL.get()
    }
    pub fn assets_dir(&self) -> &Path {
        &self.0.assets_dir
    }
    pub fn manifest(&self) -> &Manifest {
        &self.0.manifest
    }
    #[cfg(test)]
    pub(crate) fn slots(&self) -> Arc<Slots> {
        self.0.slots.clone()
    }

    /// 起動のたびに同梱の SHA-256 を照合し（DD-11-14）、通ったらランタイムを動的に読む。1回だけ。
    pub fn verify_runtime(&self) -> Result<(), Fault> {
        self.0.verified.get_or_init(|| self.verify_once()).clone()
    }

    /// 照らす物は目録の全部のモデル（透かしと自動配置）と今の target のランタイム（DD-11-14。段1設計 決め17）。
    fn verify_once(&self) -> Result<(), Fault> {
        let m = &self.0.manifest;
        let target = manifest::target_triple();
        let runtime = m
            .runtime(target)
            .ok_or_else(|| fault(3, format!("no runtime for {target}")).raise())?;
        // 読む側が要るファイル（透かしの2本、u2netp）は目録に無ければそれも差し替えとして扱う
        for model in [ModelName::TrustMark, ModelName::U2netp] {
            for f in model.files() {
                if !m.items.iter().any(|i| i.kind == "model" && i.path == *f) {
                    return Err(fault(3, format!("no manifest item for {f}")).raise());
                }
            }
        }
        // ランタイムの道：macOS の .app の中では Contents/Frameworks（P-9 の段1設計 決め29）、ほかは目録の道（段1設計 決め22 の (2)）
        let exe = if cfg!(target_os = "macos") {
            std::env::current_exe().ok()
        } else {
            None
        };
        let lib = runtime_file(&self.0.assets_dir, &runtime.path, exe.as_deref());
        if std::fs::metadata(&lib).is_err() {
            return Err(fault(3, format!("cannot read {}", lib.display())).raise());
        }
        if !runtime_matches(&lib, runtime) {
            return Err(fault(3, format!("sha256 mismatch {}", runtime.path)).raise());
        }
        for item in m.items.iter().filter(|i| i.kind == "model") {
            let path = self.0.assets_dir.join(&item.path);
            let got = core_common::hash::sha256_file(&path)
                .map_err(|_| fault(3, format!("cannot read {}", path.display())).raise())?;
            if core_common::hash::hex(&got) != item.sha256 {
                return Err(fault(3, format!("sha256 mismatch {}", item.path)).raise());
            }
        }
        let r = ORT_INIT.get_or_init(|| {
            ort::init_from(lib.display().to_string())
                .with_name("c2pa4cosplayer")
                .with_telemetry(false)
                .commit()
                .map(|_| ())
                .map_err(|e| e.to_string())
        });
        r.clone()
            .map_err(|e| fault(3, format!("ort init: {e}")).raise())
    }

    fn ensure_verified(&self) -> Result<(), Event> {
        self.verify_runtime()
            .map_err(|f| Event::new(f.category, f.number))
    }

    fn file_bytes(&self, name: ModelName) -> u64 {
        name.files()
            .iter()
            .filter_map(|f| std::fs::metadata(self.0.assets_dir.join(f)).ok())
            .map(|m| m.len())
            .sum()
    }

    fn touch_and_reap(&self, st: &mut State) {
        st.last_used = Some(Instant::now());
        if !st.reaper_started {
            st.reaper_started = true;
            let weak: Weak<Inner> = Arc::downgrade(&self.0);
            std::thread::Builder::new()
                .name("onnx-reaper".into())
                .spawn(move || {
                    while let Some(inner) = weak.upgrade() {
                        drop(inner);
                        std::thread::sleep(REAPER_TICK);
                        match weak.upgrade() {
                            Some(inner) => {
                                Onnx(inner).release_if_idle(IDLE_RELEASE);
                            }
                            None => break,
                        }
                    }
                })
                .expect("spawn onnx-reaper");
        }
    }

    /// 透かしのモデル（符号器＋復号器）。u2netp を持っていれば先に落とす（第4章 14.4）。
    pub fn watermark(&self) -> Result<Arc<TrustMark>, Event> {
        self.ensure_verified()?;
        let mut st = self.0.state.lock().unwrap();
        if let Some(w) = &st.watermark {
            let w = w.clone();
            self.touch_and_reap(&mut st);
            return Ok(w);
        }
        if st.u2netp.take().is_some() {
            tracing::info!(model = "u2netp", "onnx model released (exclusive)");
        }
        for f in ModelName::TrustMark.files() {
            if !self.0.assets_dir.join(f).is_file() {
                return Err(sig(2));
            }
        }
        let models = self.0.assets_dir.join("models");
        let tm = TrustMark::load(&models, self.0.slots.clone(), &self.0.manifest).map_err(|e| {
            tracing::warn!(error = %e, "trustmark load");
            sig(2)
        })?;
        let bytes = self.file_bytes(ModelName::TrustMark);
        tracing::info!(model = "trustmark-Q", bytes, "onnx model loaded");
        let tm = Arc::new(tm);
        st.watermark = Some(tm.clone());
        self.touch_and_reap(&mut st);
        Ok(tm)
    }

    /// 本ブロック以外のモデルの Session（今は u2netp）。透かしを持っていれば先に落とす。
    pub fn session(&self, model: ModelName) -> Result<Arc<Session>, Event> {
        if model == ModelName::TrustMark {
            return Err(sig(2));
        }
        self.ensure_verified()?;
        let mut st = self.0.state.lock().unwrap();
        if let Some(s) = &st.u2netp {
            let s = s.clone();
            self.touch_and_reap(&mut st);
            return Ok(s);
        }
        if st.watermark.take().is_some() {
            tracing::info!(model = "trustmark-Q", "onnx model released (exclusive)");
        }
        let path = self.0.assets_dir.join(model.files()[0]);
        if !path.is_file() {
            return Err(sig(2));
        }
        let threads = INTRA_THREADS_MAX.min(
            std::thread::available_parallelism()
                .map(|n| n.get())
                .unwrap_or(1),
        );
        let s = ort::session::Session::builder()
            .and_then(|b| b.with_intra_threads(threads))
            .and_then(|b| b.commit_from_file(&path))
            .map_err(|e| {
                tracing::warn!(error = %e, "onnx session");
                sig(2)
            })?;
        let bytes = self.file_bytes(model);
        tracing::info!(model = "u2netp", bytes, "onnx model loaded");
        let s = Arc::new(Session {
            inner: Mutex::new(s),
            slots: self.0.slots.clone(),
            bytes,
        });
        st.u2netp = Some(s.clone());
        self.touch_and_reap(&mut st);
        Ok(s)
    }

    /// 最後の使用から `idle` 以上たっていればモデルを落とす。落としたら真。
    pub(crate) fn release_if_idle(&self, idle: Duration) -> bool {
        let mut st = self.0.state.lock().unwrap();
        let loaded = st.watermark.is_some() || st.u2netp.is_some();
        let since = st.last_used.map(|t| t.elapsed()).unwrap_or(Duration::ZERO);
        if loaded && since >= idle {
            st.watermark = None;
            st.u2netp = None;
            tracing::info!(idle_secs = since.as_secs(), "onnx models released (idle)");
            return true;
        }
        false
    }
    #[cfg(test)]
    pub(crate) fn release_all(&self) {
        let mut st = self.0.state.lock().unwrap();
        st.watermark = None;
        st.u2netp = None;
    }

    pub fn usage(&self) -> Usage {
        let st = self.0.state.lock().unwrap();
        let mut bytes = 0;
        if st.watermark.is_some() {
            bytes += self.file_bytes(ModelName::TrustMark);
        }
        if let Some(s) = &st.u2netp {
            bytes += s.bytes;
        }
        Usage {
            watermark_loaded: st.watermark.is_some(),
            u2netp_loaded: st.u2netp.is_some(),
            bytes,
            idle: st.last_used.map(|t| t.elapsed()),
        }
    }
}

/// ランタイムの道（段1設計 決め22 の (2)）：本体が .app の中（`exe` の2つ上の `Frameworks/<ファイル名>` が在る）ならそれ、
/// 無ければ目録の道（`assets_dir` の下。開発・試験・Linux・Windows）。
pub(crate) fn runtime_file(assets_dir: &Path, rel: &str, exe: Option<&Path>) -> PathBuf {
    let bundled = exe
        .and_then(|e| Some(e.parent()?.parent()?.join("Frameworks")))
        .and_then(|fw| Some(fw.join(Path::new(rel).file_name()?)));
    match bundled {
        Some(p) if p.is_file() => p,
        _ => assets_dir.join(rel),
    }
}

/// ランタイムの照らし（DD-11-14）：SHA-256 が目録と同じか、目録が署名の区画を除いた中身の値を持ち、それが同じ。macOS の
/// 配布物は本体と同じ身元で署名し直すので、SHA-256 は取り元と変わり、中身の値は変わらない（段1設計 決め26）。
pub(crate) fn runtime_matches(lib: &Path, item: &manifest::Item) -> bool {
    match core_common::hash::sha256_file(lib) {
        Ok(got) if core_common::hash::hex(&got) == item.sha256 => true,
        Ok(_) => item
            .sha256_content
            .as_deref()
            .is_some_and(|want| codesign::content_sha256(lib).as_deref() == Some(want)),
        Err(_) => false,
    }
}

fn fault(n: u16, detail: String) -> Fault {
    Fault {
        category: Category::SIG,
        number: n,
        detail,
        location: None,
    }
}
