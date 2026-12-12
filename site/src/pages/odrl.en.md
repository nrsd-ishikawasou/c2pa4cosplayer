## The `nrsd:` terms (English)

Extension terms of this system used in the enclosed document `00_RIGHTS.json` (an ODRL 2.2 Offer; Basic Design chapter 5, 3.6). The prefix `nrsd:` expands to `https://c2pa4cosplayer.nrsd.jp/ns/odrl/`.

| Term | Kind | Meaning |
|---|---|---|
| `nrsd:commercialUse` | action (prohibition) | Commercial use (advertising, merchandise, paid distribution or sale) |
| `nrsd:removeProvenance` | action (prohibition) | Removing the matching data (C2PA signature, invisible watermark, identification number) |
| `nrsd:aiTraining` | action | Use for AI training |
| `nrsd:aiInference` | action | Use for AI inference |
| `nrsd:dataMining` | action | Use for data mining |
| `nrsd:longEdgePixels` | constraint left operand | Number of pixels on the long edge of the image |
| `nrsd:personalDeviceStorage` | value of `purpose` | Storage on the buyer's own device |
| `nrsd:personalUse` | value of `purpose` | Private use |
| `nrsd:scope` | policy property | Short form of the permitted scope (`P1` or `P2` joined with `A1`, `A2`, `A3` by `+`) |
| `nrsd:grantor` | policy property (Party) | Principal rights holder of an output made under a grant (handle name and notice code) |
| `nrsd:coRightsHolder` | policy property (Party) | Co-rights holder (handle name and notice code) |

Identifiers: a policy is `https://c2pa4cosplayer.nrsd.jp/id/policy/<batch id>`, a rights holder `…/id/notice/<notice code>`, a work `…/id/work/<identification number>`. The target of a policy is the collection of the works of that batch (`AssetCollection`; the policy identifier with `#works`), and each work belongs to it with `partOf`. They are identifiers only; there is no page behind them.

Machine-readable form: the IRI of this namespace is an ODRL 2.2 profile, and `00_RIGHTS.json` declares it with `profile`. The types of the terms (`odrl:Action`, `odrl:LeftOperand`, and so on) are in [profile.ttl](profile.ttl) (Turtle).
