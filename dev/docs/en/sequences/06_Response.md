# S-06 Response guidance (G-17)

Origin: Chapter 7, 3.1–3.4, 5, 6.1, 6.3, and 7; Chapter 6, 6.1; Chapter 12, 3.2; Chapter 10, G-17.

```mermaid
sequenceDiagram
  participant UI as ui
  participant AC as app-client
  participant GD as core-guidance
  participant CS as core-case
  participant RF as core-ref
  participant ST as core-store
  participant OS
  UI->>AC: guidance_options(case_id | None, standing = None) (B-287; steps, standing choices, the level when the match is weak)
  AC->>RF: Store::current() (B-221; platforms, templates, laws, deadlines, holidays)
  AC->>CS: Cases::case(id) (B-184; whois, match, violations)
  AC->>GD: OperatorSteps::operator_steps(whois) (B-204; Chapter 7, 5; empty if not looked up), weak_match(level)
  Note over UI: 3 choose the standing (copyright holder, depicted person, representative)
  UI->>AC: guidance_options(case_id, standing) (B-287; 1 to 2)
  AC->>GD: Venues::options(case, platforms, whois, standing) (B-200; narrowed to the kind of contact point for the standing, Article 22 contact points first)
  UI->>AC: guidance_draft(case, venue, standing, consented = false) (B-287; when a contact point is chosen)
  AC->>GD: Drafter::consent(venue, standing) (the per-country texts of 3.2, 3.2.1 and 3.2.2 and the confirmation for the standing; returned before the checks)
  UI->>AC: guidance_draft(case, venue, standing, user_fields, consented = true) (B-287; 4 to 6)
  AC->>GD: Drafter::draft(case, venue, standing, user_fields) (B-201; filled in the language sent, translated in the screen language)
  GD->>GD: templates(kind, lang), then fills the fields (URL, identification number, registration date/time, and match from the case record), then the reference translation, then warnings
  AC-->>UI: Draft (original, translation, warnings, blank fields)
  UI->>AC: open_url(the contact point's form) / open_mailto(recipient, text) (B-293, B-336)
  Note over UI: 7 after sending
  UI->>AC: record_filing(case, venue, method, sent_at, receipt_no, standing, filing_copy) (B-287)
  AC->>GD: Venues::options(case, platforms, whois, standing) (a contact point not among the candidates is refused)
  AC->>CS: Status::append_status(id, filed (with the copy of the contact point venue_info), filing_copy) (B-186; the copy, already [REDACTED], goes to filings/)
  CS->>ST: Chain::append(status, filed)
  AC->>GD: Deadlines::events(case, platforms, local_date), then Deadlines::deadlines(events, rules, holidays) (B-202)
  AC-->>UI: deadlines ("N days to the deadline" in G-16, "Add to calendar")
  UI->>AC: references(country) (B-287), then GD LawRefs::references / further_steps (B-203; Chapter 12, 3.2 is the registration rows of laws.json)
  Note over UI: the permanent text "This is not legal advice" (Chapter 7, 7)
  AC->>OS: notify (3 days before and on the day; S-07f)
```

## Gaps (found later and fixed)
- Who does the `[REDACTED]` processing of the copy of the complaint (Chapter 6, 6.1): the one that knows the User's fields is core-guidance (`Draft.user_fields`), and saving is core-case, so `Drafter::draft` also returns a “text for the copy” (a version with the User's fields replaced by `[REDACTED]`), and app-client passes it to `append_status` as `filing_copy`. `redacted_copy: String` was added to `Draft` in core-guidance.md.
- Recording the provider's response (`response`), removal, and reposting calls `append_status` directly from G-16 (not through G-17). The commands of B-286 in app-client.md lacked `record_status(id, kind, fields)`, so it was added (`record_filing` is for G-17, `record_status` for G-16).
- 2026-12-10 (the core-guidance pass): app-client was guessing the country of the deadline triggers, so the complaint row now holds a copy of the contact point at the time of the complaint, and core-guidance's `Deadlines::events` makes the triggers. A response row holds the contact point (which complaint it answers) (Chapter 6, 6.1; Chapter 7, 6.3). The confirmation texts are returned before the checks (Chapter 7, 3.2).
