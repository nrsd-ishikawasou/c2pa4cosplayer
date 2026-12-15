# Test Design Document Chapter 1: Policy and Plan

Anti-Repost Tool for Cosplay Photos  Edition 1 (Draft)  2026-09-29 · Ishikawa Sou  
Nagareyama Software Development Co., Ltd. (NRSD)  
Word version: [01_Test Design_Policy and Plan.docx](01_Test%20Design_Policy%20and%20Plan.docx)

<sub>© 2026 Nagareyama Software Development Co., Ltd. (NRSD), Lead Developer: Ishikawa Sou (石川宗). Copyright in this document belongs to Nagareyama Software Development Co., Ltd. (NRSD). Rights in the third-party standards, software, commentaries on laws, and other materials referred to in this document belong to their respective holders. This is a translation of the Japanese original; where they differ, the Japanese original prevails.</sub>

---

## Position of this document

- The test document set of this system defines the matters that the specification (Outline Design Document, Basic Design Chapters 1 to 13) delegates to "the test documents": how to confirm the quality scenarios of Chapter 1 14.2, the acceptance of Chapter 9 6.1 item 5, the judgement of the trial of Chapter 10 2.4, and the confirmation methods and pass criteria of the measurements in Chapter 13 5. It is a document set separate from the design documents (Outline Design Document "Position of this document"; CLAUDE.local.md 4 "tests are a separate document set paired with the design documents"), and test viewpoints are not mixed into the design documents.
- The structure of the document set follows ISO/IEC/IEEE 29119-3:2021 under its 4.1.3 tailored conformance (documents are bundled to suit the organization, and omitted clauses and the reasons are declared). Bundling: Chapter 1 (this document) = organizational test policy (29119-3 6.2), organizational test practices (6.3) and test plan (7.2); Chapter 2 = traceability (8.2.7); Chapter 3 = test model, test case and test procedure specifications (8.2 to 8.4); Chapter 4 = test data and test environment requirements (8.5 to 8.6); Chapter 5 = test status report, test completion report, execution log and incident report (7.3 to 7.4; IEEE 829-2008 13 to 16). Omitted clauses: staffing (7.2.9; one lead developer, Chapter 1 3), testing communication (7.2.5; the same person), tester training and ethics (6.2.5 to 6.2.6). Reasons are in the study memo "Study of the test document set" (4).
- The implementation-side levels (L0 to L6), locations and tools are held by the Overall Implementation Design (dev/docs/jp/全体実装設計書.md Draft 17, section 6). This document set holds the "items and judgements" for each level and does not restate the levels and locations.
- This chapter is based on the study memo "Study of the test document set" (claude_plan/work/検討/試験_試験の設計書群の検討.md; an internal NRSD record, not distributed).

## 1. List of design decisions

