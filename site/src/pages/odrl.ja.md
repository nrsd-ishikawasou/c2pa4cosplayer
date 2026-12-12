## `nrsd:` の語（日本語）

同封文書 `00_RIGHTS.json`（ODRL 2.2 の Offer）で使う本システムの拡張の語です（基本設計 第5章 3.6）。接頭辞 `nrsd:` は `https://c2pa4cosplayer.nrsd.jp/ns/odrl/` です。

| 語 | 種類 | 意味 |
|---|---|---|
| `nrsd:commercialUse` | 操作（禁止） | 商用の利用（広告、商品化、有償の配布・販売） |
| `nrsd:removeProvenance` | 操作（禁止） | 照合データ（C2PA署名・不可視透かし・識別番号）を消すこと |
| `nrsd:aiTraining` | 操作 | AI の学習に使うこと |
| `nrsd:aiInference` | 操作 | AI の推論に使うこと |
| `nrsd:dataMining` | 操作 | データマイニングに使うこと |
| `nrsd:longEdgePixels` | 制約の左辺 | 画像の長辺の画素数 |
| `nrsd:personalDeviceStorage` | `purpose` の値 | 購入者本人の端末への保存 |
| `nrsd:personalUse` | `purpose` の値 | 私的な利用 |
| `nrsd:scope` | 方針の項目 | 許可範囲の短い表記（`P1`・`P2` と `A1`・`A2`・`A3` を `+` でつなぐ） |
| `nrsd:grantor` | 方針の項目（Party） | 承認を受けた者の出力の主たる権利者（ハンドルネームと告知コード） |
| `nrsd:coRightsHolder` | 方針の項目（Party） | 共同の権利者（ハンドルネームと告知コード） |

識別子：方針は `https://c2pa4cosplayer.nrsd.jp/id/policy/<一括処理の番号>`、権利者は `…/id/notice/<告知コード>`、対象は `…/id/work/<識別番号>`。方針の対象は、その一括処理の作品の集まり（`AssetCollection`。方針の識別子に `#works`）で、作品は `partOf` でその集まりに属します。これらは識別子であり、頁はありません。

機械が読む形：この名前空間の IRI は ODRL 2.2 の profile で、`00_RIGHTS.json` は `profile` でこれを宣言します。語の型（`odrl:Action`・`odrl:LeftOperand` 等）は [profile.ttl](profile.ttl)（Turtle）にあります。
