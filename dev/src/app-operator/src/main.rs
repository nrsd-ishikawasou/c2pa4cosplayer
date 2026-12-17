// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! `nrsd-operator`：運営者ツールの CLI（段1設計 1）。M-01（原稿・包み・IANA・TUF の reference）と M-02（配布物・更新の電子署名・TUF の release・USB）。
//! 合言葉は環境変数（既定 `NRSD_KEY_PASSWORD`）、トークンの PIN は `NRSD_TOKEN_PIN` で受ける。本体は画面と同じ `commands`（段1設計 決め14）。

use std::path::PathBuf;
use std::sync::Arc;

use app_operator::commands::{self, ArtifactRef};
use app_operator::config::OperatorConfig;
use app_operator::keyfile::KeyFile;
use app_operator::signer::SoftSigner;
use app_operator::tuf::{Expiry, TufRepo};
use app_operator::workspace::Workspace;
use clap::{Parser, Subcommand};
use core_common::error::Event;
use core_ref::{BundleSigner, Text3};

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
        /// 既にある鍵のファイルを置き換える（無ければ STO-011 で止める。tauri の `signer generate --force` と同じ）
        #[arg(long)]
        force: bool,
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
    /// 表に1行を足す（行は YAML の写像のファイル。`id`・`L`・`url` のどれかが要る。足した表が形に合わなければ書かない）
    TableAdd {
        #[arg(long)]
        file: String,
        #[arg(long)]
        row_file: PathBuf,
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
    /// TUF の root の版を上げる（鍵の入れ替え。第1章 18.3 の4）。前の版の鍵と新しい版の鍵の両方のしきい値で署名できなければ
    /// 書かない
    TufRotate {
        #[arg(long)]
        token_pub: Vec<PathBuf>,
        /// トークン（feature piv。PIN は NRSD_TOKEN_PIN）でも署名する（オフラインの鍵の事故で残る root の鍵）
        #[arg(long)]
        cosign: bool,
        /// 共に署名する鍵のファイル（開発・試験でトークンの代わり。合言葉は --password-env）
        #[arg(long)]
        cosign_soft_key: Option<PathBuf>,
        /// root の鍵を両方失った時：新しい鍵だけで前の最新の次の版を書く（既存の利用者は README から入れ直す）
        #[arg(long)]
        new_chain: bool,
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
    match run(cli) {
        Ok(()) => {}
        Err(e) => {
            eprintln!("{}", e.number_text());
            std::process::exit(1);
        }
    }
}

fn env_secret(env: &str) -> String {
    std::env::var(env).unwrap_or_default()
}

/// 包みの署名の秘密：トークン（feature piv で `--soft-key` が無い）なら PIN、他は鍵のファイルの合言葉。
fn bundle_secret(soft_key: Option<&PathBuf>, pw: &str) -> String {
    if cfg!(feature = "piv") && soft_key.is_none() {
        env_secret("NRSD_TOKEN_PIN")
    } else {
        pw.to_string()
    }
}

fn run(cli: Cli) -> Result<(), Event> {
    let pw = env_secret(&cli.password_env);
    match cli.cmd {
        Cmd::Config {
            clone,
            update_key,
            offline_key,
            online_key,
        } => {
            let mut cfg = OperatorConfig::load();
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
            commands::set_config(cfg.clone())?;
            println!("{}", serde_json::to_string_pretty(&cfg).unwrap_or_default());
        }
        Cmd::Keygen {
            out,
            comment,
            force,
        } => println!("{}", commands::keygen(out, pw, comment, force)?),
        Cmd::Validate => {
            let issues = commands::validate()?;
            if issues.is_empty() {
                println!("ok");
            } else {
                let text: Vec<String> = issues
                    .iter()
                    .map(|i| format!("{}: {}", i.file, i.what))
                    .collect();
                println!("{}", text.join("\n"));
                std::process::exit(2);
            }
        }
        Cmd::Table {
            file,
            row,
            field,
            lang,
            value,
        } => commands::edit_table(file, row, field, lang, value)?,
        Cmd::TableAdd { file, row_file } => {
            let row = std::fs::read_to_string(&row_file).map_err(|_| app_operator::r#ref(13))?;
            commands::add_table_row(file, row)?;
        }
        Cmd::Text { file, body_file } => {
            let body = std::fs::read_to_string(&body_file).map_err(|_| app_operator::r#ref(13))?;
            commands::edit_text(file, body)?;
        }
        Cmd::Build {
            issued_at,
            soft_key,
        } => {
            let secret = bundle_secret(soft_key.as_ref(), &pw);
            let r = commands::build(secret, soft_key, issued_at)?;
            println!("version {} (previous {:?})", r.version, r.previous);
            println!(
                "added {:?}\nremoved {:?}\nchanged {:?}",
                r.added, r.removed, r.changed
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
                core_common::atomic::replace_file(&p, &r.trusted_root)
                    .map_err(|_| app_operator::r#ref(10))?;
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
            let secret = bundle_secret(soft_key.as_ref(), &pw);
            let r = commands::errata(secret, file, since, Text3 { ja, zh, en }, soft_key)?;
            println!("version {} corrections {}", r.version, r.corrections);
        }
        Cmd::Iana {
            accept,
            app_version,
        } => {
            let r = commands::iana(accept, Some(app_version))?;
            for d in r.diffs {
                println!(
                    "{}: +{} -{} ~{}",
                    d.name,
                    d.added.len(),
                    d.removed.len(),
                    d.changed.len()
                );
            }
            for p in r.written {
                println!("wrote {p}");
            }
        }
        Cmd::TufInit { token_pub } => println!("{}", commands::tuf_init(token_pub, pw)?),
        Cmd::TufRotate {
            token_pub,
            cosign,
            cosign_soft_key,
            new_chain,
        } => {
            let co = (cosign || cosign_soft_key.is_some()).then(|| commands::Cosign {
                secret: bundle_secret(cosign_soft_key.as_ref(), &pw),
                soft_key: cosign_soft_key,
            });
            let v = commands::tuf_rotate(token_pub, pw, co, new_chain)?;
            if new_chain {
                println!("new chain {v}: existing installs cannot follow it and must reinstall from the README");
            } else {
                println!("rotated {v}");
            }
        }
        Cmd::TufTargets { token_pub } => {
            println!("{}.targets.json", commands::tuf_targets(token_pub, pw)?)
        }
        Cmd::TufRelease {
            dist,
            version,
            minimum_version,
        } => println!(
            "{}.release.json",
            commands::tuf_release(pw, dist, version, minimum_version)?
        ),
        Cmd::TufOnline => {
            // CI の `tuf-online` の仕事（画面には出さない。段1設計 決め14）
            let cfg = OperatorConfig::load();
            let w = Workspace::open(&cfg.clone_dir()?)?;
            let key = cfg
                .online_key
                .as_ref()
                .ok_or_else(|| Event::new(core_common::error::Category::UPD, 6))?;
            let online: Arc<dyn BundleSigner> =
                Arc::new(SoftSigner::new(&KeyFile::load(key, &pw)?));
            let (s, t) = TufRepo::new(w.tuf_dir()).sign_online(&[online], Expiry::default())?;
            println!("{s}.snapshot.json timestamp.json({t})");
        }
        Cmd::VerifyHashes { dir, sums } => {
            for n in commands::verify_hashes(dir, sums)? {
                println!("ok {n}");
            }
        }
        Cmd::SignUpdate { artifact, version } => {
            let shown = artifact.display().to_string();
            commands::sign_update(pw, artifact, version)?;
            println!("{shown}.sig");
        }
        Cmd::AppTar { app, out } => println!("{}", commands::app_tar(app, out)?),
        Cmd::UpdateJson {
            version,
            notes_file,
            github_base,
            mirror_base,
            artifact,
            dir,
        } => {
            let notes = std::fs::read_to_string(&notes_file)
                .map_err(|_| Event::new(core_common::error::Category::REF, 8))?;
            let mut arts = Vec::new();
            for a in artifact {
                let (platform, file) = a
                    .split_once('=')
                    .ok_or_else(|| Event::new(core_common::error::Category::REF, 8))?;
                arts.push(ArtifactRef {
                    platform: platform.to_string(),
                    file: file.to_string(),
                });
            }
            let d = commands::update_json(
                version,
                notes,
                github_base.to_string(),
                mirror_base.to_string(),
                arts,
                dir,
            )?;
            println!("{d}");
        }
        Cmd::UsbExport { src, dest } => println!("{}", commands::usb_export(src, dest)?),
        Cmd::UsbVerify { dir } => {
            for p in commands::usb_verify(dir)? {
                println!("ok {p}");
            }
        }
        Cmd::UsbClear { dir } => commands::usb_clear(dir)?,
        Cmd::Commit {
            message,
            no_sign,
            push,
            pr,
        } => println!("{}", commands::commit(message, !no_sign, push, pr)?),
    }
    Ok(())
}
