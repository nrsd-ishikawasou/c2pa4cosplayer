// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! x86_64 の CPU の水準の確かめ（第11章 3.1。段1設計 決め23、app-client の段1設計 決め145）。同梱の ONNX ランタイムの
//! 埋めと読みを CI で確かめた水準 x86-64-v2（psABI の7つの機能）を見る。x86_64 でない CPU は通す。殻が窓の前に呼ぶ。

/// この CPU が x86-64-v2 の機能（CMPXCHG16B・LAHF-SAHF・POPCNT・SSE3・SSE4.1・SSE4.2・SSSE3）を全部持つか。
pub fn supported() -> bool {
    #[cfg(target_arch = "x86_64")]
    {
        std::arch::is_x86_feature_detected!("cmpxchg16b")
            && lahf_sahf()
            && std::arch::is_x86_feature_detected!("popcnt")
            && std::arch::is_x86_feature_detected!("sse3")
            && std::arch::is_x86_feature_detected!("sse4.1")
            && std::arch::is_x86_feature_detected!("sse4.2")
            && std::arch::is_x86_feature_detected!("ssse3")
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        true
    }
}

/// LAHF・SAHF を 64 ビットの形で使えるか（CPUID の 0x8000_0001 の ECX の0番。std の見分けに無い）。拡張の葉の最大が
/// 0x8000_0001 に届かない CPU は持たないとする。
#[cfg(target_arch = "x86_64")]
fn lahf_sahf() -> bool {
    use core::arch::x86_64::{__cpuid, __get_cpuid_max};
    let (max, _) = __get_cpuid_max(0x8000_0000);
    max >= 0x8000_0001 && __cpuid(0x8000_0001).ecx & 1 != 0
}
