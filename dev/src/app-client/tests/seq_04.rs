// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! L1 S-04 確かめる（T-L1-04）：自分の出力、他人の署名、同封文書のフォルダー（一致・改変・欠け）、手がかりの比較と書き出し。

use std::path::PathBuf;

use app_client::commands::{editor, exporting as ex, startup as st, works};
use app_client::startup::Startup;
use app_client::testing::*;

/// `pixels` が真なら、書き出しを `NRSD_PIXELS_OUT` に写す（T-L5-06。種で組んだ1本だけが写す）。
fn export_one(f: &Fx, pixels: bool) -> (PathBuf, PathBuf) {
    let p = photo_jpeg(&f.root.join(PHOTOS), "a.jpg", 480, 360);
    let t = editor::templates_create(&f.app).unwrap();
    let s = ex::create_session(
        &f.app,
        &ex::CreateSessionInput {
            name: "撮影".into(),
            photos: vec![p.clone()],
            template_id: t.id,
            purpose: ex::Purpose::Both,
            shoot: None,
            id_in_filename: true,
            presets: vec![],
            coholder: None,
            grant_id: None,
            dest: None,
            editing: false,
            role: None,
        },
    )
    .unwrap();
    ex::auto_place_all(&f.app, &s.id).unwrap();
    let opts = ex::get_scope_options(&f.app).unwrap();
    ex::set_scope(&f.app, &s.id, &opts.bases[0].id, &["JP".to_string()]).unwrap();
    let out = f.root.join("out");
    std::fs::create_dir_all(&out).unwrap();
    ex::start_export(&f.app, &s.id, &out).unwrap();
    for _ in 0..900 {
        if !ex::export_result(&f.app, &s.id).unwrap().running {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    let r = ex::export_result(&f.app, &s.id).unwrap();
    assert!(r.failures.is_empty(), "{:?}", r.failures);
    let delivery = r
        .output_dirs
        .iter()
        .find(|d| d.join("00_INDEX.txt").exists())
        .unwrap()
        .clone();
    // T-L5-06（3 OS の画素の差）：CI の pixels の job が NRSD_PIXELS_OUT に出力を集める（tools/pixel_diff.py）。
    // 「同じ作業」になるよう、写す試験は識別番号の種で組む（app-client の段1設計 決め132）
    if let Some(dir) = std::env::var_os("NRSD_PIXELS_OUT").filter(|_| pixels) {
        let dir = PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        // 名前は OS をまたいで同じに（識別番号は実行ごとに変わる）：<delivery|sns>_<順>.<拡張子>
        for d in &r.output_dirs {
            let kind = if d.join("00_INDEX.txt").exists() {
                "delivery"
            } else {
                "sns"
            };
            let mut files = walk_images(d);
            files.sort();
            for (i, e) in files.iter().enumerate() {
                let ext = e.extension().and_then(|x| x.to_str()).unwrap_or("bin");
                std::fs::copy(e, dir.join(format!("{kind}_{i:03}.{ext}"))).unwrap();
            }
        }
    }
    (p, delivery)
}

fn walk_images(d: &std::path::Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(rd) = std::fs::read_dir(d) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                out.extend(walk_images(&p));
            } else if matches!(
                p.extension().and_then(|x| x.to_str()),
                Some("jpg" | "jpeg" | "png" | "webp")
            ) {
                out.push(p);
            }
        }
    }
    out
}

