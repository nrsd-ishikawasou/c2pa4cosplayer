// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 境界の型の生成（全体実装設計書 第17稿 5）。feature `specta` の下だけ。
//! - `Num64`：64ビットの整数の欄に `#[specta(type = Num64)]` で指定し、TypeScript では `number`（JSON の整数は 2^53 まで）。
//! - `Unknown`：`serde_json::Value` の欄に指定し、TypeScript では `unknown`。
//! - 識別番号・告知コード・端末の番号は serde と同じく文字（`string`）に写す（ids.rs の `text_serde!`）。

use specta::{datatype::DataType, Type, Types};

pub use specta_typescript::Unknown;

/// 64ビットの整数の欄の写し先（TypeScript の `number`）。
pub struct Num64;

impl Type for Num64 {
    fn definition(types: &mut Types) -> DataType {
        <specta_typescript::Number as Type>::definition(types)
    }
}

macro_rules! text_type {
    ($t:ty) => {
        impl Type for $t {
            fn definition(types: &mut Types) -> DataType {
                <String as Type>::definition(types)
            }
        }
    };
}
text_type!(crate::ids::WorkId);
text_type!(crate::ids::NoticeCode);
text_type!(crate::ids::DeviceId);

/// 命令の関数から TypeScript を書く共通の部分（feature `bindgen`）。app-client の `gen-bindings` と app-operator の
/// `gen-operator-bindings` が使う（2つの道具に同じ描き方を書かない。app-operator の段1設計 決め25。2026-12-10 に app-client の
/// bindings.rs から移した）。
#[cfg(feature = "bindgen")]
pub mod gen {
    use specta::datatype::{DataType, Fields, Function};
    use specta::{Format, Types};
    use specta_serde::{Phase, PhasesFormat};
    use specta_typescript::Typescript;

    /// 命令の引数：Rust の名、線上の名（camelCase）、TypeScript の型。
    pub struct TsArg {
        pub name: String,
        pub key: String,
        pub ts: String,
    }

    /// 命令1つ：名、引数、戻りの TypeScript の型（無ければ `void`）。型の名前空間は `T.`。
    pub struct TsFn {
        pub name: String,
        pub args: Vec<TsArg>,
        pub ret: String,
    }

    /// Tauri の引数の名の規則（camelCase）。
    pub fn camel(s: &str) -> String {
        let mut out = String::new();
        let mut up = false;
        for c in s.chars() {
            if c == '_' {
                up = true;
            } else if up {
                out.extend(c.to_uppercase());
                up = false;
            } else {
                out.push(c);
            }
        }
        out
    }

    /// `Result<T, E>` は specta が名前のある `std::result::Result<T, E>` への参照（generics 付き）か `{ok, err}` の構造に出す。`T` を戻りに、無ければそのまま。
    fn unwrap_result(dt: &DataType, types: &Types) -> DataType {
        if let DataType::Reference(specta::datatype::Reference::Named(nr)) = dt {
            if let Some(ndt) = types.get(nr) {
                if ndt.name == "Result" {
                    if let specta::datatype::NamedReferenceType::Reference { generics, .. } =
                        &nr.inner
                    {
                        if let Some((_, t)) = generics.first() {
                            return t.clone();
                        }
                    }
                }
            }
        }
        if let DataType::Struct(s) = dt {
            if let Fields::Named(n) = &s.fields {
                let names: Vec<&str> = n.fields.iter().map(|(k, _)| k.as_ref()).collect();
                if names == ["ok", "err"] {
                    if let Some(t) = &n.fields[0].1.ty {
                        return t.clone();
                    }
                }
            }
        }
        dt.clone()
    }

    /// 浮動小数を `number` に寄せる。specta-typescript 0.0.12 は f32/f64 を `number | null`（NaN の置き場）に描くが、
    /// 線上は serde_json で NaN を拒むので null は来ない（第1章 6.2）。`Option<f32>` は Nullable が包むので `number | null` のまま。
    pub fn floats_to_number(dt: &mut DataType) {
        use specta::datatype::Primitive;
        match dt {
            DataType::Primitive(p @ (Primitive::f32 | Primitive::f64)) => *p = Primitive::i32,
            DataType::Primitive(_) | DataType::Generic(_) | DataType::Reference(_) => {}
            DataType::List(l) => floats_to_number(&mut l.ty),
            DataType::Map(m) => {
                floats_to_number(m.key_ty_mut());
                floats_to_number(m.value_ty_mut());
            }
            DataType::Struct(st) => fields_to_number(&mut st.fields),
            DataType::Enum(e) => e
                .variants
                .iter_mut()
                .for_each(|(_, v)| fields_to_number(&mut v.fields)),
            DataType::Tuple(t) => t.elements.iter_mut().for_each(floats_to_number),
            DataType::Nullable(inner) => floats_to_number(inner),
            DataType::Intersection(v) => v.iter_mut().for_each(floats_to_number),
        }
    }

