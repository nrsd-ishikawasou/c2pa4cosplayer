---
title: Privacy policy of the browser extension "Keep evidence"
---
The extension "Keep evidence" (Chromium browsers and Firefox; id `capture@c2pa4cosplayer.nrsd.jp`) lets users of c2pa4cosplayer, the application published by NRSD, keep evidence of a reposted page on their own computer.

## Information collected

The extension handles only the content of the page shown when the user presses the button (HTML, images and a screenshot) and that page's URL and title. It saves them as a file on the user's computer and hands the file to the app on the same computer (see "What the file contains" and "Hand-over to the app" below). The extension stores' declarations ("Website content" and "Web history" in the Chrome Web Store, "Website content" and "Browsing activity" in Firefox) describe this handling. The extension sends nothing to any server of NRSD or of any third party (NRSD operates none). Nothing is sent for analytics or advertising. Its only network requests are those that fetch the images of the page being saved, which go to that page's site (see "What is sent to the site" below).

## What the file contains

Only when the user presses the button, the extension packs the following about the tab shown at that moment into one file (`.wacz`, a web archive) and saves it on the user's computer through the browser's download function.

- The page URL, title and time
- An image of the whole page
- A copy of the displayed HTML and the images shown on the page
- Browser name and version, extension version, screen size

On pages that require login, what the user sees in their logged-in state is saved as is. The file exists only on the user's computer; the user imports it into the app as evidence. The extension does not transmit the file.

## What is sent to the site

The requests that fetch the page's images are the same requests the page itself makes; the extension adds nothing. The extension does not identify itself as this system and sends nothing to the site.

## Permissions and why

- `activeTab`: to read only the tab in which the button was pressed
- `scripting`: to collect the HTML and images inside that tab
- `downloads`: to save the file and hand its location to the app. When a download finishes, the extension asks the browser only for files that match its own naming pattern, so it never receives the records of other downloads

It has no `host_permissions` and no `storage`.

## Hand-over to the app

After the download completes, the extension opens the URL `c2pa4cosplayer://import?path=…`, and the operating system passes the location to the app, starting it if needed.

## Changes and contact

Changes to this policy are shown in the repository history and on the "Outages and notices" page. The contact is the `Contact` in [`/.well-known/security.txt`](/.well-known/security.txt).
