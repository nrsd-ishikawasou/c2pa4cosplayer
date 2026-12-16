// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 試験の手伝い：色差（CIE Lab と CIEDE2000）。core-image と core-render の試験が使う（feature `test-support`。段1設計 決め25）。
//! 白は sRGB の行列の和（D65）にそろえ、どの色空間の値も同じ白の Lab で比べる。

/// sRGB の行列（IEC 61966-2-1）の和。Lab の白。
const WHITE: [f64; 3] = [0.95047, 1.0, 1.08883];

fn xyz_to_lab(x: f64, y: f64, z: f64) -> [f64; 3] {
    let e = (6.0f64 / 29.0).powi(3);
    let f = |t: f64| {
        if t > e {
            t.cbrt()
        } else {
            t / (3.0 * (6.0f64 / 29.0).powi(2)) + 4.0 / 29.0
        }
    };
    let (fx, fy, fz) = (f(x / WHITE[0]), f(y / WHITE[1]), f(z / WHITE[2]));
    [116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz)]
}

/// sRGB の8ビットの値 → CIE Lab（D65。sRGB の白）。IEC 61966-2-1 の曲線と行列。
pub fn srgb8_to_lab(c: &[u8]) -> [f64; 3] {
    let lin = |v: u8| {
        let x = v as f64 / 255.0;
        if x <= 0.04045 {
            x / 12.92
        } else {
            ((x + 0.055) / 1.055).powf(2.4)
        }
    };
    let (r, g, b) = (lin(c[0]), lin(c[1]), lin(c[2]));
    let x = 0.4124564 * r + 0.3575761 * g + 0.1804375 * b;
    let y = 0.2126729 * r + 0.7151522 * g + 0.0721750 * b;
    let z = 0.0193339 * r + 0.1191920 * g + 0.9503041 * b;
    xyz_to_lab(x, y, z)
}

/// Adobe RGB (1998) の値（各成分 0〜1）→ CIE Lab（sRGB と同じ白）。Adobe RGB (1998) Color Image Encoding（2005-05）の
/// 曲線（563/256 の冪。線の部分は無い）と原色の xy（R 0.64, 0.33・G 0.21, 0.71・B 0.15, 0.06）。行列は原色の xy から、
/// RGB の (1, 1, 1) が白になるよう解く。製品の変換（moxcms の `new_adobe_rgb`）とは別の計算（core-render の段1設計 決め25）。
pub fn adobe_rgb_to_lab(c: [f64; 3]) -> [f64; 3] {
    let lin = c.map(|v| v.clamp(0.0, 1.0).powf(563.0 / 256.0));
    // 原色の XYZ（Y＝1）を列に、白を作る倍率 s を P·s＝白 で解く（Cramer）
    let col = |x: f64, y: f64| [x / y, 1.0, (1.0 - x - y) / y];
    let p = [col(0.64, 0.33), col(0.21, 0.71), col(0.15, 0.06)];
    let det = |m: [[f64; 3]; 3]| {
        m[0][0] * (m[1][1] * m[2][2] - m[2][1] * m[1][2])
            - m[1][0] * (m[0][1] * m[2][2] - m[2][1] * m[0][2])
            + m[2][0] * (m[0][1] * m[1][2] - m[1][1] * m[0][2])
    };
    let d = det(p);
    let s: [f64; 3] = std::array::from_fn(|k| {
        let mut m = p;
        m[k] = WHITE;
        det(m) / d
    });
    let xyz: [f64; 3] = std::array::from_fn(|row| (0..3).map(|k| p[k][row] * s[k] * lin[k]).sum());
    xyz_to_lab(xyz[0], xyz[1], xyz[2])
}

/// CIEDE2000（Sharma・Wu・Dalal 2005 の式。kL＝kC＝kH＝1）。
pub fn delta_e_2000(p: [f64; 3], q: [f64; 3]) -> f64 {
    let (l1, a1, b1) = (p[0], p[1], p[2]);
    let (l2, a2, b2) = (q[0], q[1], q[2]);
    let p7 = |x: f64| x.powi(7);
    let c_bar = ((a1 * a1 + b1 * b1).sqrt() + (a2 * a2 + b2 * b2).sqrt()) / 2.0;
    let g = 0.5 * (1.0 - (p7(c_bar) / (p7(c_bar) + p7(25.0))).sqrt());
    let (a1p, a2p) = ((1.0 + g) * a1, (1.0 + g) * a2);
    let (c1p, c2p) = ((a1p * a1p + b1 * b1).sqrt(), (a2p * a2p + b2 * b2).sqrt());
    let hue = |b: f64, a: f64| {
        if a == 0.0 && b == 0.0 {
            0.0
        } else {
            b.atan2(a).to_degrees().rem_euclid(360.0)
        }
    };
    let (h1p, h2p) = (hue(b1, a1p), hue(b2, a2p));
    let dlp = l2 - l1;
    let dcp = c2p - c1p;
    let dhp = if c1p * c2p == 0.0 {
        0.0
    } else if (h2p - h1p).abs() <= 180.0 {
        h2p - h1p
    } else if h2p - h1p > 180.0 {
        h2p - h1p - 360.0
    } else {
        h2p - h1p + 360.0
    };
    let d_hp = 2.0 * (c1p * c2p).sqrt() * (dhp.to_radians() / 2.0).sin();
    let lbp = (l1 + l2) / 2.0;
    let cbp = (c1p + c2p) / 2.0;
    let hbp = if c1p * c2p == 0.0 {
        h1p + h2p
    } else if (h1p - h2p).abs() <= 180.0 {
        (h1p + h2p) / 2.0
    } else if h1p + h2p < 360.0 {
        (h1p + h2p + 360.0) / 2.0
    } else {
        (h1p + h2p - 360.0) / 2.0
    };
    let t = 1.0 - 0.17 * (hbp - 30.0).to_radians().cos()
        + 0.24 * (2.0 * hbp).to_radians().cos()
        + 0.32 * (3.0 * hbp + 6.0).to_radians().cos()
        - 0.20 * (4.0 * hbp - 63.0).to_radians().cos();
    let dtheta = 30.0 * (-((hbp - 275.0) / 25.0).powi(2)).exp();
    let rc = 2.0 * (p7(cbp) / (p7(cbp) + p7(25.0))).sqrt();
    let sl = 1.0 + 0.015 * (lbp - 50.0).powi(2) / (20.0 + (lbp - 50.0).powi(2)).sqrt();
    let sc = 1.0 + 0.045 * cbp;
    let sh = 1.0 + 0.015 * cbp * t;
    let rt = -(2.0 * dtheta).to_radians().sin() * rc;
    ((dlp / sl).powi(2) + (dcp / sc).powi(2) + (d_hp / sh).powi(2) + rt * (dcp / sc) * (d_hp / sh))
        .sqrt()
}
