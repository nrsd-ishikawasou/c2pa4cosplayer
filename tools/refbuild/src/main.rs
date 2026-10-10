// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! `refbuild build [--root <repo>]`：源から `site/` を作る。`refbuild check [--root <repo>]`：入れてある `site/` と一致するか（CI）。
//! `refbuild sums [--write-reference]`：「確かめる」頁の SHA-256 を示し、`--write-reference` で `reference/src/minimum-version.yaml` に写す。

use std::path::PathBuf;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut cmd = None;
    let mut root: Option<PathBuf> = None;
    let mut write_reference = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--root" => {
                i += 1;
                root = args.get(i).map(PathBuf::from);
            }
            "--write-reference" => write_reference = true,
            c @ ("build" | "check" | "sums") => cmd = Some(c.to_string()),
            other => {
                eprintln!("unknown argument: {other}");
                std::process::exit(2);
            }
        }
        i += 1;
    }
    let root = match root {
        Some(r) => r,
        None => match refbuild::find_root(&std::env::current_dir().expect("cwd")) {
            Ok(r) => r,
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(2);
            }
        },
    };
    match cmd.as_deref() {
        Some("build") => {
            match refbuild::build(&root).and_then(|o| refbuild::write(&root, &o).map(|r| (o, r))) {
                Ok((o, removed)) => {
                    println!("wrote {} files to {}", o.len(), root.join("site").display());
                    for r in removed {
                        println!("removed {r}");
                    }
                }
                Err(e) => {
                    eprintln!("{e}");
                    std::process::exit(1);
                }
            }
        }
        Some("check") => match refbuild::check(&root) {
            Ok(d) if d.is_empty() => println!("site/ is up to date"),
            Ok(d) => {
                for l in &d {
                    println!("{l}");
                }
                eprintln!(
                    "{} differences: run `refbuild build` and commit the result",
                    d.len()
                );
                std::process::exit(1);
            }
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        },
        Some("sums") => match refbuild::build(&root) {
            Ok(o) => {
                print!("{}", String::from_utf8_lossy(&o["verify-sha256.txt"]));
                if write_reference {
                    match refbuild::write_reference_sums(&root, &o) {
                        Ok(true) => println!("reference/src/minimum-version.yaml updated"),
                        Ok(false) => {
                            println!("reference/src/minimum-version.yaml already up to date")
                        }
                        Err(e) => {
                            eprintln!("{e}");
                            std::process::exit(1);
                        }
                    }
                }
            }
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        },
        _ => {
            eprintln!("usage: refbuild build|check|sums [--root <repo>] [--write-reference]");
            std::process::exit(2);
        }
    }
}