#[test]
fn s04_inspect_own_output_foreign_file_and_enclosure_folder() {
    // 3 OS の画素を比べる書き出し（T-L5-06）は、同じ識別番号の並びで組む（app-client の段1設計 決め132）
    let f = build_with(BuildOpts {
        app_version: "0.1.0".into(),
        with_models: true,
        self_update: true,
        work_id_seed: Some(0x5EED),
        ..Default::default()
    });
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    st::record_consent(&f.app, "1", true).unwrap();
    let (original, delivery) = export_one(&f, true);
    // S-04a：自分の出力
    let out_file = std::fs::read_dir(&delivery)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .find(|p| p.extension().is_some_and(|e| e == "jpg"))
        .unwrap();
    let insp = works::inspect_image(&f.app, &out_file).unwrap();
    assert_eq!(
        insp.existing,
        core_sign::inspector::ExistingSignature::OwnRoot
    );
    assert!(insp.has_identity_assertion);
    // 3 OS の画素の差を許す分（P-10 の段1設計 決め50）でも透かしが働く：受け渡し用の透かしが読め、マニフェストの
    // soft-binding の番号（TrustMark の C2PA の形「1*」と61ビットの字。core-mark の段1設計 決め25）と同じ。CI の pixels
    // の job が3つの OS で見る
    let wm = insp.watermark_id.expect("受け渡し用の透かしが読める");
    assert_eq!(
        insp.soft_binding_value.as_deref(),
        Some(
            core_common::hash::hex(&core_mark::watermark::SoftBindingValue::from_work_id(wm).bits)
                .as_str()
        ),
        "透かしの番号がマニフェストの soft-binding の番号と同じ"
    );
    assert_eq!(
        insp.expected_notice_code.map(|c| c.display()),
        Some(app_client::commands::identity::notice_code(&f.app).unwrap())
    );
    // 署名の無いファイル（原本）
    let plain = works::inspect_image(&f.app, &original).unwrap();
    assert_eq!(
        plain.existing,
        core_sign::inspector::ExistingSignature::None
    );
    assert!(plain.signer.is_none());
    // S-04b：同封文書のフォルダー（一致 → 改変 → 欠け）
    let ok = works::verify_enclosure_folder(&f.app, &delivery).unwrap();
    fixture("verify_enclosure_folder", &ok);
    assert!(
        ok.mismatched.is_empty()
            && ok.missing.is_empty()
            && ok.extra.is_empty()
            && !ok.matched.is_empty(),
        "{ok:?}"
    );
    let readme = delivery.join("00_RIGHTS_README.txt");
    let bytes = std::fs::read(&readme).unwrap();
    std::fs::write(&readme, [bytes.as_slice(), b"x"].concat()).unwrap();
    let tampered = works::verify_enclosure_folder(&f.app, &delivery).unwrap();
    assert!(!tampered.mismatched.is_empty(), "{tampered:?}");
    std::fs::remove_file(&readme).unwrap();
    let missing = works::verify_enclosure_folder(&f.app, &delivery).unwrap();
    assert!(!missing.missing.is_empty(), "{missing:?}");
    // 余分：同封文書の前置きが付き、目録に無いファイル（段1設計 決め159。T-L1-04）
    std::fs::write(delivery.join("00_RIGHTS_EXTRA.txt"), b"x").unwrap();
    let extra = works::verify_enclosure_folder(&f.app, &delivery).unwrap();
    assert_eq!(
        extra.extra,
        vec!["00_RIGHTS_EXTRA.txt".to_string()],
        "{extra:?}"
    );
    // S-04c：手がかり（自分の出力は自分の作品データと関わる）
    let clues = works::clues(&f.app, &out_file).unwrap();
    fixture("clues", &clues);
    let (pdf, txt) = works::export_clues(&f.app, &out_file, &f.root.join("clues")).unwrap();
    fixture("export_clues", &(pdf.clone(), txt.clone()));
    assert!(std::fs::read(&pdf).unwrap().starts_with(b"%PDF"));
    assert!(txt.exists());
    // 第6章 3.4 の報告書の形（文言の題と欄の名。JSON の字でない。core-case の決め47、app-client の決め96）
    let body = std::fs::read_to_string(&txt).unwrap();
    let title = core_common::text::text(
        "core.case.report.clues_title",
        &Default::default(),
        f.app.lang(),
    );
    assert!(!body.trim_start().starts_with('{'), "{body}");
    assert!(body.contains(&title), "{body}");
    let m = app_client::commands::cases::match_image(&f.app, &out_file).unwrap();
    fixture("match_image", &m);
    // 記録の訂正・元の投稿（第2章 4.2、第3章 7.2）
    // 受け渡し用の作品（同封文書を持つ方。並列の書き出しでは並びが揺れるので stream で選ぶ）
    // 一覧は要約（app-client の決め76）なので、受け渡し用かは詳細で見る
    let all = works::list_works(&f.app, &core_sign::works::Query::default());
    let id = all
        .iter()
        .map(|s| s.id.clone())
        .find(|id| {
            works::work_detail(&f.app, id)
                .is_some_and(|d| d.data.stream == core_sign::model::Stream::Delivery)
        })
        .expect("受け渡し用の作品");
    works::record_published(
        &f.app,
        &id,
        core_sign::model::Published {
            url: "https://x.com/aya/status/1".into(),
            platform: Some("x".into()),
            posted_on: Some("2026-10-12".into()),
        },
    )
    .unwrap();
    fixture("record_published", &());
    // 段1設計 決め130（(73)。第3章 7.2）：投稿先が無ければ URL から投稿先の規則で補い、投稿の日は入れた時だけ
    works::record_published(
        &f.app,
        &id,
        core_sign::model::Published {
            url: "https://x.com/aya/status/2".into(),
            platform: None,
            posted_on: None,
        },
    )
    .unwrap();
    let second = works::work_detail(&f.app, &id).unwrap().published[1].clone();
    assert_eq!(second.platform.as_deref(), Some("x"));
    assert_eq!(second.posted_on, None);
    works::correct_work(
        &f.app,
        &id,
        vec![core_sign::model::Changed {
            field: "shoot".into(),
            before: serde_json::json!(null),
            after: serde_json::json!("夏"),
        }],
    )
    .unwrap();
    fixture("correct_work", &());
    let d = works::work_detail(&f.app, &id).unwrap();
    assert_eq!(d.published.len(), 2);
    assert_eq!(d.corrections.len(), 1);
    // 撮影の名前の表示の訂正をもう1度：一覧の要約・詳細・撮影の名前の絞りは訂正の後の値（第3章 7.2、G-12。
    // core-sign の決め46 (c)、app-client の決め76）
    works::correct_work(
        &f.app,
        &id,
        vec![core_sign::model::Changed {
            field: "shoot".into(),
            before: serde_json::json!("夏"),
            after: serde_json::json!("夏の撮影"),
        }],
    )
    .unwrap();
    let d2 = works::work_detail(&f.app, &id).unwrap();
    assert_eq!(d2.shoot_now.as_deref(), Some("夏の撮影"));
    let listed = works::list_works(&f.app, &core_sign::works::Query::default());
    assert_eq!(
        listed
            .iter()
            .find(|s| s.id == id)
            .and_then(|s| s.shoot.clone())
            .as_deref(),
        Some("夏の撮影")
    );
    let by_shoot = core_sign::works::Query {
        shoot: Some("夏の撮影".into()),
        ..Default::default()
    };
    assert_eq!(
        works::list_works(&f.app, &by_shoot)
            .iter()
            .map(|s| s.id.clone())
            .collect::<Vec<_>>(),
        vec![id.clone()]
    );
    // 訂正の命令は表示の訂正の欄（撮影の名前・共同の権利者の名）だけを受ける。許可範囲は訂正しない（第5章 2.4。
    // app-client の決め79）。共同の権利の書面の無い作品の共同の権利者の訂正も断る
    let refused = |field: &str| {
        works::correct_work(
            &f.app,
            &id,
            vec![core_sign::model::Changed {
                field: field.into(),
                before: serde_json::json!(null),
                after: serde_json::json!("x"),
            }],
        )
        .unwrap_err()
        .number_text()
    };
    assert_eq!(refused("rights.scope_id"), "INP-024");
    assert_eq!(refused("coholder"), "INP-024");
    let (dir, files) = works::regenerate_enclosure(&f.app, &id, &f.root.join("regen")).unwrap();
    fixture("regenerate_enclosure", &(dir.clone(), files.clone()));
    // 戻りの2つ目は当時の版と違ったファイルの一覧（同じ版なら空）。再生成した同封文書は置き場にある
    assert!(
        dir.join("00_RIGHTS_README.txt").exists() && dir.join("00_RIGHTS.json").exists(),
        "{dir:?} {files:?}"
    );
    let errata = works::errata(&f.app, &id, Some(&f.root.join("errata")));
    fixture("errata", &errata.clone().unwrap_or_default());
    let past = app_client::commands::identity_status::add_past_root_from_image(&f.app, &out_file);
    fixture("add_past_root_from_image", &past.as_ref().ok().cloned());
    assert_clean(&f);
    cleanup(f);
}

