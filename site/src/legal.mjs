import { effectiveDate, mailingAddress, policyEmailLink, trademark } from '../config.mjs'

const contact = `<address>
    Solicia LLC, a Florida limited liability company<br>
    ${mailingAddress ? `${mailingAddress}<br>${policyEmailLink}` : `Mailing address available on request at ${policyEmailLink}`}
  </address>`

export const privacy = `
<article class="policy">
  <h1>TCGgym Privacy Policy</h1>
  <p class="effective">Effective ${effectiveDate} · Solicia LLC</p>
  <div class="links"><a href="/privacy-summary/">Read the plain-words summary</a><a href="/terms/">Terms of Use</a></div>
  <p>Solicia LLC makes and runs TCGgym. We decide how to use your data in our free, open-source app, on tcggym.org and across our online services. Offline play needs no account or agreement and sends us none of your games.</p>
  <h2 id="what-we-collect-and-why">What we collect and why</h2>
  <ul>
    <li><strong>Account.</strong> To play online, sign in with Discord. When email sign-in is available, you can also sign in with a one-time code sent to your inbox. We use your sign-in address, account ID, session tokens and any shared Discord ID and profile fields to manage and protect your account. We record eligibility, agreement versions and when you accepted them. If you use a FinnaTCG service that connects to TCGgym, FinnaTCG shares your email address and invitation status under its own notice. We use these only to set up the games you ask for through that service.</li>
    <li><strong>Online games.</strong> We record every online game, even in private rooms. To run, recover and replay games, we store room, game and account IDs, both decks, the shuffle, moves, timing, rules and result. Your other local decks stay on your computer.</li>
    <li><strong>Game summaries and statistics.</strong> Your history covers every online game. Summaries list both account IDs, both deck lists and leaders, the result, how the game ended, turn count, length, timer setting, format and date. They omit moves. Only games between people count toward free personal and community statistics.</li>
    <li><strong>Reports and support.</strong> We use account and game IDs, blocks, messages, evidence, reports, decisions and appeals to enforce blocks, investigate misconduct and resolve support requests.</li>
    <li><strong>Update checks and connections.</strong> Site visits, updates, downloads and online play can send your IP address, request, time, app or browser version, operating system, cookies and connection or error reports. We use these to deliver files, keep you signed in, reconnect games, fix problems and prevent abuse. We count website visits with Cloudflare Web Analytics, which sets no cookies and does not track you across sites.</li>
    <li><strong>Payments.</strong> Donations are not open yet. When they open, we’ll use donation records for tax purposes and, with your permission, to confirm supporter status.</li>
  </ul>
  <h2 id="who-can-see-it">Who can see it</h2>
  <ul>
    <li><strong>You.</strong> Only you can open your replay or see your personal statistics. Replays show your seat’s view. You get both sides of finished games with a program.</li>
    <li><strong>Your opponent.</strong> During play, each seat sees only what the rules allow. Playing online means accepting the room’s reveal setting. By default, when two people finish a game, each sees the other’s deck list, final hand and any Life cards left. Organizers can turn this off for the room. The shuffle and earlier hidden cards stay private.</li>
    <li><strong>Your chosen program.</strong> We share your account ID with its service only after you accept its terms. By choosing it, you agree it gets the full record (shuffle, both decks and every move) only after the game ends. It never gets games between people.</li>
    <li><strong>The public.</strong> We publish group results and one anonymous summary per game only when two people play and both have sharing on. Anyone can reuse the data for any purpose under CC0. Public summaries show the fields above except account IDs. We never publish names, contact addresses, account IDs (even hashed), moves or replays. We publish a figure only if it covers at least 50 games from at least 10 distinct players, even after filtering. We also withhold results that could identify someone. The minimum applies only to group results, so individual summaries can still appear.</li>
    <li><strong>Service providers.</strong> Supabase stores accounts and online games. When email sign-in is available, Resend uses your sign-in address to deliver codes and track delivery. Discord handles Discord sign-in under its own policy. Stripe will handle donations when they open. Our host runs and restores games. Cloudflare delivers and protects the site and files. Messaging services deliver invitations and notices. Each gets only what it needs.</li>
    <li><strong>Linked services.</strong> Once donations open, with separate permission we’ll confirm only whether you’re a supporter, never the amount or date. Other services’ offers follow their own terms.</li>
    <li><strong>Staff and others.</strong> No system is perfectly secure. We encrypt connections and limit staff access to what’s needed for support and safety. We may share data as needed for legal duties, disputes or safety threats. Copyright notices may go to the other party.</li>
  </ul>
  <h2 id="how-long-we-keep-it">How long we keep it</h2>
  <table class="retention">
    <thead><tr><th scope="col">Data</th><th scope="col">When we delete it</th></tr></thead>
    <tbody>
      <tr><th scope="row">Unused add-on and program invitations</th><td>90 days after expiration or sooner on request</td></tr>
      <tr><th scope="row">Account, settings, add-on access, blocks, eligibility and agreement history</th><td>Within 30 days of account closure</td></tr>
      <tr><th scope="row">Replays of games between people</th><td>30 days after the game ends</td></tr>
      <tr><th scope="row">Full game records</th><td>When the replay expires. Only an open misconduct report about that game extends storage for staff review. We then delete the record when the report closes. Replay access ends on schedule.</td></tr>
      <tr><th scope="row">Your game summaries and personal statistics</th><td>When you delete your account</td></tr>
      <tr><th scope="row">Public summaries and group results</th><td>If you switch sharing off or delete your account, your games drop out of public summaries and group results at the next public data update. We can’t take back copies others have already downloaded.</td></tr>
      <tr><th scope="row">Connection, download and error logs</th><td>30 days after collection</td></tr>
      <tr><th scope="row">Support and report files</th><td>90 days after resolution. We never use case files to keep full game records longer.</td></tr>
      <tr><th scope="row">Minimal ban record</th><td>When the ban ends. We review active bans yearly.</td></tr>
      <tr><th scope="row">Donation records kept for tax purposes</th><td>After 7 years</td></tr>
      <tr><th scope="row">Backup copies, including expired game records</th><td>Within 7 days of deletion from active systems. We repeat deletions after restoring a backup. Backups never extend replay access.</td></tr>
    </tbody>
  </table>
  <p>Legal duties or disputes may require us to keep specific invitation, account, log or support records until that need ends.</p>
  <h2 id="your-choices-and-rights">Your choices and rights</h2>
  <ul>
    <li><strong>Community statistics.</strong> <strong>Include my games in community stats</strong> is on by default for new players. You can switch it off at sign-up or anytime in Settings. You keep your history and can still see personal and community statistics. At small events, a deck list and date may hint at who played.</li>
    <li><strong>Updates.</strong> Automatic checks are on by default. You can turn them off. Checks and game updates connect to a server even if you play offline.</li>
    <li><strong>Delete your account.</strong> You lose replay access. The other player keeps their private history without your account ID. Their replay expires as scheduled.</li>
    <li><strong>Contact us without signing in</strong> to request a copy, correction, deletion, restriction or transfer, or object to a use. We may verify your identity. We protect other players’ data, including hidden cards, when providing copies. Never send a sign-in code. We try to reply within one month and will tell you about permitted extensions. If we refuse, we tell you why and how to challenge it. Local law may let you appeal or contact your privacy regulator.</li>
  </ul>
  <p>Online accounts are for ages 13 and up. Higher local limits or parental permission may apply. We check eligibility before sign-in without storing your exact age. Tell us about suspected underage use or account misuse.</p>
  <p>In Europe and the UK, we rely on our agreement for requested services, legal duties where required and legitimate interests for security, preventing cheating and fixing faults. We balance those interests with your rights. If you object, we stop unless overriding reasons or legal proceedings justify continued use. Where we rely on consent, we ask separately. You can withdraw it anytime without affecting earlier lawful use.</p>
  <p>We’re based in the US. Providers may process data abroad. Contact us at ${policyEmailLink} to ask where your data is processed and for a copy of the safeguards for international transfers.</p>
  <h2 id="payments">Payments</h2>
  <p>Donations are not open yet. When they open, donations will be voluntary gifts to Solicia LLC that unlock nothing and are not tax-deductible. You’ll be able to donate without an account. Stripe will process donations. We won’t store card numbers. We’ll use payment details such as your name, email and donation amount for tax records. We never publish who donated.</p>
  <h2 id="changes-and-contact">Changes and contact</h2>
  <p>We date each version, describe important changes in advance and ask for any new permission before a new use.</p>
  ${contact}
</article>`

