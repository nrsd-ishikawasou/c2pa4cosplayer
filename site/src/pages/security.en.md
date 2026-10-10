---
title: Vulnerability reporting policy
---
## How to report

Do not post vulnerabilities in public (Issues, Discussions, social media). Send them privately through "Report a vulnerability" on the repository's Security tab (private vulnerability reporting) or by e-mail to the `Contact` in [`/.well-known/security.txt`](/.well-known/security.txt). Please include the affected app version and OS, steps to reproduce and, if known, the impact. Do not attach photos, records or your personal information.

## What NRSD does

- Acknowledges receipt within 7 days (the target in chapter 1, 18.1).
- Does not disclose the issue until a fixed version is released (disclosure together with the fix).
- Ships every fix as a new version; old versions are not patched individually. A version with a defect that damages user records or with a vulnerability is stopped from signing and registering through the "minimum version" in the reference information, which asks users to update (chapter 9, 4.2).
- Publishes the impact of vulnerabilities in bundled components as VEX (OASIS CSAF 2.0) below, linked to the SBOM, and also through the reference information and the app's Notices screen (chapter 11, 5.3).

## Key incidents

If the update signing key, the reference-information signing key or a TUF role key is compromised, this page and the Notices announce the time of the incident, the impact (which updates and reference information to distrust) and what users should do (reinstall from the README) (chapter 1, 18.3).