/// 照合と記録した出力の場所は作品の要約から答え、連鎖の行を読まない（第10章 3.4。段1設計 決め80、段2設計 項5 (a)）。
/// 段1設計 決め86：作業に入った写真は置く前で、`place_pending` が全部を置き、取り消しの履歴の段を増やさない（第4章 7.2 の
/// 「時間」の1・5）。置く前が無ければ0。
/// T-L1-04 の「D-2 の good・bad」（段1設計 決め162。試験の設計書 04 の D-2、第3章 10.2）：c2pa-org の公開の試験ファイルを
/// 確かめると、good（claim と親の素材）は身元の記録を持たない署名（②）、bad（署名が通らない・ハードの結び付けの食い違い）は
/// 改ざん（⑤）。置き場は `tools/fetch_c2pa_testfiles.py` が置き、`NRSD_C2PA_SAMPLES` で渡して `--ignored` で流す（CI の
/// test の job。P-10 の段1設計 決め104）。
#[test]
#[ignore]
fn s04_public_samples_good_and_bad() {
    use core_sign::inspector::ExistingSignature;
    let dir = PathBuf::from(
        std::env::var("NRSD_C2PA_SAMPLES").expect("NRSD_C2PA_SAMPLES に見本の置き場"),
    );
    let f = fx();
    Startup::run(&f.app).unwrap();
    pick(&f.app, &dir);
    let inspect = |name: &str| works::inspect_image(&f.app, &dir.join(name)).unwrap();
    let good = inspect("adobe-20220124-CA.jpg");
    assert_eq!(
        good.existing,
        ExistingSignature::ToolOnly,
        "{:?}",
        good.validation_codes
    );
    for name in ["adobe-20220124-E-sig-CA.jpg", "adobe-20220124-E-dat-CA.jpg"] {
        let bad = inspect(name);
        assert_eq!(
            bad.existing,
            ExistingSignature::Tampered,
            "{name}: {:?}",
            bad.validation_codes
        );
    }
    cleanup(f);
}

