// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! `nrsd-operator`：運営者ツールの CLI（段1設計 1）。M-01（原稿・包み・IANA・TUF の reference）と M-02（配布物・更新の電子署名・TUF の release・USB）。
//! 合言葉は環境変数（既定 `NRSD_KEY_PASSWORD`）で受ける。

use std::path::PathBuf;
use std::sync::Arc;

use app_operator::builder::{BundleBuilder, ErrataItem};
use app_operator::config::OperatorConfig;
use app_operator::editor::Editor;
use app_operator::iana::IanaBootstrap;
use app_operator::keyfile::KeyFile;
use app_operator::publisher::{GitOptions, Publisher};
use app_operator::release::ReleaseSigner;
use app_operator::signer::SoftSigner;
use app_operator::tuf::{Expiry, ReleaseTarget, RoleKeySet, TufRepo};
use app_operator::workspace::Workspace;
use clap::{Parser, Subcommand};
use core_common::error::Event;
use core_ref::{BundleSigner, Text3};
use core_store::schema::Schema;

#[derive(Parser)]
#[command(
    name = "nrsd-operator",
    about = "c2pa4cosplayer の運営者ツール（M-01・M-02）"
)]
struct Cli {
    /// 合言葉を入れた環境変数の名前
    #[arg(long, default_value = "NRSD_KEY_PASSWORD")]
    password_env: String,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// 設定を見る・直す
    Config {
        #[arg(long)]
        clone: Option<PathBuf>,
        #[arg(long)]
        update_key: Option<PathBuf>,
        #[arg(long)]
        offline_key: Option<PathBuf>,
        #[arg(long)]
        online_key: Option<PathBuf>,
    },
    /// 鍵のファイルを作る（minisign の形。`<out>.pub` も）
    Keygen {
        #[arg(long)]
        out: PathBuf,
        #[arg(long, default_value = "nrsd key")]
        comment: String,
    },
    /// 原稿を確かめる
    Validate,
    /// 表の欄を直す
    Table {
        #[arg(long)]
        file: String,
        #[arg(long, default_value = "")]
        row: String,
        #[arg(long)]
        field: String,
        #[arg(long)]
        lang: Option<String>,
        #[arg(long)]
        value: String,
    },
    /// Markdown の本文を置き換える（前書きは残る）
    Text {
        #[arg(long)]
        file: String,
        #[arg(long)]
        body_file: PathBuf,
    },
    /// 包みを作る（版は前の版＋1）。署名はトークン（feature piv）か鍵のファイル
    Build {
        #[arg(long)]
        issued_at: Option<String>,
        /// トークンの代わりの鍵のファイル（開発・試験）
        #[arg(long)]
        soft_key: Option<PathBuf>,
    },
    /// 開発・試験用の同梱の包み（固定の種の鍵。NRSD の root が無い間のプレビュー版と L4 のため）
    DevBundle {
        /// 置き場（殻の `assets/reference`）
        #[arg(long)]
        out: PathBuf,
        /// `1.root.json` を書く先（殻の `assets/tuf/root.json`）
        #[arg(long)]
        root_out: Option<PathBuf>,
        #[arg(long)]
        issued_at: Option<String>,
    },
    /// 訂正の印
    Errata {
        #[arg(long)]
        file: String,
        #[arg(long)]
        since: u32,
        #[arg(long)]
        ja: String,
        #[arg(long)]
        zh: String,
        #[arg(long)]
        en: String,
        #[arg(long)]
        soft_key: Option<PathBuf>,
    },
    /// IANA の RDAP のブートストラップを取り、差分を示す（`--accept` で原稿に置く）
    Iana {
        #[arg(long)]
        accept: bool,
        #[arg(long, default_value = "0.1.0")]
        app_version: String,
    },
    /// TUF の root を作る（版1）。鍵は設定の offline_key・online_key と `--token-pub`（トークンの公開鍵のファイル。SPKI の PEM）
    TufInit {
        #[arg(long)]
        token_pub: Vec<PathBuf>,
    },
    /// TUF の root の版を上げる（鍵の入れ替え）
    TufRotate {
        #[arg(long)]
        token_pub: Vec<PathBuf>,
    },
    /// 最上位の targets を署名する
    TufTargets {
        #[arg(long)]
        token_pub: Vec<PathBuf>,
    },
    /// 委任 release を署名する（配布物の一覧）
    TufRelease {
        #[arg(long)]
        dist: Vec<PathBuf>,
        #[arg(long)]
        version: String,
        #[arg(long)]
        minimum_version: Option<String>,
    },
    /// snapshot・timestamp を署名し直す（tuf-online）
    TufOnline,
    /// 配布物のハッシュを SHA256SUMS で確かめる
    VerifyHashes {
        #[arg(long)]
        dir: PathBuf,
        #[arg(long)]
        sums: PathBuf,
    },
    /// 配布物に更新の電子署名を付ける
    SignUpdate {
        #[arg(long)]
        artifact: PathBuf,
        #[arg(long)]
        version: String,
    },
    /// `.app` を `.app.tar.gz` に固める
    AppTar {
        #[arg(long)]
        app: PathBuf,
        #[arg(long)]
        out: PathBuf,
    },
    /// 更新の案内（GitHub 用・ミラー用）を site/update/ に書く
    UpdateJson {
        #[arg(long)]
        version: String,
        #[arg(long)]
        notes_file: PathBuf,
        #[arg(long)]
        github_base: url::Url,
        #[arg(long)]
        mirror_base: url::Url,
        /// `<platform>=<配布物の名前>`（`.sig` は隣から読む）
        #[arg(long)]
        artifact: Vec<String>,
        #[arg(long)]
        dir: PathBuf,
    },
    /// USB へ写す
    UsbExport {
        #[arg(long)]
        src: PathBuf,
        #[arg(long)]
        dest: PathBuf,
    },
    /// USB の写しを照らす
    UsbVerify {
        #[arg(long)]
        dir: PathBuf,
    },
    /// USB を消す
    UsbClear {
        #[arg(long)]
        dir: PathBuf,
    },
    /// コミット（電子署名つき）と引き込みの要求
    Commit {
        #[arg(long)]
        message: String,
        #[arg(long)]
        no_sign: bool,
        #[arg(long)]
        push: bool,
        #[arg(long)]
        pr: bool,
    },
}