    fn fields_to_number(f: &mut Fields) {
        match f {
            Fields::Unit => {}
            Fields::Unnamed(u) => u
                .fields
                .iter_mut()
                .filter_map(|x| x.ty.as_mut())
                .for_each(floats_to_number),
            Fields::Named(n) => n
                .fields
                .iter_mut()
                .filter_map(|(_, x)| x.ty.as_mut())
                .for_each(floats_to_number),
        }
    }

    /// 名前のある型は参照（`$s$.crate.module.Name`）、他は中身を書く。
    fn render(exp: &Typescript, types: &Types, dt: &DataType) -> Result<String, String> {
        match dt {
            DataType::Reference(r) => {
                specta_typescript::primitives::reference(exp, types, r).map_err(|e| e.to_string())
            }
            DataType::Nullable(inner) => Ok(format!("{} | null", render(exp, types, inner)?)),
            DataType::List(l) => Ok(format!("{}[]", render(exp, types, &l.ty)?)),
            _ => specta_typescript::primitives::inline(exp, types, dt).map_err(|e| e.to_string()),
        }
    }

    /// 根の名前空間を `T` として export する（`export import` の別名は verbatimModuleSyntax で使えない。2026-10-11 に ui の check で露見）。
    pub fn namespace_t(ts: &str) -> String {
        ts.replace("namespace $s$ {", "export namespace T {")
            .replace("$s$.", "T.")
            .lines()
            .filter(|l| !l.starts_with("export import "))
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// 型の全部を名前空間の形で書き、根を `T` にする。
    pub fn types_ts(types: &Types, header: String) -> Result<String, String> {
        let ts = Typescript::default()
            .layout(specta_typescript::Layout::Namespaces)
            .header(header)
            .export(types, PhasesFormat)
            .map_err(|e| e.to_string())?;
        Ok(namespace_t(&ts))
    }

    /// 命令ごとの引数（入力の相）と戻り（`Result` を外す）を描く。`mapped` は `PhasesFormat` で写した型。
    pub fn functions(fns: &[Function], mapped: &Types) -> Result<Vec<TsFn>, String> {
        let fmt = PhasesFormat;
        let exp = Typescript::default().layout(specta_typescript::Layout::Namespaces);
        let mut out = Vec::new();
        for f in fns {
            let mut args = Vec::new();
            for (name, dt) in f.args() {
                let dt = fmt
                    .map_type(mapped, dt)
                    .map_err(|e| e.to_string())?
                    .into_owned();
                let mut dt = specta_serde::select_phase_datatype(&dt, mapped, Phase::Deserialize);
                floats_to_number(&mut dt);
                // 名前のある参照は相を選んでも `_Serialize` の側に描かれる（specta-typescript 0.0.12）。引数は入力の形なので字句で `_Deserialize` に寄せる
                let ts = render(&exp, mapped, &dt)?.replace("_Serialize", "_Deserialize");
                args.push(TsArg {
                    name: name.to_string(),
                    key: camel(name),
                    ts: ts.replace("$s$.", "T."),
                });
            }
            let ret = match f.result() {
                Some(dt) => {
                    let dt = fmt
                        .map_type(mapped, dt)
                        .map_err(|e| e.to_string())?
                        .into_owned();
                    let dt = unwrap_result(&dt, mapped);
                    let mut dt =
                        specta_serde::select_phase_datatype(&dt, mapped, Phase::Deserialize);
                    floats_to_number(&mut dt);
                    render(&exp, mapped, &dt)?
                }
                None => "void".to_string(),
            };
            out.push(TsFn {
                name: f.name().to_string(),
                args,
                ret: ret.replace("$s$.", "T."),
            });
        }
        Ok(out)
    }

    /// `commands` の1つ（`invoke` は `runtime.ts` の差し込み口 `getInvoke` を通す）。
    pub fn command_line(f: &TsFn) -> String {
        let args: Vec<String> = f
            .args
            .iter()
            .map(|a| format!("{}: {}", a.key, a.ts))
            .collect();
        let keys: Vec<&str> = f.args.iter().map(|a| a.key.as_str()).collect();
        let obj = if keys.is_empty() {
            "{}".to_string()
        } else {
            format!("{{ {} }}", keys.join(", "))
        };
        format!(
            "  {}({}): Promise<{}> {{\n    return getInvoke()<{}>('{}', {obj});\n  }},\n",
            f.name,
            args.join(", "),
            f.ret,
            f.ret,
            f.name
        )
    }
}