#[test]
fn s04_place_pending_places_without_history() {
    let f = build("0.1.0", true);
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    st::record_consent(&f.app, "1", true).unwrap();
    let dir = f.root.join(PHOTOS);
    let photos = vec![
        photo_jpeg(&dir, "a.jpg", 480, 360),
        photo_jpeg(&dir, "b.jpg", 480, 360),
    ];
    let t = editor::templates_create(&f.app).unwrap();
    let s = ex::create_session(
        &f.app,
        &ex::CreateSessionInput {
            name: "撮影".into(),
            photos,
            template_id: t.id,
            purpose: ex::Purpose::Sns,
            shoot: None,
            id_in_filename: true,
            presets: vec![],
            coholder: None,
            grant_id: None,
            dest: None,
            editing: false,
            role: None,
        },
    )
    .unwrap();
    let pending = |f: &Fx| {
        f.app
            .sessions()
            .photos_of(&s.id)
            .iter()
            .filter(|p| p.status == core_work::model::PhotoStatus::Pending)
            .count()
    };
    assert_eq!(pending(&f), 2, "作業に入った写真は置く前");
    let target = editor::EditTarget::Session {
        id: s.id,
        photo: None,
    };
    let steps = editor::history(&f.app, &target).len();
    let n = ex::place_pending(&f.app, &s.id).unwrap();
    fixture("place_pending", &n);
    assert_eq!(n, 2);
    assert_eq!(pending(&f), 0, "全部を置いた");
    assert_eq!(
        editor::history(&f.app, &target).len(),
        steps,
        "最初の自動配置は段にしない"
    );
    assert_eq!(ex::place_pending(&f.app, &s.id).unwrap(), 0);
    cleanup(f);
}

