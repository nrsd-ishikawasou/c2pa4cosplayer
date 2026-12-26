---
title: What c2pa4cosplayer is
---
c2pa4cosplayer is an application for Windows, macOS and Linux with which cosplay photographers and cosplayers sign their photographs with C2PA, an invisible watermark and an identification number entirely on their own computer, state the permitted scope to the recipient with enclosed documents, and, when a repost is found, preserve evidence and get guidance on what can be done. NRSD (Nagareyama Software Development Co., Ltd.) publishes it under Apache-2.0. There is no fee.

## Download

The only official sources are the three listed in the repository README: GitHub Releases, NRSD's Hong Kong mirror listed in the README, and Flathub. Copies distributed anywhere else are not official. The SHA-256 of each package and how to tell an official build (the provenance and release attestations, and for signed builds the code-signing issuer name) are in the README.

- [README (English section)](https://github.com/nrsd-ishikawasou/c2pa4cosplayer#english)
- [Releases](https://github.com/nrsd-ishikawasou/c2pa4cosplayer/releases)

## How to check who signed a photo

1. Open the image on the [Verify page](/en/verify). The page reads the image inside your browser only and shows, from the certificate chain of the C2PA signature, the signer's handle name, notice accounts and the expected notice code. The app's Verify screen shows the same.
2. Open the notice account (URL) and look with your own eyes whether the profile or a pinned post shows the same notice code.
3. If it does, that is a clue that the owner of the account holds this signing key. If not, it is no clue. Neither the page nor the app judges match or mismatch.

## On this site

- [Verify](/en/verify): check an image and its enclosed documents locally
- [Rights by country](/en/rights/): the summaries and sources of national law that the enclosed documents point to
- [Terms and policies](/en/terms/): terms of use and privacy policy, including past versions
- [Accessibility](/en/accessibility): conformance per WCAG 2.2 success criterion (OpenACR)
- [Security policy](/en/security): how to report, component vulnerability advisories (VEX), Scorecard
- [Outages and notices](/en/notices)
- [Extension privacy](/en/extension-privacy): privacy policy of the browser extension "Keep evidence"
- [Schema and test vectors](/schema/): the JSON Schema of every record and the test vectors for the notice code and the enclosed documents, so that experts can verify without this system
- [ODRL vocabulary](/ns/odrl/): definitions of the `nrsd:` terms used in `00_RIGHTS.json`

## Position

- This system does not deal with the rights of the original works that cosplay is based on.
- The guidance is not legal advice. NRSD is not a law firm and does not guarantee any judgement.
- NRSD collects no user information. All records stay on the user's computer. The only thing that reaches NRSD is a feedback e-mail the user sends by themself.