fn main() {
    let cli = Cli::parse();
    tracing_subscriber_init();
    match run(cli) {
        Ok(()) => {}
        Err(e) => {
            eprintln!("{}", e.number_text());
            std::process::exit(1);
        }
    }
}

fn tracing_subscriber_init() {}

fn password(env: &str) -> String {
    std::env::var(env).unwrap_or_default()
}

fn ws(cfg: &OperatorConfig) -> Result<Workspace, Event> {
    Workspace::open(&cfg.clone_dir()?)
}

fn soft(path: Option<&PathBuf>, pw: &str) -> Result<Arc<dyn BundleSigner>, Event> {
    let p = path.ok_or_else(|| Event::new(core_common::error::Category::UPD, 6))?;
    Ok(Arc::new(SoftSigner::new(&KeyFile::load(p, pw)?)))
}

/// 包みの署名者：feature piv ならトークン、無ければ `--soft-key`。
fn bundle_signer(
    cfg: &OperatorConfig,
    soft_key: Option<&PathBuf>,
    pw: &str,
) -> Result<Arc<dyn BundleSigner>, Event> {
    #[cfg(feature = "piv")]
    if soft_key.is_none() {
        let serial = cfg.token_serial[match cfg.token {
            app_operator::config::TokenChoice::Primary => 0,
            app_operator::config::TokenChoice::Backup => 1,
        }];
        let pin = std::env::var("NRSD_TOKEN_PIN").unwrap_or_default();
        return Ok(Arc::new(app_operator::signer::piv::PivSigner::open(
            serial, &pin,
        )?));
    }
    let _ = cfg;
    soft(soft_key, pw)
}

fn token_keys(paths: &[PathBuf]) -> Result<Vec<core_ref::SignerKey>, Event> {
    paths
        .iter()
        .map(|p| {
            std::fs::read_to_string(p)
                .map(core_ref::SignerKey::EcdsaP256Pem)
                .map_err(|_| Event::new(core_common::error::Category::REF, 15))
        })
        .collect()
}

struct Keys {
    set: RoleKeySet,
    offline: Arc<dyn BundleSigner>,
}

fn role_keys(cfg: &OperatorConfig, token_pub: &[PathBuf], pw: &str) -> Result<Keys, Event> {
    let offline = soft(cfg.offline_key.as_ref(), pw)?;
    let online = soft(cfg.online_key.as_ref(), pw)?;
    let set = RoleKeySet::standard(
        offline.public_key(),
        token_keys(token_pub)?,
        online.public_key(),
    );
    Ok(Keys { set, offline })
}

