# Basic Design Document Chapter 10: Screens and Design

Anti-Repost Tool for Cosplay Photos  Edition 1 (Draft)  2026-09-29 · Ishikawa Sou  
Nagareyama Software Development Co., Ltd. (NRSD)  
Word version: [10_Basic Design_Screens and Design.docx](10_Basic%20Design_Screens%20and%20Design.docx)

<sub>© 2026 Nagareyama Software Development Co., Ltd. (NRSD), Lead Developer: Ishikawa Sou (石川宗). Copyright in this document belongs to Nagareyama Software Development Co., Ltd. (NRSD). Rights in the third-party standards, software, commentaries on laws, and other materials referred to in this document belong to their respective holders. This is a translation of the Japanese original; where they differ, the Japanese original prevails.</sub>

---

## Position of This Document

- Details Chapter 10 of the Outline Design Document. This chapter fits the Users' operations of the requirements of all chapters into screens, and is written after the basic design of the other chapters. It is designed together with Chapter 12 “Interface with Legal” (Chapters 10 and 12 depend on each other).
- The decisions received are as in the following table (the decisions, items to be investigated, and open items of Design Plan Edition 2, and omissions found in the item breakdown). The texts of the Design Plan's decisions, items to be investigated, and open items are per Chapter 13, 1.2 “Mapping from Design Plan decisions to the Outline Design Document and basic design” and the destination table of the Outline Design Document (not reproduced in this chapter; only the numbers and the omissions found in the item breakdown are listed).

|Number|Type|Content|
|---|---|---|
|A-13|Omission found in the item breakdown|A feedback channel for Users who do not look at GitHub|
|A-14|Omission found in the item breakdown|NRSD's position and the Terms of Use|

- Terms: “C2PA signature” and “Visible Signature” are written distinctly (Chapter 1, “Position of This Document”). On screen, the work of outputting images with a C2PA signature, invisible watermark, Visible Signature, and identification number is collectively called “export”. The operation of taking records (evidence packages, templates, backup files) outside the device as files is called “extract”, not “export” (for backup files, “create a backup”).
- The references are as in the following table.

|Reference|What is referred to|
|---|---|
|Chapter 2, 2 “Input of Information for C2PA Signatures”, 4 “The Means of Matching and the Clues”|Input of information for C2PA signatures, matching clues|
|Chapter 3, 9 “Batch Processing”, 10 “Output”|Batch processing, output, Verify|
|Chapter 4 “Image Editing and Batch Application”|Editing the Visible Signature and batch application|
|Chapter 5, 2 “Permitted Scope”|Permitted Scope|
|Chapter 6, 2 “Registration”, 4 “Matching”, 6 “Status Checking”|Registration, matching, status|
|Chapter 7, 3 “Model Texts”, 6 “Flow of Complaints”, 7 “Where the Line Is Drawn”|Flow of complaints, personal information, where the guidance draws the line|
|Chapter 8, 5 “Backup Files”|Creating and importing backups|
|Chapter 11 “Development Base”|How screens are built (Tauri), text files|
|Chapter 12, 6 “What Is Returned to the Screens”|What is returned to the screens|
|Legal Research L-19“Font licenses”, L-29“Commissioning design and characters (Japan)”|Font licenses, commissioning design and characters|

- Scope: the screens of the Client App. Screens of the operator tool are dealt with in Chapter 1, 19 “Operator Tool” (as set in the scope of the Outline Design Document). The structure of the README and public page is in Chapter 9, 5 “Download Routes” and Chapter 8 “Repository and Data Management”.

## 1. List of Design Decisions

|Number|Decision|Reason|Rejected alternatives|
|---|---|---|---|
|DD-10-1|The look is “pale colors, rounded shapes and letters, and one guide character”. The character is NRSD's original, and appears only at first-run guidance, empty states, completion, and errors; it does not appear on working screens (editing, lists)|Users like characters and cute things, and software that looks bad is not used (D-8-1“The Client App shall have an appealing appearance. Appearance is treated as a requirement directly tied to the effectiveness of the System”). Showing it even on working screens would get in the way of checking photos|No character (contrary to D-8-1“The Client App shall have an appealing appearance. Appearance is treated as a requirement directly tied to the effectiveness of the System”). A character in the style of an existing work (would touch the rights of original works ourselves; L-29“Commissioning design and characters (Japan)”)|
|DD-10-2|Design (colors, components, character) is done by NRSD's Lead Developer, who also judges whether the look passes. Understandability is judged by User trials (2.4). The contractual issues for commissioning an external designer in the future are placed in Legal L-29“Commissioning design and characters (Japan)”|There is no designer to commission (2026-09-30, NRSD). Look is a matter of taste, so one judge is appointed|Commissioning an external designer (second draft; there is no one to commission). Judging by majority vote (would not be decided)|
|DD-10-3|The screen is one window, with a vertical navigation on the left (Home, Edit, Export, Works, Reposts, Verify) and settings and help at the bottom. Work with several stages (first-run input, export, registration, taking action) proceeds within the window with the stages shown at the top|Non-technical people can always see “where am I now, and how many steps remain”. One window shows fewer OS differences|Opening several windows (confusing). Making everything a wizard (slow for experienced Users)|
|DD-10-4|Readability is judged against all success criteria of WCAG 2.2 one by one (all of A and AA are met; of AAA, those met are enumerated), by the definition in 2.7 (aspect, criterion, value, and how it is measured) (2026-09-30, NRSD's requirement). Formerly: WCAG 2.2 AA (text contrast 4.5:1 or more, component boundaries 3:1 or more, meaning not conveyed by color alone, no breakage with text enlarged to 200%)|Consideration for diversity of color vision and for fatigue from long hours viewing photos. Basing criteria on an external standard makes them judgeable|Custom criteria (cannot be judged)|
|DD-10-5|No OS integration (right-click menus, etc.) is provided. Dragging and dropping photos and folders onto the window takes its place. Reordering of layers within the screen is built with pointer events (press, move, release) rather than HTML5 drag and drop|Windows 11's new right-click menu puts conventional registrations behind “Show more options”, macOS requires a separate extension executable, and Linux differs by file manager, so the three OSes would not give the same experience. Drag and drop works the same on the three OSes. When the setting to accept files dropped onto the window (Tauri's dragDropEnabled) is enabled, HTML5 drag and drop within the screen cannot be used on Windows (the description in config.rs of tauri-utils: “Disabling it is required to use HTML5 drag and drop on the frontend on Windows”)|Registering in the right-click menu on Windows only (explanations would differ by OS)|
|DD-10-6|For the feedback channel, the app composes the feedback text and the User sends it to NRSD by their own e-mail (opening the e-mail software, or copying the text and address). The app does not send automatically|Users do not look at GitHub (D-3-3“Users shall be able to use the System without looking at GitHub”). NRSD has no servers (DD-1-2“NRSD has no servers and receives no User information (except feedback e-mails Users send themselves)”) and does not collect Users' information (D-5-1“The System does not confirm Users and collects no User information. No registration is required in order to use the System”). The User decides whether to send and what to attach|GitHub Issues (shows GitHub to Users). An external form service (sends information to a third party). Sending automatically from the app|
|DD-10-7|The screen languages are Japanese (ja), Simplified Chinese (zh-Hans), and English (en). Glyph shapes are matched by switching fonts per language. Traditional Chinese is added on request|D-9-8“The display languages are Japanese, Chinese, and English, with others added on request”. Users in mainland China use Simplified Chinese. The same kanji differ in glyph shape between Japan and China|Covering Chinese with one font (would display Chinese in Japanese glyph shapes)|
|DD-10-8|Error displays are unified into a form that always shows four things: “what happened / are the Original and records safe / what to do next / code”|What non-technical people want to know first is “are my photos safe”. The code is for identifying the cause through feedback (DD-10-6“Feedback is sent by the User from their own e-mail”)|Showing technical content as is|

## 2. Design

### 2.1 Direction (rough proposal)

|Element|Policy|
|---|---|
|Color|Pale pink as the ground, deep pink as the primary color, blue as the secondary color. Has light and dark modes, following the OS setting (can also be fixed in settings)|
|Shape|Components with rounded corners (radius 8 to 12 pixels), with weak shadows of one level only|
|Text|Rounded gothic type (2.2)|
|Character|One guide character. Motif proposal: “a small creature holding a wax seal (sealing stamp)” (a metaphor for sealing by C2PA signature). Six expressions (normal, happy, thinking, troubled, caution, good night (when offline)). The name is decided by the Lead Developer|
|Showing photos|On working screens the ground where photos are placed (the canvas of image editing, the grid and the zoomed canvas of batch application) switches to achromatic (gray) so as not to disturb judgment of photo colors. Bars, navigation, the step display and panels keep the normal ground of 2.3 (on gray only white text reaches 7:1, and this keeps component colors within the normal combinations; the same as Figma and Photoshop, which make only the area around the canvas achromatic; 2026-12-15)|
|Motion|Only screen transitions and completion effects. Stopped by the OS's “reduce motion” setting or by the app's setting|

### 2.2 Fonts

|Use|Japanese|Chinese (Simplified)|English|License|
|---|---|---|---|---|
|Screen text|Zen Maru Gothic|Resource Han Rounded CN (资源圆体)|Latin of Zen Maru Gothic|All SIL OFL 1.1 (Google Fonts, github.com/CyanoHao/Resource-Han-Rounded)|
|User input (handle name, etc.)|Characters not in the fonts above are displayed with OS fonts|Same|Same|—|
|Visible Signature|As in Chapter 4, DD-4-7“Bundled fonts are limited to SIL OFL 1.1 and are not modified” (separate from screen fonts)|—|—|—|

- The two fonts total about 18 MB (Zen Maru Gothic about 3.8 MB, Resource Han Rounded CN about 14.7 MB; measured in Chapter 11, 4.3 “Assets”). They are bundled unmodified (without subsetting) (Legal Research L-19“Font licenses”).

### 2.3 Colors

- All colors are defined with names (the “Name” in the table below), and components do not hold direct color values. The “Light mode” and “Dark mode” columns of the table are filled with that color. The values and the contrast ratio against the ground color (computed with the WCAG formula) are shown.

