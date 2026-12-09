# core-hash (business)

## Sections taken
- [Chapter 3, 6 Matching hashes](../../../../docs/en/design/03_Basic Design_Signing.md#6-matching-hash) (PDQ, ISCC, guide distances, 8 orientations, quality score)
- Roles and external components: [Chapter 11, 7.1](../../../../docs/en/design/11_Basic Design_Development Base.md#71-how-the-rust-components-are-divided)

## Dependencies
- Below: [core-common](core-common.md).

## Class diagram
```mermaid
classDiagram
  class Pdq {
    +hash(pixels: &Pixels) Result~PdqHash, Event~  %% original orientation. A side under 5 pixels is IMG-001
    +hash_all_orientations(pixels) Result~[PdqHash; 8], Event~  %% the 8 dihedral variants of the original implementation
    +distance(a, b) u32  %% Hamming
  }
  class PdqHash {
    +[u8; 32] bits
    +u8 quality  %% 0 to 100
    +to_hex() String  %% 64 hexadecimal characters (the same order as the original; the field in work data)
    +from_hex(hex, quality) Option~PdqHash~
  }
  class Iscc {
    +compute(pixels, bytes) Result~IsccCode, Event~  %% an iscc-lib error is IMG-002 (recorded by this block as an anomaly detection)
    +content_match(a, b) bool  %% exact match of the Content-Code
  }
  class IsccCode {
    +String content
    +String data
    +String instance
    +String composite  %% the ISCC-CODE composed of the three
  }
  Pdq --> PdqHash
  Iscc --> IsccCode
```

## Bridges (operations owned by this block)
|No.|Operation (in the diagram above)|Used by|Origin|
|---|---|---|---|
|B-050|(Unused. SHA-256 and its hexadecimal are core-common's B-003; 2026-12-09)|—|—|
|B-051|`Pdq`|sign, case|Chapter 3, 6; Chapter 6, 4|
|B-052|`Iscc`|sign, case|Chapter 3, 6|
- The thresholds (distances 15 and 31, quality 50) are not held by this block. The judgment is core-case's `MatchPolicy`.
- `Pixels` is core-common's `Pixels8` (B-014). It is made from core-image's `Image` and passed by the caller (core-hash does not depend on core-image).

## Algorithms (behind traits)
- None (there is no choice in the sense of Overall Implementation Design 9.1): PDQ (pdq-rs, bundling the original C++; pdqhash was rejected because its quality value does not agree; Chapter 11, DD-11-4) and ISCC (iscc-lib; this block holds the normalization, the same PIL grayscale and bicubic as iscc-sdk) are not switched but both computed, and the thresholds and the judgment are core-case's `MatchPolicy`.

## Data design
- This block writes no records. Form of values: PDQ is 256 bits (64 hexadecimal characters) plus the quality score; ISCC is the three strings of ISO 24138. They are recorded in work data (Chapter 3, 7.2; core-sign's page) and case records (Chapter 6, 2.4; core-case's page).
