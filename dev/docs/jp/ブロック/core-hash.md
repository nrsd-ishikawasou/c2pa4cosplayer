# core-hash（業務）

## 受ける節
- [第3章 6 照合用ハッシュ](../../../../docs/jp/design/03_基本設計書_署名処理.md#6-照合用ハッシュ)（PDQ、ISCC、距離の目安、8方向、画質の点）
- 役割と外部の部品：[第11章 7.1](../../../../docs/jp/design/11_基本設計書_開発基盤.md#71-rust-の部品の分け方)

## 依存
- 下：[core-common](core-common.md)。

## クラス図
```mermaid
classDiagram
  class Pdq {
    +hash(pixels: &Pixels) Result~PdqHash, Event~  %% 元の向き。5画素未満の辺は IMG-001
    +hash_all_orientations(pixels) Result~[PdqHash; 8], Event~  %% 本家の dihedral の8通り
    +distance(a, b) u32  %% ハミング
  }
  class PdqHash {
    +[u8; 32] bits
    +u8 quality  %% 0〜100
    +to_hex() String  %% 16進64文字（本家と同じ並び。作品データの欄）
    +from_hex(hex, quality) Option~PdqHash~
  }
  class Iscc {
    +compute(pixels, bytes) Result~IsccCode, Event~  %% iscc-lib の誤りは IMG-002（本ブロックで異常検出として記録）
    +content_match(a, b) bool  %% Content-Code の完全な一致
  }
  class IsccCode {
    +String content
    +String data
    +String instance
    +String composite  %% 3つを組んだ ISCC-CODE
  }
  Pdq --> PdqHash
  Iscc --> IsccCode
```

## 橋（このブロックが所有する操作）
|番号|操作（上の図）|使う側|由来|
|---|---|---|---|
|B-050|（欠番。SHA-256 とその16進は core-common の B-003。2026-12-09）|—|—|
|B-051|`Pdq`|sign・case|第3章 6、第6章 4|
|B-052|`Iscc`|sign・case|第3章 6|
- しきい値（距離15・31、画質50）は本ブロックが持たない。判定は core-case の `MatchPolicy`。
- `Pixels` は core-common の `Pixels8`（B-014）。core-image の `Image` から作り、呼ぶ側が渡す（core-hash は core-image に依存しない）。

## 算法（trait の後ろ）
- なし（全体実装設計書 9.1 の選択が無い）：PDQ（pdq-rs。本家の C++ の同梱。pdqhash は画質の値が合わず退けた。第11章 DD-11-4）と ISCC（iscc-lib。正規化は iscc-sdk と同じ PIL の L と bicubic を本ブロックが持つ）は切り替えず両方を計算し、しきい値と判定は core-case の `MatchPolicy`。

## データ設計
- 本ブロックは記録を書かない。値の形：PDQ は256ビット（16進64文字）と画質の点、ISCC は ISO 24138 の文字列3つ。記録先は作品データ（第3章 7.2。core-sign の頁）と事件記録（第6章 2.4。core-case の頁）。