|Name|Light mode|Ratio (ground #FFF7FA)|Dark mode|Ratio (ground #1E1820)|Use|
|---|---|---|---|---|---|
|bg|#FFF7FA|—|#1E1820|—|Ground|
|surface|#FFFFFF|—|#2A222D|—|Cards, input fields|
|text|#3B2B3A|12.5|#F7EAF2|14.9|Body text|
|muted|#614F5E|7.2|#CDB9C8|9.4|Supplementary|
|primary|#932C5B|7.2|#FF8CC0|8.1|Primary buttons, selection|
|on-primary|#FFFFFF|7.6 (against primary)|#2A0E1C|8.3 (against primary)|Text on primary buttons|
|accent|#3B5393|7.0|#9FB4F2|8.5|Links, information|
|success|#1D6042|7.1|#7ED3A8|9.8|Match, completion|
|warn|#754C00|7.2|#F2C265|10.5|Caution|
|danger|#A2221B|7.2|#FF9086|7.9|Failure, irreversible operations|
|border|#9C7E95|3.4|#8C7389|4.1|Boundaries of input fields and components (3:1 or more)|
|on-danger|#FFFFFF|7.6 (against danger)|#2A0E1C|8.1 (against danger)|Text on buttons for dangerous operations|
|on-warn|#FFFFFF|7.5 (against warn)|#2A0E1C|10.8 (against warn)|Text on caution badges (on the warn ground)|
|work-bg|#595959|—|#3A3A3A|—|Ground where photos are placed on working screens (editing, batch application, photo display). Achromatic (“Showing photos” in 2.1)|
|work-text|#FFFFFF|7.0 (against work-bg)|#FFFFFF|11.4 (against work-bg)|Text on the ground of working screens|
|work-focus|A 2-pixel #FFFFFF frame with a 1-pixel #000000 frame outside it|7.0 (against work-bg; the inner white)|Same|11.4 (against work-bg; the inner white)|Focus frame on working screens. On bright photos the outer black is visible|

- On the ground of working screens (work-bg), a focus frame in light mode's accent (#3B5393) has insufficient contrast (1.05 against light mode's work-bg #595959; dark mode's accent #9FB4F2 is sufficient at 5.6 against work-bg #3A3A3A, but both are aligned to work-focus so that the frame does not change between modes), so work-focus is used. All ratios were computed with the WCAG formula.
- Text colors are 7:1 or more (WCAG 2.2 1.4.6). On 2026-10-01, primary, accent, danger, and work-bg were recomputed with the WCAG formula, and all text colors in light mode became 7:1 or more (values as in the table). On 2026-10-04 the implementation's test (the WCAG formula) showed that muted, success and warn in the light display were 6.0, 5.6 and 5.6 and did not reach 7:1, so they were darkened keeping the hue (#614F5E, #1D6042, #754C00; the values in the table). border (3.4, 4.1) is not text, so the 3:1 criterion (1.4.11) suffices.
- Text is placed not only on the ground (bg) but also on the surface (cards, input fields, confirmation dialogs), so text colors are 7:1 or more and border is 3:1 or more against the surface as well. In the dark display the surface is lighter than the ground, which lowers the ratios. On 2026-12-15 it was found that danger in the dark display (#FF8A80) reached only 6.7 against the surface, so it was lightened keeping the hue (#FF9086; 7.0 against the surface; the value in the table). The lowest ratios against the surface are this danger and primary in the dark display (7.2). On the same day, the text of the badges on the warn ground, which was a direct black (2.8 in the light display), was changed to the named on-warn.
- Shadows and the scrim behind confirmation dialogs (a translucent black that darkens what is behind) carry no meaning and have no ratio requirement. Components hold no direct values for these either; they are named in the same place as the color definitions.
- Meaning is not conveyed by color alone: matching levels (Chapter 6, 4.1 “How the match level is shown”), case status, and success/failure are shown with marks of different shapes per level and text, in addition to color (the shapes of the marks are decided by the Lead Developer, and their meanings are written in a legend on screen).

### 2.4 Judgment

|What is judged|Judge|Criterion|
|---|---|---|
|Whether the look passes|Lead Developer (DD-10-2“Design is done and judged by NRSD's Lead Developer”)|Check samples of colors, components, the character's six expressions, and five main screens in both light and dark modes|
|Understandability (first-run input)|User trials|80% or more of participants (at least 5 cosplayers and photographers, initial value; 4 or more if 5) can complete input of information for C2PA signatures and posting of the Notice (G-01“Welcome”, G-02“Consent”, G-03“Signing Information”, G-04“Posting the Notice”) without explanation|
|Understandability (Permitted Scope)|User trials|80% or more of those who read the explanation correctly answer “whether purchasers may post on social media under the chosen scope” (Chapter 5, 2.2 “Explanation for non-technical people”)|
|Understandability (export and registration)|User trials|80% or more of participants (4 or more if 5) can complete a batch export of one folder and registration of one repost without explanation|
|Readability (all items of the definition in 2.7)|Lead Developer and CI|By the measurement method of each row of 2.7. Go through all operations on all screens with the screen readers of the three OSes|
|Composition of trial participants|NRSD|Include at least one User who uses assistive technology (a screen reader or magnification) daily (2026-09-30, NRSD's requirement)|

- Trials are done with a working version (preview version). Users are not asked to read design documents or explanatory documents for their opinions (asking cosplayers and photographers to read documents is a heavy burden, and actual usage can only be checked with a working version). The preview version is one in which first-run input, image editing, export, and repost registration all work, distributed before the trial (separate from the official distribution of Chapter 9, given only to trial participants; C2PA signatures and record formats are the same as production). This does not contradict D-3-5“No interviews are conducted; improvement is made based on comments after the System becomes usable”, which does not conduct interviews first. Trial participants are Users NRSD knows and asks. Points fixed as a result of trials are noted in the changes of the next version.

### 2.5 Steps of text size and spacing

|Name|Size (at standard)|Use|
|---|---|---|
|Heading 1|24 pixels|Screen titles|
|Heading 2|18 pixels|Area titles|
|Body|15 pixels|Body text, tables|
|Supplementary|13 pixels|Explanations, notes|
|Button|15 pixels (bold)|Button text|

- The “text size” setting (small, standard, large, extra large, maximum) scales everything by 0.9, 1.0, 1.2, 1.4, and 2.0 (initial values). It is checked that no content or function is lost even at maximum (2.0) (WCAG 2.2 1.4.4 “text can be resized up to 200 percent without loss of content or functionality”; satisfied by the app's setting alone, without relying on OS magnification).
- Tauri's screen zoom keys (zoomHotkeysEnabled; Ctrl/Command with − and =) are not enabled, because they conflict with the zoom keys of the editing screen (Chapter 4, 9.2 “View”) (the description in config.rs of tauri-utils).
- Spacing uses 4 pixels as the unit, with steps of 4, 8, 12, 16, 24, and 32 pixels (initial values).
- Line height is 1.6 times the body text (for readability of Japanese and Chinese; initial value).

### 2.6 List of components

|Component|Content|Rules|
|---|---|---|
|Primary button|The single main operation on a screen (“Export”, “Register”)|primary color. One per screen|
|Secondary button|Other operations|Outline only|
|Dangerous operation button|Irreversible operations (erase)|danger color. Pressing it shows a confirmation dialog (3.6)|
|Input field|Text input|Name above the field, explanation and error text below. Required fields have “required” written in the name (not just a mark)|
|Selection|Radio buttons, checkboxes, toggles|The press target, including the name, is 44×44 CSS pixels or more (2.7; pressing the name also selects). The mark (square or circle) is 24 pixels square or more|
|Stage display|The current stage of multi-stage work|At the top of the screen. Stage names and numbers|
|List (grid)|A row of reduced photo images|Draw only what is visible (3.4)|
|List (table)|Rows of cases and works|Sorting, filtering|
|Notice bar|Temporary notices at the top of the screen (3.7)|Remains until closed. Not dismissed automatically (so it does not disappear before being read). A notice whose fix is on another screen has one “Open” that moves to that screen (the destinations are after the table in 3.7). When the bar is turned off in the settings (10), notices are neither shown in the bar nor read aloud and are kept only in G-21 “Notifications”. A failed save and low free space are shown even when it is off, because work or records may be lost (interruptions and emergencies of WCAG 2.2.4; 2026-12-15)|
|Confirmation dialog|Before irreversible operations (3.6)|The button shows the operation's name rather than “Yes” (e.g., “Erase”). When it opens, the focus is put on “Cancel”. While it is open, the focus does not leave the dialog (Tab and Shift+Tab after clicking text in the dialog also go into the dialog; the modal dialog of the WAI-ARIA APG; WCAG 2.4.3 and 2.4.11). Esc is the same as “Cancel”. When another dialog is opened from a dialog (such as “Extract the evidence package” in the withdrawal dialog), the dialog opened later is drawn on top, and it also receives the focus and the keys|
|Progress display|Progress of long processing|Which item, estimated remaining time, cancel|
|Guide|The character (DD-10-1“The look is pale colors, rounded shapes, and one guide character”)|Only at first run, empty states, completion, and errors|

### 2.7 Readability definition (WCAG 2.2)

- Readability is defined by “aspect, criterion, value, and how it is measured”. All judgments are made by numbers or procedures, leaving no judgment by eye alone (2026-09-30, NRSD's requirement. Formerly: the 10 main criteria of WCAG 2.2 AA).

|Aspect|Criterion|Value|How it is measured|
|---|---|---|---|
|Standard|Every success criterion of WCAG 2.2 (A, AA, AAA) judged one by one|All of A and AA are met. Of AAA, those met are enumerated, and those not met are declared as gaps with the reason written|In the table of success criteria (86 items), write “met (method) / not met (reason) / not applicable”, updated per version|
|Text color|1.4.3, 1.4.6|Body and supplementary text 7:1 or more; large text (24 pixels or more) 4.5:1 or more. The same on the ground of working screens|Computed with the WCAG formula from the values of the color definitions in 2.3, and all combinations in the table are checked in CI|
|Non-text color|1.4.11|Component boundaries, marks, and lines in figures 3:1 or more. Marks and lines drawn over the photo (the frames of blocks on the canvas, handles, the marks of selected layers, alignment guides) are drawn in the two colors of work-focus (2.3), so that on any photo and on work-bg either the white or the black is 3:1 or more (2026-12-15)|Same as above. That the marks and lines over the photo are two-colored is also confirmed in CI|
|Not relying on color alone|1.4.1|Status, stage, and success/failure are shown with marks of different shapes and text in addition to color|Check that no meaning is lost with all screens made achromatic. Check with the appearance of protan, deutan, and tritan color vision|
|Text size|1.4.4, 1.4.12|Body text 15 pixels or more. 0.9 to 2.0 times by setting. Line height 1.6 times; paragraph spacing at least 2 times the text size. Nothing breaks when letter and word spacing are widened|Capture all screens at 2.0 times and check that no content or function is missing|
|Reflow|1.4.10|No horizontal scrolling at the minimum window of 1024×700. The photo area moves in two directions (the gap in 12; Chapter 13, H-41“WCAG 2.2 1.4.10 “Reflow” is not met; enlarging screen text shrinks the photo display area”)|Check all screens at the minimum window|
|Target size|2.5.8, 2.5.5|Press targets are 44×44 CSS pixels or more. Handles on the editing screen can also be pressed within a 44-pixel area. Of the WCAG exceptions, links inside sentences (Inline) and blocks on the canvas whose shape and size carry meaning (Essential; the same operations are available with the handles and the number fields) are excluded|Measure all components in the component list and all targets on all screens in CI|
|Focus|2.4.7, 2.4.11, 2.4.13|The focus frame is 2 pixels or more, 3:1 or more against its surroundings, and not obscured|Go around all screens with the keyboard alone and check that the focus frame is always visible. Document the focus order per screen|
|Keyboard|2.1.1, 2.1.2, 2.1.4|All functions can be done with the keyboard alone. Focus is not trapped. Single-character keys work only while there is focus. The editing screen has fields to enter position, size, and rotation as numbers (Chapter 4, 9.1)|Place in the test documents the procedure for going through all operations on all screens with the keyboard alone|
|Name, role, value|4.1.2, 1.3.1, 3.3.2|Every component has a name, role, and state. Alternative text for photos, the guide character, marks, and color swatches. Visible names on input fields|Go through all operations on all screens with the screen readers of the three OSes (Windows Narrator, macOS VoiceOver, Linux Orca). Run automated checks (the axe-core family) on all screens in CI, stopping on any violation (Chapter 11, 8.1)|
|Status messages|4.1.3|Messages such as the result of saving, copied, extracted, and errors are passed to screen readers without moving the focus. The containers (role=status, role=alert) exist before the message (the test procedures of the W3C techniques ARIA22 and ARIA19): the text of a message is copied into the two announcers that are always on the screen|Confirm in CI that only the announcers carry live region attributes in the source of the screens (T-L3-10 of Test Design Document 03)|
|Motion|2.3.3, 2.2.2|Motion stops by the OS setting and the app setting. Nothing moves or blinks automatically. No notice disappears automatically (2.6)|Check by switching the settings|
|Time limits|2.2.1, 2.2.3|No time limits are placed on operations. Long processing can be cancelled|—|
|Error prevention|3.3.1, 3.3.3, 3.3.4, 3.3.6|Input errors are shown in text with how to fix them. Irreversible operations have a confirmation dialog and a button named for the operation. Reversible operations are reverted with undo|Trace every item in the list of confirmation dialogs (3.6) and the failure-handling sections of each chapter|
|Plain language|3.1.5, 3.1.3, 3.1.4|Screen text can be understood at a lower secondary education reading level. Technical terms (C2PA signature, manifest, timestamp, notice code, etc.) get a one-sentence explanation at first appearance and a path to the glossary. Abbreviations are used only for the names of standards, formats, products and organizations and for widely used ones (C2PA, JPEG, URL, OS, etc.), and the expansion and meaning of every one of them is in the abbreviation list of G-22 “Help and Feedback” (technique G62 of WCAG 3.1.4). In technical sentences they are placed beside a plain wording (for example, visual fingerprint (PDQ); technique G97). Rewording the names of standards and formats would harm accuracy and plainness, so a form that never uses abbreviations is not taken (2026-12-15)|Check the full text of the message files in CI for sentence length (60 characters or less per sentence) and against the list of technical terms. Also check in CI that the capitalized abbreviations in the messages are in the abbreviation list. Add to the judgment of User trials (2.4)|
|Consistency|3.2.3, 3.2.4, 3.2.6|The position and names of navigation and buttons are the same on all screens. The help entrance is in the same position on all screens|Check with the component list and the screen specifications|
|Language|3.1.1, 3.1.2|The language attribute of the screen and the language attribute of the User's input (5)|Check the `lang` of elements on all screens in CI|
|OS support|—|Follow the OS high-contrast setting (Windows forced colors and the equivalents on macOS and Linux) and OS text magnification|Check all screens by switching the settings of the three OSes|
|Who judges|2.4|Include among trial participants at least one User who uses assistive technology (a screen reader or magnification) daily|Trial records|
|Publication|—|The readability policy is published on the public page in the OpenACR form (the US GSA's machine-readable accessibility conformance report; YAML and HTML), and the success criteria added in WCAG 2.2 are shown in an additional table of the same form. Updated per version, and the YAML form is validated in CI (2026-10-01, NRSD's requirement) (Chapter 8, 3.3). The judgements are the three in the first row; a criterion not yet judged before the acceptance tests (Test Design Chapter 3, 6 to 8) carries OpenACR's not-evaluated as a draft mark. Since the GSA catalog allows that term only for AAA, while any mark remains the public page shows the table as a draft and does not place the YAML, and a release is made only after every criterion has been judged (the version check of the release counts the marks and stops; 2026-12-15)|Public page|

- Source: W3C's WCAG 2.2 (the version of December 12, 2024).

## 3. Screen Structure

### 3.1 List of screens

- The three screens required by Design Plan D-8-2“The image editing screen, batch application, and the Rights Document creation screen are provided. The organization of other screens is decided in the design document” correspond to the following screens: the image editing screen is G-25“Image Editing”, batch application is G-09“Export: Batch Application”, and the Rights Document creation screen is G-10“Export: Permitted Scope”.
- The image editing screen (G-25“Image Editing”) is opened directly from “Edit” in the left navigation. It can also be opened in the middle of export (G-09“Export: Batch Application”).

|Number|Screen|What can be done|Main sources|
|---|---|---|---|
|G-01|Welcome|Choose the language. Read what it can and cannot do (does not collect Users' information, does not match on others' behalf) and that it is not involved in the rights of the original works. Choose “Start”, “Use only to verify”, or “Restore from backup”|Outline Design Document “What the System protects and does not protect”, Chapter 12, 6 “What Is Returned to the Screens”|
|G-02|Consent|Read and agree to the Terms of Use and Privacy Policy|Chapter 12, 3.1 “Required for using NRSD's services”|
|G-03|Signing Information|Enter the handle name, role, and Notice accounts. Each field shows “what it is used for and where it is kept”. Keys, certificates, and the notice code are made on the device at this time|Chapter 2, 2 “Input of Information for C2PA Signatures”|
|G-04|Posting the Notice|Copy the notice code and sample Notice texts (short, medium, long) and post following per-platform procedures (images)|Chapter 2, 2.1 “Input procedure”, 2.2 “Limits of the places where notice codes are posted”, Chapter 5, DD-5-6“Notice templates are prepared in three lengths: short, medium, long”|
|G-05|Create Backup|Create a backup file (signing keys and all records encrypted with a passphrase) and choose where to save it. See the date of the last one|Chapter 8, 5 “Backup Files”|
|G-06|Restore from Backup|Enter a backup file and passphrase and import signing keys and records (drag allowed)|Chapter 8, 5 “Backup Files”|
|G-07|Home|See recent works, work in progress (continue), cases in progress, announcements, the number of pending timestamps, and the date of the last backup. Go on to the main work|—|
|G-08|Export: Photos and Purpose|Choose a folder (or photos), and decide the purpose (social media / delivery / both) and shoot name. Choose whether to add the identification number after the saved file name for social media (initial value is to add it; afterwards the previous choice; for delivery it is always added; Chapter 3, 7.1). Choose a joint rights holder (one of the counterparties of imported joint-rights documents, or none). When coming from “Export only this photo” in G-25“Image Editing”, it opens with that one photo selected|Chapter 3, 8.2 “Differences between streams”, Chapter 4, 12 “Batch Application”|
|G-09|Export: Batch Application|Apply a template to the photos of the chosen folder in batch. Choose the template (whether to include on delivery too is per template). See the results of auto-placement in a grid, and per photo adjust the group's position, size, and rotation, and the layers' visibility and color, and add layers for that photo only (Chapter 4, DD-4-3“A group of layers is the unit of placement”). To change the content or formatting of the Visible Signature, or to write the content of a layer for that photo only, “Edit Visible Signature” opens G-25“Image Editing” in the edit-the-work-session state (Chapter 4, 13.1 “Two states of the image editing screen”). Even if stopped midway, the work session is saved automatically|Chapter 4, 12 “Batch Application”, 7 “Placement”|
|G-10|Export: Permitted Scope|Choose the Permitted Scope for delivery (P1, P2, A1 to A3) and the countries of the Enclosed Document (purchasers' common nationalities). See pictures of what can and cannot be done|Chapter 5, 2 “Permitted Scope”, 3 “Enclosed Document”|
|G-11|Export: Run and Results|See progress, the list of failures and remedies, the output folder, the list of identification numbers (copyable), and guidance on how C2PA signatures remain per destination|Chapter 3, 9 “Batch Processing”, 10 “Output”|
|G-12|Works|List and search work data (identification number, shoot name, date). See work details (C2PA signature, timestamp, Permitted Scope, output location)|Chapter 3, 7 “Identification Numbers and Work Data”|
|G-13|Verify|Put in any image or Enclosed Document and see the results for the C2PA signature, timestamp, invisible watermark (identification number), matching, and Enclosed Document hashes. Usable even before first-run input. Shows the signer's Notice accounts and the expected notice code, and can open the account|Chapter 3, 10.2 “Checking by the User”, Chapter 2, 4.1 “Matching with the Notice account”, Chapter 5, DD-5-4“The SHA-256 of the Enclosed Documents is recorded in the manifest”|
|G-14|Register a Repost|Enter the URL, reposted image, screenshot, page record, and evidence input fields, see the matching result, and “Register”|Chapter 6, 2 “Registration”, 4 “Matching”|
|G-15|Reposts (Case List)|See cases by reposting site and by status. Cases with the commercial-use mark come to the top. See the last checked date and possible actions|Chapter 6, 6 “Status Checking”, 8 “List and Means”, Chapter 7, 6.2 “Joint action and priority”|
|G-16|Case Details|See evidence, matching, results of identifying the operator, and status history. “Check current status”, “Take action”, “Extract evidence package”, “Withdraw”|Chapter 6, 3 “Evidence Preservation” to 7|
|G-17|Action Guide|Choose the complainant's standing (copyright holder, subject, authorized agent), choose a contact point, and see the required items and evidence to attach. Confirm the guidance on personal information, copy the model text, and open the contact point. Record “complaint made”. See “To prepare further” (optional registrations)|Chapter 7 “Legal Action Guidance”, Chapter 12, 3.2 “Optional for Users (the System only guides)”|
|G-18|Authorizations and Joint Rights|Create and import authorizations, create revocations. Create and import joint-rights documents (passed as files, or delivered directly to verified counterparties). Add counterparties and mark them verified with the safety number|Chapter 2, 5 “Authorizations and Joint Rights”, 5.5 “Adding contacts (handover of documents)”|
|G-19|Keys and Notice Code|Notice code, validity of the personal root and signing certificate, remaking (changes of input, 20 years after the personal root was made), remaking keys and re-posting the notice code (loss, leak), history of changes of input|Chapter 2, 3.4 “Expiry and input errors”, 6 “Rights Holder Information”, 7 “Signing Keys”|
|G-20|Settings|The items of 10 of this chapter|—|
|G-21|Notifications|See changes to the terms, reference information updates and corrections, app updates, remaking of the personal root, notices that backup locations are unreachable, free space, procedural deadlines, and vulnerability advisories for components (3.7 “List of notices”)|Chapter 12, 6 “What Is Returned to the Screens”, Chapter 9, 4 “Updates”, Chapter 8, 5 “Backup Files”, 6 “Capacity”, Chapter 7, 6.3, Chapter 11, 5.3|
|G-22|Help and Feedback|Read per-screen help and the matching procedure. Compose feedback text and send it by one's own e-mail|6.3 and 9 of this chapter|
|G-23|About This App|Version, code signing publisher (says so when unsigned), not being involved in the rights of the original works, not collecting Users' information, list of licenses|Chapter 9, 3 “Proof of the Official Version”, Chapter 12, 6 “What Is Returned to the Screens”|
|G-24|Compare Clues|When an image thought to be one's own work has someone else's C2PA signature, see the clues of the invisible watermark, timestamp, ingredient history, Original, and Notice side by side (no judgment). Go on to possible actions (G-17“Action Guide”)|Chapter 2, 4.4 “Clues when a person posing as the Rights Holder appears”, Design Plan 5.5 “Handling of Matching When a Signature Has Been Overwritten”|
|G-25|Image Editing|The screen for creating and editing Visible Signature templates. On a sample photo, stack text layers (name, account, date, license notice, identification number, free text) and image layers (overlay images); decide per layer the stacking order, visibility, lock, and opacity, and the text's font, size, color, direction (horizontal, vertical, rotation), and outline; and save as a template. A single photo can also be opened, drawn on for that photo only, and exported. It has two states, “edit the template” and “edit the work session”, and shows the current state at the top of the screen (Chapter 4, 13.1 “Two states of the image editing screen”). The state in the middle of editing is saved automatically and can be continued from “Work in progress” on Home. Opened from “Edit” in the left navigation|Chapter 4, 2 “Scope of the Visible Signature”, 3 “Text Layers”, 4 “Groups and Layers”, 5 “Image Layers”, 6 “Fonts and Emoji”, 7 “Placement”, 8 “Templates”, 9 “Editing Operations”, 11 “Work Sessions (the State in the Middle of Editing)”|

### 3.2 Transitions

|From|To|Condition|
|---|---|---|
|First start|G-01“Welcome”|—|
|G-01“Welcome”|G-02“Consent”|“Start”|
|G-01“Welcome”|G-06“Restore from Backup”|“Restore from backup”|
|G-01“Welcome”|G-13“Verify”|“Use only to verify”|
|G-01“Welcome”|G-02“Consent”|When the identity is received through “Connect to another device”|
|G-02“Consent”, then G-03“Signing Information”, then G-04“Posting the Notice”, then G-05“Create Backup”|G-07“Home”|“Back” is possible at each step. Even if stopped midway, input is saved and continues at the next start. G-05 can be skipped (if skipped there is no backup location, and a notice saying so appears on Home; Chapter 8, 5.5)|
|G-13“Verify”|G-24“Compare Clues”|When there is someone else's C2PA signature and it relates to one's own watermark or work data. When the matching result is “Watermark with someone else's number” (Chapter 6, 4.1)|
|G-24“Compare Clues”|G-17“Action Guide”|“See possible actions”|
|G-07“Home”|G-08“Export: Photos and Purpose”, then G-09“Export: Batch Application”, then (for delivery) G-10“Export: Permitted Scope”, then G-11“Export: Run and Results”|For social media only, G-10“Export: Permitted Scope” is skipped|
|G-07“Home” and navigation|G-12“Works”, G-13“Verify”, G-15“Reposts (Case List)”|—|
|G-07“Home”|The screen of the stage where the work session stopped (if the stage of Chapter 4, 11.2 is choosing photos, G-25“Image Editing” (G-09 if there are two or more photos); if batch application, G-09“Export: Batch Application”; if Permitted Scope, G-10“Export: Permitted Scope”; if export, G-11“Export: Run and Results”. 2026-12-11)|“Continue” in “Work in progress”|
|G-07“Home” and navigation|G-25“Image Editing”|“Edit” in the navigation, or “Create a Visible Signature” on Home|
|G-25“Image Editing”|G-08“Export: Photos and Purpose”|“Export a folder with this template” (proceeds with the chosen template)|
|G-25“Image Editing”|G-08“Export: Photos and Purpose”|“Export only this photo” (opens with the open photo selected. Purpose, export preset, shoot name, whether to add the identification number to the file name, joint rights holder, and export destination are decided here. Next is G-10“Export: Permitted Scope” if delivery, or G-11“Export: Run and Results” if social media only. As it is one photo, G-09“Export: Batch Application” is not passed through)|
|G-09“Export: Batch Application”|G-25“Image Editing” (edit-the-work-session state)|“Edit Visible Signature” (opens the selected photo. Edits take effect in that work session at once. “Back” returns to G-09“Export: Batch Application”; Chapter 4, 13.1 “Two states of the image editing screen”)|
|G-11“Export: Run and Results”|G-09“Export: Batch Application”, or G-25“Image Editing” (edit-the-work-session state)|When fixing photos that need adjustment or have missing glyphs in the pre-export check (“Back to adjust”). Batch exports return to G-09“Export: Batch Application”, single-photo exports to G-25“Image Editing”|
|At start|Notice at the top of G-07“Home”|When the previous session did not end properly (Chapter 4, 11.5 “After abnormal termination”). “Continue” opens the work session or template draft|
|G-15“Reposts (Case List)”|G-14“Register a Repost”|“Register a repost”|
|G-14“Register a Repost”|G-16“Case Details”|After registration|
|G-14“Register a Repost”|G-24“Compare Clues”|When the matching result is “Watermark with someone else's number” (Chapter 6, 4.1; moving there does not keep what was entered before registration)|
|G-16“Case Details”|G-17“Action Guide”|“Take action”|
|G-17“Action Guide”|G-16“Case Details”|After recording “complaint made”|
|G-12“Works”, G-13“Verify”|G-14“Register a Repost”|“Register this repost” from the matching result (only if first-run input has been completed)|
|G-13“Verify”|G-03“Signing Information”|When “Register this repost” is pressed before first-run input (registration needs the signing information)|
|G-21“Notifications”, banner at the top of the screen|G-14“Register a Repost”|Opening the notice of an arrived extension record (with the record and the URL of the recorded page filled in; when it could not be received, the User chooses the record file; Chapter 6, 2.2.2. 2026-12-11)|
|Settings (G-20“Settings”)|G-05“Create Backup”, G-06“Restore from Backup”, G-18“Authorizations and Joint Rights”, G-19“Keys and Notice Code”, G-23“About This App”|—|
|Any screen|G-22“Help and Feedback”|Help mark, F1 key|
|At start|G-21“Notifications”|Changes to the terms (if re-consent is needed, the consent screen first), or when below the minimum version (Chapter 9, 4 “Updates”)|

![Figure 10-1 Screen transitions](fig/d06_画面の遷移.png)

Figure 10-1 Screen transitions

- Even before first-run input, G-13“Verify”, G-22“Help and Feedback”, and G-23“About This App” can be used. From G-13“Verify” before first-run input, one cannot proceed to G-14“Register a Repost”; an entrance to G-03“Signing Information” is shown instead (the exit of G-13“Verify”).

### 3.3 Layout of the main screens (rough proposal)

- The minimum window size is 1024×700 pixels. In windows smaller than this, the left navigation collapses to icons only.
- The following shows the content of each area. The final rendering of the look is done in the Lead Developer's design (DD-10-2“Design is done and judged by NRSD's Lead Developer”). The figures are rough proposals of the layout, and colors use the definitions of 2.3 “Colors”.

G-07“Home”

|Area|Content|
|---|---|
|Top|The character's remark (according to the time of day and state), N pending timestamps, “Last backup: N minutes ago” and, per location, the date/time of the last successful verification (notified only when no location has been reachable for 7 days; Chapter 8, 5.5)|
|Upper center|Two large buttons: “Export photos” and “Register a repost”|
|Center|Work in progress (reduced image, work session name, last edited date/time, current stage; “Continue”)|
|Center|Recent works (reduced images in a row, 10 items)|
|Right|Cases in progress (status and a word on what to do next), announcements (number unread)|

![Figure 10-2 Layout of G-07“Home” (rough proposal)](fig/d07_G-07.png)

Figure 10-2 Layout of G-07“Home” (rough proposal)

G-09“Export: Batch Application”

|Area|Content|
|---|---|
|Top|Stage display (four stages: photos and purpose, batch application, Permitted Scope, run; the current stage emphasized)|
|Left|Filtering by status, the history list (Chapter 4, 10.5 “History list”) with undo and redo, and the save state (the template is chosen in G-08“Export: Photos and Purpose”. Chapter 4, 12.1 “Flow”. 2026-12-10). If the original version of the work session's template has become newer, “The template has a new version” and “Take in” (Chapter 4, 8.2 “Versions”). “Edit Visible Signature” (opens G-25“Image Editing” in the edit-the-work-session state)|
|Center|Grid of photos (reduced images shown with the Visible Signature overlaid). A caution mark and the reason on photos that “need adjustment”. A pencil mark on adjusted photos|
|Right|Enlargement of the selected photo (with the “Move the view” buttons below it; chapter 4, 9.2 “View”) and adjustment tools (candidate group positions, size, rotation, layer visibility and color, add a layer for that photo only, undo and redo). To change an element's text or font, or to write the content of a layer for that photo only, “Edit Visible Signature” opens G-25“Image Editing”|
|Bottom|“Re-place everything automatically”, “Next”|

![Figure 10-3 Layout of G-09“Export: Batch Application” (rough proposal)](fig/d08_G-09.png)

Figure 10-3 Layout of G-09“Export: Batch Application” (rough proposal)

G-25“Image Editing”

|Area|Content|
|---|---|
|Top|Current state (“Template: \<name>” or “Work session: \<name> (Photo: \<file name>)”; Chapter 4, 13.1 “Two states of the image editing screen”), save state (“Saved” and time; saved automatically), “Save”, “Save as” (“Also save to template” in the edit-the-work-session state), undo and redo, open the history list|
|Upper left|List of templates (edit-the-template state), or list of the work session's photos (edit-the-work-session state). “Open photo”, import fonts, import image assets|
|Left|List of groups and list of layers. Higher layers are drawn in front. Per layer, toggles for visibility and lock, and opacity. Drag, or use “Move layer up” and “Move layer down” on the selected layer, to change stacking order. “Add text layer”, “Add image layer”, “Duplicate”, “Delete”|
|Center|The Visible Signature overlaid on the sample photo as it will actually look. Elements are moved by dragging, resized with the corner handles, and rotated with the top handle. Snap lines to edges and centers are shown. Below the canvas, the “Move the view” buttons (chapter 4, 9.2 “View”)|
|Right|Settings of the selected element: text (account name, etc.) and the placeholder list, font, size, color (white, black, auto to suit the background), direction (horizontal, vertical) and rotation (−180 to 180 degrees; Chapter 4, 3.2 “Formatting”), outline and shadow, opacity, the group's placement (single, tiling). In the edit-the-work-session state, a switch “All photos in this work session” / “This photo only” at the top. For overlay images, choosing the image and cautions on imported assets|
|Bottom area|Change the sample photo (edit-the-template state; check how it looks on bright, dark, portrait, and landscape photos). The “also include on delivery” toggle. “Compare before/after”|
|Bottom|“Export a folder with this template” (edit-the-template state), “Export only this photo” (edit-the-work-session state for a single-photo work session)|

![Figure 10-7 Layout of G-25“Image Editing” (rough proposal)](fig/d12_G-25.png)

Figure 10-7 Layout of G-25“Image Editing” (rough proposal)

G-10“Export: Permitted Scope”

|Area|Content|
|---|---|
|Upper|Two radio buttons for the basic scope (P1 Viewing only / P2 Viewing and private printing). Each has a sentence and a picture, and what can and cannot be done is shown in text|
|Middle|Three checkboxes for additional permissions (A1 Introducing on social media / A2 Personal editing / A3 AI training and inference). A3 is unchecked by default|
|Lower|The conditions always included (commercial use requires separate permission, no transfer, sharing, or reposting, rights do not transfer, do not remove Matching Data) shown as fixed text|
|Right|Countries of the Enclosed Document (choose purchasers' common nationalities; no default) and a preview of the Enclosed Document|

![Figure 10-4 Layout of G-10“Export: Permitted Scope” (rough proposal)](fig/d09_G-10.png)

Figure 10-4 Layout of G-10“Export: Permitted Scope” (rough proposal)

G-14“Register a Repost”

|Area|Content|
|---|---|
|Upper|URL field. On pasting, platform determination and a notice “You have N items from this site in your list”|
|Middle left|Field for the reposted image (file or URL) and the matching result (level mark and text)|
|Middle right|Field for screenshots (a required mark for pages requiring login), page record (taken by default; the option “Do not take it for this registration”)|
|Lower|Input fields for evidence that should be kept (collapsed; “as far as you know”), cautions on saving (Chapter 12, 6 “What Is Returned to the Screens”)|
|Bottom|“Register” (if evidence is scarce, a line saying so)|

![Figure 10-5 Layout of G-14“Register a Repost” (rough proposal)](fig/d10_G-14.png)

Figure 10-5 Layout of G-14“Register a Repost” (rough proposal)

G-16“Case Details”

|Area|Content|
|---|---|
|Upper|Case number, domain of the repost destination, status (mark and text), commercial-use mark|
|Left|List of evidence (screenshots, fetch records, presence of timestamps)|
|Right|Matching result (identification number, Permitted Scope, candidates for what is violated), who and where (country, provider, contact point)|
|Lower|Status history (in date order)|
|Bottom|“Check current status”, “Take action”, “Extract evidence package”, “Withdraw”. At the very bottom, the permanent text “This is not legal advice”|

![Figure 10-6 Layout of G-16“Case Details” (rough proposal)](fig/d11_G-16.png)

Figure 10-6 Layout of G-16“Case Details” (rough proposal)

### 3.4 Displaying large lists

- Works (G-12“Works”) and the grid (G-09“Export: Batch Application”) are lists that draw only the visible rows (virtual lists), and reduced images are saved on the device and reused.
- [To be measured] Time to first display of a list of 10,000 works, and scrolling a grid of 500 images. Assumption: within 1 second, smooth (around 60 frames per second). Criterion: first display within 2 seconds, no perceptible stutter when scrolling (checked in trials).
- The list of works (G-12 "Works"), and the recent works and the number of pending trusted timestamps on the home screen (G-07 "Home" and notices) are taken from the summaries in the index of work data (Chapter 8, 2.1), without reading the rows of the chain. The matching candidates (G-13, G-14 and registering a case), the listing of corrected versions (G-12) and opening a recorded output folder (G-11) also take them from the summaries, and the work details are read only for the matched works and the opened work (2026-12-11). Only the summaries are sent to the screen (2026-12-11; reading the whole chain of 10,000 works and verifying the record signatures was measured at about 6 seconds, and sending the whole work data at about 400 MB). When the details of a work are opened, the chain of that work is read and verified (Chapter 8, 4).

### 3.5 Specifications per screen

- The purpose, main elements, states (empty, processing, error), and exits of each screen are shown. Entrances are summarized in the table of 3.2 “Transitions” (only G-01“Welcome” has first start as its entrance, which is also written in the screen specification). For screens with layout figures, see 3.3 as well.

#### G-01 Welcome

- Purpose: choose the language, and read what this app can and cannot do and that it is not involved in the rights of the original works.
- Recommending device encryption: after the three key points, a line “Records are saved on this PC. Please enable PC encryption (Windows device encryption / BitLocker, macOS FileVault, Linux LUKS)” and guidance on how to open each OS's setting are placed (Chapter 8, DD-8-7“Encryption of records is left to full-disk encryption of the OS”).
- Entrance: first start.
- Elements: language selection (Japanese, Chinese, English), the three key points (does not collect, does not match on others' behalf, not involved in the rights of the original works), the text on photos from before adoption (the clues that can be shown are limited to the Original and the fact of publication, and keep the Originals (RAW files and unpublished photos) without deleting them and note where and when they were published; Chapter 2, 4.5, Chapter 13 H-25; the same text as G-22; 2026-12-17), “Start”, “Use only to verify”, “Restore from backup”, “Connect to another device”.
- Connect to another device (2026-12-10; Chapter 8, 5.4): when the keystore is a passphrase file, the passphrase is created or opened first (the same fields as G-03). Then the link QR code, the passphrase and a waiting message are shown; when an existing device reads them under “Link the device” in G-20 and the identity is received, it goes on to G-02 “Consent”.
- Exits: G-02“Consent”, G-13“Verify”, G-06“Restore from Backup”.

#### G-02 Consent

- Purpose: agree to the Terms of Use and Privacy Policy (Chapter 12, DD-12-2“Terms of Use and Privacy Policy are agreed as standard terms”).
- Elements: key points (five lines: not involved in the rights of the original works, does not match on others' behalf, Users' records are on the device and NRSD does not receive them, not legal advice, scope of disclaimers), full text (scrolling), version and effective date, two buttons “Agree and continue” and “Continue without agreeing”. Above the buttons: “If you do not agree, NRSD's reference information (new versions of contact points, sample texts, and references to each country's law) will not be obtained. The version bundled with the app will be used. Other functions can be used” (Chapter 12, DD-12-3“Consent gates only the fetching of reference information”).
- If not agreed: the fact of not agreeing is recorded on the device, and reference information is not obtained. Entrances to agree later are placed in “Terms of Use” in G-20“Settings” and in G-21“Notifications”.
- Exits: G-03“Signing Information” (with either button). When the terms change, this screen is shown at start, and the exit is the original screen (from G-21“Notifications”).

#### G-03 Signing Information

- Purpose: enter the information for C2PA signatures (Chapter 2, 2 “Input of Information for C2PA Signatures”).
- Elements:

|Field|Kind|Limits|Explanatory text (what it is used for, where it is kept)|
|---|---|---|---|
|Handle name|Text|Chapter 2, 2.3 “Input validation”|Goes into the certificate and is published together with C2PA-signed images. Do not enter your real name|
|(Only Linux using the key file; Chapter 2, 7.5) Passphrase protecting the key|Masked, entered twice|15 characters or more (NIST SP 800-63B-4; the same as Chapter 8, 5.2)|The signing key is saved encrypted with a passphrase. Enter it each time the app starts (Chapter 2, 7.5 “Storage method per OS”)|
|Role|Selection (cosplayer, photographer, authorized person)|Required|Goes into the image's record (manifest)|
|Notice accounts|URLs (several; add and remove)|Chapter 2, 2.3 “Input validation”|Go into the certificate and are published. These are the accounts where the notice code is posted|

- State: pressing “Create” shows progress (a few seconds) while keys and certificates are made.
- Errors: error text below the field (Chapter 2, 2.3 “Input validation”). If the keystore cannot be written, the reason and what to do next (Chapter 2, 8 “Handling Failures”). On Linux, before the signing information is created, “Use passphrase-protected storage” is shown; pressing it shows the passphrase field above (Chapter 2, 7.5 “Storage method per OS”; 2026-12-12).
- Exit: G-04“Posting the Notice”. Even if stopped midway, input remains (Chapter 2, 2.1 “Input procedure”).

#### G-04 Posting the Notice

- Purpose: copy the notice code and sample texts and post them on the Notice account (Chapter 2, 2.2 “Limits of the places where notice codes are posted”, Chapter 5, 6 “Support for Notices”).
- Elements: notice code (copy button), three levels of sample texts (short, medium, long) in three languages (copy buttons), per-posting-site procedures (images), a “Posted” check (optional; the app does not check whether it was posted).
- Exits: G-05“Create Backup” (recommended), G-07“Home”.

#### G-05 Create Backup

- Purpose: create a backup file (Chapter 8, 5.2 “How it is made”).
- The screen title is “Backup” (the same word as Time Machine and Windows File History; the design term is not changed).
- Elements: choose one location (external storage, the Cloud sync folder, another device of one's own; those reachable are detected and shown; several may be chosen), print the emergency kit (a single PDF: the QR code and text of the recovery key, the locations, how to restore, and the procedure for the person taking over; Chapter 8, 5.1), passphrase (entered twice, masked, an estimate of strength and a guide to the time to crack it; Chapter 8, 5.2), whether to include the Originals (default: include), “Back up now”. Afterwards it is automatic every hour and on closing (Chapter 8, 5.5) (2026-09-30, NRSD's requirement).
- Guidance: the “3-2-1” way of keeping backups (three copies, two kinds of media, one in a separate place; Chapter 8, 5.6 “Guidance on where to keep backups”) is shown in one line and a figure. When a location on the same PC is chosen as the destination, “If this PC breaks, the backup will be lost too” is shown.
- States: progress (N MB of M MB, estimated remaining time), completion (destination and creation date/time), and “Your backups are up to date” when nothing has changed. For each location, when there are three or more full backups of the same personal root, the oldest is shown as one that may be deleted (Chapter 8, 5.6). When this PC lacks the recovery key (it was remade on another device, and so on), a field to enter the passphrase once is shown (Chapter 8, 5.1).
- Errors: not enough free space, passphrase too short or commonly used.
- Exits: G-07“Home”, G-20“Settings”.

#### G-06 Restore from Backup

- Purpose: restore from a backup file (Chapter 8, 5.3 “How it is restored (import)”).
- Elements: choosing the backup file from the point in time to restore (drag allowed; the full backup and diffs in the same place are applied in order), passphrase, “Restore”. “Restore with the emergency kit” (read the recovery key's QR code or type its text), “Open as a handover” (read-only, in a separate window and data location; reopen or remove handovers opened before from a list; Chapter 8, 5.3). The choice when the personal root differs (replace, cancel; Chapter 8, 5.3 “How it is restored (import)”). When a diff is missing, the missing number and “Restore up to the gap”. In the handover window, it opens only with the backup file and the recovery key.
- States: progress, completion (number imported, list of records that failed verification).
- Errors: wrong passphrase or broken file (Chapter 8, 8 “Handling Failures”).
- Exits: G-07“Home”. When coming from G-01“Welcome” at first start, after restoring it proceeds via G-02“Consent” to G-07“Home” (Chapter 12, DD-12-3“Consent gates only the fetching of reference information”).

#### G-07 Home

- Purpose: see recent works, work in progress, cases in progress, and announcements, and go on to the main work (layout in 3.3).
- Empty state (first use): the guide character says “Let's export your first photo”, and shows “Export photos” and “Create a Visible Signature”.
- At the top, “Last backup: N minutes ago” (the same form as Time Machine) and, per location, the date/time of the last successful verification are shown (Chapter 8, 5.5).
- Each row of work in progress has “Continue” and other operations (rename, delete the work session; a confirmation dialog (3.6) before deleting).
- If the previous session did not end properly, a notice appears at the top, showing the last saved work sessions and template drafts with “Continue” (3.7, Chapter 4, 11.5 “After abnormal termination”).
- Exits: G-08“Export: Photos and Purpose”, G-12“Works”, G-13“Verify”, G-14“Register a Repost”, G-15“Reposts (Case List)”, G-21“Notifications”, G-25“Image Editing”, and the screens of the stages of work in progress.

#### G-08 Export: Photos and Purpose

- Purpose: choose photos and decide the purpose and export presets (Chapter 4, 12.1 “Flow”, 14.1 “Export presets”).
- Elements: choosing photos and folders (drag allowed), the number chosen and the number of unreadable photos, purpose (social media, delivery, both), export presets (several may be chosen), shoot name, whether to add the identification number to the file name, choosing a template, the role for this work session (default: the role of the signing information; Chapter 2, 2.3), authorization (required when the role is an authorized person; one of the authorizations meeting the conditions of Chapter 2, 5.4 (valid and matching scope); the number of photos that do not match the chosen authorization is shown; if there is none, export is not possible and the User is guided to G-18), joint rights holder (one of the counterparties of imported joint-rights documents, or none; per work session; `{coholder}` of Chapter 4, 3.1 “Content and placeholders”), export destination folder.
- Single-photo export: when coming from “Export only this photo” in G-25“Image Editing”, it opens with that one photo selected, and the open work session is used instead of choosing a template.
- Errors: the same folder as the Original cannot be chosen as the export destination (Chapter 4, 14.5 “Location and names”).
- Exits: G-09“Export: Batch Application”. For single-photo export, G-10“Export: Permitted Scope” if delivery is included, or G-11“Export: Run and Results” if social media only.

#### G-09 Export: Batch Application

- Purpose: apply the Visible Signature to all photos and adjust per photo (Chapter 4, 12 “Batch Application”; layout in 3.3).
- Elements: photo grid (status marks; Chapter 4, 12.2 “Photo status”. Beside the mark of a photo that needs adjustment, the kinds of its layout notices too; Chapter 4, 3.2; 2026-12-13), filtering by status, selecting photos (several), adjusting together (Chapter 4, 12.3 “Adjusting together”), enlargement of the selected photo and adjustment tools, history list, save state.
- State: auto-placement progress (which photo). Photos are drawn in the grid as soon as they are placed, and photos not yet placed show an in-progress mark (Chapter 4, 7.2 “Time”). While auto-placement is in progress, the screen does not move to the exits (G-10, G-11) and shows the number of photos remaining.
- Exits: G-10“Export: Permitted Scope” (if there is delivery), G-11“Export: Run and Results”, G-25“Image Editing” (“Edit Visible Signature”; edit-the-work-session state).

#### G-10 Export: Permitted Scope

- Purpose: choose the Permitted Scope for delivery and the countries of the Enclosed Document (Chapter 5; layout in 3.3).
- Elements: basic scope (P1, P2), additional permissions (A1, A2, A3), the text of the conditions always included, countries of the Enclosed Document (several), preview of the Enclosed Document and the version of the reference information pinned by the work session (Chapter 5, 4 “Pinning and reproduction”).
- Exit: G-11“Export: Run and Results”.

#### G-11 Export: Run and Results

- Purpose: see the progress and results of export (Chapter 3, 9 “Batch Processing”, Chapter 4, 14 “Export”).
- Elements: progress (which photo, estimated remaining time, number failed so far, cancel; Chapter 3, 9), results (number exported, list of failures and reasons, open the export destination), list of identification numbers (copyable), guidance on how C2PA signatures remain per posting site (Chapter 3, 10.3 “Retention on posting sites and in the cloud”), check of photos needing adjustment, with missing glyphs, or before placement (before export; the kind's text and the photo numbers; export is not stopped; Chapter 4, 12.2; the text for unreadable photos adds that HEIC and RAW files can be exported after conversion; R-3-1-1; 2026-12-17). When the export is not started (not enough space, the same folder as the originals, the authorization, 20 years), the reason is shown in the error format (6.3), and a destination problem can be fixed on this screen by choosing the destination again (2026-12-13).
- Exits: G-07“Home”, G-12“Works”, G-09“Export: Batch Application” or G-25“Image Editing” (when “Back to adjust” is pressed in the pre-export check; batch exports to G-09“Export: Batch Application”, single-photo exports to G-25“Image Editing”).

#### G-12 Works

- Purpose: list and search exported works and see details (Chapter 3, 7 “Identification Numbers and Work Data”).
- Elements: list (reduced image, identification number, shoot name, date, timestamp status, mark for a problem with the Original), search (identification number, shoot name, date range; narrowing to works whose original has a problem), details (C2PA signature, timestamp, Permitted Scope and the version of the Enclosed Document (Chapter 5, 4 “Pinning and reproduction”), export location, open the work session, the current location and state of each Original file, and “Search for originals” when an Original has a problem (Chapter 2, 4.2; with progress and cancel; the result is the number relinked and, for Originals not found, the backup locations that contain them with a way to G-06)). The Original mark shows the result of the check in Chapter 2, 4.2 (missing, changed, unreadable) with a differently shaped mark and words (2.3). An Original whose location was recorded by another device is shown as “not checked on this device” (2026-12-11).
- The Enclosed Document of each work can be made again as the version of that time. When a corrected version comes out, the affected works are listed and corrected-version Enclosed Documents are generated (Chapter 5, 2.4, 4).
- “Search by image” (opens the Google Lens and TinEye pages; uploading the photo is done by the User; Chapter 6, 2.1). Correction of the displayed shoot name and name of the joint rights holder (appended as a correction record; the original value and date/time are listed in the correction history; Chapter 3, 7.2; the Permitted Scope is not corrected: Chapter 5, 2.4). Record where it was originally posted (URL, destination, date of posting; optional, several) (`published` of Chapter 3, 7.2; used for “URL of the original post” in complaint model texts).
- Empty state: “No works yet” and a path to export.
- Exits: G-14“Register a Repost” (from the matching result), work session screens.

#### G-13 Verify

- Purpose: check any image or Enclosed Document (Chapter 3, 10.2 “Checking by the User”, Chapter 2, 4.1 “Matching with the Notice account”). This screen leaves no records (regardless of whether signing information exists; a stateless check, like Adobe Verify and c2patool). Records arise only from registration in G-14, which can proceed only after the signing information (3.2).
- Elements: putting in images and Enclosed Documents (drag allowed), results (words for C2PA signature verification; the table of Chapter 3, 10.2 “Checking by the User”), signer (handle name, Notice accounts, expected notice code, a button to open the account), timestamp, matching of the watermark's identification number against one's own work data, match level of the matching hash, match of Enclosed Document hashes, a mark on outputs carrying the hash of a revoked authorization (Chapter 2, 5.1), and a caution when the signer's handle name is hard to distinguish from one's own name (the skeleton of UTS #39; Chapter 2, 4.1), and how it is shown when the signer is oneself (the table in Chapter 2, 3.6 and 4.1; 2026-12-10).
- Exits: G-24“Compare Clues” (when there is someone else's C2PA signature related to one's own work, and when the matching result is “Watermark with someone else's number”; Chapter 6, 4.1), G-14“Register a Repost” (only if first-run input (G-03“Signing Information”) has been completed, because registration attaches a record signature with the User's key). Before first-run input, instead of G-14“Register a Repost”, “To register a repost, first enter your signing information” and an entrance to G-03“Signing Information” are shown.

#### G-14 Register a Repost

- Purpose: register a repost and keep evidence (Chapter 6, 2 “Registration”; layout in 3.3).
- Elements: URL, reposted image, screenshot (guidance on how to take it; Chapter 6, 2.2.2 “Guidance on taking screenshots”), choice of timestamp for evidence (a free TSA, or a paid TSA that has been set up; Chapter 6, 3.2 “Trusted timestamps”), page record (taken by default together with registration. When the URL is entered, it is shown that the IP address is visible to the other party and that a VPN can be used if this is a concern, and “Do not take it for this registration” can be chosen. Fetching does not identify the System. Chapter 1, 4.2 “Communication with the outside”, Chapter 6, 2.1 “Procedure”, DD-6-8“Fetch requests do not identify the System”), fields for evidence that should be kept, matching result, “Register”.
- When opened from an arrived extension record, the record (the page record field) and the URL of the recorded page (only when the URL field is empty) are filled in. When opened from the notice that it could not be received, the window to choose the record file opens (Chapter 6, 2.2.2. 2026-12-11).
- States: fetch progress, deferred timestamp.
- Exit: G-16“Case Details”.

#### G-15 Reposts (Case List)

- Purpose: see registered cases (Chapter 6, 8 “List and Means”).
- Elements: groups per reposting site, count, status, last checked date, commercial-use mark, the text on joint action (other rights holders can each file their own complaint about the same repost, and since nothing is shared between users, whether someone else has filed is not known; Chapter 7, 6.2 “Joint action and priority”; the same text as G-17; 2026-12-17), filtering (status), “Register a repost”.
- Empty state: “No registered reposts” and a path to registration.
- Exits: G-14“Register a Repost”, G-16“Case Details”.

#### G-16 Case Details

- Purpose: see the case's evidence and status and choose the next step (Chapter 6; layout in 3.3).
- Elements: case number, repost destination, status, list of evidence, matching result, who and where, status history, guide dates of procedural deadlines (days counted from the date of complaint: the 7-day notification of Japan's designated providers, 10 to 14 business days after a counter-notice in the United States, etc.; Chapter 7, 6.3 “Display of procedural deadlines”), “N days to the deadline”, “Add to calendar (.ics)”, “Check current status”, “Take action”, “Extract evidence package”, “Withdraw”, permanent text that it is not legal advice.
- Exit: G-17“Action Guide”.

#### G-17 Action Guide

- Purpose: choose the complainant's standing and a contact point, and make the complaint text (Chapter 7).
- Elements: choice of the complainant's standing (copyright holder, subject, authorized agent; chosen first; Chapter 7, 3.4 “Standing of the complainant”). Depending on standing, the kinds of contact points shown (copyright, portrait), model texts, and confirmation texts (Chapter 7, 3.2.1 “Liability for mistaken or false complaints”) switch. If subject is chosen, copyright model texts are not shown and portrait/privacy contact points are shown. Candidate contact points (for Japan's Large-Scale Specified Telecommunications Service Providers, the contact point for requests under the law is shown first; Chapter 7, 2.1 “List of contact points in the first edition (initial content of the reference information)”), required items and evidence to attach, a confirmation check that personal information may be passed to the other party (Chapter 7, 3.2 “Guidance that personal information is passed to the other party”), a confirmation check on the liability for mistaken or false complaints and on the matching clues (for cases whose matching result is one of the three weak results listed in Chapter 7, 3.2.1, a caution for that result at the top; Chapter 7, 3.2.1 “Liability for mistaken or false complaints”), explanation of the other party's counter procedures (Chapter 7, 3.2.2 “The other party's counter procedures”), model text (Chapter 7, 3.3 “Contents of the model texts”; name and the like are entered only on this screen and not saved), buttons to copy the text and open the contact point, recording “complaint made”, the text on joint action (the same as G-15; 2026-12-17).
- Exit: G-16“Case Details”.

#### G-18 Authorizations and Joint Rights

- Purpose: create and import authorizations, revocations, and joint-rights documents (Chapter 2, 5 “Authorizations and Joint Rights”).
- Elements: create (the counterparty (chosen from the confirmed contacts, or typed as a handle name and notice code; Chapter 2, 5.5), scope, term, condition text), import (file; the result of the check; Chapter 2, 5.4 “Checking documents”), list (valid, outside the term, revoked). “Add a counterparty” (show one's own QR code, read the counterparty's QR code, or a short passphrase; once connected, the same safety number appears on both sides, and comparing them marks the counterparty “verified”; the same flow as Signal's safety numbers; Chapter 2, 5.5). The list of verified counterparties (“Remove this counterparty”). Documents are delivered directly to verified counterparties. “Renew” for each authorization 30 days before its term ends (Chapter 2, 5.1 “Authorization”).
- Exit: G-20“Settings”.

#### G-19 Keys and Notice Code

- Purpose: see the notice code, certificate validity, remaking, and history of changes (Chapter 2, 3.4 “Expiry and input errors”, 6 “Rights Holder Information”, 7 “Signing Keys”).
- Elements: notice code (copy), validity of the personal root and signing certificate, “Remake”, remaking keys and re-posting the notice code (loss, leak; confirmation dialog), history of changes (field names are shown in words; a remaking row shows the new notice code and the reason; certificate remaking and validity extension (`epoch` in Chapter 2, 6) show the first 12 characters of the serial numbers; the certificate itself is not shown; 2026-12-10).
- Exit: G-20“Settings”.

#### G-20 Settings

- Purpose: change settings (10).
- Devices: “Link the device” keeps only the side that reads a new device's QR code or passphrase (the QR code is shown by the new device's G-01; 2026-12-10). Turning the OS identity check off asks for the check (Chapter 2, 7.4).
- After erasing the records: with no failed items, the app exits at once. Otherwise the app window, without the navigation or banners, shows only the list of what could not be erased (location and reason) and “Exit”, adding that items in the OS keystore are erased with the OS's tool and that devices the removal notice did not reach must remove this device in their own settings (Chapter 9, 2.3 steps 4 and 5; 2026-12-13). Until exit, saving on close, background jobs and the patrol do not write back into the erased locations.
- Exits: G-05“Create Backup”, G-06“Restore from Backup”, G-18“Authorizations and Joint Rights”, G-19“Keys and Notice Code”, G-23“About This App”.

#### G-21 Notifications

- Purpose: see changes to the terms, reference information updates and corrections, app updates, remaking of the personal root, notices that backup locations are unreachable, free space, procedural deadlines, and vulnerability advisories for components (3.7 “List of notices”).
- When an update is ready, “The update is ready. It will be applied when you close the app” and “Restart now to update” are shown at the top of the notification list and at the top of the screen. “Restart now to update” cannot be pressed in the middle of batch processing, registration, or backup creation (Chapter 9, DD-9-5“Replacement happens on close or when the User presses the button”).
- Elements: notification list (unread mark, date, kind). For changes to the terms, the effective date and a summary of the changes are shown, and re-consent is asked at the first start after the effective date (G-02“Consent”; Chapter 12, 4.3 “Procedure for changes”).
- Exits: the destination screen of each notification.

#### G-22 Help and Feedback

- Purpose: read per-screen help and the matching procedure, and compose feedback text (6.3, 9).
- Elements: help (explanation of the current screen), matching procedure, the text on photos from before adoption (the same as G-01), legal references by country (country, summary, source; Chapter 7, 4 “References to Each Country's Law”; the same list as G-17, readable without a case; 2026-12-17), glossary, abbreviation list (expansion and meaning; 2.7 “Plain language”), feedback (kind, body, choice of information to attach, open in e-mail software or copy).
- Exit: the screen it was opened from (close).

#### G-23 About This App

- Purpose: see the version, proof of the official version, and the list of licenses (Chapter 9, 3 “Proof of the Official Version”).
- Elements: versions (the app, reference information, and C2PA (the c2pa-rs version and the claim version; Chapter 3, DD-3-7)), code signing publisher (says so when unsigned; Chapter 9, DD-9-3), how to check the SHA-256 and provenance attestations of distributables, statement of not being involved in the rights of the original works, statement of not collecting Users' information, full text of the current versions of the Terms of Use and Privacy Policy and guidance to past versions on the public page (the display under Article 548-3 of the Civil Code; Chapter 12, 4.3 “Procedure for changes”), the System's license and the list of third-party licenses, open the location of operation logs.
- Exits: G-20“Settings” (where it was opened from), the list of licenses and full text of the terms (displayed within the same screen).

#### G-24 Compare Clues

- Purpose: see side by side the clues when a person posing as the Rights Holder appears (Chapter 2, 4.4 “Clues when a person posing as the Rights Holder appears”).
- Elements: the five clues (invisible watermark, timestamp, ingredient history, Original, Notice) side by side, text stating no judgment is made, extracting the clues, “See possible actions”.
- Exit: G-17“Action Guide”.

#### G-25 Image Editing

- Purpose: create and edit Visible Signature templates. Edit the Visible Signature within a work session and for a single photo (Chapter 4; layout in 3.3).
- States: “edit the template” and “edit the work session” (Chapter 4, 13.1 “Two states of the image editing screen”). The meaning of Save (Ctrl+S) and of the undo history for each state is as in Chapter 4, 13.1 “Two states of the image editing screen”.
- Elements: list of templates (create new, rename, copy, reorder, delete, extract and import as `.nrsdtpl`; Chapter 4, 8.1 “Management”, 8.3 “Passing on (export and import)”; for work sessions whose template has a new version, “Take in the new version”; Chapter 4, 8.2 “Versions”), import fonts (TTF, OTF; at import, it is shown once that “the conditions for using fonts are for the User to check”; Chapter 4, 6.4 “Imported fonts”), import assets for image layers (Chapter 4, 5 “Image Layers”), layer list, group list, display on the sample photo, settings of the selected layer (formatting in Chapter 4, 3.2 “Formatting”; colors chosen from the color field, hexadecimal, picking from the photo, recently used colors, template colors), the group's placement (single, tiling; Chapter 4, 7.4 “Tiling”), placeholder list, history list, view operations (Chapter 4, 9.2 “View”), save state, missing-glyph marks.
- Elements (edit-the-work-session state): list of the work session's photos, the switch “All photos in this work session” / “This photo only”, adding layers for that photo only and entering their content, “Also save to template”, “Open photo” (creates a single-photo work session).
- “Export a folder with this template” is placed in the edit-the-template state, and “Export only this photo” in the edit-the-work-session state for a single-photo work session.
- Exits: G-08“Export: Photos and Purpose” (Export a folder with this template, Export only this photo), G-09“Export: Batch Application” (“Back” when coming from batch application).

### 3.6 List of confirmation dialogs

|Situation|Text of the dialog (summary)|Buttons|
|---|---|---|
|Passphrase at start (Linux using the key file only; Chapter 2, 7.5)|Enter the passphrase to open the signing key. If you forget it, the key cannot be restored without a backup file (Chapter 2, 7.5 “Storage method per OS”)|Open, Use only to verify (no C2PA signing)|
|Withdraw a case|Choose a reason (mistake, already permitted, other). The evidence files are deleted and a record of withdrawal is kept. If they may be needed within the period for claiming damages (3 years from knowledge, etc.; Chapter 1, 8.4 “Retention and deletion”), extract the evidence package first|Extract evidence package, Withdraw, Cancel|
|Delete a template|Work sessions made from this template are not affected|Delete, Cancel|
|Close during a long task the User started (the kinds of task are in Chapter 1, 10.5; 2026-12-17)|(Task) is in progress. Stop it and close? You can do it again the next time you open the app|Stop and close, Cancel|
|Delete a work session|Deletes the photo adjustments and history. Exported images are not deleted|Delete, Cancel|
|Re-place automatically (all, or the selected photos)|Adjustments will be lost (can be undone. Chapter 4, 12.3 “Adjusting together”. 2026-12-10)|Re-place, Cancel|
|Remove a photo from the work session|The adjustments of that photo and the layers for that photo only will be deleted. Exported images are not deleted (Chapter 4, 11.6 “Replacing or moving photos”. 2026-12-10)|Remove, Cancel|
|Remake keys (every 20 years, loss, suspected leak)|The notice code will change. Post the new code on your Notice accounts, and keep the old code in your Notice as “old code (until today's date)” (for a suspected leak, write “the old code is not used from today”). Old images can be matched with the old code (Chapter 2, 3.6 “Past personal roots”)|Remake, Cancel|
|Erase this device's records|Signing keys, work data, case records and evidence, templates, work sessions, and settings are erased. They cannot be restored without a backup. Type the confirmation word (Chapter 9, 2.3 “Procedure for “Erase this device's records””)|Make a backup first (when a backup is recommended; goes to G-05; 2026-12-13), Erase (can be pressed after typing the word), Cancel (default)|
|Replace from backup|The current records are replaced with the backup. A backup of the current records is made first|Make a backup and replace, Cancel|
|First registration (page record taken by default)|A record of the page is taken together with registration. The other site can see your IP address|Take and register, Do not take it for this registration|
|Delete data at uninstallation (the dialog when the uninstallation proceeds with the Windows uninstaller checkbox “Also erase the records (works, cases, evidence, templates)” selected; Chapter 9, 2.3 “Procedure for “Erase this device's records””. 2026-12-12)|Records (works, cases, evidence, templates) are erased. They cannot be restored without a backup. Signing keys remain. To erase signing keys too, first use “Erase this device's records” in the app's settings. Erase the records?|Yes (erase), No (keep the records; default). The button names are the OS's because it is an OS dialog|
|Create a revocation|Stops the counterparty's exports under this authorization. Revocation cannot be undone. It is delivered to the counterparty directly (if verified) or passed as a file|Revoke, Cancel|
|Remove a verified counterparty|From now on, documents with this counterparty are not delivered directly. Imported documents remain|Remove, Cancel|
|Remove a device|Stops syncing records and backing up with this device. The device's records are not erased (to erase them, use “Erase this device's records” on that device)|Remove, Cancel|
|Export a template with imported fonts|Imported fonts will be put in the `.nrsdtpl`. Make sure the font license allows redistribution (Chapter 4, 8.3 “Passing on (export and import)”. 2026-12-10)|Export with fonts, Export without fonts, Cancel|
|Include the Originals in the first backup (the first backup to a location that holds Originals, that is, external storage or another device, when there is at least one Original. 2026-12-12)|Includes the Originals (N photos, about M GB). The first time takes a while. They are not included in Cloud sync folders (Chapter 8, 5.5 “Backup locations and automatic backups”)|Include, Do not include|
|Send a template with imported fonts to a verified counterparty (2026-12-13)|Same as when exporting a template (Chapter 4, 8.3 “Passing on (export and import)”)|Send with fonts, Send without fonts, Cancel|
|Import a font (added to this table on 2026-12-13)|The user checks the font's terms of use (license); the app does not check them (Chapter 4, 6.4 “Imported fonts”)|Checked, Cancel|
|Delete a successor copy (added to this table on 2026-12-13)|Deletes this successor copy. Backup files are not deleted. Close the successor window before deleting it (Chapter 8, 5.3 “How it is restored (import)”)|Delete, Cancel|
|Confirm with the OS password (environments without an OS user-verification mechanism; added to this table on 2026-12-13)|Confirms the user with the OS user's password before the operation. The password is not kept in the app (Chapter 2, 7.4 “Authentication when using the app”)|Confirm, Cancel|

- The default button of a confirmation dialog is never the irreversible side (so that pressing Enter does not erase).

### 3.7 List of notices

|Notice|Where shown|When shown|
|---|---|---|
|Backup locations unreachable|Top of Home, G-21“Notifications”|When no location has been reachable for 7 days (Chapter 8, 5.5 “Backup locations and automatic backups”)|
|Pending timestamps|Top of Home|When there are deferred ones (Chapter 1, 7.9 “Offline export and later timestamps”)|
|Remaking the personal root|G-21“Notifications”, a dialog at start (after 20 years)|19 years after the personal root was made (guidance to remake within a year) and 20 years (C2PA signing stops and remaking is required) (Chapter 2, 3.4 “Expiry and input errors”, 8 “Handling Failures”)|
|The previous session did not end properly|Top of G-07“Home”|At start, when the previous session was not closed properly (Chapter 4, 11.5 “After abnormal termination”)|
|The template has a new version|Left of G-09“Export: Batch Application”, top of G-25“Image Editing” (edit-the-work-session state)|When the original version of the template copied by the work session has gone up (Chapter 4, 8.2 “Versions”)|
|Reference information update|G-21“Notifications”|When a new version has been obtained|
|Extension record arrived|G-21“Notifications” and the top of the screen|When a record from the browser extension is received and checked (stays until the User registers with that record or marks it read; Chapter 6, 2.2.2. 2026-12-11)|
|Extension record could not be received|Top of the screen (numbered)|When the location is outside the accepted ones or the check of the record fails (opening it lets the User choose the record file in G-14“Register a Repost”; Chapter 6, 2.2.2. 2026-12-11)|
|Reference information correction|G-21“Notifications” (one line in the same form as the content of app updates), G-12“Works”|When a version carrying the correction mark has been obtained. The list of affected sales and a single button “Make corrected-version Enclosed Documents” (Chapter 5, 2.4)|
|Procedural deadline|G-21“Notifications”, OS notification, G-16“Case Details”|3 days before the deadline and on the day (Chapter 7, 6.3). Those missed while not running are shown at the next start|
|Vulnerability advisory for components|G-21“Notifications”, G-23“About This App”|When a VEX of CSAF 2.0 has come in the reference information package (affected, not affected, fixed version; Chapter 11, 5.3)|
|Anomaly detection and crash report|A dialog at the next start|If there is a report (Chapter 1, 10.3 “Errors”), show “See the contents”, “Send (attach to an e-mail)”, and “Do not send” (9)|
|App update|G-21“Notifications” and the top of the screen|When an update is ready (replaced on closing or with “Restart now to update”; Chapter 9, 4.1 “Flow and states”)|
|Changes of the app update|G-21“Notifications”|At the first start of a new version (newer than the version that last started; step 6 of Chapter 9, 4.1). Shows the previous and new versions and the summary of that version's changes (in the User's language; Added, Changed, Fixed and Security of that version's section of the CHANGELOG.md built into the app; Chapter 9, 6.4) (2026-12-14)|
|Reference information is old|G-21“Notifications”. More than 30 days after expiry, also at the top of G-17“Action Guide”|When the reference information package has expired (Chapter 8, 3.4 “Reference information package”)|
|Unsupported CPU|A dialog at start (before opening the app's screens)|When the CPU does not support x86-64-v2. Shows “The CPU of this PC is not supported” and the conditions of supported machines (Chapter 11, 3.1 “Minimum supported OS versions”), then exits|
|Recommending OS encryption|G-01“Welcome”|First run only (Chapter 8, DD-8-7“Encryption of records is left to full-disk encryption of the OS”)|
|Changes to the terms|G-02“Consent” at start|The first start after the effective date|
|Low free space|Notice bar|Free space under 1 GB (Chapter 8, 6.1 “Guide to device capacity”)|
|Save failure|The save state at the top of the screen and a notice bar|When saving a work session or template draft fails (Chapter 4, 11.3 “How saving works”). Always shown regardless of the setting that turns off the save state display (10)|
|Record chain broken|Notice bar, G-16“Case Details”|When the background chain verification after startup finds a row whose digital signature does not match (Chapter 8, 4 “Integrity”. STO-001)|
|Records that cannot be checked with your own key|Notice bar|When there are rows that cannot be checked with your current and past personal roots. Rows of a key recreated on another device are resolved by taking in the identity through device-to-device synchronization (Chapter 8, 4 “Integrity” and 5.4 “Device-to-device synchronization”. STO-017)|
|Aligning signature information|Notice bar|When, in device-to-device synchronization, the signature information or a recreated key of another device was taken in, when both devices changed separately, or when it was not taken in (Chapter 8, 5.4 “Device-to-device synchronization”. AUT-013, AUT-014)|
|A contact recreated their key|Notice bar|When a confirmed contact recreates their key and the safety number changes (Chapter 2, 5.5 “Adding contacts (handover of documents)”)|
|A received document was not taken in|Notice bar|When a document received directly from a confirmed contact did not pass the check (Chapter 2, 5.4 “Checking documents”. AUT-008, SYN-006)|
|A template arrived from a confirmed contact|G-21“Notifications” and the notice bar|When a template (`.nrsdtpl`) sent directly by a confirmed contact is received. Opening it makes G-25“Image Editing” take it in through the import checks. It stays until taken in or marked as read (Chapter 4, 8.3 “Passing on (export and import)”, Chapter 13, H-50. 2026-12-13)|
|Authorization renewal|Notice bar, G-18“Authorizations and Joint Rights”|When there is an authorization within 30 days of its end (Chapter 2, 5.1 “Authorization”)|
|Evidence file missing|Notice bar, G-16“Case Details” (a mark on each missing evidence row)|When the background check after startup finds that the evidence file of a case that has not been withdrawn is missing (Chapter 6, 7 “Corrections”. CAS-005)|
|Evidence of a withdrawn case left behind|Notice bar (when withdrawing), G-21“Notifications” (while it remains)|When the evidence folder of a withdrawn case could not be moved to the OS trash, both at withdrawal and in the clean-up after sync or startup. Shows the location left and asks the user to delete it by hand (Chapter 6, 7. 2026-12-13)|
|Original not found at its location|Notice bar|When the background check of originals after startup finds no original at the recorded location (Chapter 2, 4.2 “Original”)|
|Reference information notice|G-21“Notifications” (title and body)|When the `notices.json` of the reference information package has a row within its period (Chapter 8, 3.4 “Reference information package”)|
|Reference information not used|Notice bar|When the fetched reference information package did not pass verification (Chapter 8, 3.4 “Reference information package”. REF-002, REF-003, REF-005, REF-010, REF-011). Not shown when the TUF timestamp fetched from the network has expired (REF-009), which is treated as a download failure (row 5 of the table in Chapter 8, 3.4)|
|Backup check failed|Notice bar|When the restore check after an automatic backup did not pass (Chapter 8, 5.5 “Backup locations and automatic backups”)|
|No space for the backup check|Notice bar|When the monthly restore check in Chapter 8, 5.5 was not run because the temporary location lacked free space. It shows that the check did not run and the space needed (twice the size of the backup), and asks the user to free up space (the backup-check-failed bar is not shown)|
|Restored from a backup|Notice bar|When records were restored from a backup (Chapter 8, 5.3 “How it is restored (import)”)|
|Export failure|Notice bar, G-11“Export: Run and Results”|When some photos failed to export, and when writing at the end of the export (the index and the files to hand out) failed (Chapter 3, 9 “Batch Processing”)|
|Clock record version is newer|Notice bar|When the clock record was written by a newer version than this app (Chapter 1, 8.3 “Formats and versions”, Chapter 9, 4.1 “Flow and states”)|
|Bundled model check failed|Notice bar|When the bundled models do not pass the check at startup (Chapter 3, 5 “Invisible Watermark”)|
|Update being prepared, download waiting|G-21“Notifications”|While the update's distributable is being downloaded (“Preparing the update”), and when it cannot be downloaded because of a metered connection, a lack of free space, or an unreachable public page (Chapter 9, 4.1 “Flow and states”, step 2. UPD-001)|
|Update download or verification failed|Notice bar, G-21“Notifications”|When the download failed three times in a row at every source (with guidance to reinstall by hand), and when the update did not pass verification (Chapter 9, 4.1 “Flow and states”, steps 2 and 3. UPD-002, UPD-003)|
|Location where updates cannot be installed|Notice bar (at start), G-21“Notifications”|On macOS, when the app is started from a location mounted read-only (inside a disk image, or the App Translocation location). Updates are not checked, and the User is told to move the app to the Applications folder and start it again (Chapter 9, 2.1 “Distributables per OS”. UPD-011)|
|Unreadable records set aside|Notice bar, G-21“Notifications”|When an unreadable record is moved aside to `<name>.bad` (the count and the name of the first record; it can be restored from a backup. Chapter 1, 8.3 “Formats and versions”. STO-002)|
|Update at startup failed|Notice bar|When replacing with the update at startup failed and the app runs at the current version (Chapter 9, 4.1 “Flow and states”)|
|Work session opened from a version backup|Top of G-09“Export: Batch Application”|When the work session file could not be read and it was opened from a version backup (Chapter 4, 11.4 “Version backups”)|
|Photo not at its recorded location|Top of G-09“Export: Batch Application”|When opening a work session and a photo is not at its recorded location. Shows locate, search a folder and remove from the work session (Chapter 4, 11.6 “Replacing or moving photos”)|
|Work session opened read-only|Top of G-09“Export: Batch Application” and G-25“Image Editing”|When another window or process is using the work session (Chapter 4, 11.7 “Opening at the same time”)|
|Completion of long processing|OS notification|Completion of export and backups (8)|

- Destinations of “Open” on a notice bar (2.6): a failed backup check goes to G-05, originals that cannot be found go to G-12 (opened narrowed to works whose original has a problem), missing evidence files, a broken chain of records and unreadable records set aside go to G-06 (the text guides restoring from a backup), records that cannot be verified with one’s own key go to the device-connection part of G-20, signing information changed separately on different devices goes to G-03, a key re-created on another device that was taken in goes to G-19, a peer’s re-created key goes to G-18, and extension captures go to G-14. The same table is used for moving from a row in G-21 (low free space goes to G-15, a deadline goes to the case in G-16). Notices whose text has no operation on another screen (no free space for the backup check, failed check of the bundled models, clock record of a newer version, reference information not used, restored from a backup, document not taken in, failed update at startup, failed export) have no “Open”.
- The notice that originals cannot be found shows the number of works with a problem and how to fix it (choose a folder with “Search for originals” in G-12; Chapter 2, 4.2).
- For a failed update download (UPD-002; guidance to reinstall by hand), “Open” on the notice bar and on the row in G-21 opens, in the browser, the entrance page of the public page in the screen language (its “Download” section links to the README and the releases). An update that fails verification (UPD-003) does not ask for a reinstall, so it has no “Open”.

## 4. Mapping of Requirements to Screens

- For each requirement of Chapters 2 to 9, the User's operation and the screen where it is done are shown. Requirements with no User operation (internal processing, NRSD's work) are marked “—”, and anything that appears on screen (result displays, guidance) is shown.

|Requirement|User's operation / what appears on screen|Screen|
|---|---|---|
|R-2-1-1|Check the signer (content of the certificate)|G-13“Verify”|
|R-2-1-2|Notice of certificate validity, remaking, correcting input|G-19“Keys and Notice Code”, G-21“Notifications”|
|R-2-2-1|Post the notice code. Open the Notice account of an image's signer and match|G-04“Posting the Notice”, G-13“Verify”|
|R-2-2-2|— (the Original's fingerprint is recorded at export; visible in work details)|G-12“Works”|
|R-2-2-3|Re-post the notice code|G-04“Posting the Notice”, G-19“Keys and Notice Code”|
|R-2-3-1|See the clues side by side|G-24“Compare Clues”|
|R-2-3-2|Read the clues that can be shown for photos from before adoption|G-01“Welcome”, G-22“Help and Feedback”|
|R-2-3-3|See possible actions|G-24“Compare Clues”, G-17“Action Guide”|
|R-2-4-1|Input of information for C2PA signatures|G-02“Consent”, G-03“Signing Information”, G-04“Posting the Notice”|
|R-2-4-2|Create and import authorizations, create revocations|G-18“Authorizations and Joint Rights”|
|R-2-4-3|Create and import joint-rights documents|G-18“Authorizations and Joint Rights”|
|R-2-5-1|— (the range that goes into the certificate is shown in G-03“Signing Information”)|G-03“Signing Information”|
|R-2-5-2|— (no field for real names; 7)|All screens|
|R-2-5-3|See the history of changes of input|G-19“Keys and Notice Code”|
|R-2-6-1|OS user authentication at start. On Linux using the key file (Chapter 2, 7.5), the passphrase dialog at start (3.6) and the “passphrase-protected storage” setting in G-03“Signing Information”|OS screens, the dialog at start, G-03“Signing Information”|
|R-2-6-2|Remake keys and re-post the notice code|G-19“Keys and Notice Code”, G-04“Posting the Notice”|
|R-2-6-3|Create a backup and restore on another device. Link devices and sync records (Chapter 8, 5.4)|G-05“Create Backup”, G-06“Restore from Backup”, G-20“Settings” (devices)|
|R-3-1-1|Guidance on unsupported formats (converting HEIC and RAW)|G-08“Export: Photos and Purpose”, G-11“Export: Run and Results”|
|R-3-1-2|Notices about broken, huge, and already signed images|G-08“Export: Photos and Purpose”, G-11“Export: Run and Results”|
|R-3-2-1|— (fields not recorded; recorded fields are visible in work details)|G-12“Works”|
|R-3-2-2|— (the specification version is shown in G-23“About This App”)|G-23“About This App”|
|R-3-2-3|— (records of the Permitted Scope are visible in work details)|G-12“Works”|
|R-3-3-1|Timestamps of C2PA signatures are automatic (DigiCert, GlobalSign, FreeTSA in that order; Chapter 3, 4 “Trusted Timestamps”). Setting up accounts of paid TSAs for evidence, and choosing per case|G-20“Settings”, G-14“Register a Repost”, G-16“Case Details”|
|R-3-3-2|See the number of deferred timestamps and the results of later attachment|G-07“Home”, G-12“Works”|
|R-3-4-1|— (the watermark ID is visible in work details)|G-12“Works”|
|R-3-4-2|—|—|
|R-3-4-3|— (processing time is seen in the progress)|G-11“Export: Run and Results”|
|R-3-5-1|—|—|
|R-3-6-1|See, copy, and search identification numbers. Put them in the Visible Signature|G-09“Export: Batch Application”, G-11“Export: Run and Results”, G-12“Works”|
|R-3-6-2|See work data|G-12“Works”|
|R-3-7-1|—|—|
|R-3-7-2|Choose the purpose|G-08“Export: Photos and Purpose”|
|R-3-7-3|— (that the Original is not changed is stated in a word in G-08“Export: Photos and Purpose”)|G-08“Export: Photos and Purpose”|
|R-3-7-4|— (removal of shooting information is stated in a word in G-08“Export: Photos and Purpose”)|G-08“Export: Photos and Purpose”|
|R-3-8-1|Interrupt and resume, list of failures and remedies|G-11“Export: Run and Results”|
|R-3-8-2|See progress and results|G-11“Export: Run and Results”|
|R-3-9-1|Open the output folder|G-11“Export: Run and Results”|
|R-3-9-2|Check outputs|G-13“Verify”|
|R-3-9-3|Read how C2PA signatures remain per destination|G-11“Export: Run and Results”|
|R-4-1-1|Place elements (name, account, date, overlay, license notice, identification number)|G-25“Image Editing”|
|R-4-1-2|Change direction and color|G-25“Image Editing”, G-09“Export: Batch Application” (per-photo adjustment)|
|R-4-1-3|See the licenses of bundled fonts. When importing fonts, see that the conditions of use are for the User to check|G-23“About This App”, G-25“Image Editing”|
|R-4-1-4|Read cautions on imported assets|G-25“Image Editing”|
|R-4-1-5|Add layers, change order, hide, lock, change opacity|G-25“Image Editing”, G-09“Export: Batch Application” (per-photo visibility)|
|R-4-2-1|Save, choose, rename, copy, reorder, delete, extract, and import templates (to another device of one's own via sync (Chapter 8, 5.4) or backup files; to a counterparty via a `.nrsdtpl` file or direct delivery to a verified counterparty; Chapter 4, 8.3)|G-25“Image Editing”, G-09“Export: Batch Application” (choose)|
|R-4-2-2|Choose a default template|G-25“Image Editing”, G-09“Export: Batch Application”|
|R-4-3-1|See the results of auto-placement|G-09“Export: Batch Application”|
|R-4-3-2|Adjust photos that “need adjustment”|G-09“Export: Batch Application”|
|R-4-4-1|Adjust with the preview, undo|G-25“Image Editing”, G-09“Export: Batch Application”|
|R-4-4-2|— (non-destructive)|—|
|R-4-4-3|Stop midway, continue, recover after abnormal termination|G-07“Home” (work in progress), G-09“Export: Batch Application”, G-25“Image Editing”|
|R-4-5-1|Apply to a folder in batch and adjust per photo|G-08“Export: Photos and Purpose”, G-09“Export: Batch Application”|
|R-4-6-1|Choose size, compression, and color space for social media|G-08“Export: Photos and Purpose” (detailed settings), G-20“Settings” (defaults)|
|R-5-1-1|Choose the Permitted Scope (explanations and pictures)|G-10“Export: Permitted Scope”|
|R-5-1-2|See the Permitted Scope per work|G-12“Works”|
|R-5-1-3|Guidance that it cannot be changed after sale|G-10“Export: Permitted Scope”, G-12“Works”|
|R-5-2-1|Preview of the Enclosed Document|G-10“Export: Permitted Scope”|
|R-5-2-2|Check the Enclosed Document|G-13“Verify”|
|R-5-3-1|See the version of the Enclosed Document|G-10“Export: Permitted Scope”, G-12“Works”|
|R-5-3-2|Notice of reference information updates|G-21“Notifications”|
|R-5-4-1|Choose the countries of the Enclosed Document|G-10“Export: Permitted Scope”, G-20“Settings” (defaults)|
|R-5-5-1|Copy sample Notice texts|G-04“Posting the Notice”, G-20“Settings”|
|R-5-5-2|— (G-04“Posting the Notice” shows that the notice code is a clue for matching Entitlement)|G-04“Posting the Notice”|
|R-6-1-1|“Register”|G-14“Register a Repost”|
|R-6-1-2|Put in screenshots|G-14“Register a Repost”|
|R-6-1-3|— (recorded on the device with a record signature)|—|
|R-6-1-4|—|—|
|R-6-2-1|Fill in the evidence input fields|G-14“Register a Repost”|
|R-6-2-2|Display of fetch failures, cautions on saving|G-14“Register a Repost”|
|R-6-3-1|See whether there is a timestamp|G-16“Case Details”|
|R-6-3-2|Extract the evidence package|G-16“Case Details”|
|R-6-4-1|See the match level and candidates for what is violated|G-14“Register a Repost”, G-16“Case Details”|
|R-6-5-1|See the status, check the current status|G-15“Reposts (Case List)”, G-16“Case Details”|
|R-6-5-2|Record that a complaint was made|G-17“Action Guide”|
|R-6-6-1|Withdraw|G-16“Case Details”|
|R-6-6-2|See the matching result and guidance on responsibility before complaining|G-17“Action Guide”|
|R-6-7-1|See the list per reposting site and possible actions|G-15“Reposts (Case List)”|
|R-7-1-1|Choose a contact point|G-17“Action Guide”|
|R-7-1-2|Notice of reference information updates|G-21“Notifications”|
|R-7-2-1|See the model text in the original in the language of the contact point's country (with a reference translation in the screen language beside it; Chapter 7, 3.3 “Contents of the model texts”)|G-17“Action Guide”|
|R-7-2-2|Confirm the guidance on personal information|G-17“Action Guide”|
|R-7-3-1|Read references to each country's law|G-17“Action Guide”, G-22“Help and Feedback”|
|R-7-4-1|Read the procedure for identifying the operator|G-16“Case Details”, G-17“Action Guide”|
|R-7-4-2|Read the guidance for when the location is unknown|G-17“Action Guide”|
|R-7-5-1|See and extract the evidence to attach|G-17“Action Guide”, G-16“Case Details”|
|R-7-5-2|Commercial-use mark, the approach to joint action|G-15“Reposts (Case List)”, G-17“Action Guide”|
|R-7-6-1|See the line-drawing text and sources|G-16“Case Details”, G-17“Action Guide”|
|R-8-1-1|—|—|
|R-8-1-2|— (notice that reference information and updates failing verification are not used)|G-21“Notifications”|
|R-8-2-1|— (the data location can be seen in settings)|G-20“Settings”|
|R-8-2-2|— (that nothing leaves the device is shown in G-01“Welcome” and G-23“About This App”)|G-01“Welcome”, G-23“About This App”|
|R-8-4-1|Restore from a backup|G-06“Restore from Backup”|
|R-8-5-1|Notice of free space|G-21“Notifications”|
|R-8-5-2|— (connections in mainland China use the mirror automatically)|—|
|R-8-7-1|— (while GitHub is unavailable, obtained from the mirror)|—|
|R-9-1-1|— (installer screens are OS standard)|—|
|R-9-1-2|— (the uninstaller's question)|Uninstaller|
|R-9-2-1|See how to tell the official version|G-23“About This App”|
|R-9-2-2|—|—|
|R-9-3-1|Update notices|G-21“Notifications”|
|R-9-3-2|Notice of update failure|G-21“Notifications”|
|R-9-3-3|—|—|
|R-9-4-1|— (README)|—|
|R-9-5-1|See the list of licenses|G-23“About This App”|

- Count: of the 104 requirements of Chapters 2 to 9 of the Outline Design Document (the number after deleting four requirements on the private repository and accepting Users in Design Plan Edition 2), 91 have a User operation or screen display (including OS authentication screens and the uninstaller), and 13 have no screen (internal processing, NRSD's work, README). All requirements with operations exist on some screen.

## 5. Languages

- Texts are placed per language in ICU MessageFormat JSON (Chapter 11, DD-11-8“Internationalization uses message files”), and text is not hard-coded in screens. Keys are named `<screen>.<component>.<role>` (e.g., `g03.handle.label`, `g03.handle.help`, `common.button.cancel`, `err.STO-031.what`). Keys use only lowercase Latin letters and periods, and insertions within a sentence are ICU `{name}`. Plurals and gender are handled with MessageFormat. The keys of fixed texts composed by the core (the headings of `00_INDEX.txt`, the report and verification procedure documents, the emergency kit, and the headings of corrected-version Enclosed Documents; excluding `err.*` of Chapter 1, 10.3) are `core.<block name>.<name>` (e.g., `core.sign.index_heading`), placed in the same message files. Keys of texts the core chooses and returns to a screen (the words of a check result, the confirmation texts, warnings, attachments, and field headings of the guidance) take the same form (e.g., `core.guidance.confirm.subject`; 2026-12-10). Text that the core passes to an OS dialog (the reason for the identity check; Chapter 2, 7.4) uses the same form (`core.client.osauth.<name>`), and the message files are bundled in the distribution and read by the core at startup (2026-12-10).
- Switching languages: chosen in G-01“Welcome” and G-20“Settings”. The default is the OS language (ja, those beginning with zh, otherwise en). Switching takes effect without restarting.
- Glyph shapes: screen elements carry a `lang` attribute (BCP 47 (RFC 5646) language tags: ja, zh-Hans, en), and the per-language fonts (2.2) are applied. The notation of dates and numbers follows the regional data of Unicode CLDR (used by `Intl`). Strings entered by Users are displayed with the screen language's attribute.
- Dates, times, numbers: displayed with `Intl.DateTimeFormat` and `Intl.NumberFormat` according to the screen language and region. Recorded in UTC ISO 8601 (Chapter 1, 10.7 “Time”). Times related to evidence always show the time offset (e.g., UTC+9) beside them. Record time marks (“Verified”, “Estimated” and “Clock changed” of Chapter 1, 10.7) are shown as short words after the time, with an explanation (G-12, G-13, G-16, G-24; 2026-12-12). Calendar dates (deadlines, effective dates) are shown on that day without shifting by time zone (2026-12-12).
- Symbols: the separator between fields, the mark between a name and a value, and enclosing parentheses are also kept in the message files (ja “・” “：” “（）”, zh “·” “：” “（）”, en “·” “: ” “ ()”). Lists of values and ranges of numbers and dates are drawn with CLDR (`Intl.ListFormat`, `formatRange`) (2026-12-12).
- Consistent terms: a glossary (identification number, Permitted Scope, Enclosed Document, notice code, case, repost, etc.) is defined in three languages, and translators follow it. Translations are checked by NRSD (Chapter 11, DD-11-8“Internationalization uses message files”).
- Translations are exchanged in XLIFF 2.1 (OASIS). The source of the texts stays as ICU MessageFormat JSON; CI converts it to XLIFF to hand to translators and imports the returned XLIFF into JSON (CI checks that the round trip does not change the content; Chapter 11, DD-11-8“Internationalization uses message files”) (2026-10-01, NRSD's requirement).
- The screen language and the countries of the Enclosed Document are separate settings (Chapter 1, 10.8 “Languages and countries”). Even with the screen in English, the Japanese version of the Enclosed Document can be chosen.
- Text length: English is longer than Japanese, so it is checked that buttons and headings do not break at English lengths (included in the readability check; 2.4).

## 6. Guidance

### 6.1 First-run guidance

- The flow of G-01“Welcome”, G-02“Consent”, G-03“Signing Information”, G-04“Posting the Notice” (3.2). After input, creating a backup (G-05“Create Backup”) is recommended.
- G-01“Welcome” shows “This app does not collect your information. All records are kept in this PC. If you lose the PC, you lose the records too, so please create a backup”.
- Rights of the original works (Chapter 12, 6 “What Is Returned to the Screens”): G-01“Welcome” uses one screen, showing the following, and proceeds when “I understand” is pressed.
  - “What this app protects is the rights to the photos you took or appear in.”
  - “It does not handle the rights to the works on which the cosplay is based (characters, etc.). Please check your relationship with the rights holders of the original works yourself.”
- Consent to the Terms of Use (G-02“Consent”): the full text is shown with scrolling; consent is possible without reading to the end, but the key points (five lines) are shown above the full text. The only input asked for is the handle name, role, and Notice accounts of the signing information (G-03“Signing Information”). No e-mail or other registration is asked for.
- Posting the Notice (G-04“Posting the Notice”): a copy button for the notice code, three levels of sample texts (short, medium, long; including the explanation that the C2PA mark is not a label of AI generation; Chapter 5, 6.1 “Levels of sample text”), and procedure images for each platform: X, Instagram, Weibo, Xiaohongshu. How to substitute a pinned post is also shown (Chapter 2, 2.2 “Limits of the places where notice codes are posted”). It is shown that keeping the notice code posted is the clue by which people who see the images can match.
- Guidance on first-time warnings such as SmartScreen (including macOS “Open Anyway” for unsigned versions) concerns the time before the app starts, so it is placed in the README (Chapter 9, 2 “Installation”, 5 “Download Routes”).

### 6.2 Legal guidance

- As in the table of Chapter 12, 6 “What Is Returned to the Screens”. At the very bottom of G-16“Case Details” and G-17“Action Guide”, the text “This is not legal advice” is always shown. G-17“Action Guide” does not display model texts until the guidance on personal information has been confirmed.

### 6.3 Errors and help

- Example of the error form (DD-10-8“Error displays follow a uniform pattern”):

|Item|Example (not enough free space in the middle of export)|
|---|---|
|What happened|There was not enough free space at the save location, and export stopped at the 12th photo.|
|Are the Original and records safe|Your original photos have not been changed. The 11 completed can be used as they are.|
|What to do next|Free up space and press “Continue”. You can also change the save location.|
|Code|STO-031|

- Error codes take the form of Chapter 1, 10.3 “Errors” (three letters of category and three digits; e.g., `STO-031`), and the list is placed in the developer-side documents (sent with feedback). Technical details (exception strings) are written only in the operation log and not shown on screen.
- A failure reaches the screen in the on-the-wire form of Chapter 1, 10.3 (number and insertion values), and the screen builds the four fields above from it (2026-10-11).
- If a failure relates to the connection, what can be done offline is shown (export can continue, registration can be recorded, and fetching and timestamps can be done later) (Chapter 1, 7.9 “Offline export and later timestamps”).
- Help: from each screen's “?”, the explanation of that screen (short text and images) is opened. Help text has three languages by the same mechanism as the screen texts and is updated with the app version. Content that changes easily, such as contact points and laws, is placed not in help but in the reference information (Chapter 7, DD-7-3“NRSD maintains contact points, texts, and references as reference information”).
- Maintaining help: in a version that changes a screen, that screen's help is fixed in the same version (included in the checklist of the release procedure; Chapter 9, 6.1 “Procedure”).

## 7. Considerations in Display

|Information|Handling|
|---|---|
|Real names|No input field. The name field of complaint model texts is entered only within G-17“Action Guide” and not saved (Chapter 7, 3.1 “Kinds of model text”)|
|Signing keys|Not shown on screen. They leave the device only inside backups encrypted with a passphrase (Chapter 2, 7.1 “Generation and storage”)|
|Backup passphrase|The input field is masked. Not saved|
|Public key fingerprints and notice code|Public information, displayed (G-04“Posting the Notice”, G-19“Keys and Notice Code”, G-23“About This App”)|
|Content of reposted pages|What is fetched is not rendered (Chapter 6, DD-6-1“Repost pages are fetched without running scripts”). Screenshots (taken by the User) are displayed reduced|

- Assuming situations where the screen is shown to others (streaming, screen sharing), G-20“Settings” has a “display consideration” toggle (hiding Notice accounts and case URLs).

## 8. OS Integration

- DD-10-5“No OS integration; drag and drop is used instead”. No right-click menus, file associations, or resident presence (notification area icons). The URL scheme registered with the OS (Chapter 1, 10.10) is only the app's own one (receiving from the browser extension) and does not fall under the three that DD-10-5 rejects.
- Drag and drop onto the window: dropping photos and folders on G-07“Home” or G-08“Export: Photos and Purpose” starts the export flow, on G-13“Verify” verifies, on G-06“Restore from Backup” restores from a backup, and on G-14“Register a Repost” puts them in the reposted image and screenshot fields.
- OS notifications: OS notifications are used only for the completion of long processing (export, backups) and for procedural deadlines (3.7; 3 days before the deadline and on the day; Chapter 7, 6.3) (Tauri's notification feature) (aligned with 3.7 on 2026-10-01).

## 9. Feedback Channel

- “Send feedback” in G-22“Help and Feedback”: enter the kind (does not work / hard to understand / error in contact points or sample texts / other), body, and choice of information to attach (app version, OS, recent error codes; included by default; photos, records, and personal information are not attached).
- Before sending, the sentence “All NRSD receives is this e-mail (e-mail address, body, attached information). It is used only for replying and improvement” and guidance to the Privacy Policy are shown (Chapter 12, 5 “Privacy Policy”).
- Reports of anomaly detection and of the app crashing (the crash report of Chapter 1, 10.3 “Errors”) are asked about at the next start with “Send a report?”, showing “See the contents”, “Send (attach to an e-mail)”, and “Do not send”. Nothing is sent automatically (DD-10-6“Feedback is sent by the User from their own e-mail”) (2026-10-01, NRSD's requirement).
- The app composes the text and shows “Open in e-mail software” (mailto) or “Copy text and address”. The mailto URL is up to 2,000 characters (within the 2,083-character limit of Windows `ShellExecute`), and for texts exceeding this only “Copy” is shown. The one who sends is the User, and the app does not send automatically (DD-10-6“Feedback is sent by the User from their own e-mail”).
- NRSD replies to e-mails received. Guide for acknowledgment: reply within 7 days (initial value). User information is not used other than the e-mail address received for replying (Chapter 12, 5 “Privacy Policy”).

## 10. Settings

|Section|Item|Default|
|---|---|---|
|Display|Screen language|OS language (5)|
|Display|Light / dark mode|Follow the OS|
|Display|Text size|Standard (small, standard, large, extra large, maximum; 2.5)|
|Display|Reduce motion|Follow the OS|
|Display|Display consideration (hide Notice accounts and case URLs)|Off|
|Display|Notice bar (when off, notices are kept only in G-21 “Notifications”; a failed save and low free space are shown even when off; 2.6; 2026-12-15)|On|
|Display|Window size and position (per device; tauri-plugin-window-state)|Previous values|
|Export|Default output folder|Next to the photo folder|
|Export|Default export preset for social media. Presets made with “Decide myself” are saved with names in `export.presets` and listed|X (2048 on the long side, JPEG 92, sRGB; Chapter 4, 14.1 “Export presets”)|
|Export|Default template|The last used template (at first, “Name only” of Chapter 4, 8.4 “Default templates”)|
|Export|Whether to add the identification number to file names for social media (Chapter 3, 7.1 “Identification number”; can be changed per work session in G-08, and the changed value becomes the next default)|Add|
|Export|Whether to keep the shooting date and time, and whether to keep the camera and lens model names (two switches; the items the user can turn off under Chapter 3, 8.4 “Removal of shooting information”; other shooting information is always removed as that section says; the one-line note in G-08 points to this setting; 2026-12-13)|Keep both|
|Editing|Number of undo steps|200 (50 to 1,000; Chapter 4, 10.4 “Number of steps and memory”)|
|Editing|Automatic saving|Always on (cannot be turned off; Chapter 4, 11.3 “How saving works”). Only the save state display can be toggled. Save failure notices are shown even if the display is turned off (3.7)|
|Editing|Recently used colors (how colors are chosen in Chapter 4, 3.2 “Formatting”)|Up to 8|
|Signing information|The mark of whether the Notice was posted (the optional check in G-04“Posting the Notice”; the app does not check whether it was posted)|None|
|Export|Default for AI training|Not allowed (A3 of Chapter 5 “Rights Documents”)|
|Export|Timestamps of C2PA signatures|Automatic (free TSAs; Chapter 3, 4 “Trusted Timestamps”; not chosen)|
|Registration|Accounts of paid TSAs for evidence (Japanese accredited providers, Chinese trusted timestamps; Chapter 6, 3.2 “Trusted timestamps”; the URL, user name, and passphrase are kept not in `settings.json` but in the OS keystore as `tsa-<provider number>`; Chapter 3, 4, Chapter 2, 7.5)|None (if set, can be chosen per case)|
|Registration|Extension save location (where records of the browser extension “Keep evidence” are picked up; the app looks directly in it and in `c2pa4cosplayer/` under it; Chapter 6, 2.2.2. 2026-12-11)|`c2pa4cosplayer/` under the User's Downloads|
|Rights Documents|Countries of the Enclosed Document|None (the User chooses purchasers' common nationalities; Chapter 5, 5 “Countries”)|
|Rights Documents|Default Permitted Scope|P1 (checked every time in G-10“Export: Permitted Scope”)|
|Rights Documents|Sample Notice texts|Copies of the three levels (same as G-04“Posting the Notice”)|
|Signing information|Handle name, role, Notice accounts|Can be changed (the signing certificate is remade; its validity is the same as the personal root's; Chapter 2, 3.4 “Expiry and input errors”)|
|Terms of Use|Consent status, and agreeing or withdrawing consent (Chapter 12, DD-12-3“Consent gates only the fetching of reference information”)|The choice at the first G-02“Consent”|
|Signing information|Authorizations and joint rights, keys and notice code|To G-18“Authorizations and Joint Rights”, G-19“Keys and Notice Code”|
|Updates|Do not download update distributables on metered or data-saver connections (connection judgment in Chapter 1, 4.2 “Communication with the outside”)|On|
|Data|“Backup”: locations (several; external storage, the Cloud sync folder, another device), automatic every hour and on closing (cannot be turned off), printing the emergency kit, whether to include the Originals, “Back up now” (Chapter 8, 5.5)|Decided at first run|
|Data|The public key of the recovery key and the passphrase-wrapped private key (independent of the device; made when the backup location is first decided, and the private key is placed in each device's OS key store and in the printed emergency kit; “Remake the recovery key” shows that old backups open only with the old emergency kit, has the User choose a new passphrase, makes the key, and goes straight on to printing the emergency kit; Chapter 8, 5.1)|Made at first run|
|Data|“Devices” (Chapter 8, 5.4 “Device-to-device synchronization”; the list shows the name, the time of the last sync, and “Remove this device”)|—|
|Data|Portable kit (the app and reference information to USB), importing reference information and updates from files (Chapter 9, 5, 4.5)|—|
|Data|“Open the data folder” (opens the app data location of Chapter 8, 2.1 “Arrangement” in the OS file manager), “Open the log folder” (Chapter 1, 10.4 “Operation log”)|—|
|Reference information|Exchange reference information with one's other devices and verified counterparties (Chapter 8, 3.4). Use relays for direct connections (when off, only the same network and the Cloud sync folder)|On|
|Signing information|OS user verification before signing, documents, importing backups, and erasing records (Touch ID, Windows Hello, the OS password on Linux; Chapter 2, 7.4)|On|
|Data|Erase this device's records (including signing keys; typing a confirmation word is required; Chapter 9, 2.3 “Procedure for “Erase this device's records””)|—|
|Updates|Obtaining updates (cannot be turned off; replaced on closing or with “Restart now to update”; Chapter 9, 4.1 “Flow and states”)|Replace on closing|

- Saving: settings are placed as `settings.json` (with a `schema` version) in the OS's per-user app data location. Keys are written as the section and item of this table in lowercase `section.item` (e.g., `export.default_preset`, `rights.default_scope`; device-specific items take the prefix below, as in `device.display.language`, `device.backup.destinations`, `device.sync.use_relay`; the examples were aligned with the rule on 2026-10-02). Items independent of the device (the User's choices other than the screen language: the default export preset and template, the Permitted Scope, the countries of the Enclosed Document, the number of undo steps, the default for AI training, the save state display, the public key of the recovery key, and the read state of notifications (the notification number and the date/time read; the same as Feedly and Apple News aligning read state across devices)) take the newer of the values that came from another device or a backup. Items per device (locations, display, whether there is a key passphrase, use of relays, the list of devices, TSA accounts) keep the current device's values, and their keys carry the prefix `device.`. Signing keys are not put in settings (OS keystore). Templates are included in backups and can be used on another device (R-4-2-1, Chapter 4, 8.3 “Passing on (export and import)”).

## 11. Mapping to Requirements

|Requirement number (text in the Outline Design Document)|Sections in this chapter|
|---|---|
|R-10-1-1|1 “List of Design Decisions” (DD-10-1“The look is pale colors, rounded shapes, and one guide character”, DD-10-2“Design is done and judged by NRSD's Lead Developer”), 2.1 “Direction (rough proposal)”, 2.4 “Judgment”|
|R-10-1-2|1 “List of Design Decisions” (DD-10-4“Readability is judged against all WCAG 2.2 success criteria”), 2.2 “Fonts”, 2.3 “Colors”, 2.7 “Readability definition (WCAG 2.2)”|
|R-10-2-1|3 “Screen Structure”, 4 “Mapping of Requirements to Screens”|
|R-10-3-1|1 “List of Design Decisions” (DD-10-7“Screen languages are Japanese, Chinese (Simplified), and English”), 5 “Languages”|
|R-10-3-2|1 “List of Design Decisions” (DD-10-7“Screen languages are Japanese, Chinese (Simplified), and English”), 5 “Languages”|
|R-10-4-1|6 “Guidance”|
|R-10-4-2|6 “Guidance”|
|R-10-4-3|6 “Guidance”|
|R-10-5-1|7 “Considerations in Display”|
|R-10-6-1|1 “List of Design Decisions” (DD-10-5“No OS integration; drag and drop is used instead”), 8 “OS Integration”|
|R-10-7-1|1 “List of Design Decisions” (DD-10-6“Feedback is sent by the User from their own e-mail”), 9 “Feedback Channel”|
|R-10-8-1|10 “Settings”|

## 12. Gaps Declared in This Chapter

- The gaps of this chapter follow the table in Chapter 13, 4.1 “Gaps in the mechanism” (the rows whose chapter column is this chapter; with why they cannot be closed, the extent addressed, the remaining risks, and who bears them) (not reproduced in this chapter).

## 13. Corrections to Other Chapters and the Outline Design Document

- Add to the Outline Design Document requirement R-10-2-1 that its correspondence is shown in the table of 4 “Mapping of Requirements to Screens” of this chapter.
- In line with Design Plan Edition 2, the first-run screens (G-02“Consent”, G-03“Signing Information”, G-04“Posting the Notice”, G-05“Create Backup”, G-06“Restore from Backup”), the key screen (G-19“Keys and Notice Code”), the feedback channel (9), and clue comparison (G-24“Compare Clues”) were revised.
