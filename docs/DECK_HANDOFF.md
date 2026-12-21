# Private Mac deck import check

Sharing, gallery pages, list display and copying stay on the source website.
Keep its tab open. The ordinary Download TCGgym action always links to
`https://tcggym.org/download/` with no fragment.

For an explicit Open in TCGgym click, open a separate tab with
`noopener noreferrer`. Replace the source list's `#v1=` prefix with
`#import-onepiece-v1=`. Example:

`https://tcggym.org/download/#import-onepiece-v1=5:1xOP09-042,4xOP09-046`

Keep the canonical source fragment within 1,800 ASCII characters including
`#v1=`. The payload is a total and comma-separated quantity × ID entries
(literal lowercase x, leader first, no duplicate IDs, up to 100 cards).
Omit query strings, titles, account IDs, gallery IDs and return destinations.
The fragment is available to the browser and may appear in history.
The download page has no deck UI or parsing code. Without a verified app
the player sees the ordinary download page and can return to the original
tab to copy the list. Do not send the deck to a server.

The Mac app verifies the cards with the installed game and requires
**Save deck**. Partial lists are supported. Match and replay screens
defer preview until Home, Play or Decks is safe. The app retains one pending
link at startup and one additional link while a preview is open, in memory only.

## Release gates

1. Obtain approval for signing and deploying the website association. Verify
   the Apple application identifier prefix from the profile for
   `org.tcggym.desktop`. Enable Associated Domains for this app ID and use a
   matching Mac provisioning profile. Don't assume the Team ID is the prefix.
2. Build the website with the verified prefix in `TCGGYM_APP_ID_PREFIX`.
   With it unset the build omits the association file. After approval, verify
   HTTPS 200, JSON content type and no redirects at
   `https://tcggym.org/.well-known/apple-app-site-association` and check that
   only the download path with the import fragment is associated. Verify
   ordinary downloads stay in the browser, even with the app installed.
3. Merge the opt-in Tauri config `src-tauri/tauri.import.conf.json` into the
   authorized Mac build using the Tauri build --config option from apps/desktop.
   Include the matching profile and retain any release-required entitlements.
   Inspect the signed result with `codesign -d --entitlements :- <app>`.
   Verify the signed application identifier matches the website entry and
   the associated domains entitlement includes `applinks:tcggym.org`.
4. After macOS has obtained the association, click from a different domain
   with the signed build closed and open. Verify the fragment survives,
   Cancel leaves the library unchanged, and Save adds one copy. Also test
   missing game, unknown card, active match, and a browser without the app.
   Keep the source website on copy/paste until these checks pass.

[Apple setup](https://developer.apple.com/documentation/xcode/supporting-associated-domains)
and [Universal Links diagnostics](https://developer.apple.com/documentation/technotes/tn3155-debugging-universal-links).