export const terms = `
<article class="policy">
  <h1>TCGgym Terms of Use</h1>
  <p class="effective">Effective ${effectiveDate} · Solicia LLC</p>
  <div class="links"><a href="/privacy/">Privacy Policy</a><a href="/privacy-summary/">Privacy summary</a></div>
  <h2 id="what-youre-agreeing-to">What you’re agreeing to</h2>
  <p>Solicia LLC operates TCGgym, a free, open-source practice simulator for Mac and Windows. These Terms govern access to our online services. You can play offline on your computer without signing in or accepting these Terms. Offline play sends us none of your games. The app checks for updates by default. You can turn that off.</p>
  <p>The app and online server code are licensed under the GNU Affero General Public License, version 3 or later (AGPL-3.0-or-later). See the license and source distributed with the app for your rights to use, study, change and share it. These Terms leave those rights intact. Access to our servers is separate. The code license does not grant rights to third-party card pictures, names, logos or text.</p>
  <p>TCGgym is unofficial. No game publisher is affiliated with TCGgym or endorses it. The game names, characters, card art and other third-party material belong to their respective rights holders. The simulator can make rules mistakes. Check the official rules and event organizer’s rulings for tournament play.</p>${trademark ? `
  <p>${trademark}</p>` : ''}
  <h2 id="your-account">Your account</h2>
  <ul>
    <li>You must be at least 13 and meet any higher local minimum for online use. If local law requires a parent or guardian to agree for you, complete that step before joining. Use Discord only if you meet its rules too.</li>
    <li>Online play requires sign-in. Supabase stores your TCGgym account. Sign in with Discord. When email sign-in is available, you can also use a one-time code sent to your inbox through Resend. Give accurate information, keep your sign-in details and codes private and tell us promptly if someone else accesses your account.</li>
    <li>Online play is open to anyone who signs in and accepts these Terms. At busy times you may wait in a short queue. Card lists come with the app. Every signed-in player can add the available card pictures for free.</li>
  </ul>
  <h2 id="every-online-game-is-recorded">Every online game is recorded</h2>
  <p>Our server records every online game, even in a private room. A person or a program can take either seat. We use the full record to run and recover the game and give each player their own replay. Each replay follows its player’s view during play.</p>
  <p>By playing online, you agree to the room’s end-of-game reveal. When a game between people ends, each player sees the other’s deck list, final hand and any Life cards left. The shuffle and earlier hidden cards stay private. This reveal is on by default and can be turned off for the room.</p>
  <p>By choosing a program as your opponent, you agree under its terms that it receives the full record (the shuffle, both decks and every move) so it can rebuild the game. This happens only after the game ends and never for games between people. You also get both sides of your finished game.</p>
  <p>For games between people, we delete the full record and replays <strong>30 days after the game ends</strong>. Only an open report of misconduct in that game can extend storage of the full record. If the deadline has passed, we delete it when the report closes. Replay access ends on schedule.</p>
  <p>We keep a short game summary for your history and statistics until you delete your account. The <a href="/privacy/">Privacy Policy</a> lists what we keep, describes deletion and backups, and tells you how to exercise your rights.</p>
  <h2 id="free-statistics-and-open-community-data">Free statistics and open community data</h2>
  <p>Your personal statistics cover games between people. <strong>Include my games in community stats</strong> is on by default for new players. You can switch it off at sign-up or anytime in Settings. You can still see your own statistics and the community’s results.</p>
  <p>We publish community statistics and the anonymous game summaries behind them as open data. Anyone can reuse the data for any purpose under CC0. We publish group results such as win rates and one summary per included game. Each summary shows both deck lists and leaders, the result, how the game ended, the number of turns, game length, timer setting, format and date. We never publish player names, contact addresses, account IDs (even hashed), moves or replays.</p>
  <p>We include a game in the public summaries and group results only when two people play and both have <strong>Include my games in community stats</strong> switched on. If either player switches it off or a program takes either seat, we leave the game out of both. At a very small event, a deck list and date can sometimes hint at who played. If that concerns you, switch the setting off before you play.</p>
  <p>If you switch sharing off or delete your account, your games drop out of public summaries and group results at the next public data update. We can’t take back copies others have already downloaded.</p>
  <p>We publish a figure only if it covers at least 50 games from at least 10 distinct players, even after filtering. We also withhold results that could single someone out. This minimum applies to group results only. It does not hide individual summaries.</p>
  <h2 id="donations">Donations</h2>
  <p>Donations are not open yet. When they open, donations on tcggym.org will be voluntary gifts to Solicia LLC, the company that makes and runs TCGgym. Stripe will process the payments. They unlock nothing, and nothing is promised in return. Donations are not tax-deductible.</p>
  <p>Some other services may offer something to TCGgym supporters. Those offers are theirs, under their own terms. If you link such a service to your TCGgym account and allow it, we confirm to that service only that you are a supporter (not how much or when you gave).</p>
  <h2 id="rules-of-play">Rules of play</h2>
  <p>Use the official, unmodified client on our servers. You can still modify the open-source code and run your own games elsewhere under the license.</p>
  <ul>
    <li>Play your own seat. Do not cheat, use unauthorized programs or live assistance, inspect hidden cards, exploit bugs or manipulate the clock or results.</li>
    <li>Treat other players with respect. No harassment, threats, hate, impersonation, sharing private information or deliberately disrupting matches.</li>
    <li>Do not bypass access controls, blocks or bans. Do not disrupt the service or file deliberately false reports.</li>
  </ul>
  <p>Use <strong>Block</strong> to avoid another player and <strong>Report</strong> to flag a problem. Include the match ID if possible. While a report of misconduct is open, we may review the match it concerns if we still have the record. We may warn players, stop a match, remove content, restrict access or suspend or ban accounts. We may act immediately to protect players or the service. If you think we made a mistake, write to ${policyEmailLink} with your account reference and what happened. We will review the decision.</p>
  <h2 id="packs-and-material-you-provide">Packs and material you provide</h2>
  <p>Use only packs and content you have permission or another lawful right to use. Do not upload, distribute or link to infringing material, malicious files or someone else’s private information through our services. An invitation or a download gives you no right to redistribute someone else’s work.</p>
  <p>An add-on may include rules, a card list and pictures. Card lists are published separately with their own notice. We may withdraw an add-on or stop hosting its games.</p>
  <p>You keep your rights in the content you submit. To the extent needed, you allow Solicia to store, copy and process that content to provide the features you use and resolve reports. This includes publishing anonymous summaries and group results for public reuse when both people have sharing on. It also covers the end-of-game reveal and sending a finished game to the program you chose as described above. For game records, only the uses and time limits described above apply. This permission is nonexclusive, limited to those purposes and lasts only as long as needed for them. It covers only rights you can grant. It does not give us ownership of your local packs.</p>
  <h2 id="copyright-and-takedowns">Copyright and takedowns</h2>
  <p>Send copyright reports, including US Digital Millennium Copyright Act (DMCA) notices, to Solicia LLC at ${policyEmailLink}. For other rights concerns, identify the affected material, where it appears and how we can contact you.</p>
  <p>For a US copyright notice, please include all of the following.</p>
  <ol>
    <li>Identify the protected work, or provide a representative list for multiple works on one site.</li>
    <li>Identify the material you want removed and give enough information to locate it, such as the URL or add-on name, version and card number.</li>
    <li>Provide your name, address, telephone number and, if you have one, your inbox address.</li>
    <li>State that you honestly believe the use you identified is not authorized by the owner, its agent or the law.</li>
    <li>State that the information is accurate and, under penalty of perjury, that you are authorized to act for the owner of the exclusive right involved.</li>
    <li>Sign physically or electronically.</li>
  </ol>
  <p>We review notices promptly and may disable access or remove material. If your submission was removed by mistake, contact the same address for the counter-notice process. We may need to share notices or counter-notices with the other party. We terminate repeat infringers’ accounts in appropriate circumstances.</p>
  <h2 id="changes-and-interruptions">Changes and interruptions</h2>
  <p>We may update, pause or end online features, including support for particular games. We may need to act quickly for safety, technical or legal reasons. Where possible, we will give advance notice of major changes.</p>
  <p>When we change these Terms, we will describe what changed and when. To keep using online features after that date, you must accept the updated Terms. You can decline, play offline and still contact us or exercise your privacy rights.</p>
  <h2 id="warranties-and-responsibility">Warranties and responsibility</h2>
  <p>Where the law allows, we provide the service “as is” without guaranteeing continuous access. We cannot promise error-free rules, saved replays beyond the stated period, or better tournament results. To the extent allowed by law, we exclude implied warranties of merchantability, fitness for a particular purpose and non-infringement.</p>
  <p>Where permitted, Solicia LLC is not responsible for indirect or consequential losses, such as missed tournament prizes. This limit does not apply to fraud, intentional misconduct, gross negligence, death or injury caused by negligence, or any liability the law says we cannot limit. You keep all mandatory consumer protections and remedies.</p>
  <h2 id="governing-law-and-contact">Governing law and contact</h2>
  <p>The laws of <strong>Florida</strong> govern these Terms, subject to any mandatory protections where you live. You may bring a case in any court open to you under applicable law. For help resolving a dispute, contact Solicia LLC at ${policyEmailLink}.</p>
  ${contact}
</article>`
