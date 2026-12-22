# tcggym.org

Run from this directory with Node 22 or newer. No package installation is needed.

```sh
npm test          # build, check links and test statistics
npm run build     # static output in dist/
npm run check:release  # check both public installers and build
npm run preview   # Python 3, http://127.0.0.1:4173
```

For Cloudflare Pages, use `site` as the root directory, `npm run build` as the build command and `dist` as the output directory. The site reads the shared game directory from `../packages/games.json`. Build with the repository checkout available.

The live site is a direct-upload Pages project named `tcggym`: run `npm test`, then, from this directory so Wrangler finds `functions/`, `npx wrangler pages deploy dist --project-name tcggym --branch main`. `public/_headers` sets the security headers (a same-origin Content Security Policy, no framing). The pages use no inline scripts or styles; keep it that way or widen the policy.

Edit `config.mjs` for the headline, policy effective date, mailing address, locale, maker link and email addresses (`generalEmail` for the footer and general questions, `policyEmail` for Privacy and Terms). Set `showGameNames` to false to hide game names and the rules repository link. Timer labels live in `public/clocks.js`. Rebuild after edits.

The home screenshot is `public/game-table.png`. The social preview is `public/share.png`.

## Publishing a release

A new app version needs no website change and no redeploy. The pages carry no version number. `functions/api/latest.js` is a Pages Function at `/api/latest`: it asks the GitHub API and the release's signed `latest.json` at the same time (GitHub often refuses one or the other from Cloudflare's shared addresses), caches the answer at the edge for five minutes and returns the version, publish date and asset names (only the version when the API refused). Every good answer is also kept for a week as a last-known-good copy at that edge; if GitHub refuses both, that copy is served and GitHub is asked again a minute later. Only an edge that has never had a good answer replies 503, after a second try; that reply is never cached. `public/latest.js` fills the number in on the home and download pages. If the call fails, the text reads "The latest version for Mac and Windows". `public/_routes.json` limits the function to `/api/*`, so every other page is served as a static file. Drafts and pre-releases are never "latest", so a version appears only after it is published.

The download buttons use `/releases/latest/download/<asset>`. The asset names live in `public/downloads.js`, which `config.mjs`, `npm run check:release` and the browser all read. Keep them the same as the release workflow's; a test checks `release.yml` produces both.

In the HTML, the header and home Download buttons open `/download/`. `public/downloads.js` detects the computer (`navigator.userAgentData.platform`, else the user agent). On a Mac it links them straight to the universal disk image (drag to Applications) and reads "Download for Mac"; on Windows, to the x64 setup, which also runs on Windows on ARM. The script then swaps the download icon for a plain Apple or Windows logo (hidden from screen readers), and gives the Mac and Windows buttons on `/download/` their logos too. On phones the home page adds "TCGgym is a desktop app for Mac and Windows." Linux, Chrome OS and unknown browsers keep the plain button. On `/download/` the visitor's card moves first and is highlighted. Without JavaScript everything stays on `/download/`. After a release is published, `npm run check:release` checks that both downloads resolve on the latest release. It stops before replacing `dist` if either is unavailable.

The full Privacy Policy and Terms are at `/privacy/` and `/terms/`. Their public text lives in `src/legal.mjs`. The short version is at `/privacy-summary/`. Leave `mailingAddress` null to show the request-by-email message.

## Sample files

The build uses `data/sample.mjs` to write a static dashboard dataset at `dist/dashboard-sample.json`. It also writes `dist/tcggym-sample-games.json` and `dist/tcggym-sample-games.csv` for download without seat or match identifiers. Statistics opens without results. Selecting “Show sample data” loads the sample file in the browser.

The rows follow `game.summaries`. Only fictional seat labels are used to count distinct players. Empty deck maps and extra `deck_labels` stand in for lists. In the downloads, winner 0 or 1 refers to the matching leader and deck column suffix. Dates are UTC. Popularity measures share of seats. Matchups combine both seat orders and include draws in the denominator.

Everything under `dist` is public. Never substitute a private database export. A live version needs a trusted export that checks both sharing preferences, excludes program seats, removes identifiers and enforces the publication thresholds before release. The browser filters are for sample data only.
