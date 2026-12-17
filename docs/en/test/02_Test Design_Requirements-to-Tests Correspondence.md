# Test Design Document Chapter 2: Requirements-to-Tests Correspondence

Anti-Repost Tool for Cosplay Photos  Edition 1 (Draft)  2026-09-29 · Ishikawa Sou  
Nagareyama Software Development Co., Ltd. (NRSD)  
Word version: [02_Test Design_Requirements-to-Tests Correspondence.docx](02_Test%20Design_Requirements-to-Tests%20Correspondence.docx)

<sub>© 2026 Nagareyama Software Development Co., Ltd. (NRSD), Lead Developer: Ishikawa Sou (石川宗). Copyright in this document belongs to Nagareyama Software Development Co., Ltd. (NRSD). Rights in the third-party standards, software, commentaries on laws, and other materials referred to in this document belong to their respective holders. This is a translation of the Japanese original; where they differ, the Japanese original prevails.</sub>

---

## Position of this document

- Traceability (8.2.7) of ISO/IEC/IEEE 29119-3:2021. For each of the 150 requirements of the Outline Design Document (R-numbers; the text is in the Outline Design Document) it links "what satisfies it". There are three kinds of satisfier: test numbers (T-numbers of Chapter 3; for L0, the block name through section links), documents (the argument in Chapter 13 1 to 3), and NRSD actions and real machines (trial judgement, expert confirmation, lead developer's judgement).
- This table is kept by hand. The tool `tools/trace_requirements.py` (P-13; plan WP-11) reads it, checks that the T-numbers in the satisfier column exist in Chapter 3 and in code, workflows or runbooks, and writes `dev/generated/requirements.json`. A requirement without a satisfier, or a T-number found nowhere, is red (`tools/tests/test_requirements.py`). To change how a requirement is satisfied, edit its row in this table (2026-12-17: this used to say the tool regenerates the table and it must not be edited directly, but the tool does not regenerate it).
- Draft 1 of 2026-10-11 built the scaffold (number, name, received section, owner) with the tool and filled the satisfier column by per-chapter rules and individual judgement (study memo (4)).

## 1. Requirements and satisfiers

|Requirement|Content (Outline Design Document)|Received section|Satisfier (T-numbers, document, NRSD; L0 block)|
|---|---|---|---|
|R-1-1-1|What each component holds and does not hold is uniquely determined.|Chapter 1 4.1 6|T-L1-01, T-L1-14, T-L1-15, T-L1-16, T-L2-01〜03; L0: app-client|
|R-1-1-2|It is stated explicitly that Phase 2, sales management, rights in source works, and collection of User information are outside the boundary.|Chapter 1 4.1|document (argument in Chapter 13 1 to 3)|
|R-1-2-1|For all data, the source, storage location, public/non-public status, and writer are determined.|Chapter 1 8.1|T-L1-08, T-L1-15; L0: core-store|
|R-1-2-2|The identifier scheme and the versions of data formats are determined.|Chapter 1 8.2 8.3|T-L1-01 (migration), T-L6-03; L0: core-common, core-store|
|R-1-2-3|The locations of secrets (Users' signing keys, NRSD's keys) are listed.|Chapter 1 8.5|document (argument in Chapter 13 1 to 3)|
|R-1-2-4|The retention and deletion policy is determined.|Chapter 1 8.4|T-L1-07 (sweep); L0: core-store|
|R-1-2-5|Multilingual file names and characters can be handled.|Chapter 1 8.6|T-L1-03 (names); L0: core-common|
|R-1-3-1|Each flow—signing, sales, social media posting, Registration, updates, and distribution of reference information—runs uninterrupted from start to end.|Chapter 1 7|T-L1-01〜12; L0: app-client|
|R-1-3-2|Even after partial failure, no data inconsistency remains.|Chapter 1 7 10.2|T-L1-14; L0: app-client, core-store|
|R-1-3-3|Work that can be done offline is distinguished from work that needs a connection, and work can be held while offline.|Chapter 1 4.2 7.9|T-L1-07 (pending and later attached); L0: app-client, core-net|
|R-1-4-1|The trust boundaries are shown in a figure.|Chapter 1 11.1|document (argument in Chapter 13 1 to 3)|
|R-1-4-2|There is a list of threats (impersonation, fake apps, key theft, tampering).|Chapter 1 11.2|document (argument in Chapter 13 1 to 3)|
|R-1-5-1|The behavior when the TSA, GitHub, or posting sites stop is determined.|Chapter 1 12|T-L1-07, T-O-03; L0: Operator tools and procedures|
|R-1-6-1|In case of device loss or failure, Users can export records and import them on another device.|Chapter 1 13|T-L1-08, T-P-06; L0: app-client|
|R-1-6-2|One person can use multiple devices.|Chapter 1 13|T-L1-09; L0: app-client|
|R-1-6-3|Transfer and termination of rights (including revocation of authorization) can be handled.|Chapter 1 13|T-L1-11; L0: app-client|
|R-1-7-1|Scale and performance targets, handling of failures, records (operation logs), version compatibility, and handling of time are common to all chapters.|Chapter 1 10 14|T-P-01〜07, T-L1-07, T-L1-13, T-L1-01, T-L1-17; L0: app-client, core-common, core-store|
|R-1-7-2|The screen language and the country of Rights Documents are handled separately.|Chapter 1 10.8|T-L1-12; L0: core-store|
|R-1-8-1|NRSD's points of involvement, operating structure, and contact during failures are determined.|Chapter 1 18|document (argument in Chapter 13 1 to 3); L0: Operator tools and procedures|
|R-1-8-2|Operating costs and who bears them are determined.|Chapter 1 18|document (argument in Chapter 13 1 to 3); L0: Operator tools and procedures|
|R-1-9-1|There are a structure diagram, a data flow diagram, and a trust boundary diagram.|Chapter 1 4.1（図1-1） 7（図1-2） 11.1（図1-3）|document (argument in Chapter 13 1 to 3); L0: app-client|
|R-1-9-2|There is a mapping table from Design Plan decision numbers to this document's requirement numbers.|Chapter 1 Chapter 13 1.2|document (argument in Chapter 13 1 to 3)|
|R-1-9-3|There is a chapter dependency table and an order for entering the basic design (below).|Chapter 1 概要設計書 1-9 20|document (argument in Chapter 13 1 to 3); L0: app-client, core-store, Distributables|
|R-1-10-1|NRSD can make releases, maintain reference information, and receive feedback.|Chapter 1 19|T-O-01, T-O-02; L0: app-operator|
|R-1-10-2|The operator functions themselves do not become a path for fake updates or fake reference information.|Chapter 1 19|T-L1-07 (refuses forged packages and manifests), T-O-03; L0: app-operator|
|R-2-1-1|The signer (the information placed in the certificate) can be confirmed from an image's C2PA signature.|Chapter 2 3|T-L1-02, T-L1-04, T-L1-09, T-L1-11; L0: core-identity, ui|
|R-2-1-2|There are provisions for certificate expiry and renewal and for input errors.|Chapter 2 3.4 2.3|T-L1-02, T-L1-04, T-L1-09, T-L1-11; L0: core-identity|
|R-2-2-1|There is a means by which anyone can confirm the link between the signer and the Rights Holder of the photograph by matching with the Notice account.|Chapter 2 2.4 4.1|T-L1-02, T-L1-04, T-L1-09, T-L1-11; L0: core-common, core-identity|
|R-2-2-2|Possession of the Original can be used as a clue.|Chapter 2 4.2|T-L1-02, T-L1-04, T-L1-09, T-L1-11; L0: core-sign|
|R-2-2-3|There is a provision for when a Notice account is taken over.|Chapter 2 4.3|T-L1-04; L0: core-case|
|R-2-3-1|When prior signing, replacement of signatures, or counter-complaints occur, matching clues can be laid out side by side (without judgment).|Chapter 2 4.4 4.6|T-L1-04; L0: core-case, core-sign|
|R-2-3-2|For photographs published before adoption, the clues that can be shown and the range that cannot are stated (what cannot be shown is declared in Chapter 13).|Chapter 2 4.5|T-L1-04; L0: ui|
|R-2-3-3|From the clues, the true Rights Holder can see what actions are possible (Chapter 7).|Chapter 2 4.4|T-L1-06; L0: core-case|
|R-2-4-1|A non-technical person can complete the input of information for C2PA signatures (the criterion is set in the basic design).|Chapter 2 2（判定の基準はChapter 10 2.4 の利用者の試行）|T-U-01; L0: app-client, core-common, core-identity, core-rights|
|R-2-4-2|Authorizations can be granted, scoped, time-limited, and revoked.|Chapter 2 5.1 5.3 5.4|T-L1-02, T-L1-04, T-L1-09, T-L1-11; L0: core-identity|
|R-2-4-3|A photographer and a cosplayer can handle the same photograph.|Chapter 2 5.2|T-L1-02, T-L1-04, T-L1-09, T-L1-11; L0: core-identity|
|R-2-5-1|The range placed on images (made public) is determined.|Chapter 2 6|T-L1-02, T-L1-04, T-L1-09, T-L1-11; L0: core-identity|
|R-2-5-2|Real names are not unintentionally made public in signatures or on screen.|Chapter 2 6 2.3|T-L1-02, T-L1-04, T-L1-09, T-L1-11; L0: core-identity|
|R-2-5-3|The history of changes remains on the device.|Chapter 2 6|T-L1-02, T-L1-04, T-L1-09, T-L1-11; L0: core-identity|
|R-2-6-1|They are stored safely and protected during processing.|Chapter 2 7.1 7.5 7.6|T-L1-02, T-L1-04, T-L1-09, T-L1-11; L0: core-identity|
|R-2-6-2|On loss or leak, the key can be remade and the Notice re-posted, and the handling of past signatures is determined.|Chapter 2 7.2|T-L1-02, T-L1-04, T-L1-09, T-L1-11; L0: core-identity|
|R-2-6-3|They can be used on multiple devices.|Chapter 2 7.3|T-L1-09; L0: core-backup|
|R-3-1-1|The supported formats are determined.|Chapter 3 2|T-L1-03, T-L1-04, T-L4-03, T-L4-05, T-P-02, T-P-03; L0: core-image|
|R-3-1-2|Broken images, huge images, and images that already have a signature can be handled safely.|Chapter 3 2|T-L1-03, T-L1-04, T-L4-03, T-L4-05, T-P-02, T-P-03; L0: core-image|
|R-3-2-1|The items recorded and the items not recorded (personal information) are determined.|Chapter 3 3|T-L1-03, T-L1-04, T-L4-03, T-L4-05, T-P-02, T-P-03; L0: core-image, core-rights, core-sign|
|R-3-2-2|The version of the specification followed is determined.|Chapter 3 3|T-L1-03, T-L1-04, T-L4-03, T-L4-05, T-P-02, T-P-03; L0: core-image, core-rights, core-sign|
|R-3-2-3|Whether to record the Permitted Scope and Visible Signature operations is determined (decided together with Chapter 5).|Chapter 3 3|T-L1-03, T-L1-04, T-L4-03, T-L4-05, T-P-02, T-P-03; L0: core-image, core-rights, core-sign|
|R-3-3-1|The TSA (considering TSAs in China as well) is determined.|Chapter 3 4|T-L1-07, T-L6-08; L0: core-sign|
|R-3-3-2|When unreachable, timestamps can be held and added later.|Chapter 3 4|T-L1-07; L0: core-sign|
|R-3-4-1|The information embedded and the strength are determined.|Chapter 3 5|T-L1-03, T-L1-04, T-L4-03, T-L4-05, T-P-02, T-P-03; L0: core-mark|
|R-3-4-2|The relationship with “processing that does not change the appearance” in Figure 3 is sorted out.|Chapter 3 5|T-L1-03, T-L1-04, T-L4-03, T-L4-05, T-P-02, T-P-03; L0: core-mark|
|R-3-4-3|It runs on typical machines without a GPU (the speed criterion is set in the basic design).|Chapter 3 5|T-P-03; L0: core-mark|
|R-3-5-1|What they are computed on and where they are recorded are determined.|Chapter 3 6|T-L1-03, T-L1-04, T-L4-03, T-L4-05, T-P-02, T-P-03; L0: core-hash|
|R-3-6-1|Numbers are issued uniquely and can be written in file names and captions.|Chapter 3 7|T-L1-03, T-L1-04, T-L4-03, T-L4-05, T-P-02, T-P-03; L0: core-sign|
|R-3-6-2|The items and recording location of work data are determined.|Chapter 3 7|T-L1-03, T-L1-04, T-L4-03, T-L4-05, T-P-02, T-P-03; L0: core-sign|
|R-3-7-1|Processing runs in an order that does not break the signature.|Chapter 3 8|T-L1-03, T-L1-04, T-L4-03, T-L4-05, T-P-02, T-P-03; L0: core-image, core-sign, core-work|
|R-3-7-2|The differences between delivery and social media are determined.|Chapter 3 8|T-L1-03, T-L1-04, T-L4-03, T-L4-05, T-P-02, T-P-03; L0: core-image, core-sign, core-work|
|R-3-7-3|The Original is not changed.|Chapter 3 8|T-L1-03, T-L1-04, T-L4-03, T-L4-05, T-P-02, T-P-03; L0: core-image, core-sign, core-work|
|R-3-7-4|Shooting information (location, etc.) is removed.|Chapter 3 8|T-L1-03, T-L1-04, T-L4-03, T-L4-05, T-P-02, T-P-03; L0: core-image, core-sign, core-work|
|R-3-8-1|Interruption, resumption, and partial failure are handled.|Chapter 3 9|T-L1-03, T-L1-14; L0: core-sign|
|R-3-8-2|Progress and results can be shown.|Chapter 3 9|T-L4-03; L0: core-sign|
|R-3-9-1|The names and structure of output are determined.|Chapter 3 10|T-L1-03, T-L1-04, T-L4-03, T-L4-05, T-P-02, T-P-03; L0: core-sign, ui|
|R-3-9-2|Users can check their output themselves.|Chapter 3 10|T-L1-04, T-L4-03; L0: core-sign, ui|
|R-3-9-3|Whether C2PA signatures remain on posting sites and Cloud is known, and the handling when they do not is determined (by NRSD's decision Cloud is also investigated).|Chapter 3 10|T-L6-07; L0: core-sign, ui|
|R-4-1-1|Name, account name, date, overlay image, and license statement can be placed.|Chapter 4 3.1 5|T-L1-03, T-L1-10, T-L4-02, T-P-04, T-P-07; L0: core-work|
|R-4-1-2|Orientation (vertical writing, rotation) and color can be changed.|Chapter 4 3.2 3.3|T-L1-03, T-L1-10, T-L4-02, T-P-04, T-P-07; L0: core-render|
|R-4-1-3|The licenses of the fonts used have been checked.|Chapter 4 6|T-L5-08; L0: core-render, Bundled assets|
|R-4-1-4|Imported assets are handled safely.|Chapter 4 5 6.4 8.3|T-L1-03, T-L1-10, T-L4-02, T-P-04, T-P-07; L0: core-render, core-work|
|R-4-1-5|Elements can be stacked as layers, with stacking order, visibility, locking, and opacity.|Chapter 4 4|T-L1-03, T-L1-10, T-L4-02, T-P-04, T-P-07; L0: core-work|
|R-4-2-1|Designs can be saved and reused, and used on multiple devices.|Chapter 4 8|T-L1-09, T-L1-10; L0: core-work, Bundled assets|
|R-4-2-2|Whether to provide default templates is determined.|Chapter 4 8.4|T-L1-03, T-L1-10, T-L4-02, T-P-04, T-P-07; L0: Bundled assets|
|R-4-3-1|Signatures can be placed avoiding the subject.|Chapter 4 7.2|T-L1-03 (auto-placement), T-U-05; L0: core-work|
|R-4-3-2|Nothing breaks even for images where the signature does not fit.|Chapter 4 7.3|T-L1-03, T-L1-10, T-L4-02, T-P-04, T-P-07; L0: core-render|
|R-4-4-1|Adjustments can be made while viewing a preview, and undone.|Chapter 4 9 10|T-L1-03, T-L1-10, T-L4-02, T-P-04, T-P-07; L0: core-work, ui|
|R-4-4-2|The Original is not damaged.|Chapter 4 2 11.8 14.5|T-L1-03, T-L1-10, T-L4-02, T-P-04, T-P-07; L0: core-work|
|R-4-4-3|The state of editing in progress is saved automatically and can be resumed later.|Chapter 4 11|T-L1-10, T-L1-14; L0: core-work|
|R-4-5-1|Signatures can be applied to a folder in one batch and adjusted per photograph.|Chapter 4 12|T-L1-03, T-L4-03, T-U-03; L0: core-work|
|R-4-6-1|Images can be output in the size, compression, and color space for social media.|Chapter 4 14|T-L1-03; L0: core-image, core-work|
|R-5-1-1|A non-technical person can understand the meaning and choose (the criterion is set in the basic design).|Chapter 5 2|T-U-02; L0: core-rights, ui|
|R-5-1-2|Which Permitted Scope was chosen for which image is recorded.|Chapter 5 2|T-L1-03, T-L1-04, T-L1-11; L0: core-rights, ui|
|R-5-1-3|The handling of changes after sale is determined.|Chapter 5 2|T-L1-11 (errata); L0: core-rights, ui|
|R-5-2-1|They include the matters of Design Plan 9.2.|Chapter 5 3|T-L1-03, T-L1-04, T-L1-11; L0: core-rights, Reference information|
|R-5-2-2|Rewriting can be detected.|Chapter 5 3|T-L1-04; L0: core-rights, Reference information|
|R-5-3-1|Who wrote it, who checked it, and which version it is can be known.|Chapter 5 4|expert confirmation (known_red line); L0: Reference information|
|R-5-3-2|Updates can be delivered to Users (distribution of reference information; 1-3).|Chapter 5 4|T-L1-07; L0: Reference information|
|R-5-4-1|There is a link covering all countries and a way to decide the nationalities enclosed.|Chapter 5 5|T-L1-03 (countries); L0: core-rights|
|R-5-5-1|Example Notice texts (three languages) can be shown.|Chapter 5 6|T-L1-02; L0: core-rights, ui, Reference information|
|R-5-5-2|The information needed for Entitlement matching can be included in the Notice.|Chapter 5 6|T-L1-02; L0: core-rights, ui, Reference information|
|R-6-1-1|Registration can be done with one button.|Chapter 6 2|T-L1-05, T-L4-04, T-U-03; L0: core-case|
|R-6-1-2|For pages that require login, what the User obtained themselves can be imported.|Chapter 6 2|T-L1-05 (.wacz), T-L4-06 (hand-off from the extension), T-L6-08 (extension stores); L0: core-case, Browser extension|
|R-6-1-3|Registrations are recorded on the User's device and do not affect other Users' records.|Chapter 6 2|T-L1-05, T-L1-07, T-L4-04; L0: core-case, Browser extension|
|R-6-1-4|There is room to accept Registrations from Phase 2.|Chapter 6 2|T-L1-05 (accept_auto); L0: core-case, Browser extension|
|R-6-2-1|The matters to be shown later (Design Plan 10.3) can be kept.|Chapter 6 2.2 3.1 3.3|T-L1-05, T-L1-07, T-L4-04; L0: core-case, Browser extension|
|R-6-2-2|There are provisions for failures to obtain and for malicious sites.|Chapter 6 2.2 3.1 3.3|T-L1-05 (failure branches), T-L1-13; L0: core-case, Browser extension|
|R-6-3-1|A timestamp is attached, and it can be shown that nothing was tampered with.|Chapter 6 3.2 3.4|T-L1-05, T-L1-07, T-L4-04; L0: core-case|
|R-6-3-2|Evidence can be exported in a form that can be handed to experts.|Chapter 6 3.2 3.4|T-L1-05 (BagIt); L0: core-case|
|R-6-4-1|The degree of match and what is violated can be shown.|Chapter 6 4（抵触の候補の規則はChapter 5 2.3）|T-L1-05, T-L1-07, T-L4-04; L0: core-case|
|R-6-5-1|The User can see what happened to registered reposts afterward.|Chapter 6 6|T-L1-05, T-L1-07, T-L4-04; L0: core-case|
|R-6-5-2|It is linked to the record of complaints.|Chapter 6 6|T-L1-05, T-L1-07, T-L4-04; L0: core-case|
|R-6-6-1|Wrong Registrations can be withdrawn.|Chapter 6 7|T-L1-05 (withdrawal); L0: core-case|
|R-6-6-2|The handling of registering a repost that is not the User's own work is determined.|Chapter 6 7|T-L1-05; L0: core-case|
|R-6-7-1|Registered reposts can be gathered into a list and possible actions presented (not shared among Users).|Chapter 6 8|T-L1-05, T-L1-07, T-L4-04; L0: core-case|
|R-7-1-1|Contact points per posting site and provider can be known.|Chapter 7 2|T-L1-06, T-L1-07; L0: Reference information, Operator tools and procedures|
|R-7-1-2|Changes in contact points can be followed (distribution of reference information; 1-3).|Chapter 7 2|T-L1-07, T-O-01; L0: Reference information, Operator tools and procedures|
|R-7-2-1|They can be shown per country and language.|Chapter 7 3|T-L1-06, T-L1-07; L0: core-guidance, Reference information|
|R-7-2-2|Users can know in advance that complaints may pass their personal information to the other party.|Chapter 7 3.2 3.2.1|T-L1-06, T-L1-07; L0: core-guidance, Reference information|
|R-7-3-1|References to each country's laws are accumulated in an “all countries” frame and delivered to Users.|Chapter 7 4|T-L1-06, T-L1-07; L0: Reference information|
|R-7-4-1|The procedure can be shown.|Chapter 7 5|T-L1-06, T-L1-07; L0: core-guidance|
|R-7-4-2|It is shown that action is abandoned when the location cannot be determined even after investigation (declared as a gap in Chapter 13).|Chapter 7 5|T-L1-06; L0: core-guidance|
|R-7-5-1|The flow of complaining with the evidence package, the Permitted Scope, and the Enclosed Document attached can be understood.|Chapter 7 6|T-L1-06, T-L1-07; L0: core-case, core-guidance, ui|
|R-7-5-2|The approach of joint action and of prioritizing commercial use is shown.|Chapter 7 6|T-L1-06, T-L1-07; L0: core-case, core-guidance, ui|
|R-7-6-1|It is stated explicitly that this is not legal advice, and the sources of information are stated.|Chapter 7 7|T-L1-06, T-L3-02; L0: ui|
|R-8-1-1|It holds the software, the public page, and reference information, and no personal information.|Chapter 8 3|T-O-01, P-6/L0 of P-11; L0: README etc., core-ref, Public page, Operator tools and procedures|
|R-8-1-2|Reference information and updates of modified versions can be distinguished from official ones.|Chapter 8 3.2|T-L1-07 (forged package); L0: README etc.|
|R-8-2-1|The placement of Rights Holder Information, ledgers, evidence, and work data is determined.|Chapter 8 2.1|T-L1-08 (locations); L0: core-store|
|R-8-2-2|It is guaranteed that they do not leave the device (except when the User exports them).|Chapter 8 2.2|T-L1-15; L0: core-store|
|R-8-4-1|Tampering can be detected, history remains, and recovery from exports is possible.|Chapter 8 4 5|T-L1-08, T-L1-14; L0: core-backup, core-store, core-sync|
|R-8-5-1|A guide to device capacity is shown.|Chapter 8 6.1|T-L1-07 (free-space notice); L0: core-store|
|R-8-5-2|Distributions and reference information of the Public Repository can be obtained from mainland China as well.|Chapter 8 6.2|T-L6-07; L0: Operator tools and procedures|
|R-8-7-1|There is a provision for when GitHub becomes unusable.|Chapter 8 7|T-L1-07 (the next source), T-O-03; L0: core-net, Operator tools and procedures|
|R-9-1-1|Non-technical people can install it on the three OSes.|Chapter 9 2.1|T-L5-01〜05, T-L6-01, T-L6-04, T-L6-06; L0: Distributables, README etc.|
|R-9-1-2|The handling of device data on uninstall is determined.|Chapter 9 2.2 2.3|T-L1-12 (wipe), T-L4-07 (what could not be erased, and exit); L0: README etc., app-client|
|R-9-2-1|It can be distinguished from fake apps.|Chapter 9 3|T-L5-05, T-L6-01; L0: README etc., Repository skeleton and CI|
|R-9-2-2|The keys used for releases are protected.|Chapter 9 3.2 4.3（TUF の役割の鍵）|T-O-02, T-O-03; L0: README etc., core-ref|
|R-9-3-1|It is updated without User operation, and what is received is verified.|Chapter 9 4.1|T-L1-07, T-L2-04, T-L6-02; L0: app-client|
|R-9-3-2|Failure does not break it, and data is migrated.|Chapter 9 4.4 4.5|T-L1-07, T-L6-03; L0: app-client, core-store|
|R-9-3-3|There is a provision for when the update route is taken over.|Chapter 9 4.3（TUF） 4.5|T-L1-07 (forged manifest), T-O-03; L0: app-client, core-ref|
|R-9-4-1|It can be obtained from the README without confusion, including from mainland China.|Chapter 9 5|T-L6-01, T-L6-07; L0: README etc., app-client, Distributables|
|R-9-5-1|The required license notices are bundled.|Chapter 9 6.2|T-L5-08; L0: Repository skeleton and CI|
|R-10-1-1|The design policy (cute, a character) is set, and who judges it is determined.|Chapter 10 1（DD-10-1 DD-10-2） 2.1 2.4|judgement by the lead developer (Chapter 10 2.4); L0: ui|
|R-10-1-2|Readability (text size, color vision) is considered.|Chapter 10 1（DD-10-4） 2.2 2.3 2.7|T-A-01〜04, T-L3-03, T-L3-04, T-L3-06, T-L3-07, T-L3-08, T-L3-09, T-L3-10, T-L4-08, T-L4-10, T-L4-11, T-L4-12, T-L4-13, T-L4-14, T-L6-05, T-L6-09, T-L6-10, T-L6-11, T-L6-12, T-L6-13, T-U-04; L0: ui|
|R-10-2-1|The User operations of the requirements of all chapters (Chapters 2 to 9) exist on some screen.|Chapter 10 3 4|T-L3-01, T-L4-01〜04, T-L4-09, T-P-05; L0: ui|
|R-10-3-1|It can be used in Japanese, Chinese, and English.|Chapter 10 1（DD-10-7） 5|T-L3-02; L0: ui|
|R-10-3-2|Kanji glyph forms and date and number notation suit the language and country.|Chapter 10 1（DD-10-7） 5|T-L3-02, T-L3-06; L0: ui|
|R-10-4-1|On first run, guidance is given on entering information for C2PA signatures, posting the Notice, agreeing to the Terms of Use, and not being involved in rights in source works (“What the System protects and does not protect”).|Chapter 10 6|T-L4-01; L0: ui|
|R-10-4-2|It is shown that this is not legal advice and that complaints may pass personal information to others (Chapter 7).|Chapter 10 6|T-L1-06, T-L4-04; L0: ui|
|R-10-4-3|Errors and help are understandable to non-technical people.|Chapter 10 6|T-L3-02, T-L1-13; L0: ui|
|R-10-5-1|Real names and key information are not shown on screen.|Chapter 10 7|T-L3-05 (masking); L0: ui|
|R-10-6-1|Whether to provide it is determined.|Chapter 10 1（DD-10-5） 8|T-L1-01 (drop, deep link); L0: app-client, ui|
|R-10-7-1|Problems can be reported without looking at GitHub (the receiver is the operator functions; 1-10).|Chapter 10 1（DD-10-6） 9|T-L1-12; L0: ui|
|R-10-8-1|The setting items are determined.|Chapter 10 10|T-L1-12; L0: core-store|
|R-11-1-1|The conditions of Design Plan 6.2 are met.|Chapter 11 2|document (argument in Chapter 13 1 to 3)|
|R-11-2-1|Quality and continued maintenance have been checked, and there is a provision for when maintenance stops.|Chapter 11 4 5 12|T-L5-08 (SBOM); L0: Repository skeleton and CI, Bundled assets, Operator tools and procedures|
|R-11-3-1|It complies with the licenses of third-party components and fonts.|Chapter 11 4 5.1|T-L5-08; L0: Repository skeleton and CI, Bundled assets|
|R-11-3-2|NRSD's license is determined.|Chapter 11 9|L0 of P-11; L0: README etc.|
|R-11-4-1|It can be built on the three OSes, and wording is externalized.|Chapter 11 3 8 DD-11-8|T-L5-01〜03, T-L5-06, T-L3-02; L0: Repository skeleton and CI|
|R-11-5-1|There are provisions for dependency updates and tampering.|Chapter 11 5 6|T-L5-07, T-L5-08; L0: Repository skeleton and CI, Operator tools and procedures|
|R-12-1-1|The laws covered are listed on three axes—area of law, country, and point in the System—and each row links to the legal documents.|Chapter 12 2|document (argument in Chapter 13 1 to 3)|
|R-12-1-2|Whether Users need to declare or register anything is determined.|Chapter 12 3|T-L1-02 (consent), T-L1-06; L0: core-guidance, core-ref|
|R-12-1-3|What returns to the screens (consent, disclaimers, rights in source works, passing on personal information) has been handed to Chapter 10.|Chapter 12 6|T-L4-01, T-L3-02; L0: ui|

## 2. Counts

- 150 requirements. Requirements satisfied only by documents: 7 (confirmed by Chapter 13). Requirements involving NRSD actions: 5. The rest are tests.
