import { bugReport, emailLink, policyEmailLink, leaderRules, onlineStatus, rummyGame, rulingIssues, source } from '../config.mjs'
import { installGame } from './games.mjs'
import { icon } from './icons.mjs'

export const about = `
  <h1>Our goals</h1>
  <p class="lead">After a close match, have you ever wondered what would have happened if you played a turn differently? We wanted a place to find out. Free, played by the rules, with nothing hidden from the people using it. So we started building TCGgym in the fall of 2026.</p>
  <h2>What we're building</h2>
  <p>A practice table on your computer. Build a deck, try a change, play it out and step back through the turns that mattered. Offline play works without an account. ${onlineStatus} Community statistics appear once there are enough games.</p>
  <h2>What we promise</h2>
  <p>TCGgym is free, with no paid version and nothing to unlock. No ads. We don't sell data. The public data is free for everyone.</p>
  <p>The app and the online server are open source under the GNU AGPL, version 3 or later, so anyone can check how they work. Hidden cards stay hidden. We never publish names, emails, account IDs, moves or replays, and sharing your game results is a switch you control. If something isn't ready, we say so.</p>
  <h2>How it's made</h2>
  <p>Our ${leaderRules} are an independent implementation that follows the official rules. We wrote them in our own words. Karan Kochar (<a href="https://karankochar.dev">karankochar.dev</a>), who also builds the app, checked them against the official comprehensive rules, version 1.2.1. If you find a ruling we got wrong, <a href="${rulingIssues}">show us the turn on GitHub</a>.</p>
  <h2>Who makes TCGgym?</h2>
  <p>Karan Kochar created TCGgym with help from <a href="/contributors/">community contributors</a>.</p>
  <h2>Who publishes it</h2>
  <p>Solicia LLC is the small company that publishes TCGgym. Once donations open, you'll be able to give a voluntary gift to Solicia LLC. It won't unlock anything.</p>
  <p>TCGgym is an unofficial practice tool. It is not affiliated with, endorsed or sponsored by any card game publisher.</p>
  <p><a href="${bugReport}">Report a bug on GitHub</a>, where reports are public. For private feedback, email ${emailLink}.</p>
  <div class="links"><a href="${source}">View the code</a> · <a href="/faq/">Read the FAQ</a> · <a href="/support/">Support TCGgym</a></div>`