fn run(cli: Cli) -> Result<(), Event> {
    let pw = password(&cli.password_env);
    let mut cfg = OperatorConfig::load();
    let schema = Schema::new();
    match cli.cmd {
        Cmd::Config {
            clone,
            update_key,
            offline_key,
            online_key,
        } => {
            if clone.is_some() {
                cfg.clone = clone;
            }
            if update_key.is_some() {
                cfg.update_key = update_key;
            }
            if offline_key.is_some() {
                cfg.offline_key = offline_key;
            }
            if online_key.is_some() {
                cfg.online_key = online_key;
            }
            cfg.save()?;
            println!("{}", serde_json::to_string_pretty(&cfg).unwrap_or_default());
        }
        Cmd::Keygen { out, comment } => {
            let k = KeyFile::generate()?;
            k.save(&out, &pw, &comment)?;
            println!("{}", k.public().to_tauri_string());
        }
        Cmd::Validate => {
            let issues = Editor::validate(&ws(&cfg)?, &schema)?;
            if issues.is_empty() {
                println!("ok");
            } else {
                println!("{}", BundleBuilder::issues_text(&issues));
                std::process::exit(2);
            }
        }
        Cmd::Table {
            file,
            row,
            field,
            lang,
            value,
        } => Editor::edit_table(&ws(&cfg)?, &file, &row, &field, lang.as_deref(), &value)?,
        Cmd::Text { file, body_file } => {
            let body = std::fs::read_to_string(&body_file)
                .map_err(|_| Event::new(core_common::error::Category::REF, 13))?;
            Editor::edit_text(&ws(&cfg)?, &file, &body)?;
        }
        Cmd::Build {
            issued_at,
            soft_key,
        } => {
            let w = ws(&cfg)?;
            let signer = bundle_signer(&cfg, soft_key.as_ref(), &pw)?;
            let at = issued_at.unwrap_or_else(app_operator::now_rfc3339);
            let r = BundleBuilder::build(&w, &schema, signer, &at, Vec::new())?;
            println!("version {} (previous {:?})", r.out.version, r.previous);
            println!(
                "added {:?}\nremoved {:?}\nchanged {:?}",
                r.diff.added, r.diff.removed, r.diff.changed
            );
            for w in r.warnings {
                println!("budget {}: {}/{}", w.path, w.used, w.budget);
            }
        }
        Cmd::DevBundle {
            out,
            root_out,
            issued_at,
        } => {
            let root = std::env::current_dir().map_err(|_| app_operator::r#ref(14))?;
            let root = app_operator::workspace::find_repo_root(&root)?;
            let at = issued_at.unwrap_or_else(app_operator::now_rfc3339);
            let r = app_operator::devbundle::write_dev_bundle(&root, &out, &at)?;
            if let Some(p) = root_out {
                if let Some(d) = p.parent() {
                    std::fs::create_dir_all(d).map_err(|_| app_operator::r#ref(10))?;
                }
                std::fs::write(&p, &r.trusted_root).map_err(|_| app_operator::r#ref(10))?;
            }
            println!("dev bundle version {} at {}", r.version, r.out.display());
        }
        Cmd::Errata {
            file,
            since,
            ja,
            zh,
            en,
            soft_key,
        } => {
            let w = ws(&cfg)?;
            let signer = bundle_signer(&cfg, soft_key.as_ref(), &pw)?;
            let r = BundleBuilder::mark_errata(
                &w,
                signer,
                &app_operator::now_rfc3339(),
                vec![ErrataItem {
                    file,
                    since,
                    reason: Text3 { ja, zh, en },
                }],
            )?;
            println!(
                "version {} corrections {}",
                r.out.version,
                r.out.index.corrections.len()
            );
        }
        Cmd::Iana {
            accept,
            app_version,
        } => {
            let w = ws(&cfg)?;
            let http = core_net::http::Http::new(&app_version)?;
            let fetched = IanaBootstrap::fetch(&http, &app_version)?;
            for (name, d) in IanaBootstrap::diff(&w, &fetched) {
                println!(
                    "{name}: +{} -{} ~{}",
                    d.added.len(),
                    d.removed.len(),
                    d.changed.len()
                );
            }
            if accept {
                for p in IanaBootstrap::accept(&w, &fetched)? {
                    println!("wrote {p}");
                }
            }
        }
        Cmd::TufInit { token_pub } => {
            let w = ws(&cfg)?;
            let k = role_keys(&cfg, &token_pub, &pw)?;
            TufRepo::new(w.tuf_dir()).init_root(&k.set, &[k.offline], Expiry::default().root)?;
            println!("1.root.json");
        }
        Cmd::TufRotate { token_pub } => {
            let w = ws(&cfg)?;
            let k = role_keys(&cfg, &token_pub, &pw)?;
            TufRepo::new(w.tuf_dir()).rotate_root(&k.set, &[k.offline], Expiry::default().root)?;
            println!("rotated");
        }
        Cmd::TufTargets { token_pub } => {
            let w = ws(&cfg)?;
            let k = role_keys(&cfg, &token_pub, &pw)?;
            let v = TufRepo::new(w.tuf_dir()).sign_targets(
                &k.set,
                &[k.offline],
                Expiry::default().targets,
            )?;
            println!("{v}.targets.json");
        }
        Cmd::TufRelease {
            dist,
            version,
            minimum_version,
        } => {
            let w = ws(&cfg)?;
            let offline = soft(cfg.offline_key.as_ref(), &pw)?;
            let targets: Vec<ReleaseTarget> = dist
                .iter()
                .map(|p| ReleaseTarget::from_file(p, &version, minimum_version.as_deref()))
                .collect::<Result<_, _>>()?;
            let v = TufRepo::new(w.tuf_dir()).sign_release(
                &[offline],
                Expiry::default().release,
                &targets,
            )?;
            println!("{v}.release.json");
        }
        Cmd::TufOnline => {
            let w = ws(&cfg)?;
            let online = soft(cfg.online_key.as_ref(), &pw)?;
            let (s, t) = TufRepo::new(w.tuf_dir()).sign_online(&[online], Expiry::default())?;
            println!("{s}.snapshot.json timestamp.json({t})");
        }
        Cmd::VerifyHashes { dir, sums } => {
            let text = std::fs::read_to_string(&sums)
                .map_err(|_| Event::new(core_common::error::Category::UPD, 8))?;
            for n in ReleaseSigner::verify_hashes(&dir, &text)? {
                println!("ok {n}");
            }
        }
        Cmd::SignUpdate { artifact, version } => {
            let key = KeyFile::load(
                cfg.update_key
                    .as_ref()
                    .ok_or_else(|| Event::new(core_common::error::Category::UPD, 6))?,
                &pw,
            )?;
            let unix = time::OffsetDateTime::now_utc().unix_timestamp();
            ReleaseSigner::sign_update(&key, &artifact, &version, unix)?;
            println!("{}.sig", artifact.display());
        }
        Cmd::AppTar { app, out } => {
            ReleaseSigner::make_app_tar_gz(&app, &out)?;
            println!("{}", out.display());
        }
        Cmd::UpdateJson {
            version,
            notes_file,
            github_base,
            mirror_base,
            artifact,
            dir,
        } => {
            let w = ws(&cfg)?;
            let notes = std::fs::read_to_string(&notes_file)
                .map_err(|_| Event::new(core_common::error::Category::REF, 8))?;
            let mut arts = Vec::new();
            for a in artifact {
                let (platform, file) = a
                    .split_once('=')
                    .ok_or_else(|| Event::new(core_common::error::Category::REF, 8))?;
                let sig = std::fs::read_to_string(dir.join(format!("{file}.sig")))
                    .map_err(|_| Event::new(core_common::error::Category::REF, 8))?;
                arts.push((
                    platform.to_string(),
                    file.to_string(),
                    sig.trim().to_string(),
                ));
            }
            let (gh, mirror) = ReleaseSigner::make_update_json_pair(
                &schema,
                &version,
                notes.trim(),
                &app_operator::now_rfc3339(),
                &github_base,
                &mirror_base,
                &arts,
            )?;
            let d = w.update_dir();
            std::fs::create_dir_all(&d)
                .map_err(|_| Event::new(core_common::error::Category::REF, 14))?;
            std::fs::write(
                d.join("latest.json"),
                serde_json::to_vec_pretty(&gh).unwrap_or_default(),
            )
            .map_err(|_| Event::new(core_common::error::Category::REF, 14))?;
            std::fs::write(
                d.join("latest.mirror.json"),
                serde_json::to_vec_pretty(&mirror).unwrap_or_default(),
            )
            .map_err(|_| Event::new(core_common::error::Category::REF, 14))?;
            println!("{}", d.display());
        }
        Cmd::UsbExport { src, dest } => {
            let m = Publisher::export_usb(&src, &dest)?;
            println!("{}", m.display());
        }
        Cmd::UsbVerify { dir } => {
            for p in Publisher::verify_usb(&dir)? {
                println!("ok {p}");
            }
        }
        Cmd::UsbClear { dir } => Publisher::clear_usb(&dir)?,
        Cmd::Commit {
            message,
            no_sign,
            push,
            pr,
        } => {
            let h = Publisher::commit_and_pr(
                &ws(&cfg)?,
                &message,
                GitOptions {
                    sign: !no_sign,
                    push,
                    pr,
                },
            )?;
            println!("{h}");
        }
    }
    Ok(())
}
