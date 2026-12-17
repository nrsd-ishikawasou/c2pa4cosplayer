# Test Design Document Chapter 5: Records and Reports

Anti-Repost Tool for Cosplay Photos  Edition 1 (Draft)  2026-09-29 · Ishikawa Sou  
Nagareyama Software Development Co., Ltd. (NRSD)  
Word version: [05_Test Design_Records and Reports.docx](05_Test%20Design_Records%20and%20Reports.docx)

<sub>© 2026 Nagareyama Software Development Co., Ltd. (NRSD), Lead Developer: Ishikawa Sou (石川宗). Copyright in this document belongs to Nagareyama Software Development Co., Ltd. (NRSD). Rights in the third-party standards, software, commentaries on laws, and other materials referred to in this document belong to their respective holders. This is a translation of the Japanese original; where they differ, the Japanese original prevails.</sub>

---

## Position of this document

- Bundles the test status report (7.3) and test completion report (7.4) of ISO/IEC/IEEE 29119-3:2021 with the execution log (13), anomaly report (14) and test report (16) of IEEE 829-2008.

## 1. Execution records

|Level|Form of record|Location|Retention|
|---|---|---|---|
|L0 to L5|CI job logs and the output of `tools/known_red.py` (number of reds not on the list, "now green" lines)|GitHub Actions run logs (public repository)|GitHub retention period|
|L0 to L5 (development machine)|Output of the same commands. The Brief and 自走.md record "passed count, red count, zero reds not on the list"|claude_plan (outside Git)|—|
|L6|Record fields of the runbook `tools/runbooks/02` (T-L6-01 to 06, per release) and of `tools/runbooks/10` (T-L6-07 to 14): environment (machine and OS version of Chapter 4 E-4), application version, result per item, date, recorder|Repository (internal operator document; not distributed to users)|Kept per version|
|Trial|Only the rates in the user trial fields of the runbook `tools/runbooks/10` (no personal information, photographs or remarks of participants; Chapter 12)|Same|Same|

## 2. Incident reports

- An incident (defect) is placed in the repository as a "failing test" with reproducing input, expected and actual results (Chapter 1 DT-1-4). An incident for which no test can be written is not reported (0.13). A design error is handled as a revision of the specification, and the test is corrected to match the revision.
- Reds by design (while an NRSD item is missing) are not incidents but lines of `tools/known_red.txt` (Chapter 1 4.2).

## 3. Status reports (29119-3 7.3)

- Progress is kept as state (CLAUDE.local.md 0.13): the block × step table (claude_plan/loop/進捗.md) and "green, red, CI pending" per level. No narrative.

## 4. Completion report (29119-3 7.4; per release)

|Section|Content|Source|
|---|---|---|
|Summary of testing performed|Number of tests and results per level (green; number of listed reds)|Last CI run and L6 records|
|Deviations from planned testing|Tests not run and why (e.g. part of L6 skipped for lack of a real machine)|Runbook records|
|Test completion evaluation|Whether the exit criteria of Chapter 1 2 were met per level|Same|
|Factors that blocked progress|Missing NRSD items (listed red lines), environments|known_red.txt|
|Test measures|Performance (Chapter 3 6), accessibility (Chapter 3 7), trial rates (Chapter 3 8)|Records|
|Residual risks|Declared breaks of Chapter 13 4.1 that tests cannot confirm (numbers only)|Chapter 13|
|Test deliverables and reusable assets|Test code, data generation tools, fixtures, test vectors|Repository|

- Location: one record per version in `tools/runbooks/02`, paired with the version section of `CHANGELOG.md`. Not published on the public page (not for users).