export const faq = `
  <h1>Questions</h1>
  <details open><summary>Is TCGgym really free? What's the catch?</summary>
    <p>It's free, and there's no paid version. You can donate once donations open, but a donation unlocks nothing. Everyone gets the same app and the same statistics. The code is public, so you can check what it does.</p>
  </details>
  <details><summary>Can I play today?</summary>
    <p>Yes. <a href="/download/">Download TCGgym for Mac or Windows</a> and play ${rummyGame} offline right away. Other games need an internet connection to install. ${onlineStatus}</p>
  </details>
  <details><summary>How do I play online?</summary>
    <p>Sign in to the app with Discord and accept the terms. Then open a game that supports online rooms, choose <strong>Play a friend</strong> and share the code. Public matchmaking is coming soon. When the servers are busy, you may wait in a short queue, and the app keeps trying for you. You can play offline anytime.</p>
  </details>
  <details><summary>Will it run on my computer?</summary>
    <p>TCGgym runs on Mac (Apple Silicon and Intel) and Windows x64. The Windows version is new and still being tested. <a href="${bugReport}">Report a problem</a> if something breaks. TCGgym is a desktop app, so there's no version to play in a web browser.</p>
  </details>
  <details><summary>Which games come with it? Can I play my own deck?</summary>
    <p>${rummyGame} comes with TCGgym. ${installGame} <a href="/games/">See the Games directory</a>.</p>
    <p>In games with deck building, you can import a list, copy it and try changes. Sign in to add available card pictures for free.</p>
  </details>
  <details><summary>Who makes TCGgym? Is it official?</summary>
    <p>Karan Kochar created TCGgym with help from <a href="/contributors/">community contributors</a>. Solicia LLC publishes it. It's an unofficial practice tool, not affiliated with, endorsed or sponsored by any card game publisher. We don't use official logos or card pictures on this site.</p>
  </details>
  <details><summary>Who checked the rules, and what if one is wrong?</summary>
    <p>Karan Kochar, who also builds TCGgym, checked the ${leaderRules} against the official comprehensive rules, version 1.2.1. They're an independent implementation that follows the official rules, written in our own words. If something looks wrong, <a href="${rulingIssues}">report it on GitHub</a> with the cards involved and what happened.</p>
  </details>
  <details id="report"><summary>How do I report a problem or send feedback?</summary>
    <ol>
      <li>In the app, open <strong>Settings</strong> or the <strong>Match menu</strong> and choose <strong>Report a problem</strong>. You can also <a href="${bugReport}">open the bug form on GitHub</a>. You'll need a GitHub account.</li>
      <li>Say what you were trying to do, what happened instead and how to repeat it. Include your app version, computer and game.</li>
      <li>Check the draft before you post it. Nothing is sent until you submit it on GitHub.</li>
    </ol>
    <p>GitHub reports are public. Leave out personal details, sign-in links, room codes, private deck lists, saves and replays. For private feedback, or if you don't use GitHub, email ${emailLink}.</p>
  </details>
  <details><summary>Do I need an account, Discord or a password?</summary>
    <p>This website has no login, and offline play needs no account. Online play needs a free account. Sign in to the app with Discord. There are no passwords. Online play is for players 13 and older, or older where local law requires.</p>
  </details>
  <details><summary>Where can I see my stats?</summary>
    <p>Your own stats are in the app when you sign in. Only you can see your win rates, matchups and game history. The <a href="/statistics/">website dashboard</a> shows community statistics.</p>
  </details>
  <details><summary>Can my opponent see my hand or my list?</summary>
    <p>During a game, no. Each player sees only what their seat is allowed to see, and replays show your own view, so your opponent can't look back at what you held on turn three.</p>
    <p>By default, when an online game between two people ends, you'll both see each other's deck list, final hand and remaining Life. You'll see the room's setting before you play, and event organizers can turn this reveal off.</p>
  </details>
  <details><summary>Are private rooms recorded? How long do you keep games?</summary>
    <p>Offline games stay on your computer. We record every online game, private rooms included, to run the match, recover it if a connection drops and give you replays. "Private" means who can join, not whether it's recorded.</p>
    <p>You can watch replays of games between people for 30 days. After that we delete the full record, unless the game is part of an open report, in which case we delete it when the report is closed. A short game summary stays for your stats in the app until you delete your account.</p>
  </details>
  <details><summary>Could my tournament list end up in public data?</summary>
    <p>It could, if you leave sharing on. Sharing starts on when you create an account in the app. If both players have it on, the public summary of a game includes both deck lists, even from a private room. To keep your games out, switch off <strong>Include my games in community stats</strong> when you sign up or in Settings, before you play. If you switch it off later, your games leave the public data at the <a href="/open-data/#updates">next update</a>, but we can't take back copies people already downloaded.</p>
  </details>
  <details><summary>What if someone quits or stalls?</summary>
    <p>Quitting counts as a loss, and stalling until your time runs out loses on the clock. You can block a player so you don't meet them again, or report them. The people who make TCGgym read the reports.</p>
  </details>
  <details><summary>I'm a developer. Can I contribute?</summary>
    <p>You can read, build and change the app and the online server under the GNU AGPL, version 3 or later. Both are in the <a href="${source}">same repository</a>, and <a href="${bugReport}">issues</a> are welcome now. We aren't accepting outside code yet. Before we do, we'll add a contributor agreement. It will let us license contributions under the AGPL and, if ever needed, other terms. You'll be able to read it before you send anything. The open data is free to use under CC0.</p>
  </details>
  <p class="contact">Still have a question? Email ${emailLink}. For bugs, <a href="${bugReport}">report a problem on GitHub</a>.</p>`

export const privacySummary = `
  <h1>Privacy summary</h1>
  <p>This is a plain-words summary. If it differs from the <a href="/privacy/">Privacy Policy</a>, the full policy applies. Read the <a href="/terms/">Terms of Use</a> for online play.</p>
  <ul class="points">
    <li><strong>We don't sell data.</strong> The public data is free for everyone.</li>
    <li><strong>Offline play needs no account</strong> and doesn't send your games to us. The app checks for updates on its own. Turn that off in <strong>Settings → App updates</strong>.</li>
    <li><strong>Signing in to the app</strong> works with Discord. No passwords. Online play is for players 13 and older, or older where local law requires.</li>
    <li><strong>We record online games</strong>, private rooms included, to run the match, recover it if a connection drops and give you replays.</li>
    <li><strong>You can watch replays of games between people for 30 days.</strong> Then we delete the full record, unless the game is part of an open report. Then it's deleted when the report closes.</li>
    <li><strong>A short summary of each game</strong> (decks, leaders, result, length, timer and date) stays for your stats in the app until you delete your account.</li>
    <li><strong>Community sharing is on by default.</strong> In the app, switch it off at sign-up or in Settings. Public data never includes names, emails, account IDs, moves or replays. If you switch sharing off or delete your account, your games leave the public data at the <a href="/open-data/#updates">next update</a>. We can't take back copies already downloaded.</li>
    <li><strong>After a game between people</strong>, both players see each other's deck list, final hand and remaining Life by default. You'll see the room setting before you play, and organizers can turn it off.</li>
    <li><strong>When donations open</strong>, Stripe will handle payments. Solicia LLC will keep tax records for seven years.</li>
  </ul>
  <p>Solicia LLC is the small company that publishes TCGgym.</p>
  <p>For privacy questions, email ${policyEmailLink}.</p>
  <div class="links"><a href="/privacy/">Privacy Policy</a><a href="/terms/">Terms of Use</a></div>`

