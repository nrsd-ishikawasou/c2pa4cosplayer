# Basic Design Document Chapter 13: Design Verification

Anti-Repost Tool for Cosplay Photos  Edition 1 (Draft)  2026-09-29 · Ishikawa Sou  
Nagareyama Software Development Co., Ltd. (NRSD)  
Word version: [13_Basic Design_Design Verification.docx](13_Basic%20Design_Design%20Verification.docx)

<sub>© 2026 Nagareyama Software Development Co., Ltd. (NRSD), Lead Developer: Ishikawa Sou (石川宗). Copyright in this document belongs to Nagareyama Software Development Co., Ltd. (NRSD). Rights in the third-party standards, software, commentaries on laws, and other materials referred to in this document belong to their respective holders. This is a translation of the Japanese original; where they differ, the Japanese original prevails.</sub>

---

## Position of This Document

- Performs Chapter 13 of the Outline Design Document (13-1 to 13-4) on Chapters 1 to 12 of the basic design. It argues that this design achieves the purpose (protecting Users' photo rights and deterring), and declares the known gaps.
- The decisions received are as in the following table (the decisions, items to be investigated, and open items of Design Plan Edition 2, and omissions found in the item breakdown). The texts of the Design Plan's decisions, items to be investigated, and open items are per Chapter 13, 1.2 “Mapping from Design Plan decisions to the Outline Design Document and basic design” and the destination table of the Outline Design Document (not reproduced in this chapter; only the numbers and the omissions found in the item breakdown are listed).

|Number|Type|Content|
|---|---|---|
|A-10|Omission found in the item breakdown|Mapping from Design Plan decisions to the design|
|All chapters|—|This document takes the design of all chapters as the object of verification|

- Method of verification: correspondences of numbers (requirements, decisions, destination table) were checked by mechanically extracting numbers from the documents and comparing them. Scenarios, threats, and gaps were checked by following the text of each chapter.
- It reflects the revision of Design Plan Edition 2 (2026-09-29): the System does not collect Users' information and is completed within the Client App. Certificates for C2PA signatures are made on the device and require no certificate authority. Persons posing as the Rights Holder cannot be excluded, and matching clues are shown. No private repository is set up.
- Notation: “[NRSD to confirm]” marks matters NRSD checks and decides (listed in 6).

## 1. Completeness (13-1)

### 1.1 Mapping from requirements to sections of the basic design

- All 150 requirements of the Outline Design Document (in Edition 2, four requirements on the private repository and accepting Users were deleted) appear in the “Mapping to Requirements” table of some chapter (0 missing, 0 nonexistent numbers).

|Chapter|Number of requirements|Number of design decisions (DD)|
|---|---|---|
|1 Overall Architecture|25|11|
|2 Signing Information and Matching|17|11|
|3 Signing|22|8|
|4 Image Editing and Batch Application|14|14|
|5 Rights Documents|10|7|
|6 Registration and Evidence Preservation|14|8|
|7 Legal Action Guidance|10|6|
|8 Repository and Data Management|8|10|
|9 Distribution and Updates|9|8|
|10 Screens and Design|12|8|
|11 Development Base|6|15|
|12 Interface with Legal|3|10|
|Total|150|116|

- The correspondence of the 104 requirements of Chapters 2 to 9 (of which 91 involve User operations) with screens follows the table of Chapter 10, 4 “Mapping of Requirements to Screens” (91 have screens, and 13 are internal processing, NRSD's work, or README).

### 1.2 Mapping from Design Plan decisions to the Outline Design Document and basic design

- For the 63 decisions of Design Plan Edition 2 (D-5-5“The System provides the means of matching but does not perform matching on anyone’s behalf”, D-7-7“Identification numbers are issued by the Client App and recorded automatically in the C2PA manifest. Whether they are appended to file names is chosen by the User when saving”, and D-13-3“Registration of contact details for notifying authors is dealt with in the Phase 2 design plan” were added in Edition 2), the receiving requirements (Outline Design Document) and receiving sections (basic design) are shown in the following table (Outline Design Document R-1-9-2, the item breakdown omission A-10“Mapping from Design Plan decisions to the design”). All 63 have receiving sections. 61 have receiving requirements; the two that are not requirements, the purpose (D-2-3“The greatest value of the System shall be deterrence”) and a scope line (D-6-2“The System shall not be built as a website”), are dealt with in 2.2 and 3.4 of Chapter 13.
- The premise decisions (D-3-4“The System is built on the premise that delivery, Visible Signatures, and the rights relationship with the photographer are understood by the cosplayer personally”, D-3-5“No interviews are conducted; improvement is made based on comments after the System becomes usable”) are received in the “Premises” of the Outline Design Document, and the handling when they break is shown in 4.2.

|Decision|Content of the decision|Receiving requirements|Receiving sections (basic design)|
|---|---|---|---|
|D-2-1|What the System protects shall be the rights (copyright and portrait rights) that the Rights Holders have in their own photographs|R-1-1-2|Chapter 1, 4.1 “Components”, Chapter 1, 2.1 “Purpose”|
|D-2-2|The scope of the System shall be the application of licenses|R-1-1-2|Chapter 1, 4.1 “Components”, Chapter 4, 2 “Scope of the Visible Signature”|
|D-2-3|The greatest value of the System shall be deterrence|No corresponding requirement (it is the purpose of the System, argued in Chapter 13, 2.2 “How it works toward deterrence”)|Chapter 1, 2.1 “Purpose”, Chapter 13, 2.2 “How it works toward deterrence”|
|D-2-4|Automated detection shall be a separate design plan|R-1-1-2, R-6-1-4|Chapter 1, 4.1 “Components”, Chapter 6, 2.6 “Intake from Phase 2”|
|D-2-5|Sales management is not handled. Anyone who needs it shall fork and modify the System, and NRSD takes no part in the results|R-1-1-2|Chapter 1, 4.1 “Components”, Chapter 11, 9 “NRSD's License (Decision on O-09“NRSD’s license type”)”|
|D-2-6|Representation in legal proceedings and legal judgment are not performed|R-1-1-2, R-7-6-1|Chapter 1, 3 “Constraints”, Chapter 7, 7 “Where the Line Is Drawn”|
|D-3-1|The Users shall be the Rights Holders of the images (cosplayers and photographers) and those authorized by either of them|R-2-4-2, R-2-4-3|Chapter 2, 5 “Authorizations and Joint Rights”, Chapter 7, 3.4 “Standing of the complainant”|
|D-3-2|Viewers and the Operator are not defined within the System|R-1-1-1|Chapter 1, 2.2 “Stakeholders”, Chapter 1, 4.1 “Components”|
|D-3-3|Users shall be able to use the System without looking at GitHub|R-9-4-1, R-10-7-1“Problems can be reported without looking at GitHub (the receiver is the operator functions; 1-10)”|Chapter 9, 5 “Download Routes”, Chapter 10, 9 “Feedback Channel”|
|D-3-4|The System is built on the premise that delivery, Visible Signatures, and the rights relationship with the photographer are understood by the cosplayer personally|R-2-4-3|Chapter 2, 5.2 “Joint rights (photographer and cosplayer)”, Chapter 13, 4.2 “When premises (Outline Design Document “Premises”) break”|
|D-3-5|No interviews are conducted; improvement is made based on comments after the System becomes usable|R-10-7-1“Problems can be reported without looking at GitHub (the receiver is the operator functions; 1-10)”, R-1-10-1|Chapter 10, 2.4 “Judgment”, Chapter 13, 4.2 “When premises (Outline Design Document “Premises”) break”|
|D-3-6|On the premise that a person posing as the Rights Holder cannot be excluded, how matching is handled is set out in Chapter 5|R-2-3-1|Chapter 2, 4.4 “Clues when a person posing as the Rights Holder appears”|
|D-5-1|The System does not confirm Users and collects no User information. No registration is required in order to use the System|R-1-1-2, R-8-2-2|Chapter 1, 3 “Constraints”, Chapter 2, 2 “Input of Information for C2PA Signatures”, Chapter 8, 2.2 “Not leaving the device”|
|D-5-2|The certificate for C2PA signatures is created inside the Client App from information entered by the User. No certificate authority is required|R-2-1-1, R-2-1-2|Chapter 2, 3 “Certificates”|
|D-5-3|Acts of a person posing as the Rights Holder (signing first, replacing signatures, and reverse complaints) are treated as impossible to prevent; clues for matching are presented. No judgment is made|R-2-3-1, R-2-3-3|Chapter 2, 4.4 “Clues when a person posing as the Rights Holder appears”, Chapter 7, 3.2.1 “Liability for mistaken or false complaints”|
|D-5-4|Identity and entitlement are treated separately|R-2-1-1, R-2-2-1|Chapter 2, 4 “The Means of Matching and the Clues”|
|D-5-5|The System provides the means of matching but does not perform matching on anyone’s behalf|R-2-2-1, R-2-3-1|Chapter 2, 4.1 “Matching with the Notice account”, Chapter 2, 4.4 “Clues when a person posing as the Rights Holder appears”|
|D-6-1|The Client App shall be a desktop application running on Windows, macOS, and Linux|R-9-1-1, R-11-1-1“The conditions of Design Plan 6.2 are met”|Chapter 9, 2.1 “Distributables per OS”, Chapter 11, 3.1 “Minimum supported OS versions”|
|D-6-2|The System shall not be built as a website|No corresponding requirement (a scope line; checked in Chapter 13, 3.4 “Scope lines” that it is not crossed)|Chapter 1, 3 “Constraints”, Chapter 1, 4.1 “Components”|
|D-6-3|The development base is not fixed to any specific library in this document. The statement on c2pa-python in Section 6 of the Draft Project Proposal is not carried over|R-11-1-1“The conditions of Design Plan 6.2 are met”|Chapter 11, 1 “List of Design Decisions”, Chapter 11, 2 “Basis for Selection (Conditions of Design Plan 6.2)”|
|D-6-4|The development base shall be selected in the design document from among those meeting the conditions in Section 6.2|R-11-1-1“The conditions of Design Plan 6.2 are met”|Chapter 11, 2 “Basis for Selection (Conditions of Design Plan 6.2)”|
|D-7-1|A C2PA signature is attached to every image output|R-3-2-1, R-3-7-1|Chapter 3, 3 “C2PA Manifest”, Chapter 3, 8.1 “Order”|
|D-7-2|The three layers of Section 4 of the Draft Project Proposal (C2PA signature, invisible watermark, matching hashes) are carried over|R-3-2-1, R-3-4-1, R-3-5-1|Chapter 3, 3 “C2PA Manifest”, Chapter 3, 5 “Invisible Watermark”, Chapter 3, 6 “Matching Hash”|
|D-7-3|Two streams are provided: (1) delivery and (2) social media|R-3-7-2|Chapter 3, 8.2 “Differences between streams”|
|D-7-4|Matching Data is attached to Delivery Images, and Enclosed Documents are enclosed with them|R-3-7-2, R-5-2-1|Chapter 3, 8.2 “Differences between streams”, Chapter 5, 3 “Enclosed Document”|
|D-7-5|A Visible Signature in a design chosen by the Rights Holder is added to Social Media Images|R-4-1-1, R-4-6-1|Chapter 4, 2 “Scope of the Visible Signature”, Chapter 4, 14 “Export”|
|D-7-6|A missing signature is treated as something that can be concluded to be intentional removal by the recipient|R-3-9-3|Chapter 3, 10.3 “Retention on posting sites and in the cloud”, Chapter 3, 13 “Gaps Declared in This Chapter”|
|D-7-7|Identification numbers are issued by the Client App and recorded automatically in the C2PA manifest. Whether they are appended to file names is chosen by the User when saving|R-3-6-1|Chapter 3, 7.1 “Identification number”, Chapter 1, 8.2 “Identifier scheme”|
|D-8-1|The Client App shall have an appealing appearance. Appearance is treated as a requirement directly tied to the effectiveness of the System|R-10-1-1“The design policy (cute, a character) is set, and who judges it is determined”|Chapter 10, 2 “Design”|
|D-8-2|The image editing screen, batch application, and the Rights Document creation screen are provided. The organization of other screens is decided in the design document|R-10-2-1“The User operations of the requirements of all chapters (Chapters 2 to 9) exist on some screen”|Chapter 10, 3.1 “List of screens”|
|D-8-3|A design created on the editing screen becomes a template that can be applied to single images or by folder|R-4-2-1, R-4-5-1|Chapter 4, 8 “Templates”, Chapter 4, 12 “Batch Application”|
|D-8-4|Even in batch application, placement, orientation, and color can be adjusted for each photograph|R-4-5-1, R-4-1-2|Chapter 4, 12.3 “Adjusting together”, Chapter 4, 4.3 “Group operations”|
|D-8-5|The details of the screens are decided in the design document|R-10-2-1“The User operations of the requirements of all chapters (Chapters 2 to 9) exist on some screen”|Chapter 10, 3.5 “Specifications per screen”|
|D-9-1|The Rights Holder chooses, at the time of sale, how far rights are granted|R-5-1-1|Chapter 5, 2.1 “Options (decision on O-04“Options for the Permitted Scope”)”|
|D-9-2|The Permitted Scope chosen at the time of sale is the criterion for judging what a repost infringes|R-5-1-2, R-6-4-1|Chapter 5, 2.3 “Linking to images”, Chapter 6, 4.2 “What is violated”|
|D-9-3|Delivery Images are accompanied by an Enclosed Document stating the matters in Section 9.2|R-5-2-1|Chapter 5, 3 “Enclosed Document”|
|D-9-4|The Enclosed Document includes a sentence stating that the images must not be passed to others without permission. Its loss is not due to the fault of the Rights Holder|R-5-2-1|Chapter 5, 3.2 “Outline of the common part”|
|D-9-5|Information covering all countries is published as a link destination, and text versions are enclosed only for the nationalities common among purchasers|R-5-4-1|Chapter 5, 5 “Countries”|
|D-9-6|The party pursued is the Infringer, regardless of whether it is a purchaser|R-7-5-1|Chapter 7, 6 “Flow of Complaints”|
|D-9-7|The location of the server is taken to be ascertainable by investigation; if it cannot be ascertained, action is abandoned|R-7-4-1, R-7-4-2|Chapter 7, 5 “Identifying the Operator”|
|D-9-8|The display languages are Japanese, Chinese, and English, with others added on request|R-10-3-1“It can be used in Japanese, Chinese, and English”|Chapter 10, 5 “Languages”|
|D-10-1|Registration of reposts by Users themselves is included within the scope of this document|R-6-1-1|Chapter 6, 2 “Registration”|
|D-10-2|Registration is done from the Client App with a single button, and evidence is preserved at the same time|R-6-1-1, R-6-2-1|Chapter 6, 2.1 “Procedure”, Chapter 6, 3 “Evidence Preservation”|
|D-10-3|Pages requiring login are obtained by the User personally logging in|R-6-1-2|Chapter 6, 2.2 “Fetching without running scripts”|
|D-10-4|Input fields indicating evidence that should be kept are provided|R-6-2-1|Chapter 6, 2.3 “Input fields for evidence that should be kept”|
|D-10-5|The specific items to be obtained are decided in the design document|R-6-2-1|Chapter 6, 2.4 “Fields of registration data”, Chapter 6, 3.1 “Correspondence with the items to be shown later (Design Plan 10.3)”|
|D-10-6|The judgment on matching and the responsibility for Registration are borne by the User who registered|R-6-6-2|Chapter 6, 7 “Corrections”, Chapter 7, 3.2.1 “Liability for mistaken or false complaints”|
|D-10-7|Evidence is stored on the User’s device and not published. The System does not collect evidence|R-8-2-1, R-8-2-2|Chapter 6, 3 “Evidence Preservation”, Chapter 8, 2 “Device Data”|
|D-10-8|The status of registered reposts can always be seen in the Client App|R-6-5-1|Chapter 6, 6 “Status Checking”|
|D-10-9|Information on registered reposts is listed on the User’s device, and the options for action are presented. No sharing among Users takes place (dealt with in Phase 2)|R-6-7-1|Chapter 6, 8 “List and Means”|
|D-11-1|How to pursue infringement is not judged|R-7-6-1|Chapter 7, 7 “Where the Line Is Drawn”|
|D-11-2|Contact points, sample texts, and references to the laws of each country are presented as guidance|R-7-1-1, R-7-2-1, R-7-3-1|Chapter 7, 2 “Contact Points”, Chapter 7, 3 “Model Texts”, Chapter 7, 4 “References to Each Country's Law”|
|D-11-3|The laws of each country are accumulated as references within an “all countries” framework and added with each implementation|R-7-3-1|Chapter 7, 4 “References to Each Country's Law”|
|D-12-1|The Public Repository is provided. No Private Repository is provided|R-8-1-1|Chapter 8, 3 “Public Repository”|
|D-12-2|The software is published, and its being taken away is not prevented|R-8-1-2|Chapter 8, 3.2 “Distinguishing modified versions”, Chapter 11, 9 “NRSD's License (Decision on O-09“NRSD’s license type”)”|
|D-12-3|Rights Holder Information, the signing key, work data, the ledger, and evidence are kept on the User’s device; NRSD does not collect them|R-8-2-1, R-8-2-2|Chapter 8, 2 “Device Data”|
|D-12-4|The public page is viewable and not editable, and information that could be used for impersonation is not posted on it|R-8-1-1|Chapter 8, 3.3 “Public page (decision on O-05“Content of the public page”)”|
|D-12-5|Fork operation by Users themselves is not presupposed|R-8-1-2|Chapter 8, 3.2 “Distinguishing modified versions”|
|D-12-6|Distribution is from a GitHub link, with an easy-to-understand README|R-9-4-1|Chapter 9, 5 “Download Routes”|
|D-12-7|The Client App receives binaries from the Public Repository and updates itself|R-9-3-1|Chapter 9, 4 “Updates”|
|D-13-1|Phase 2 shall be a separate design plan|R-1-1-2, R-6-1-4|Chapter 1, 4.1 “Components”, Chapter 6, 2.6 “Intake from Phase 2”|
|D-13-2|The Registration mechanism shall be designed so as to leave room to accept Registration from automated detection later|R-6-1-4|Chapter 6, 2.6 “Intake from Phase 2”|
|D-13-3|Registration of contact details for notifying authors is dealt with in the Phase 2 design plan|R-1-1-2|Chapter 1, 4.1 “Components”, Chapter 6, 8 “List and Means”|

### 1.3 Destination table (Outline Design Document “Destination Table”)

|Number|Content|Result|Section where resolved|
|---|---|---|---|
|I-01|C2PA certificates (Edition 2: requirements for certificates made on the device)|Resolved|Chapter 2, 3 “Certificates”|
|I-02|Matching with the Notice account|Resolved (Weibo's limit is [To be measured])|Chapter 2, 2.2 “Limits of the places where notice codes are posted”, 4.1 “Matching with the Notice account”|
|I-03|Retention of C2PA on posting sites|Resolved (partly [To be measured])|Chapter 3, 10.3 “Retention on posting sites and in the cloud”|
|I-04|Connection to GitHub from mainland China (Edition 2: distribution and updates)|Resolved (reachability is [To be measured])|Chapter 8, 6.2 “Mainland China”, Chapter 9, 5 “Download Routes”|
|I-05|Code signing|Resolved|Chapter 9, DD-9-1“One distribution per OS, code-signed”|
|I-06|Differences in rights by country|Resolved|Chapter 12, 2 “List of Laws Covered”, all items of the Legal Research (34)|
|I-07|Knowing the purchasers' countries|Resolved (purchasers' countries cannot be narrowed down; with a VPN the country is unknown and cannot be determined; the design does not depend on the purchaser's country)|Chapter 5, 5 “Countries”|
|I-08|Expert review of the wording of Rights Documents|Resolved (distributed only after review)|Chapter 12, DD-12-10“The wording of Rights Documents is distributed only after expert review”, Chapter 5, 4 “Management of the Wording”|
|O-01|How matching clues are shown (retitled in Edition 2)|Resolved|Chapter 2, 4 “The Means of Matching and the Clues”|
|O-02|Development base|Resolved|All design decisions of Chapter 11 “Development Base”|
|O-03|Approach to the governing law|A proposal is placed (adoption depends on confirmation by experts; not written in the Enclosed Document until confirmed; Chapter 12, DD-12-10“The wording of Rights Documents is distributed only after expert review”)|Chapter 5, 3.5 “Legal position (handled in legal)”, 5 “Countries”|
|O-04|Options of the Permitted Scope|Resolved|Chapter 5, 2.1 “Options (decision on O-04“Options for the Permitted Scope”)”|
|O-05|Content of the public page|Resolved|Chapter 8, 3.3 “Public page (decision on O-05“Content of the public page”)”|
|O-06|Sharing information on reposting sites|Deleted in Edition 2 (not shared; D-10-9“Information on registered reposts is listed on the User’s device, and the options for action are presented. No sharing among Users takes place (dealt with in Phase 2)”)|Chapter 6, 8 “List and Means”|
|O-07|OS integration|Resolved (not provided)|Chapter 10, DD-10-5“No OS integration; drag and drop is used instead”|
|O-08|Issuer of identification numbers|Decided in Design Plan Edition 2 (D-7-7“Identification numbers are issued by the Client App and recorded automatically in the C2PA manifest. Whether they are appended to file names is chosen by the User when saving”; issued by the Client App; the same value as the matching number and work number)|Chapter 3, 7.1 “Identification number”, Chapter 1, 8.2 “Identifier scheme”|
|O-09|NRSD's license|Resolved (Apache-2.0; NRSD's decision of 2026-09-30)|Chapter 11, 9 “NRSD's License (Decision on O-09“NRSD’s license type”)”|
|O-10|Format of work data records (retitled in Edition 2; recorded on the User's device)|Resolved|Chapter 3, 7.2 “Work data fields (decision on O-10“Recording format of work data”)”, Chapter 8, 2.1 “Arrangement”|
|O-11|Visible Signature on Delivery Images|Resolved (decided per template)|Chapter 3, DD-3-6“Visible Signatures on Delivery Images are decided per template”|
|B-2|Include the cloud in the scope of I-03“Retention of C2PA signatures on posting sites and Cloud”|Resolved (Drive is [To be measured])|Chapter 3, 10.3 “Retention on posting sites and in the cloud”|

## 2. Reaching the Purpose (13-2)

### 2.1 Paths per usage scenario (Design Plan 4.3)

- Each scenario is traced from start to end through screens, requirements, and sections of the basic design. There are no breaks. None of the scenarios goes through NRSD.

|Scenario|Path (screens and processing in order)|Requirements|Sections of the basic design|End|
|---|---|---|---|---|
|Preparation|G-01“Welcome”, then G-02“Consent”, then G-03“Signing Information” (input of signing information; keys, certificates, and notice code made on the device), then G-04“Posting the Notice”, then (optional) G-05“Create Backup”, then create a Visible Signature template in G-25“Image Editing”|R-2-4-1, R-2-6-1, R-4-2-1, R-12-1-2“Whether Users need to declare or register anything is determined”|Chapter 2, 2 “Input of Information for C2PA Signatures”, 3 “Certificates”, Chapter 8, 5 “Backup Files”, Chapter 4, 8 “Templates”|Ready to C2PA-sign. All records are on the device|
|Notice|G-04“Posting the Notice” (copy the notice code and sample texts), then post on each site's profile|R-2-2-1, R-5-5-1, R-5-5-2|Chapter 2, 2 “Input of Information for C2PA Signatures”, Chapter 5, 6 “Support for Notices”|The notice code is on the Notice account, and anyone can match by following from the image's certificate|
|Sale|G-08“Export: Photos and Purpose” (delivery), then G-09“Export: Batch Application” (Visible Signature by template), then G-10“Export: Permitted Scope” (Permitted Scope, countries of the Enclosed Document), then G-11“Export: Run and Results” (batch processing: invisible watermark, PDQ, manifest, C2PA signature, timestamp), then the output folder to the cloud (outside the System)|All requirements of Chapter 3 “Signing”, requirement groups 5-1 “Permitted Scope”, 5-2 “Enclosed Documents”, 5-3 “Wording”, 5-4 “Countries”|Chapter 3, 8 “Processing Order and Streams” to 10, Chapter 5, 2 “Permitted Scope” to 5, Chapter 4, 12 “Batch Application”|A folder with the Enclosed Document. Work data on the device|
|Posting|G-08“Export: Photos and Purpose” (social media), then G-09“Export: Batch Application” (Visible Signature, per-photo adjustment), then G-11“Export: Run and Results”, then posting (outside the System). Whether to write the identification number in the caption is up to the User (optional; Chapter 3, 7.1 “Identification number”)|All requirements of Chapter 4 “Image Editing and Batch Application”, R-3-6-1, R-3-7-2, R-3-9-3|Chapter 4 “Image Editing and Batch Application”, Chapter 3, 7.1 “Identification number”, 8.2 “Differences between streams”|Images with the Visible Signature, invisible watermark, and identification number. The User knows that C2PA signatures disappear on social media|
|Registration|G-15“Reposts (Case List)”, then G-14“Register a Repost” (URL, reposted image, screenshot, evidence fields), then matching (watermark, then PDQ), then “Register”, then evidence preservation and timestamp, then saving on the device|Requirement groups 6-1 “Registration”, 6-2 “Obtaining evidence”, 6-3 “Preserving evidence”, 6-4 “Matching”|Chapter 6, 2 “Registration” to 4|A case record (with record signature and timestamp) and evidence are on the device|
|Checking|G-15“Reposts (Case List)” (list per reposting site), then G-16“Case Details”, then “Check current status” (fetched only when pressed)|R-6-5-1, R-6-5-2, R-6-7-1|Chapter 6, 6 “Status Checking”, 8 “List and Means”|The status history is appended with timestamps. Possible actions are shown|
|Taking action|G-16“Case Details”, then “Take action”, then G-17“Action Guide” (contact points, required items, confirming personal information, model texts), then the User sends, then recording “complaint made”, then (if needed) “Extract evidence package”|All requirements of Chapter 7 “Legal Action Guidance”, R-6-3-2, R-12-1-3“What returns to the screens (consent, disclaimers, rights in source works, passing on personal information) has been handed to Chapter 10”|Chapter 7, 2 “Contact Points” to 7, Chapter 6, 3.4 “Export”|A complaint by the User. An evidence package that can be given to experts (with verification instructions)|
|Matching (when a person posing as the Rights Holder appears)|G-13“Verify” (put in the image), then G-24“Compare Clues” (lay out the clues), then G-17“Action Guide” (possible actions)|R-2-3-1, R-2-3-2, R-2-3-3, R-2-2-1|Chapter 2, 4 “The Means of Matching and the Clues”, Design Plan 5.5 “Handling of Matching When a Signature Has Been Overwritten”|No judgment is made; clues and means are shown to the User|

- “Immediate action not required” in Section 5 of the Draft Project Proposal is met by separating registration (evidence preservation) and taking action (complaints) into different scenarios and screens, and by showing the “last checked date” in the case list (G-15“Reposts (Case List)”).

### 2.2 How it works toward deterrence

- Deterrence works when those who repost know that “if I repost, who the Rights Holder is can be known, evidence remains, and complaints can be made to contact points”. The contributions of each chapter are as follows.

|What is made known|Mechanism responsible|Chapter|
|---|---|---|
|Who the Rights Holder is|The Visible Signature (name, identification number), the signer of the C2PA signature, the notice code on the Notice account|Chapter 4 “Image Editing and Batch Application”, Chapter 3 “Signing”, Chapter 2 “Signing Information and Matching”|
|That unauthorized use is not permitted|The Enclosed Document (the opening sentence, D-9-4“The Enclosed Document includes a sentence stating that the images must not be passed to others without permission. Its loss is not due to the fault of the Rights Holder”), the terms of use in the manifest (cawg.metadata), AI training not allowed (cawg.training-mining), the Notice (including the explanation of the meaning of the C2PA mark)|Chapter 5 “Rights Documents”, Chapter 3 “Signing”|
|That it can be traced even if removed|The invisible watermark (identification number), the matching hash|Chapter 3 “Signing”|
|That evidence remains|Preservation and timestamps at registration|Chapter 6 “Registration and Evidence Preservation”|
|That complaints can be made|Contact points and model texts, guidance on the public page|Chapter 7 “Legal Action Guidance”, Chapter 8 “Repository and Data Management”|
|That Users increase thanks to a good look (a premise of deterrence)|Screens and design|Chapter 10 “Screens and Design”|

- Limits of deterrence: on social media where C2PA signatures disappear (Chapter 3, 10.3 “Retention on posting sites and in the cloud”) and for reposts whose location is unknown (Chapter 7, 5 “Identifying the Operator”), deterrence depends on the Visible Signature and invisible watermark. This is declared as a gap in 4.

## 3. Consistency (13-3)

### 3.1 Threats and countermeasures

|Threat|Countermeasure requirements|Countermeasure sections|What remains (numbers of 4)|
|---|---|---|---|
|T-1“Posing as the Rights Holder to C2PA-sign first or replace the C2PA signature”|R-2-3-1, R-2-2-2|Chapter 2, 4.4 (clues) and 4.6 (the app does not overwrite others' C2PA signatures)|H-1“Prior C2PA signing, replacement, and counter-complaints by persons posing as the Rights Holder cannot be prevented”|
|T-2“Treating the true Rights Holder's post as a repost and complaining to the provider”|R-2-3-3, R-6-6-2|Chapter 2, 4.4 “Clues when a person posing as the Rights Holder appears”, Chapter 7 “Legal Action Guidance”|H-1“Prior C2PA signing, replacement, and counter-complaints by persons posing as the Rights Holder cannot be prevented”|
|T-3“Distributing a fake app”|R-9-2-1|Chapter 9, DD-9-3“Official builds are identified by the code-signing publisher and SHA-256”, 3 “Proof of the Official Version”, Chapter 10, G-23“About This App”|H-15“Fake apps obtained outside the README cannot be prevented; SmartScreen may warn early even for code-signed builds”|
|T-4“Stealing a User's signing key to C2PA-sign”|R-2-6-1, R-2-6-2|Chapter 2, 7 “Signing Keys”|H-13“If the device is fully compromised, C2PA signing until the key is remade cannot be prevented; signatures with a leaked key are shown valid until the old personal root expires (up to 40 years)”|
|T-5“Stealing and reading a backup file”|R-8-4-1|Chapter 8, 5 (encryption with a passphrase)|H-14“If a User who never decided a backup location loses the device, records, evidence, and signing keys are lost; if the printed recovery key is lost and the passphrase forgotten too, nothing can be restored” (a backup with a weak passphrase can be read; T-5 of Chapter 8, 5.2)|
|T-6“Rewriting records on the device”|R-8-4-1|Chapter 1, DD-1-5“Device records carry record signatures and are verified”, Chapter 8, 4 “Integrity”|H-13“If the device is fully compromised, C2PA signing until the key is remade cannot be prevented; signatures with a leaked key are shown valid until the old personal root expires (up to 40 years)” (if the signing key is taken too, rewriting of records cannot be told apart either)|
|T-7“Distributing fake reference information or updates”|R-9-3-3, R-5-3-2, R-7-1-2, R-8-1-2|Chapter 9, DD-9-4“The update signing key stays outside CI; code-signing credentials are CI secrets”, 4 “Declaration of Gaps (13-4)”, Chapter 1, DD-1-6“NRSD signs reference information and places it in the Public Repository and the mirror”|H-16“If the update signing key leaks, existing Users reinstall by hand”|
|T-8“Stealing NRSD's keys”|R-1-10-2|Chapter 1, 19 “Operator Tool”, Chapter 9, DD-9-4“The update signing key stays outside CI; code-signing credentials are CI secrets”|H-22“If NRSD's keys (update, reference information) are stolen, fake updates or reference information may be distributed”|
|T-9“Touching malicious content when fetching repost pages”|R-6-2-2|Chapter 6, DD-6-1“Repost pages are fetched without running scripts”, 2.2 “Fetching without running scripts”|H-33“Unknown vulnerabilities in components cannot be prevented until disclosed” (the danger when Users view reposted pages in their own browsers is outside the System)|
|T-10“Fake timestamp responses”|R-3-3-1|Chapter 3, 4 “Trusted Timestamps” (verification of the certificate chain)|—|
|T-11“Tampering with imported templates or backup files”|R-4-1-4, R-8-4-1|Chapter 4, 8.3 “Passing on (export and import)”, Chapter 8, 5.3 “How it is restored (import)”, Chapter 1, 10.6 “Validation of inputs from outside”|—|
|T-12“NRSD later denying the content of reference information it distributed”|R-5-3-1|Chapter 1, 7.5 “Fetching reference information”, Chapter 8, 3.4 “Reference information package” (the package's version and the TUF metadata signed with NRSD's keys are kept on the device)|—|
|T-13“Fetching repost pages shows the User's IP address to the other site”|R-6-2-2|Chapter 1, 4.2 “Communication with the outside”, Chapter 10, 3.6 “List of confirmation dialogs”|H-26“Taking a record of the repost page (the Registration default) shows the User's IP address to the other site”|
|T-14“Keys, evidence, or personal information appearing in the operation log”|R-1-7-1 (a requirement to make the handling of records common; the Outline Design Document has no requirement aimed at this threat)|Chapter 1, 10.4 “Operation log”|—|
|T-15“Huge images and decompression bombs (images, templates, backup ZIPs)”|R-3-1-2|Chapter 1, 10.6 “Validation of inputs from outside”, Chapter 8, 5.3 “How it is restored (import)”|—|
|T-16“Huge responses, repeated redirects, and delayed responses from repost pages”|R-6-2-2|Chapter 1, 4.2 “Communication with the outside” (timeouts and limits)|—|
|T-17“External text displayed on screen triggering screen commands”|The Outline Design Document has no requirement aimed at this threat. It is listed in the list of threats (R-1-4-2), and countermeasures were set in the basic design|Chapter 1, 6.2 “Between the screen and the core”|—|
|T-18“Calling commands from the screen that read or write arbitrary files”|The Outline Design Document has no requirement aimed at this threat. It is listed in the list of threats (R-1-4-2), and countermeasures were set in the basic design|Chapter 1, 6.2 “Between the screen and the core” (permission of commands, range of files)|—|
|T-19“Exploiting vulnerabilities in the app core with malicious fonts or images”|R-4-1-4|Chapter 1, 10.6 “Validation of inputs from outside”, Chapter 4, 5 “Image Layers”, 6.4 “Imported fonts”|H-33“Unknown vulnerabilities in components cannot be prevented until disclosed”|
|T-20“Keep returning old valid reference packages or rolling back versions (freeze, rollback)”|R-8-1-2|Chapter 8, 3.4 “Reference information package”|H-39“If distribution of reference information is stopped (frozen), new contact points do not arrive”|
|T-21“Fetch requests for repost pages reveal to the Reposter that evidence is being collected”|R-6-2-2|Chapter 6, 2.2 “Fetching without running scripts”|H-26“Taking a record of the repost page (the Registration default) shows the User's IP address to the other site”|
|T-22“Taking over CI or the GitHub organization to place correctly code-signed fake builds in official releases”|R-9-2-1, R-9-2-2|Chapter 1, 8.5 “List of secrets”, Chapter 8, 3.5 “Protection of the GitHub account and repository”, Chapter 11, 8.3 “Handling of secrets”|H-44“If CI or the GitHub organization is taken over, correctly code-signed fake builds may be placed in official releases”|
|T-23“Rewriting the public page's “Check notice code” page to show a fake notice code”|R-2-2-1|Chapter 8, 3.3 “Public page (decision on O-05“Content of the public page”)”, 3.5 “Protection of the GitHub account and repository”. The same computation can also be done in the app's G-13“Verify”, and the method of computing the notice code is public (Chapter 2, 2.4 “How the notice code is made”), so viewers can check by other means. The page is a single file of our own JavaScript that works even when the User saves it and opens it locally, and the page's hash is listed in the README and the reference information (Chapter 8, 3.3; 2026-09-30, NRSD's requirement)|H-44“If CI or the GitHub organization is taken over, correctly code-signed fake builds may be placed in official releases” (the public page is also inside the same organization)|
|T-24“Posing as the User's device or a verified counterparty”|R-1-6-2, R-2-4-2|Chapter 8, 5.4 “Device-to-device synchronization” (mutual verification by the chain of signing certificates and signatures over random numbers; identity is verified by the personal root), Chapter 2, 5.5 “Adding contacts (handover of documents)” (safety numbers), Chapter 1, 10.6 (verification of the record signatures of received rows and documents)|H-13“If the device is fully compromised…” (when the device's key is taken)|
|T-25“Distributing a fake reference information package from another device or a counterparty”|R-8-1-2|Chapter 8, 3.4 “Reference information package” (verification of NRSD's signature and the version is the same regardless of the source)|—|
|T-26“IP addresses and device numbers being visible to the relays for direct connections”|R-8-2-2|Chapter 8, 5.4 “Device-to-device synchronization” (end-to-end encryption, random device numbers, a setting not to use relays), Chapter 12, 5.2 “List of what is sent outside the device”, Chapter 2, 3.6 (the remaking statement attached to a corrected version and handed outside does not contain the device number)|The same nature as H-26 (the IP address is visible to the other party). For the DHT nodes, see T-26 in Chapter 8, 5.4 (2026-12-10)|

### 3.2 Dependency table

- There are 15 pairs that the dependency table of the Outline Design Document 1-9 lists as “mutually dependent”. The handling of each pair is as follows, and in every pair both chapters refer to each other.

|Pair|Handling|
|---|---|
|Chapters 2 and 8|Designed together (first round)|
|Chapters 3 and 11, Chapters 4 and 11|Designed back and forth (first round; the outline of Chapter 11 was placed first, and Chapter 11 was revised after Chapters 3 and 4)|
|Chapters 3 and 5|Chapter 3 was designed first, and after designing Chapter 5, Chapter 3 (recording the Permitted Scope in the manifest) was revised in the second round|
|Chapters 6 and 8|Chapter 8 was designed first, and after designing Chapter 6, Chapter 8 (where evidence is kept and capacity) was revised in the second round|
|Chapters 10 and 12|Designed together (at the end of the first round)|
|Chapter 10 and Chapters 2, 4, 5, 7|Chapter 10 was designed last, and in the second round the sections on the relation to screens in each chapter were revised|
|Chapter 12 and Chapters 2, 3, 5, 6, 7|Chapter 12 was designed last, and in the second round the legal references in each chapter were revised|

- Chapter 10 “Screens and Design” and Chapter 12 “Interface with Legal” receive the requirements of all chapters. 10 and 12 have been added to the “chapters depended on” of each chapter of the Outline Design Document.

### 3.3 Location of data and responsibilities

- In the list of data of Chapter 1, 8.1 “List of data”, the origin, storage location, scope of publication, and writer of each piece of data are each decided uniquely.
- All NRSD holds are the content of the Public Repository, the update and reference-information keys and the TUF role keys (root and targets offline; snapshot and timestamp in CI's `tuf-online`), code signing credentials (Artifact Signing signing permissions, the Developer ID certificate, the notarization API key), the write key of the Hong Kong mirror, and the owner accounts of the GitHub organization (Chapter 1, 8.5 “List of secrets”). Users' information and records do not reach NRSD (Chapter 8, 2.2 “Not leaving the device”). Feedback e-mails reach NRSD only when Users send them themselves (Chapter 10, 9 “Feedback Channel”).

### 3.4 Scope lines

|Line|Basis that it is not crossed|
|---|---|
|Does not handle the rights of the original works (Outline Design Document “What the System protects and does not protect”)|Chapter 12, 4.1 (purpose of the terms), Chapter 10, 6.1 (guidance in G-01“Welcome”), Legal L-29“Commissioning design and characters (Japan)” (the character does not imitate existing works)|
|Does not handle sales management (D-2-5“Sales management is not handled. Anyone who needs it shall fork and modify the System, and NRSD takes no part in the results”)|Chapter 5, 5 (holds no purchaser information)|
|Does no automated detection (D-2-4“Automated detection shall be a separate design plan”)|Chapter 6, 6.2 (fetched only when pressed)|
|Does not make legal judgments or act as agent (D-2-6“Representation in legal proceedings and legal judgment are not performed”)|All design decisions of Chapter 7 “Legal Action Guidance”, Chapter 12, 3.2 (does not make registration applications)|
|Not built as a website (D-6-2“The System shall not be built as a website”)|Chapter 1, DD-1-2“NRSD has no servers and receives no User information (except feedback e-mails Users send themselves)” (no servers), Chapter 10, DD-10-6“Feedback is sent by the User from their own e-mail” (no external forms)|
|A desktop app for three OSes (D-6-1“The Client App shall be a desktop application running on Windows, macOS, and Linux”)|Chapter 9, 2 (Windows, macOS, Linux)|
|The public page carries no information usable for impersonation (D-12-4“The public page is viewable and not editable, and information that could be used for impersonation is not posted on it”)|Chapter 8, 3.3 “Public page (decision on O-05“Content of the public page”)”. The “Check notice code” page is a static page that reads images only within the browser and sends them nowhere, and it carries no User information. The threat of rewriting the page is dealt with in T-23“Rewriting the public page's “Check notice code” page to show a fake notice code”|
|Does not collect Users' information (D-5-1“The System does not confirm Users and collects no User information. No registration is required in order to use the System”)|Chapter 1, DD-1-2“NRSD has no servers and receives no User information (except feedback e-mails Users send themselves)”, Chapter 8, 2.2 “Not leaving the device”, Chapter 12, 5 “Privacy Policy”|
|Does not match on others' behalf or judge (D-5-3“Acts of a person posing as the Rights Holder (signing first, replacing signatures, and reverse complaints) are treated as impossible to prevent; clues for matching are presented. No judgment is made”, D-5-5“The System provides the means of matching but does not perform matching on anyone’s behalf”)|Chapter 2, 4 “The Means of Matching and the Clues”, Chapter 10, G-24“Compare Clues”|
|Does not share among Users (D-10-9“Information on registered reposts is listed on the User’s device, and the options for action are presented. No sharing among Users takes place (dealt with in Phase 2)”)|Chapter 6, 8 “List and Means”|

## 4. Declaration of Gaps (13-4)

- Zero gaps is impossible. For each known gap, it is shown why it cannot be closed, how far it has been addressed, the remaining risk, and who bears it.

### 4.1 Gaps in the mechanism

|Number|Gap|Why it cannot be closed|Extent addressed|Remaining risk|Who bears it|Chapter|
|---|---|---|---|---|---|---|
|H-1|Prior C2PA signing, replacement, and counter-complaints by persons posing as the Rights Holder cannot be prevented|Anyone can obtain and use the app, and C2PA signatures can also be made with other software (Design Plan 5.2 “Persons Posing as the Rights Holder”)|Clues (invisible watermark, timestamp, ingredient history, Original, Notice) are laid out side by side. This app does not overwrite others' C2PA signatures|Viewers and providers believe a false signer|The true Rights Holder (acts on the clues)|Chapter 2 “Signing Information and Matching”|
|H-2|Matching results remain probabilistic|After recompression or cropping, only a match level can be shown|The identification number read from the watermark takes priority, and PDQ is shown in levels. Responsibility is shown before complaints|Mistaken registrations and complaints|The registering User (D-10-6“The judgment on matching and the responsibility for Registration are borne by the User who registered”)|Chapter 6 “Registration and Evidence Preservation”|
|H-3|Reposts whose location cannot be determined are not acted on|If investigation finds nothing, there is nowhere to complain|Procedures for RDAP, DNS, CDN contact points, and ICP filing are shown|Reposts that cannot be dealt with remain|User|Chapter 6 “Registration and Evidence Preservation”, Chapter 7 “Legal Action Guidance”|
|H-4|C2PA signatures are lost on social media and elsewhere|Depends on posting sites' processing (I-03“Retention of C2PA signatures on posting sites and Cloud”)|Visible Signature and invisible watermark, guidance at output|With heavy processing where the watermark cannot be read, only the matching hash|User|Chapter 3 “Signing”|
|H-5|Removal of rights management information by format conversion or recompression is excluded in Japan from deemed infringement, excluded in China as technically unavoidable, and in the US requires intent and knowledge of the link to infringement|Provisions of law (L-1“Removal or alteration of rights management information (Japan)”, L-2“Removal or alteration of rights management information (China)”, L-3“Removal or alteration of rights management information (US)”)|States that treating the loss of a C2PA signature as “intentional removal” is limited to cases without format conversion|Cannot claim on the basis of loss on social media|User|Chapter 3 “Signing”|
|H-6|Images exported offline have no timestamp in the manifest|Timestamps come from external TSAs|Attached later to the work data|The image alone cannot show the time of the C2PA signature|User|Chapter 3 “Signing”|
|H-7|Visible Signatures can be removed by cropping or painting over|It is a display on top of the pixels|Supplemented by the invisible watermark and matching hash|Viewers may not notice, just by looking, that a repost with the Visible Signature removed is the Rights Holder's photo|User|Chapter 4 “Image Editing and Batch Application”|
|H-8|Enclosed Documents can be removed in passing; whether they form a contract depends on the country|Handling at the purchaser's hands is outside the System|The document's hash is recorded in the manifests of all images. The opening sentence (D-9-4“The Enclosed Document includes a sentence stating that the images must not be passed to others without permission. Its loss is not due to the fault of the Rights Holder”)|Purchasers do not look at the document|The one who removed it (D-9-4“The Enclosed Document includes a sentence stating that the images must not be passed to others without permission. Its loss is not due to the fault of the Rights Holder”), User|Chapter 5 “Rights Documents”|
|H-9|Pages requiring login rely only on the User's screen images; status changes are not recorded while the User does not check|The System does not log in. No scheduled crawling (D-2-4“Automated detection shall be a separate design plan”)|Hashes and timestamps of screenshots, display of the “last checked date”. With the browser extension “Save evidence”, the whole page, the HTML, the URL, and the date/time can be kept in one file from the User's own browser (Chapter 6, 2.2.2; narrowed by NRSD's requirement of 2026-09-30)|Evidence may be weak|User|Chapter 6 “Registration and Evidence Preservation”|
|H-10|Complaints may pass the User's name and contact details to the other party|Provisions of each country's procedures (L-8“Takedown request procedures (China)”, L-9“Takedown request procedures (US)”)|A prior confirmation check, guidance on the option of an agent|Contact from the other party|User|Chapter 7 “Legal Action Guidance”|
|H-11|Changes in contact points and laws may be reflected late|Quarterly checks|Distribution of the reference information package (with TUF metadata signed with NRSD's keys; not waiting for app updates), feedback channel|Periods of guiding to old contact points|NRSD|Chapter 7 “Legal Action Guidance”, Chapter 12 “Interface with Legal”|
|H-12|The System does not verify Users; viewers who do not match cannot tell a false signer; general verification sites show “Valid” (not Trusted)|Users' information is not collected (D-5-1“The System does not confirm Users and collects no User information. No registration is required in order to use the System”). The C2PA trust list is limited to conforming products (I-01“C2PA signing certificates”)|The matching procedure using the notice code is shown on the public page, in the README, and in sample Notice texts|Those who do not match cannot tell whether the signer is genuine|Viewers, Users|Chapter 2 “Signing Information and Matching”|
|H-13|If the device is fully compromised, C2PA signing until the key is remade cannot be prevented; signatures with a leaked key are shown valid until the old personal root expires (up to 40 years)|A problem outside the OS keystore. The System has no revocation mechanism (CRL, etc.) (Chapter 2, 7.2 “Loss and leaks”)|OS keystore, remaking keys and re-posting the notice code. Users are guided to write in the Notice “the old code is not used after (date)”|Fake C2PA signatures until re-posting. Even after re-posting, fake C2PA signatures look valid to viewers who do not match against the Notice. Fake C2PA signatures without timestamps cannot be told apart from those before the leak|User|Chapter 1 “Overall Architecture”, Chapter 2 “Signing Information and Matching”|
|H-14|If a User who never decided a backup location loses the device, records, evidence, and signing keys are lost; if the printed recovery key is lost and the passphrase forgotten too, nothing can be restored|Records are not collected (D-12-3“Rights Holder Information, the signing key, work data, the ledger, and evidence are kept on the User’s device; NRSD does not collect them”)|Locations are detected and proposed at first run; afterwards automatic and differential, with monthly verification of restoring (Chapter 8, 5.5). Can be opened with either the passphrase or the recovery key (Chapter 8, 5.1). Narrowed by NRSD's requirement of 2026-09-30|Loss for Users who did not decide a location|User|Chapter 8 “Repository and Data Management”|
|H-15|Fake apps obtained outside the README cannot be prevented; SmartScreen may warn early even for code-signed builds|Outside the distribution route|Code signing, how to tell the official version (hash, publisher name), statement in the README|Giving keys and records to a fake app|User|Chapter 9 “Distribution and Updates”|
|H-16|If the update signing key leaks, existing Users reinstall by hand|Tauri's update public key is embedded in the app|The update signing key is kept on an operator's PC not connected to the network, with a paper backup. Outside build automation (Chapter 9, DD-9-4“The update signing key stays outside CI; code-signing credentials are CI secrets”)|The risk of fake updates until reinstalling|NRSD|Chapter 9 “Distribution and Updates”|
|H-17|In mainland China the README may be unreachable|Reachability of github.com (I-04“Access to GitHub from mainland China”)|Direct links from the Chinese section of the README to the Hong Kong mirror (Chapter 9, 5 “Download Routes”). Reachability of the mirror from mainland China is not guaranteed either|Users who cannot reach the README and have no one around with a portable kit (Chapter 9, 5) cannot obtain it (narrowed by NRSD's requirement of 2026-09-30)|User|Chapter 8 “Repository and Data Management”, Chapter 9 “Distribution and Updates”|
|H-18|C2PA validators do not treat the System's timestamps as trusted time and check certificate validity at the time of checking; images past the personal root's expiry (40 years from creation) are shown as failed by general validators|Free use of TSAs on the C2PA TSA trust list is described as premised on a C2PA conformance record, and there is no explicit permission for use without registration (Chapter 3, 4 “Trusted Timestamps”)|The certificate's validity is made the same as the personal root's, and the personal root is 40 years. Timestamps are held in the form of RFC 4998 ERS and automatically re-wrapped before the TSA certificate's expiry, keeping the proof through the 20 years (Chapter 3, 4; 2026-10-01, NRSD's requirement). Every image is shown valid for at least 20 years from signing (Chapter 2, DD-2-11“Certificate validity is long enough that every image is shown valid for 20 years from signing”). RFC 3161 timestamps remain as evidence of time|Verification results of images more than 20 years after signing and past the personal root's expiry|User|Chapter 3 “Signing”|
|H-19|HEIC and RAW pixels are not read; there is no right-click menu|Decoding licenses and implementation maturity, differences among three OSes (DD-10-5“No OS integration; drag and drop is used instead”)|Guidance on conversion, drag and drop|More effort|User|Chapter 10 “Screens and Design”, Chapter 11 “Development Base”|
|H-20|Visual taste does not suit everyone; trials are small|A matter of taste; interviews are not done first (D-3-5“No interviews are conducted; improvement is made based on comments after the System becomes usable”)|One judge is appointed, and fixes are made from feedback after the app is usable|Some Users do not use it|NRSD|Chapter 10 “Screens and Design”|
|H-21|Changes in law may be reflected late|Quarterly reviews|Consolidated into the L numbers of the Legal Research, with referring sections traceable in the table (Chapter 12, DD-12-1“Legal interpretations and sources are kept only in the Legal Research”)|Old guidance after amendments|NRSD|Chapter 12 “Interface with Legal”|
|H-22|If NRSD's keys (update, reference information) are stolen, fake updates or reference information may be distributed|The final trust anchor|The update signing key on a PC not connected to the network, the reference-information signing key in a hardware token. Both outside build automation (Chapter 9, DD-9-4“The update signing key stays outside CI; code-signing credentials are CI secrets”, Chapter 11, DD-11-13“The update signing key and the reference-information signing key are not kept in CI”)|Fake distribution until the keys are replaced|NRSD|Chapter 1 “Overall Architecture”, Chapter 9 “Distribution and Updates”|
|H-23|There is no central mechanism to tell third parties of revoked authorizations|Users' information is not collected|The default term of authorizations is 90 days; renewal is notified 30 days before the end, and a renewal document can be made with one operation. Revocations are delivered directly to verified counterparties and take effect on arrival. Outputs made under a revoked authorization can be told apart in G-13“Verify” and by the procedure on the public page (Chapter 2, 5.1, 5.5; narrowed by NRSD's requirement of 2026-09-30)|Outputs under an authorization after revocation|Principal Rights Holder|Chapter 2 “Signing Information and Matching”|
|H-24|Information on repost sites is not shared among Users|Sharing requires collecting Users' information (D-10-9“Information on registered reposts is listed on the User’s device, and the options for action are presented. No sharing among Users takes place (dealt with in Phase 2)”)|One's own registrations are listed per reposting site. Sharing is handled in Phase 2 (D-13-3“Registration of contact details for notifying authors is dealt with in the Phase 2 design plan”)|Other Rights Holders are less likely to notice the same reposting site|User|Chapter 6 “Registration and Evidence Preservation”|
|H-25|For photos published before adoption, clues are limited to the Original and the fact of publication|There is no invisible watermark, work data, or timestamp|Guidance on how to show possession of the Original (Chapter 2, 4.2 “Original”)|Hard to distinguish from someone who C2PA-signed first|The true Rights Holder|Chapter 2 “Signing Information and Matching”|
|H-26|Taking a record of the repost page (the Registration default) shows the User's IP address to the other site|Fetching is a request to the other server, and there is no relay server (Chapter 1, DD-1-2“NRSD has no servers and receives no User information (except feedback e-mails Users send themselves)”)|Shown before registration, and can be turned off for that registration only. Registration is possible with screenshots even when off. That a VPN can be used is shown|Gives the other party a clue to one's location|User|Chapter 1, 4.2 “Communication with the outside”, Chapter 6 “Registration and Evidence Preservation”|
|H-27|On Linux without Secret Service, a passphrase is needed at each start|The kernel keyring is cleared on reboot|A key file encrypted with a passphrase (age)|Lower usability|User|Chapter 2, 7.5 “Storage method per OS”|
|H-28|Emoji whose COLRv1 paints the rendering components do not support cannot be drawn|Drawing is done with our own components (skrifa, tiny-skia) (Chapter 4, DD-4-5“Text shaping and rendering use the same Rust mechanism for preview and export”)|Glyphs that cannot be drawn are marked and reported (Chapter 4, 6.3 “Emoji”)|Some emoji are not drawn|User|Chapter 4, 6.3 “Emoji”|
|H-29|Auto-save occurs 2 seconds after operations stop; operations just before an abnormal exit may be lost|Writing synchronously on every operation would slow operations|Saving after 2 seconds, 5 version backups, recovery after abnormal termination|The last 2 seconds of operations|User|Chapter 4, 11 “Work Sessions (the State in the Middle of Editing)”|
|H-30|The app does not crop, so photos outside Instagram's aspect-ratio range may be cropped on the posting site|Cropping is a judgment of composition and outside the scope (Chapter 4, 2 “Scope of the Visible Signature”)|Reported before export|The Visible Signature may be cropped off|User|Chapter 4, 14.1 “Export presets”|
|H-31|When two machines are used in parallel, records made while not connected (the other device not running, and the relay unreachable too) do not align until the differential backup catches up through the Cloud sync folder|A direct connection holds only while the other side is running, and NRSD has no storage location (D-6-2“The System shall not be built as a website”)|Devices connect directly wherever they are and align (Chapter 8, 5.4; narrowed by NRSD's requirement of 2026-09-30)|Discrepancies during the delay|User|Chapter 8, 5.4 “Device-to-device synchronization”|
|H-32|Unusable on Intel Macs and on PCs whose CPUs lack AVX2 etc. (x86-64-v3) (Intel before 2013, and some Pentium/Celeron after 2013)|The ONNX runtime used by the watermark and auto-placement stopped distributing for Intel macOS, and prebuilt x86_64 components require x86-64-v3 at minimum (Chapter 11, 3.1 “Minimum supported OS versions”)|The CPU is checked at start and unsupported ones are reported. The README shows the conditions of machines it runs on|Some Users cannot use it|User|Chapter 11, 3.1 “Minimum supported OS versions”|
|H-33|Unknown vulnerabilities in components cannot be prevented until disclosed|Because they are unknown|Dependency policy, SBOM, vulnerability checks (Chapter 11, 5 “Dependency Policy”, 6 “SBOM and Provenance Attestations”). When published, NRSD releases a fixed version|Risk until publication|User (harmed). NRSD releases the fixed version|Chapter 11|
|H-34|Notice of changes to the Terms of Use does not reach the app of Users who keep working offline|The only routes from NRSD to Users are the reference information Users come to fetch and the public page (no servers)|Announced on the public page at least 30 days before the effective date, and the app shows it at the next connection and asks for re-consent (Chapter 12, 4.3 “Procedure for changes”)|Changes may take effect without the User knowing|User|Chapter 12, 4.3 “Procedure for changes”|
|H-35|The disclaimer wording in the Terms of Use and its precedence over the software license are not yet reviewed by experts|NRSD is not a legal expert|A writing policy and drafts in line with the Consumer Contract Act (Chapter 12, 4.2 “Draft wording of the key clauses (drafts)”) are placed, and experts check before publication|Some disclaimer clauses may be void|NRSD|Chapter 12, 4.2 “Draft wording of the key clauses (drafts)”|
|H-36|Cannot be installed on Windows without WebView2 and without network access|Tauri's screens require WebView2, and the default installation obtains it from the network|Windows 10 (April 2018 and later) and 11 have WebView2 as part of the OS (Chapter 9, 2.1 “Distributables per OS”)|Cannot be installed on some corporate PCs|User|Chapter 9, 2.1 “Distributables per OS”|
|H-37|Removing the app alone leaves records and signing keys on the device|The distribution formats for macOS and Linux have no uninstaller. Keeping records is the default (usable after reinstalling)|“Erase this device's records” in the app, guidance on removal in the README (Chapter 9, 2.2 “Uninstallation and device records”, 2.3 “Procedure for “Erase this device's records””)|If one forgets to erase before transfer or disposal, records may pass to the next owner|User|Chapter 9, 2.2 “Uninstallation and device records”|
|H-38|If a device without OS full-disk encryption is stolen, records (evidence, case records, Rights Holder Information) may be read|Even if the app encrypted them, the key could only be kept on the same device, and losing the key loses the evidence (Chapter 8, DD-8-7“Encryption of records is left to full-disk encryption of the OS”)|OS encryption is recommended in first-run guidance and the README. Signing keys in the OS keystore|Leak of records|User|Chapter 8, DD-8-7“Encryption of records is left to full-disk encryption of the OS”|
|H-39|If distribution of reference information is stopped (frozen), new contact points do not arrive|Packages are limited to those signed with NRSD's keys, and while NRSD cannot issue a new package (a key accident, CI stopped, distribution points blocked), no new package arrives from any source|Package expiry and notices (Chapter 8, 3.4 “Reference information package”). The last package held keeps being used|Guidance to old contact points while none of the five sources (Chapter 8, 3.4) delivers and no one around holds one (narrowed by NRSD's requirement of 2026-09-30)|User|Chapter 8, 3.4 “Reference information package”|
|H-40|Even after checking matching clues, a User may still wrongly complain about someone else's photo|No judgment is made (Design Plan D-5-3“Acts of a person posing as the Rights Holder (signing first, replacing signatures, and reverse complaints) are treated as impossible to prevent; clues for matching are presented. No judgment is made”, D-5-5“The System provides the means of matching but does not perform matching on anyone’s behalf”)|Before complaints, the liability for mistaken complaints is shown and confirmation of the clues is asked (Chapter 7, 3.2.1 “Liability for mistaken or false complaints”)|Damage to the other party and the User's liability for compensation|User|Chapter 7, 3.2.1 “Liability for mistaken or false complaints”|
|H-41|WCAG 2.2 1.4.10 “Reflow” is not met; enlarging screen text shrinks the photo display area|As a desktop app, the minimum window is 1024×700 pixels and it has screens that show photos large|No horizontal scrolling at the minimum window size. Text size can be chosen in five steps (0.9 to 2.0 times) (Chapter 10, 2.5 “Steps of text size and spacing”)|Readability for Users who enlarge|User|Chapter 10, 2.7 “Readability definition (WCAG 2.2)”, 12 “Gaps Declared in This Chapter”|
|H-42|Including the personal root certificate in the C2PA certificate chain (x5chain) does not follow C2PA 2.4's “should not include”|The notice code is computed from the personal root's public key, so for viewers to compute the notice code from the image alone, the personal root certificate is needed (Chapter 2, DD-2-9“The personal root certificate is included in x5chain”)|Other requirements of the specification (requirements for end-entity certificates, etc.) are met. [To be measured] that c2pa-rs and general verification sites show it as Valid|Some validators may show warnings|User|Chapter 2 “Signing Information and Matching”|
|H-43|After the notice code is changed (20-year renewal, loss without backup, suspected leak), matching of old works no longer agrees unless the old code is kept in the Notice. After a loss without backup, the corrected version of a work exported before the loss cannot be shown as a “legitimate corrected version”|The notice code is made from the personal root's public key, and the personal root is remade every 20 years (Chapter 2, DD-2-11“Certificate validity is long enough that every image is shown valid for 20 years from signing”). The Notice text is posted by the User, and the app cannot rewrite it. On a loss without backup the old key exists nowhere, so no remaking statement from the old root to the new root can be signed|The remaking confirmation dialog guides the User to keep the old code in the Notice as “old code (until date)”. The app keeps past personal roots on the device and can handle the User's old outputs and documents addressed to old codes (Chapter 2, 3.6 “Past personal roots”, 7.2 “Loss and leaks”). A timestamp earlier than the re-posting is a clue. For a remaking where the old key remains (20-year renewal, suspected leak), the remaking statements are attached to the corrected version, and the buyers' check can follow them (Chapter 5, 3.4)|Viewers are confused when matching old works. For the corrected version of a work from before a loss without backup, the buyer judges by checking against the old code in the Notice|User|Chapter 2 “Signing Information and Matching”, Chapter 5 “Rights Documents”|
|H-44|If CI or the GitHub organization is taken over, correctly code-signed fake builds may be placed in official releases|Code signing credentials are placed in CI secrets, and the official sources and how to tell them are displayed in the same GitHub organization (Chapter 9, DD-9-4“The update signing key stays outside CI; code-signing credentials are CI secrets”)|Distributables are built reproducibly, so a third party can build the same distributable from the same source and compare (Chapter 9, 3.2; 2026-10-01, NRSD's requirement). Update signatures are outside CI, so fake distributables do not enter existing Users' updates. Owners' two-factor authentication and multiple authentication methods, rules for the main branch and tags, immutable releases, limiting release secrets to the release environment (Chapter 8, 3.5 “Protection of the GitHub account and repository”, Chapter 11, 8.3 “Handling of secrets”). Ask Artifact Signing and Apple to revoke certificates|Users who newly obtain it between the takeover and its discovery|Users who newly obtain it (harmed). Responses (announcement on the public page, requesting certificate revocation, rebuilding) are by NRSD|Chapter 1 “Overall Architecture”, Chapter 8 “Repository and Data Management”, Chapter 9 “Distribution and Updates”, Chapter 11 “Development Base”|
|H-45|While the GitHub organization has one owner, if that person loses all authentication and recovery methods, the organization cannot be recovered|GitHub does not recover accounts that have lost two-factor methods and recovery methods, nor does it recover by identity verification (GitHub's account recovery policy). Free accounts are limited to one per person (Terms of Service B.3), so a second account of one's own cannot be had for free. Paid accounts are not prohibited by the wording of the terms, but what GitHub recommends is “two or more people”, and it would not prepare for accidents in which that person can no longer act|Register several authentication methods and keep recovery codes on paper in another place. Keep a copy of the Public Repository at hand so it can be rebuilt elsewhere. Make a trusted separate person the second owner (Chapter 8, DD-8-9“Protected by a GitHub organization and immutable releases”, 3.5 “Protection of the GitHub account and repository”)|Loss of the organization name, releases, and existing URLs. A gap until the sources of updates and reference information are switched|NRSD|Chapter 1 “Overall Architecture”, Chapter 8 “Repository and Data Management”|
|H-46|Auto-placement may miss the subject|Estimating salient regions is estimation by a model and can err|Per-photo adjustment and the “needs adjustment” mark (Chapter 4, 7.2 “Auto-placement”, 12.2 “Photo status”)|On overlooked photos the Visible Signature overlaps the subject|User|Chapter 4 “Image Editing and Batch Application”|
|H-47|Characters absent from all bundled and imported fonts cannot be drawn|OS fonts are not used (Chapter 4, DD-4-6“Text is drawn only with bundled and imported fonts, never OS fonts”)|Missing glyphs are marked and a list is shown before export. Not exported as boxes (Chapter 4, 3.4 “Missing glyphs”)|Names and text using those characters cannot be drawn|User|Chapter 4 “Image Editing and Batch Application”|
|H-48|On Linux, preview photo colors do not reflect the display's color settings|Linux's screen component (WebKitGTK) outputs sRGB as is and does not look at the display's color settings (the record of the fix for WebKit bug 177185)|On Linux the display's ICC (the Wayland color management protocol, X11's `_ICC_PROFILE`, colord) is read and the preview is converted to the display's color space before sending (Chapter 4, 9.4; narrowed by NRSD's requirement of 2026-10-01). On displays with no ICC set, sRGB as is. Export colors are determined by the drawing components and are not affected by differences in preview display|Color judgment on wide-gamut displays|User|Chapter 4 “Image Editing and Batch Application”, Chapter 11 “Development Base”|
|H-49|In the Flatpak build, the OS user verification (Chapter 2, 7.4) cannot be required|From the Flatpak sandbox (Chapter 9, 2.1 permissions: network and portals) neither the system bus polkit nor the PAM setuid helper can be reached (bubblewrap sets NO_NEW_PRIVS in a way that cannot be turned off), and xdg-desktop-portal has no portal that verifies the user (checked against the portal API list on 2026-12-10)|It falls under “not asked when the OS does not support it” in Chapter 2, 7.4. Keys are kept in the OS keystore, and the AppImage build verifies through PAM|In the Flatpak build, someone else at an unlocked PC can perform C2PA signing, document creation, device linking and so on|Users who chose the Flatpak build|Chapter 2 “Signing Information and Matching”, Chapter 9 “Distribution and Updates”|
|H-50|A confirmed contact can repeatedly send templates and reference bundles within the limit (128 MiB per file; Chapter 2, 5.5) and use up the device's free space|Receiving from confirmed contacts is automatic (Chapter 2, 5.5), and refusing by the number of sends would also refuse proper sends|The per-file limit. Received templates are imported only when the user presses the button, and only reference bundles that pass verification are used|The device's free space decreases|The User (after removing the contact in G-18 nothing more arrives)|Chapter 2 “Signing Information and Matching”, Chapter 8 “Repository and Data Management”|
|H-51|An authorized person can export photos taken outside the term or the scope period of an authorization by rewriting or deleting the photo's shooting date (the EXIF date)|The shooting date is a value the holder of the photo can rewrite, and the comparison with the authorization is made on the authorized person's device. A photo without a shooting date is compared with the export date (Chapter 2, 5.3)|The comparison prevents mistakes. The gist of the authorization (scope, term) goes into the output's manifest; in outputs that keep the shooting date (the default of Chapter 3, 8.4) third parties can compare the two, and an output without a shooting date shows that it has none|Outputs that make photos outside the term or period appear to be under the authorization|Principal Rights Holder (shorten the term and limit the scope by shoot name)|Chapter 2 “Signing Information and Matching”|

### 4.2 When premises (Outline Design Document “Premises”) break

|Premise|When it breaks|Handling|
|---|---|---|
|The cosplayer understands delivery, the Visible Signature, and the rights relationship with the photographer (D-3-4“The System is built on the premise that delivery, Visible Signatures, and the rights relationship with the photographer are understood by the cosplayer personally”)|There is no agreement on rights between photographer and cosplayer|Joint-rights documents (Chapter 2, 5.2 “Joint rights (photographer and cosplayer)”) are made only when there is agreement. Disputes between parties without agreement are not judged by the System|
|No interviews; fixes from feedback after the app is usable (D-3-5“No interviews are conducted; improvement is made based on comments after the System becomes usable”)|No feedback comes|The mechanism for composing feedback (Chapter 10, 9 “Feedback Channel”) and trials (Chapter 10, 2.4 “Judgment”) are done before the first publication|
|GitHub is usable|GitHub becomes unusable|Updates and reference information are obtained from the mirror. Records are on the device, so work does not stop (Chapter 8, 7 “Dependence on GitHub”)|
|NRSD continues operation|NRSD's operation stops|Distribution of updates and reference information stops. Records remain on the device, and C2PA signatures can be verified because they do not rely on revocation lists. Termination is announced under the terms (“Change and termination of services” in Chapter 12, 4.1 “List of clauses”)|
|Zero gaps is impossible|—|Declared as in 4.1 of this chapter|

### 4.3 Legal issues

- The issues of Chapter 12, 7 “Legal Issues (Placed in the Legal Research as Material for Operational Decisions)” (the arrangement on unauthorized practice of law, the presumption under the Electronic Signatures Act, copying for evidence, whether it constitutes a telecommunications business, whether representatives or agents abroad are needed for feedback e-mails, minor Users, the precedence between the license and the Terms of Use) are not guaranteed by the design to meet legal requirements, and are left to NRSD's operational decisions.
- The System does not collect Users' information. All NRSD receives is feedback e-mails Users send themselves, and their handling is published in the Privacy Policy (Chapter 12, 5 “Privacy Policy”). Personal information laws abroad (China's Personal Information Protection Law, the GDPR, etc.) become operational issues only for these e-mails.
- Export control is treated, by using only public standard cryptography and distributing it publicly and free of charge, as a transaction not requiring permission in Japan and as not requiring notification in the United States, and is checked at each release (Chapter 12, DD-12-8“Only public standard cryptography is used, distributed openly and free of charge”).
- The wording of Rights Documents is distributed only after review by experts (Chapter 12, DD-12-10“The wording of Rights Documents is distributed only after expert review”, Design Plan 9.5 “Approach to Governing Law (Reference)”). Countries not yet reviewed are shown only by the link to complete coverage (Chapter 5, 4 “Management of the Wording”).

## 5. List of Measurements and Checks

- The [To be measured], [To be confirmed], and [Estimate required] items of each chapter are collected. Listed here are the values and behaviors placed as design premises whose measurement results would revise the design. Premise values placed in each chapter (times, sizes, rates) are written in each chapter and not listed in this section. These are not pass criteria for tests. How to check and the pass criteria are set in the test documents (this document does not write tests).
- The handling when results deviate is written in the relevant section of each chapter (e.g., if TrustMark's time deviates from the premise, the variant is changed; Chapter 3, 5 “Invisible Watermark”).
- The sections are divided by when the design depends on the premise (early implementation, first build, mid-implementation, before publication, trials).
- The items of 5.1 are checked with small prototypes (spikes) before implementation begins, and the results (done, not possible, alternative) are recorded in this section before implementation. For those not possible, the alternative is decided before starting (2026-09-30, NRSD's requirement).

### 5.1 Checked early in implementation

|Matter|Chapter|
|---|---|
|That c2pa-rs makes C2PA signatures with the two-tier certificates made on the device and verification yields “valid (signer not on the trust list)”|Chapter 2, 3.5 “Fields”|
|That the macOS Keychain can read keys without a confirmation dialog even after updating an app signed by the same developer|Chapter 2, 7.5 “Storage method per OS”|
|That the adopted c2pa-rs version can write `c2pa.watermarked.bound` and `relatedAssertions`|Chapter 3, 3.4 “Recording of actions”|
|The adopted c2pa-rs version's list of exempt actions and list of validation status codes|Chapter 3, 3.4 “Recording of actions”, 10.2 “Checking by the User”|
|Embedding and verification with 16-bit TIFF (verified on 2026-12-10: it works; the same test as the next row)|Chapter 3, 3.7 “Embedding per format”|
|That when c2pa-rs embeds after XMP and EXIF are written, the segments remain and verification passes (four formats; verified on 2026-12-10 with c2pa-rs 0.91.1: it works; core-sign test `export_four_formats_and_sixteen_bit`)|Chapter 3, 3.6 “The file's rights statement (IPTC photo metadata)”|
|TrustMark's CPU processing time, and the time at 100 million pixels|Chapter 1, 14.1 “Scale and performance targets”, Chapter 3, 5 “Invisible Watermark”|
|Agreement between the PDQ component and the original reference implementation (checked on 2026-10-02; pdq-rs was adopted; the remaining difference is the JPEG decoder)|Chapter 11, DD-11-4“PDQ uses pdqhash”|
|Vertical glyphs (the three bundled fonts with vertical glyphs)|Chapter 4, 3.3 “Vertical writing”|
|Drawing match across three OSes|Chapter 4, 3.5 “Drawing”|
|That all COLRv1 paints of emoji can be drawn|Chapter 4, 6.3 “Emoji”|
|Time to draw one group and show it on screen|Chapter 4, 9.4 “Preview”|
|Difference in color conversion between moxcms and lcms2|Chapter 4, 14.3 “Resizing, color conversion, and JPEG export”|
|That written WARC files can be opened with common tools (pywb, etc.)|Chapter 6, 2.2.1 “Saving in WARC and WACZ”|
|Correctness of the form of `00_RIGHTS.json` (ODRL validation tools)|Chapter 5, 3.6 “Machine-readable Permitted Scope (ODRL)”|
|That with c2pa-rs's `rust_native_crypto`, verification of timestamps and certificate chains works the same as with OpenSSL|Chapter 11, DD-11-15“c2pa-rs does not bring in OpenSSL”|
|That the operator tool can sign the `targets.json` of the TUF delegation `reference` with a YubiKey PIV key and attach the attestation certificate to the index|Chapter 8, 3.4 “Reference information package”, Chapter 9, 4.3, Chapter 1, 19 “Operator Tool”|
|That on PCs whose CPUs do not support x86-64-v3 it does not crash at start and can report that they are unsupported. That it runs under x64 emulation on ARM Windows|Chapter 11, 3.1 “Minimum supported OS versions”, Chapter 9, 2.1 “Distributables per OS”|
|App start-up|Chapter 1, 14.1 “Scale and performance targets”|
|That the ONNX runtime's dynamic library can be loaded under macOS library validation|Chapter 9, 3.1 “Code signing”|
|With outputs of C2PA-capable cameras and Lightroom, the assertions containing location, model, and serial numbers (the list of redaction targets)|Chapter 3, 3.8 “Redaction of ingredient manifests”|
|The form of the soft binding value written by the c2pa-rs and TrustMark implementations|Chapter 3, 3.1 “Fields recorded”|
|Color difference when drawing on 16-bit Adobe RGB TIFF|Chapter 4, 3.5 “Drawing”|
|Read rate of the watermark in 16-bit images (the residual of the 8-bit copy multiplied by 257 and added; Chapter 3, 5)|Chapter 3, 5 “Invisible Watermark”|
|The version of trustmark on crates.io at the start of implementation (whether 0.3.0 or later exists; whether taking in per 4.4 is needed)|Chapter 11, 4.4 “Taking in TrustMark”|
|That c2pa-rs and the parser of the public page's “Check notice code” page can read certificates with notAfter in 2050 or later (GeneralizedTime)|Chapter 2, 3.4 “Expiry and input errors”|
|That c2pa-rs can handle redaction of assertions in deeply nested ingredient manifests|Chapter 3, 3.8 “Redaction of ingredient manifests”|
|That each event in the error list (Chapter 1, 10.3 “Errors”) is actually caused and falls into the defined handling (a normal-path branch). That anomaly detections are zero|Chapter 1, 10.3 “Errors”|
|The functions of the components added to Chapter 11, 4.1 on 2026-09-30: in-house RFC 3161 requests and verification (the responses of the three TSAs of Chapter 3, 4), agreement between serde_json_canonicalizer and our own minimal implementation, replacement of icann-rdap-client's bootstrap, the three Tauri plugins, yubikey's PIV signing and attestation, zxcvbn's estimation|Chapter 11, 4.1, Chapter 3, 4, Chapter 8, 3.4, 5.2|
|That c2pa 0.91 can make CAWG identity assertions (X.509), and that the custom labels `jp.nrsd.rights`, `cawg.metadata`, and `cawg.training-mining` can be written as JSON assertions|Chapter 3, 3.1 “Fields recorded”|
|That image's TIFF encoding can write arbitrary tags (700, 315, 33432)|Chapter 3, 3.6 “The file's rights statement (IPTC photo metadata)”|
|That the public page's own JavaScript reads JUMBF, COSE, and X.509 in the four formats and produces the same notice code as Rust's G-13“Verify”|Chapter 8, 3.3 “Public page (decision on O-05“Content of the public page”)”|
|That the read-back verification of exports (step 13 of Chapter 3, 8.1) passes on all outputs and fits within the per-image time target (Chapter 1, 14.1)|Chapter 3, 8.1 “Order”|
|That the two-tier form of backup recipients (the recovery key's X25519, and a key file encrypted with the passphrase) holds within the age specification|Chapter 8, 5.1 “Format”|
|That direct connections (iroh) between devices and with verified counterparties work on the three OSes and from mainland China. Comparing safety numbers, and the QR code and passphrase flows (the passphrase flow includes publication to and lookup in pkarr's DHT and SPAKE2 key agreement). Exchange of reference information and documents|Chapter 8, 5.4 “Device-to-device synchronization”, 3.4 “Reference information package”, Chapter 2, 5.5|
|That the browser extension “Save evidence” can, on the Chrome family and Firefox, gather the full-page screenshot, HTML, images, URL, and date/time into one file and hand it to the app. That it passes the extension stores' review|Chapter 6, 2.2.2, Chapter 9, 2|
|Generation of the emergency kit (a single PDF), restoring from the recovery key's QR code, and the read-only state of “Open as a handover”|Chapter 8, 5.1, 5.3|
|That OS user verification (LAContext, IUserConsentVerifierInterop, polkit) can be called from a Tauri window on the three OSes|Chapter 2, 7.4|
|Extracting the display ICC on Linux (the Wayland color management protocol, X11's `_ICC_PROFILE`, colord), and agreement of the colors of the converted preview|Chapter 4, 9.4|
|That moving to the OS trash (trash) works on the three OSes and can be undone|Chapter 6, 7|
|That the `.ics` (VTODO and VALARM) can be read by Google Calendar, Outlook, and Apple's Calendar|Chapter 7, 6.3|
|That records in the WACZ Signing form can be verified with py-wacz and ReplayWeb.page. That the BagIt bag can be verified with bagit tools. Creation and renewal of ERS EvidenceRecords|Chapter 6, 2.2.1, 3.2, 3.4|
|Verification of TUF metadata (tough) and its connection to Tauri's update mechanism. Root replacement|Chapter 9, 4.3|
|That in the Flatpak version, selection, URLs, and notifications via xdg-desktop-portal work. Flathub's review|Chapter 9, 2.1|
|Reproducibility of two builds (three OSes; agreement of the contents with signatures removed)|Chapter 9, 3.2|
|Agreement between iscc-lib's Content-Code and the original reference implementation|Chapter 3, 6|
|That detached JWS records can be verified with common JWS tools (jose, etc.). Acceptance of the JAdES headers|Chapter 1, 8.3|
|Conformance to PDF/A-2u and 3u and PDF/UA-1 (krilla's validation and veraPDF) and extraction of embedded files|Chapter 1, 10.11, Chapter 8, 5.1, Chapter 6, 3.4|
|That little_exif can write the UTF-8 type of Exif 3.0. If not, write it in-house|Chapter 3, 3.6|
|That UTS #39 restriction-level judgment and skeletons do not produce false positives for Japanese and Chinese names|Chapter 2, 2.3|
|That the measurement methods of the readability definition (Chapter 10, 2.7) (automated checks, the screen readers of the three OSes, the plain-language check of texts) run in CI and on the three OSes|Chapter 10, 2.7 “Readability definition (WCAG 2.2)”|
|That with the split storage of work sessions (per-photo records, an append-only history, an index), automatic saving of a 5,000-photo work session fits within 2 seconds and loading within 2 seconds|Chapter 4, 11.3 “How saving works”|
|That the timestamp at the head of the chain and the verification procedure from the chain can be followed by experts with common tools|Chapter 1, 8.3 “Formats and versions”, Chapter 6, 3.4 “Export”|

### 5.2 Checked at the first build

|Matter|Chapter|
|---|---|
|Total size of distributables|Chapter 9, 2 “Installation”, Chapter 11, 4.3 “Assets”|
|Checking each component's license in the distributables|Chapter 11, 4.2 “Screen components”|
|The minimum supported OS of the bundled ONNX runtime (`minos` on macOS)|Chapter 11, 3.1 “Minimum supported OS versions”, 8.2 “At release”|
|That the AppImage starts in a fresh Ubuntu 24.04 environment (without FUSE 2)|Chapter 9, 2.1 “Distributables per OS”|
|That on macOS starting directly from the DMG can be detected and the User told to move it to “Applications”|Chapter 9, 2.1 “Distributables per OS”|
|The size of the shared components bundled in the Linux AppImage (expected to be about 70 MB or more)|Chapter 9, 2.1 “Distributables per OS”|
|Where macOS WKWebView data is created (a target of the erase-records operation)|Chapter 8, 2.1 “Arrangement”|

- Measured (2026-10-12, the first AppImage built on the Linux development machine; unsigned, with the development reference package): the distributable is 231 MB (under 300 MB). Inside: fonts 68 MB, models 67 MB, ONNX runtime 21 MB, the passphrase list 0.8 MB, reference information 0.6 MB, the license list 0.7 MB, and the bundled shared components (WebKitGTK, GTK, GLib and others, 186 items) 234 MB after extraction. With a FUSE-free start (`APPIMAGE_EXTRACT_AND_RUN`) the four end-to-end flows passed. The two macOS rows and Windows are measured in CI.

### 5.3 Checked mid-implementation

|Matter|Chapter|
|---|---|
|Time to create reduced images and auto-place 500 photos|Chapter 4, 7.2 “Auto-placement”, 12.4 “Large numbers of photos”|
|First display of a list of 10,000 works, scrolling a grid of 500 images|Chapter 10, 3.4 “Displaying large lists”|
|Time to create a 5 GB backup including evidence|Chapter 8, 5.2 “How it is made”|
|Exporting 500 images for social media|Chapter 1, 14.1 “Scale and performance targets”|

- Measured (2026-10-12, Linux development machine, release build): exporting one 24-megapixel image for social media took 2.6 s (target 10 s in Chapter 3, 5; T-P-03 of Test Design Document 03; 21.6 s in a debug build). The four rows of this table are measured by the weekly `perf` workflow in CI (T-P-02, 04 to 07), which keeps the records.

### 5.4 Checked before posting and publication

|Matter|Chapter|
|---|---|
|Read rate of the invisible watermark|Chapter 3, 5 “Invisible Watermark”|
|Whether C2PA signatures remain in Patreon post images and attachments, and in Google Drive|Chapter 3, 10.3 “Retention on posting sites and in the cloud”|
|Display size and recompression on each posting site|Chapter 4, 14.1 “Export presets”|
|Reachability of the mirror and README from mainland China|Chapter 8, 6.2 “Mainland China”, Chapter 9, 5 “Download Routes”|
|Weibo's profile limit|Chapter 2, 2.2 “Limits of the places where notice codes are posted”|
|pixiv's contact point for requests under the Information Distribution Platform Act (check in the Ministry's list after notification within 3 months of designation)|Chapter 7, 2.1 “List of contact points in the first edition (initial content of the reference information)”|

### 5.5 Checked in User trials (preview version)

|Matter|Chapter|
|---|---|
|Hit rate of auto-placement|Chapter 4, 7.2 “Auto-placement”|
|Understandability (first-run input, Permitted Scope, export and registration)|Chapter 10, 2.4 “Judgment”|

### 5.6 Estimates

|Matter|Chapter|
|---|---|
|Cost of the Hong Kong mirror (unit prices of Alibaba Cloud OSS in the Hong Kong region; the formula is in Chapter 8, 6.3 “Estimate of mirror cost”)|Chapter 1, 18.2 “Operating costs (initial estimate at publication, researched in September 2026)”, Chapter 8, 6.3 “Estimate of mirror cost”|
|Cost of expert review of the wording of Rights Documents|Chapter 1, 18.2 “Operating costs (initial estimate at publication, researched in September 2026)”|
|Offerings and fees of paid timestamps for evidence for individuals|Chapter 6, 3.2 “Trusted timestamps”|
|Preparing virtual machines of the minimum OSes for release checks|Chapter 9, 6.1 “Procedure”|

## 6. Matters NRSD Checks and Decides [NRSD to confirm]

- The name of the provider receiving feedback e-mails and the country where the data is kept (“External environment” of Chapter 12, 5.1 “List of clauses”; a matter published under the Act on the Protection of Personal Information, not decided by standards; stated when NRSD decides the receiving means).
- NRSD's development and operation structure is set in Chapter 1, 3 “Constraints” (one Lead Developer, no commissioning).

## 7. Corrections to the Outline Design Document

- Align the table of gaps in Outline Design Document 13-4 “Declaration of gaps” with the table of 4.1 “Gaps in the mechanism” of this chapter (H-1“Prior C2PA signing, replacement, and counter-complaints by persons posing as the Rights Holder cannot be prevented” to H-51 (rewriting of the shooting date by an authorized person)).
- The threats of Chapter 1, 11.2 are made 26 by adding T-24“Posing as the User's device or a verified counterparty”, T-25“Distributing a fake reference information package from another device or a counterparty”, and T-26“IP addresses and device numbers being visible to the relays for direct connections” (2026-09-30, NRSD's requirement).
- The requirements of the Outline Design Document are 150 (R-4-1-5 and R-4-4-3 of Chapter 4 were added).