|No.|Decision|Reason|Rejected alternative|
|---|---|---|---|
|DT-1-1|The test document set is a tailored conformance to ISO/IEC/IEEE 29119-3:2021, bundled into five documents|With a one-person organization (Chapter 1 3), splitting by document type increases duplication. Keeping the clause names of the standard keeps the set readable by third parties|The IEEE 829-2008 document types (a superseded standard). A single document (too long)|
|DT-1-2|Test levels are L0 to L6 of the Overall Implementation Design 6.1, mapped to the ISTQB CTFL v4.0 2.2 levels (component, component integration, system, system integration, acceptance) (2). Entry criteria and exit criteria are defined for each level (ISTQB 5.1.3)|Levels follow the implementation structure (crates, shell, screens, distributables, real machines). Without exit criteria, "closed" cannot be stated|Levels cut by function (do not match the structure)|
|DT-1-3|The exit criterion at every level is "zero reds not on the list", and the reds that may be put on the list (`tools/known_red.txt`) are limited to "tests that fail only while an item NRSD must provide is missing" (4.2)|Holes are not hidden (CLAUDE.local.md 0.12). The meaning of a red is kept to one kind|Judgement by threshold (pass rate), which blurs the meaning of a red|
|DT-1-4|Incident (defect) reports exist only as failing tests inside the repository; no separate ledger or Issues|CLAUDE.local.md 0.13 "a bug exists only when there is a failing test"; Chapter 8 3.5 "Issues are disabled"|Issues, a ledger|
|DT-1-5|The correspondence between requirements (150 R-numbers) and tests is held in the table of Chapter 2: L0 is traced through section links (the "received sections" of each block page), and L1 to L6 are traced by test numbers that carry R-numbers. The tool `tools/trace_requirements.py` (P-13) regenerates the table and turns requirements without a satisfier red|Outline Design Document "Chapter 13 and the test documents refer to this number". A hand-kept table goes stale|Writing R-numbers into every L0 test (retrofitting 338 tests gains nothing)|
|DT-1-6|Performance measures are written in the form of ISO/IEC 25023:2016 (name, formula, measured object, environment), and the judgement is the guideline of the specification (Chapter 1 14.1, Chapter 13 5.3). On the CI runner, 1.5 times the guideline is red (allowance for variance; initial value); the judgement against the guideline itself is on a real machine (L6)|The CI runner is not the "typical PC" of Chapter 1 14.1|Judging by CI alone|
|DT-1-7|Accessibility (Chapter 10 2.7) is confirmed with the five steps of WCAG-EM 2 (W3C, 2026-07; covers applications); the sample is all 25 screens; automated checks (axe) are auxiliary; screen readers are on real machines of the three OSes|Chapter 10 2.7 holds the list of success criteria but not a confirmation procedure|Automated checks only (most of WCAG cannot be judged automatically)|
|DT-1-8|The inputs for C2PA verification tests are the good and bad files of c2pa-org/public-testfiles, and our own outputs are placed in the test data under the same naming rule|Confirm with the same inputs as third-party conformance tools|Only self-made violating files|

## 2. Test levels and criteria

|Level|ISTQB level|Object|Entry criteria|Exit criteria|Who and where|
|---|---|---|---|---|---|
|L0 unit|component|Inside crates, screen components and tools (block steps 9 and 10)|Step 8 (implementation audit) is closed|Zero reds not on the list across workspace `--no-fail-fast`, vitest, unittest|Claude. Development machine and CI|
|L1 sequence|component integration|S-01 to S-12 as one path through the real core (no shell)|L0 green. Injections (Overall Implementation Design 2.5) in place|12 tests green. Fixtures exist for every command. Every event of errors.yaml falls into its defined handling|Claude. Development machine and CI|
|L2 shell commands|system (shell)|Gate, failure form and notifications of the shell wrappers|The shell builds (webkit2gtk)|The table of all commands × 8 states is green|Claude. Development machine (U-1 done) and CI|
|L3 screens|system (screens)|Screen transitions, wording, accessibility (automated)|`npm run check` is 0 with generated types|vitest green, axe 0 violations on 25 screens|Claude. Development machine and CI|
|L4 end to end|system|The four flows of Chapter 10 2.4 with the real shell and screens|The distributable (L5) builds|The four flows are green|Claude. Development machine (xvfb) and CI|
|L5 distributables|system integration|Contents, size, start-up of the three OS distributables and pixel differences across the three OSes|The CI build job builds|The items of Chapter 4 2 are green (signing reds are on the list)|CI (three OSes). Linux also on the development machine|
|L6 acceptance|acceptance|Install, update, migration, start-up and export on real machines with the minimum OS; screen readers; performance guidelines; the trial|L5 green. Preview version|The judgements of Chapter 3 6 to 8 pass and are recorded|NRSD (real machines). Claude provides procedures and record fields|

- Test types (ISTQB 2.2): functional (L0 to L4), performance (Chapter 3 6), usability and accessibility (Chapter 3 7), security (verification tests at L0; per threat of Chapter 13 3.1), compatibility and portability (L5). White-box (L0) and black-box (L1 to L6).
- Out of scope (IEEE 829 "features not to be tested"): Phase 2 (automatic detection), sales management, rights in the original works, collection of user information (outside the scope of the Outline Design Document); the internal behaviour of posting sites and Cloud services (only the measurements of Chapter 13 5.4); Intel Macs and Windows on ARM (outside the targets of Chapter 11 3.1; ARM only as the measurement of Chapter 9 2.1).

