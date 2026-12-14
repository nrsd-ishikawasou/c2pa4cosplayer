// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! T-L1-14（第1章 14.2 の目標1 の書き出しの途中の電源断と保存の途中の落ち、7.8、10.2）：書き出しと保存の途中で一時のファイルと `state/running` を残した記録から起動すると、
//! 後始末が走り、原本は変わらず、記録は壊れず、続きから書き出せる。行を足す途中で連鎖の流れの末尾に残った書きかけ
//! （第1章 10.2 の追記）は隔離の場所へ退き、壊れた記録としては知らせない。

use app_client::commands::{editor, exporting as ex, startup as st, works};
use app_client::jobs::BackgroundJobs;
use app_client::startup::Startup;
use app_client::testing::*;

#[test]
fn power_cut_during_export_is_cleaned_up_and_resumable() {
    let f = build("0.1.0", true);
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    st::record_consent(&f.app, "1", true).unwrap();
    let dir = f.root.join("photos");
    let p = photo_jpeg(&dir, "a.jpg", 320, 240);
    let sha_before = core_common::hash::hex(&core_common::hash::sha256_file(&p).unwrap());
    let t = editor::templates_create(&f.app).unwrap();
    let s = ex::create_session(
        &f.app,
        &ex::CreateSessionInput {
            name: "撮影".into(),
            photos: vec![p.clone()],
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
    ex::auto_place_all(&f.app, &s.id).unwrap();
    // 電源断の跡：待ち行列に載った一時の名前、作業のフォルダーの書きかけ、running の印
    let out = f.root.join("out");
    std::fs::create_dir_all(&out).unwrap();
    let temp = out.join("~$a_X.jpg.1.tmp");
    std::fs::write(&temp, b"half written").unwrap();
    f.app.export_queue.add_temp(&temp).unwrap();
    let work_tmp = f
        .app
        .paths
        .data_dir()
        .join("sessions")
        .join("~$work.json.9.tmp");
    std::fs::create_dir_all(work_tmp.parent().unwrap()).unwrap();
    std::fs::write(&work_tmp, b"{").unwrap();
    // 閉じずにもう1度起動 → 前回不正終了 → 後始末
    let r = Startup::run(&f.app).unwrap();
    assert!(!r.last_exit_was_clean);
    BackgroundJobs::schedule_all(&f.app.arc(), false);
    f.app.scheduler.run_pending();
    assert!(!temp.exists(), "待ち行列の一時の名前は消える");
    assert!(f.app.export_queue.temps().is_empty());
    assert_eq!(
        core_common::hash::hex(&core_common::hash::sha256_file(&p).unwrap()),
        sha_before,
        "原本は変わらない"
    );
    // 続きから書き出せる
    ex::start_export(&f.app, &s.id, &out).unwrap();
    for _ in 0..900 {
        if !ex::export_result(&f.app, &s.id).unwrap().running {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    let res = ex::export_result(&f.app, &s.id).unwrap();
    assert!(res.failures.is_empty(), "{:?}", res.failures);
    assert_eq!(
        works::list_works(&f.app, &core_sign::works::Query::default()).len(),
        1
    );
    // 連鎖の流れは末尾に足して書く（第1章 10.2）ので、行を足す途中の電源断の跡は流れの末尾の書きかけ。次の起動で
    // 退け、確定していない行なので壊れた記録としては知らせない（第1章 14.2「壊れた記録はない」）
    let data = f.app.paths.data_dir().to_path_buf();
    let stream = core_store::chain::all_streams(&data)
        .into_iter()
        .find(|s| s.starts_with("works/"))
        .expect("書き出しの後の作品の流れ");
    let mut torn = std::fs::OpenOptions::new()
        .append(true)
        .open(data.join(format!("{stream}.jsonl")))
        .unwrap();
    std::io::Write::write_all(&mut torn, b"{\"prev\":\"9a\0\0").unwrap();
    drop(torn);
    let _ = std::fs::remove_file(f.app.paths.state_dir().join("last-verify.json"));
    Startup::run(&f.app).unwrap();
    // 裏の検証の仕事（jobs.rs の VerifyChains）と同じ確かめを直に呼ぶ（裏のスレッドは1度目の起動で動いていて、
    // 積んだ仕事の終わりを待つ口が無い）。隔離した行か先端の不一致があれば「連鎖が壊れた」を知らせる条件
    let rep =
        core_store::startup::verify_all_on_startup(&f.app.paths, &f.app.chain, &f.app.work_index)
            .unwrap()
            .chains;
    assert!(
        rep.quarantined.is_empty() && rep.head_mismatch.is_empty(),
        "{:?} {:?}",
        rep.quarantined,
        rep.head_mismatch
    );
    assert_eq!(rep.torn, vec![stream.clone()]);
    assert_eq!(
        std::fs::read_dir(data.join(&stream).join("quarantine"))
            .unwrap()
            .count(),
        1,
        "書きかけを隔離の場所へ退ける"
    );
    assert_eq!(
        works::list_works(&f.app, &core_sign::works::Query::default()).len(),
        1
    );
    let _ = std::fs::remove_file(&work_tmp);
    assert_clean(&f);
    cleanup(f);
}