export const support = `
  <h1>Support TCGgym</h1>
  <p class="lead">TCGgym is free. Here's how you can help.</p>
  <h2>Report a problem</h2>
  <p>Found a play that didn't work the way the rules say? Tell us which game you played, which version of the rules you used, the cards involved, what you did and what happened. A short way to repeat it helps most. For anything else that breaks in the app, open an issue on TCGgym. Please leave out private details and deck lists you don't want public, because GitHub issues are public.</p>
  <div class="actions">
    <a class="button" href="${rulingIssues}">Report a ruling on GitHub ${icon('external')}</a>
    <a href="${bugReport}">Report an app bug ${icon('external')}</a>
  </div>
  <p class="contact">For questions or private details, email ${emailLink}.</p>
  <h2>Donate <span class="tag">Coming soon</span></h2>
  <p>Donations aren't open yet. When they open, you'll be able to give through Stripe.</p>
  <ul>
    <li>Donations are voluntary gifts to Solicia LLC, the small company that publishes TCGgym.</li>
    <li>They unlock nothing. Everyone gets the same app and the same statistics for free.</li>
    <li>You can donate without an account. We never publish who donated.</li>
    <li>They are not tax-deductible.</li>
  </ul>
  <button class="button" disabled>Donations coming soon</button>
  <h2>Thank you</h2>
  <p>Thanks to everyone who supports TCGgym by donating, reporting rule mistakes, testing the app, contributing to the project or helping other players in the community.</p>
  <div class="links"><a href="/about/">Who makes TCGgym</a></div>`

export const openData = `
  <h1>Open data</h1>
  <h2>The numbers belong to everyone</h2>
  <p>We share anonymous game summaries and the group results behind the charts under <a href="https://creativecommons.org/publicdomain/zero/1.0/">CC0 1.0</a>. Anyone can use them for anything, free. Make a matchup chart for your store, show the numbers in a video or build your own tools. You don't need to ask us.</p>
  <p id="updates">We update the open data every day once enough people are playing, and more often when there's a lot to share. While there are only a few games, updates may be less frequent.</p>
  <section class="panel">
    <h2>Try the sample files</h2>
    <p><strong>Sample data only.</strong> Each row is one made-up game. The samples use made-up leaders and deck labels in place of card lists. There are no real games in these files.</p>
    <div class="actions">${['csv','json'].map(ext => `
      <a class="button" href="/tcggym-sample-games.${ext}" download>${icon('download')}Download sample ${ext.toUpperCase()}</a>`).join('')}
    </div>
    <p class="fine">If you show them anywhere, please label them as samples.</p>
  </section>
  <h2>What a public summary includes</h2>
  <ul>
    <li>Both deck lists and leaders</li>
    <li>Which seat won, or a draw, and how the game ended</li>
    <li>Turns, game length and timer setting</li>
    <li>Game rules version, format and date</li>
  </ul>
  <h2>What we never publish</h2>
  <ul>
    <li>Names, emails or account IDs (not even scrambled ones)</li>
    <li>Individual moves</li>
    <li>Replays</li>
    <li>Games where either player switched sharing off</li>
  </ul>
  <p>Only online games between two people are included.</p>
  <h2>Testing a list you want to keep quiet?</h2>
  <p>Sharing starts on when you create an account in the app. A public summary includes both deck lists, even for a game in a private room, and someone at a small event might recognize an unusual deck from the list and date. The 50-game minimum applies to chart figures, not to single game summaries.</p>
  <p>To keep your games out, switch off <strong>Include my games in community stats</strong> when you sign up or in <strong>Settings</strong>. Your own stats are in the app when you sign in.</p>
  <p>If you switch sharing off later or delete your account, we'll remove your games at the next public update. We can't take back copies people have already downloaded.</p>
  <p>This setting only controls what we publish. We still record online games to run the match and give you replays, and your opponent may see your list when the game ends. See the <a href="/faq/">FAQ</a>.</p>
  <p>For questions about open data, email ${emailLink}.</p>
  <div class="links"><a href="/statistics/">Try the sample dashboard</a></div>`