## 3. Test strategy (29119-3 7.2.7)

- Test basis: the specification sections (the "received sections" of block pages), sequences S-01 to S-15, screen specifications (Chapter 10 3.5), the error ledger (dev/errors.yaml), the JSON Schemas of records and test vectors (dev/schemas).
- Techniques: boundary values and equivalence partitioning (sections with input limits; Chapter 1 10.6), state transitions (the state machines of Overall Implementation Design 3 and Chapter 10 3.2), decision tables (the command gate: command group × 8 states), scenarios (S-numbers), experience-based (attempts per threat in Chapter 13 3.1).
- Regression: all levels are run on every change (Chapter 11 8.1). Updates of rendering, colour and watermark components compare output images (Chapter 11 5.4).
- Automation: L0 to L5 are fully automated (CI). Only L6 is a procedure (real machines).
- Risk register (7.2.6): the declared breaks of Chapter 13 4.1 (H-1 to H-51) and the "Risk:" items of each chapter are the test risks and are not copied into this document set. Those that can be confirmed by tests are linked to items in Chapter 3; those that cannot remain as declared breaks.
- Suspension and resumption (IEEE 829 9): while CI `test` (L0, L1) is red, L4 and L5 are not run (so as not to multiply the causes of reds in upper levels). Resumption is when the block owning the red has been rolled back to the step and turned green. Reds by design (on the list) are not a reason for suspension.

## 4. Pass criteria

### 4.1 Definition of green

- Zero reds not on the list (`tools/known_red.txt`). The list reads four kinds of logs: Rust (cargo test), vitest, WebdriverIO and the tools unittest (P-10; Overall Implementation Design 6.1).

### 4.2 Reds that may be put on the list

- Only tests that fail solely while an item NRSD must provide (keys, credentials, artwork, expert confirmation of texts, addresses, the initial package) is missing. One line holds the test name and the "missing item"; the line is removed once the item is provided and the test passes (`known_red.py` reports "now green"). Unimplemented, unconfirmed or difficult tests are never put on the list. A test that cannot become green in the environment that checks it even after the item is provided (e.g., the signing test T-L5-05 of the distributables, since CI's dist builds with an unsigned configuration) is not put on the list; it is skipped there with the reason and must pass in the environment that confirms it (release). A release is made only when the list is empty (Chapter 11, 8.2; 2026-12-16).

### 4.3 Judgement per level

- L0 to L4: expected and actual results match. Performance, accessibility and the trial follow the judgements in Chapter 3 6 to 8.
- L5: the items of Chapter 3 5 (presence, SHA-256, size, start-up, pixel difference).
- L6: the judgements of Chapter 3 6 to 8, with the real-machine records (Chapter 5).

## 5. Activities and milestones (29119-3 7.2.8, 7.2.10; no dates)

|Milestone|Test activity|
|---|---|
|Block steps 9 and 10|Write L0 tests and run the whole workspace|
|app-client steps 9 and 10|Write and run L1. Emit fixtures|
|ui and P-10 steps 9 and 10|Write L3, L2 and L4 and run them on CI|
|P-9 and P-10 step 10|L5 on CI|
|Before the preview version|L6 items 6 (performance) and 7 (accessibility) on real machines|
|After the preview version|L6 item 8 (trial). Anything outside the judgement is received as a revision of the specification and the steps are rolled back|
|Before the first official version|L6 acceptance (Chapter 3 6). Completion report of Chapter 5|

- Responsibility (in place of 7.2.9): L0 to L5, procedures and record fields are Claude's (on behalf of the lead developer); L6 on real machines and the trial are NRSD's.

## 6. Correspondence with requirements

- Of the requirements of Outline Design Document Chapter 13 (Design Verification) (13-1 to 13-4), the tests receive only the parts delegated to "the test documents", and this chapter 2 to 5 receives them. The correspondence between the 150 requirements and the tests is Chapter 2.