/// 段1設計 決め87：開く時に読めるようになった写真は、段にしない置き方で置く（第4章 7.2 の「時間」の5、12.2）。
/// 開き直しは開いた作業の表から除いてから（アプリを開き直したのと同じ道）。
#[test]
fn s04_readable_again_is_placed_without_history() {
    use core_work::model::PhotoStatus;
    let f = build("0.1.0", true);
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    st::record_consent(&f.app, "1", true).unwrap();
    let a = photo_jpeg(&f.root.join(PHOTOS), "a.jpg", 480, 360);
    let good = std::fs::read(&a).unwrap();
    let t = editor::templates_create(&f.app).unwrap();
    let s = ex::create_session(
        &f.app,
        &ex::CreateSessionInput {
            name: "撮影".into(),
            photos: vec![a.clone()],
            template_id: t.id,
            purpose: ex::Purpose::Sns,
            shoot: None,
            id_in_filename: true,
            presets: vec![],
            coholder: None,
            grant_id: None,
            dest: None,
            editing: false,
            role: None,
        },
    )
    .unwrap();
    ex::place_pending(&f.app, &s.id).unwrap();
    let status = |f: &Fx| f.app.sessions().photos_of(&s.id)[0].status;
    let reopen = |f: &Fx| {
        f.app.open_sessions.lock().unwrap().remove(&s.id);
        ex::open_session(&f.app, &s.id).unwrap();
    };
    std::fs::write(&a, b"broken").unwrap();
    reopen(&f);
    assert_eq!(status(&f), PhotoStatus::Unreadable);
    let target = editor::EditTarget::Session {
        id: s.id,
        photo: None,
    };
    let steps = editor::history(&f.app, &target).len();
    std::fs::write(&a, &good).unwrap();
    reopen(&f);
    let now = status(&f);
    assert!(
        now != PhotoStatus::Pending && now != PhotoStatus::Unreadable,
        "置かれる {now:?}"
    );
    assert_eq!(
        editor::history(&f.app, &target).len(),
        steps,
        "最初の配置は段にしない"
    );
    cleanup(f);
}

/// 書き出した後に作品の流れのフォルダーを退けても、照合は一致を返し、記録した範囲の外の出力の場所を開ける。
#[test]
fn s04_summaries_answer_without_chain() {
    let f = build("0.1.0", true);
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    st::record_consent(&f.app, "1", true).unwrap();
    let (_, delivery) = export_one(&f, false);
    let out_file = std::fs::read_dir(&delivery)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .find(|p| p.extension().is_some_and(|e| e == "jpg"))
        .unwrap();
    // 範囲の外のフォルダーを出力の場所に足す（訂正版の口と同じ、core-sign の訂正の行）
    let outside = tempdir();
    let id = works::list_works(&f.app, &core_sign::works::Query::default())[0]
        .id
        .clone();
    f.app
        .works
        .correct(
            &id,
            vec![core_sign::model::Changed {
                field: "output.locations".into(),
                before: serde_json::json!(null),
                after: serde_json::json!([outside.to_string_lossy()]),
            }],
            "0.1.0",
        )
        .unwrap();
    // G-11 の出力のフォルダーの並びも訂正の後の場所（開く命令が許す場所と同じ。段1設計 決め84）
    let sid = f.app.sessions().recover()[0].id;
    let dirs = ex::export_result(&f.app, &sid).unwrap().output_dirs;
    assert!(dirs.contains(&outside), "{dirs:?}");
    // 作品の流れ（works/<年>/…）を退ける。索引の写しと記憶は残る
    let works_dir = f.app.paths.data_dir().join("works");
    let moved = f.root.join("works_moved");
    std::fs::create_dir_all(&moved).unwrap();
    for e in std::fs::read_dir(&works_dir).unwrap().flatten() {
        if e.path().is_dir() {
            std::fs::rename(e.path(), moved.join(e.file_name())).unwrap();
        }
    }
    let m = app_client::commands::cases::match_image(&f.app, &out_file).unwrap();
    assert!(!m.work_refs.is_empty(), "要約の照合の値から一致する {m:?}");
    ex::open_output_folder(&f.app, &outside).unwrap();
    let _ = std::fs::remove_dir_all(&outside);
    cleanup(f);
}
