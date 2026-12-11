# core-sign (business; C2PA signing, timestamps and ERS, the export flow, work data)

## Sections taken
- [Chapter 2, 4.2 Originals](../../../../docs/en/design/02_Basic Design_Signing Information and Matching.md#42-original), [4.6 Exporting an image that carries someone else's C2PA signature](../../../../docs/en/design/02_Basic Design_Signing Information and Matching.md#46-exporting-images-that-carry-someone-elses-c2pa-signature)
- Chapter 3: [1 List of design decisions](../../../../docs/en/design/03_Basic Design_Signing.md#1-list-of-design-decisions), [2 Input](../../../../docs/en/design/03_Basic Design_Signing.md#2-input), [3.1 Items recorded](../../../../docs/en/design/03_Basic Design_Signing.md#31-fields-recorded), [3.2 Items not recorded](../../../../docs/en/design/03_Basic Design_Signing.md#32-fields-not-recorded), [3.3 Language of rights statements](../../../../docs/en/design/03_Basic Design_Signing.md#33-language-of-rights-statements), [3.4 Record of operations](../../../../docs/en/design/03_Basic Design_Signing.md#34-recording-of-actions), [3.5 Where the timestamp goes](../../../../docs/en/design/03_Basic Design_Signing.md#35-where-the-timestamp-is-placed), [3.6 The file's rights statement](../../../../docs/en/design/03_Basic Design_Signing.md#36-the-files-rights-statement-iptc-photo-metadata), [3.7 Embedding per format](../../../../docs/en/design/03_Basic Design_Signing.md#37-embedding-per-format), [3.8 Redacting ingredient manifests](../../../../docs/en/design/03_Basic Design_Signing.md#38-redaction-of-ingredient-manifests), [4 Timestamps](../../../../docs/en/design/03_Basic Design_Signing.md#4-trusted-timestamps), [5 Invisible watermark](../../../../docs/en/design/03_Basic Design_Signing.md#5-invisible-watermark), [6 Matching hash](../../../../docs/en/design/03_Basic Design_Signing.md#6-matching-hash), [7.1 Identification number](../../../../docs/en/design/03_Basic Design_Signing.md#71-identification-number), [7.2 Items of work data](../../../../docs/en/design/03_Basic Design_Signing.md#72-work-data-fields-decision-on-o-10recording-format-of-work-data), [8.1 Order](../../../../docs/en/design/03_Basic Design_Signing.md#81-order), [8.2 Differences between streams](../../../../docs/en/design/03_Basic Design_Signing.md#82-differences-between-streams), [8.3 The Original is not changed](../../../../docs/en/design/03_Basic Design_Signing.md#83-the-original-is-not-changed), [8.4 Removal of shooting information](../../../../docs/en/design/03_Basic Design_Signing.md#84-removal-of-shooting-information), [8.5 Quality of delivery export](../../../../docs/en/design/03_Basic Design_Signing.md#85-quality-of-delivery-export), [9 Batch processing](../../../../docs/en/design/03_Basic Design_Signing.md#9-batch-processing), [10.1 Names and structure](../../../../docs/en/design/03_Basic Design_Signing.md#101-names-and-structure), [10.2 Checking by the User](../../../../docs/en/design/03_Basic Design_Signing.md#102-checking-by-the-user), [11 Handling of failures](../../../../docs/en/design/03_Basic Design_Signing.md#11-handling-failures)
- Roles and external components: [Chapter 11, 7.1](../../../../docs/en/design/11_Basic Design_Development Base.md#71-how-the-rust-components-are-divided)

## Dependencies
- Below: [core-common](core-common.md), [core-store](core-store.md) (`Chain`, `AtomicFile`, `WorkIndex`, `Space`), [core-net](core-net.md) (`post_timestamp`, `Scheduler`), [core-hash](core-hash.md), [core-image](core-image.md), [core-identity](core-identity.md) (`current`, `with_signing_key`, `PastRoots`, `Grants::fits` and `is_revoked`, `skeleton`, `expected_notice_code`), [core-mark](core-mark.md), [core-render](core-render.md) (`composite`), [core-rights](core-rights.md) (`EnclosureBuilder::build`, `RightsText::rights_fields`, `EnclosureVerifier::verify`), [core-work](core-work.md) (`export_plan`, `render_export`, `mark_exported`, `parallelism`).
- Boundary with the outside B-332 (TSA; via core-net).
- Checking revocation of authorizations (Chapter 2, 5.4 “at the start of a batch export”) is done once at the start by app-client with `Grants::is_revoked`; this block checks only `Grants::fits` per photo (term and scope; revocation is not looked at; a photo without a shooting date uses the export date). A revocation that arrives midway takes effect from the next export.
- `InsertContext` (insertions): this block adds the work's identification number and passes it to core-work. The TSA list `tsa.json` is passed by the caller from the reference information (this block does not depend on core-ref; the caller copies each `TsaEntry` into a `TsaCredential`). The rights statement values (`RightsFields`) are also made once by the caller with core-rights and put into `ExportEnv`.
- The types that cross the boundary (`Changed`, `Published`, `Query`, `Inspection`, `WorkView` and what they nest) derive `specta::Type` under the feature `specta` (Overall Implementation Design, 17th draft, 5; off by default, not in the distributables). 64-bit fields map to `Num64` of core-common, `serde_json::Value` fields to `Unknown`, and identification numbers and notice codes to strings.

## Class diagram
```mermaid
classDiagram
  class WorkData {
    +WorkId id
    +Stream stream
    +Original original
    +Output output
    +Bytes manifest
    +Rights rights
    +Option~CoRights~ co_rights
    +Signer signer
    +Tsa tsa
    +AppInfo app
    +Rfc3339 created_at
    +ClockStamp clock
    +Option~WorkId~ duplicate_of
    +[Ingredient] ingredients
  }
  class Original {
    +Hash sha256
    +Format format
    +Size px
    +Option~PdqHash~ pdq
    +Path path
    +[OriginalVersion] versions  %% re-developed, the RAW before development
    +Option~Rfc3339~ date_time_original
  }
  class Output {
    +Hash sha256
    +Format format
    +Size px
    +PdqHash pdq
    +IsccCode iscc
    +String file_name
    +String original_name
    +Option~NameFix~ name_fix
    +[Path] locations
  }
  class Tsa {
    +TsaState state  %% Attached | Pending
    +[TsResponse] responses  %% each item: tsa_id, gen_time, response_b64, root_sha256 (SHA-256 of the root certificate used for the match; Chapter 3, 4; absent in old rows)
  }
  class Rights {
    +ScopeId scope_id
    +u32 scope_version
    +Option~[(String, Hash)]~ enclosure_hashes  %% delivery only
    +u32 ref_version
    +[(String, Hash)] text_file_hashes  %% the wording files used (Chapter 5, 4)
  }
  class NrsdRights {
    +WorkId work_id
    +IsccCode iscc
    +Hash original_sha256
    +Size original_px
    +ScopeId scope_id
    +u32 scope_version
    +Option~Hash~ enclosure_sha256
    +Option~String~ co_rights_holder  %% named only when there is a joint rights document
    +Option~Hash~ co_rights_document_sha256  %% SHA-256 of the joint rights document file (Chapter 2, 5.1)
    +Option~String~ grantor
    +Option~GrantSummary~ grant  %% summary of the authorization (Chapter 2, 5.1); the authorization is attached as an ingredient (inputTo)
    +u32 ref_version
    +[(String, Hash)] text_file_hashes
    +Option~String~ shoot  %% shoot name (the original file name is not included)
  }
  class ExistingSignature {
    <<enumeration>>
    None
    OwnRoot  %% 1: current or past personal root, then imported as an ingredient
    ToolOnly  %% 2: camera or developing software (no identity record), then parentOf, redaction
    KnownParty  %% 3: a counterpart with an authorization or joint-rights document, then named
    Stranger  %% 4: an unrelated person's identity, then not processed
    Tampered  %% 5: a tampering code, then not processed
  }
  class Exporter {
    +export_one(env: ExportEnv, queue: ExportQueue, session: Session, item: ExportItem, planned: PlannedName, scope: PermittedScope, enclosure: Option~Enclosure~) Result~Exported, ExportFailure~  %% Exported is the work data and the notes for the processing list (Chapter 3, 2 and 8.4); SIG-008 if the authorization does not fit (Chapter 2, 5.4); steps 1 to 14 of 8.1; a failure carries the step and the event; session is read only (the caller records completion with mark_exported of core-work); may be called in parallel per photo (ExportEnv and ExportQueue are Sync)
    +cleanup_after_crash(queue: ExportQueue) [Path]
  }
  class ExportEnv {
    +Paths paths
    +Chain chain
    +WorkIndex work_index
    +IdentityStore identity
    +Keystore keystore
    +Watermark watermark
    +ColorEngine color
    +Fonts fonts
    +KeepFields keep
    +Option~Http~ http
    +[TsaCredential] tsa_set  %% the caller copies the rows of tsa.json (id, url, roots, order, auth, retired)
    +Timestamps timestamps  %% the timestamping entry that holds the clock
    +Uuid batch_id  %% the batch ID (one per export run; the name of the work chain; Chapter 1, 8.3)
    +Option~RightsFields~ rights_fields  %% made once by the caller with core-rights
    +[Hash] known_roots  %% personal roots of the issuers of authorizations and co-rights documents
  }
  class ExportQueue {
    +[QueueItem] items  %% session, preset, batch_id
    +[Path] temps  %% temporary names (written before creating)
    +new(paths, schema) ExportQueue  %% through the record gateway (B-024)
    +push(session, preset, batch_id)
    +pop_next() Option~QueueItem~
    +add_temp(path)
    +remove_temp(path)
  }
  class Inspector {
    +inspect(path, identity: Option~IdentityStore~, watermark: Option~Watermark~, known_roots: [Hash], own_handle: Option~String~) Inspection  %% validation codes, signer, expected notice code, whether own root, ingredients, watermark, PDQ
    +status_word_key(code) String
    +verify_readback(temp_path, expected: WorkData, watermark: Watermark) Result  %% SIG-006 (the failed check's name as an argument)
  }
  class Inspection {
    +ExistingSignature existing  %% 1 to 5 of the table in Chapter 3, 2 (outsideValidity is a mark, not a stop)
    +[StatusCode] validation_codes
    +Map status_words  %% code to word key (Chapter 3, 10.2)
    +Option~String~ own_grant  %% the authorization ID when the output was made under one stored here
    +bool own_grant_revoked  %% that authorization has been revoked (Chapter 13, H-23)
    +Option~SignerInfo~ signer
    +Option~NoticeCode~ expected_notice_code
    +Option~Period~ own_root
    +[IngredientInfo] ingredients
    +Option~WorkId~ watermark_id
    +Option~PdqHash~ pdq
    +Option~u8~ pdq_quality  %% the PDQ quality score (clues use it for the below-50 rule of Chapter 3, 6)
    +bool similar_handle  %% UTS #39 skeleton match
  }
  class Timestamps {
    +new(paths, clock: Clock, schema) Timestamps  %% ers.json and chain-heads.json go through the record gateway (B-024)
    +timestamp(http, message, tsa_set: [TsaCredential]) [TsResponse]  %% the first three by order, in parallel; the verified responses; TSA-001 if none; all responses go to the clock (Chapter 1, 10.7)
    +attach_pending_timestamps(http, targets: [PendingTarget], tsa_set, on_attached) AttachReport
    +timestamp_chain_head(http, tsa_set) ChainHeads  %% writes chain-heads.json and adds the root's timestamp as a new ERS chain
    +ers_update(http, tsa_set, today) u32  %% a renewal ATS for chains past one year before expiry
    +ers_for(leaf: Hash) Option~Der~  %% the EvidenceRecord of the chain containing that leaf
    +verify_record(record: Der, leaf, roots_pem) [TsInfo]
  }
  class TsaStrategy {
    <<trait>>
    +pick(tsa_set) [TsaCredential]  %% retired rows are not chosen (they stay in roots for verification; Chapter 3, 4)
  }
  class Rfc3161 {
    <<module>>
    +request(message, nonce) Der  %% SHA-256, certReq true
    +verify(response: Der, message, nonce: Option, roots_pem) TsInfo  %% der, x509-cert, spki; the SignedData form is in-house too
    +verify_token(token: ContentInfo, message, nonce, roots_pem) TsInfo
  }
  class Ers {
    <<module>>
    +archive_timestamp(leaves, leaf, token: Der) ArchiveTimeStamp  %% RFC 4998 (with the partial tree)
    +renewal(prev: ArchiveTimeStamp, token: Der) ArchiveTimeStamp
    +record(chains) EvidenceRecord
    +verify_chain(chain, leaf, roots_pem) [TsInfo]
  }
  class ManifestBuilder {
    +build(input: ManifestInput) Builder  %% the assertions of 3.1, the actions of 3.4 (allActionsIncluded true), the redactions of 3.8, claim_generator, title is the portable name. cawg.identity comes from NrsdSigner's dynamic_assertions (photographer cawg.creator, cosplayer jp.nrsd.subject, authorized person cawg.publisher)
    +sign_with_timestamp(builder, signer: NrsdSigner, format, bytes) (output, manifest)  %% passes Rfc3161 to send_timestamp_request of c2pa's Signer (sigTst2 of 3.5)
    +redaction_uris(original) [String]
  }
  class Works {
    +works(query: Query) [WorkView]  %% identification number, original SHA-256, shoot name, period
    +work(id) WorkData
    +summaries(query: Query) [WorkSummary]  %% summaries for the list (from the index copy; shoot name after corrections)
    +match_keys() [MatchKey]  %% matching candidate values (from the summaries; core-case's matching)
    +errata_keys() [ErrataKey]  %% values for judging corrected versions (from the summaries; app-client's listing)
    +is_output_location(dir) bool  %% whether it is a recorded output location (including ones added by correction rows)
    +correct(id, changed: [Changed], app_version)  %% a kind: correction row
    +record_timestamps(id, responses: [TsResponse])  %% a kind: timestamp row
    +pending() [(id, output_sha256)]
    +record_published(id, published: Published)
    +link_original(id, path) Result
    +pending_timestamps_count() u32
    +verify_originals(own, now) [OriginalIssue]  %% only Originals recorded by this device (Chapter 2, 4.2; decision 50)
    +original_issues(own) [OriginalIssue]  %% from the device's record (G-12 marks)
    +own_original_files(own) [OriginalFile]  %% from the summaries (backup)
    +link_original(id, path)  %% recorded as a new version of the Original when the SHA-256 matches
    +paired_raw(photo) Option~Path~  %% the RAW with the same base name (Chapter 2, 4.2)
    +missing_originals(own) [OriginalFile]  %% Originals with a problem in the device's record (decision 51)
    +find_originals(dir, wanted, cancel) [Path]  %% filter by size, match by SHA-256 (decision 51)
  }
  class OriginalIssue {
    +WorkId work_id
    +IssueKind kind  %% Missing | Changed (different SHA-256) | Unreadable
    +Path recorded_path
  }
  class Naming {
    +plan_names(out_root, session, items, date, sanitizer: NameSanitizer) [PlannedName]  %% 10.1, the checks of the three OSes, serial numbers, temporary names. Folder collisions are _2, _3. Nested folders are separated by the caller through out_root (Chapter 3, 9)
    +write_index(folder, rows) Path  %% 00_INDEX.txt (headings in three languages; serial number, identification number, original name, shoot name)
  }
  class NameSanitizer {
    <<trait>>
    +fix(path) (Path, Option~NameFix~)
  }
  class SizeFitter {
    <<trait>>
    +fit(image, format, settings, max_bytes, quality_floor, tiff) Fitted  %% over 5 MB lowers quality by 2 at a time, floor 80; still over at the floor is marked INP-018
  }
  Exporter --> WorkData
  Exporter ..> ManifestBuilder
  Exporter ..> Timestamps
  Exporter ..> Naming
  Exporter ..> Inspector
  Exporter ..> SizeFitter
  Exporter --> ExportQueue
  Timestamps ..> Rfc3161
  Timestamps ..> Ers
  Timestamps ..> TsaStrategy
  Naming ..> NameSanitizer
  Works --> WorkData
  WorkData --> Original
  WorkData --> Output
  WorkData --> Tsa
  WorkData --> Rights
  ManifestBuilder --> NrsdRights
  Inspection --> ExistingSignature
  Inspector --> Inspection
```

## Bridges (operations owned by this block)
|No.|Operation (in the diagram above)|Used by|Origin|
|---|---|---|---|
|B-160|`Inspector::inspect`|app-client, case|Chapter 3, 10.2; Chapter 2, 4.6|
|B-161|`Exporter::export_one` (`session` is read only; may be called in parallel per photo)|app-client|Chapter 3, 8.1 and 7.2|
|B-162|`Timestamps::timestamp` (the caller passes `tsa_set` from the reference information)|case|Chapter 3, 4 and Chapter 1, 10.7|
|B-163|`Timestamps::attach_pending_timestamps(targets, tsa_set)` (pending ones of work data and of case status appends. The caller gathers the targets from `Works` and core-case's `Cases` and passes them)|app-client|Chapter 3, 4; Chapter 6, 3.2|
|B-164|`Timestamps::timestamp_chain_head`, `ers_update`|app-client|Chapter 3, 4|
|B-165|`Timestamps::ers_for`|case|Chapter 3, 4|
|B-166|`Inspector::status_word_key`|app-client|Chapter 3, 10.2|
|B-167|`Works` (search, details, corrections, original post, linking Originals, pending count, summaries for the list `summaries`; the index fold `WorkSummaryFold`; 2026-12-11; the values for the routes that ask about all works `match_keys`, `errata_keys`, `is_output_location`, and the interface for asking about works `WorkSource` (matching values and single lookups; core-case takes it); 2026-12-11)|app-client, backup, case|Chapter 3, 7.2; Chapter 2, 4.2|
|B-168|`Exporter::cleanup_after_crash`|app-client|Chapter 3, 9|
|B-169|`Works::verify_originals`, `link_original`, `missing_originals`, `find_originals`|app-client, case, backup|Chapter 2, 4.2|

## Algorithms (behind traits)
|Trait|Implementation|Switching|Origin|
|---|---|---|---|
|`TsaStrategy`|Three in parallel in the order of `tsa.json`; the first goes to `sigTst2`, the rest to the work data|The order of `tsa.json`|Chapter 3, 4|
|`NameSanitizer`|The limits and reserved words of the three OSes, NFC/NFD collisions|Fixed|Chapter 3, 10.1|
|`SizeFitter`|Lower the quality by 2 at a time (floor 80)|Constants of the initial values|Chapter 4, 14.1|

## Data design (records and outputs whose form this block holds)
|Record|Form|Fields|Origin|
|---|---|---|---|
|`works/<year>/<batch number>.jsonl` + `.sig` (`nrsd.work/1`; chain); rows added later go to the per-device follow-up chains (Chapter 3, 7.2)|JSON Lines|The table in Chapter 3, 7.2 (`WorkData`; rows are distinguished by `kind`: `work`, `correction`, `published`, `timestamp` (later attachment of a pending timestamp), `original_version`)|Chapter 3, 7.2|
|`state/export-queue.json` (`nrsd.export_queue/1`)|JSON|`items[]` (`session`, `preset`, `batch_id` (the same batch ID on resuming)), `temps[]` (absolute paths of temporary names)|Chapter 3, 9|
|`state/ers.json` (`nrsd.ers/1`)|JSON|`chains[].ats[]` (`der_b64`, `leaves_hex`, `tsa_id`, `gen_time`, `tsa_not_after`), `next_renewal`|Chapter 3, 4|
|`chain-heads.json` (`nrsd.chain_heads/1`)|JSON|`at`, `heads[]` (`stream`, `seq`, `last_bytes_sha256`); the leaves are the SHA-256 of `last_bytes_sha256`|Chapter 3, 4; Chapter 8, 2.1|
|Output: delivery folder|`<date>_<shoot name>_delivery/`: images (`<shoot name>-<serial>-<identification number>.<extension>`), the Enclosed Document (core-rights), `00_INDEX.txt`|Chapter 3, 10.1|Chapter 3, 10.1|
|Output: social media folder|`<date>_<shoot name>_sns/<preset>/<original name>_<identification number>.<extension>`|Chapter 3, 10.1|Chapter 3, 10.1|
|Manifest (inside the output)|JUMBF (c2pa)|The assertions of Chapter 3, 3.1, the actions of 3.4, the timestamp in `sigTst2`|Chapter 3, 3|
- Algorithm records kept in the `app` field: the watermark variant and model version (core-mark's `model_info`), the color conversion component and version, the PDQ threshold (Chapter 3, 7.2).
