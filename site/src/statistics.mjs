import { icon } from './icons.mjs'

export const statistics = `
  <div class="intro">
    <h1>Community statistics</h1>
    <p class="lead">Which leaders show up most? How does each leader do in different matchups? How long do games take, and how do they end?</p>
    <p>Community statistics are free to read. This website has no login. Your own stats are in the app when you sign in. They're free, and only you can see them.</p>
  </div>
  <div id="sample-banner" hidden>
    <p><strong>Sample data.</strong> These games are made up. Please don't share these numbers as real results.</p>
    <button id="hide" aria-controls="dashboard">Hide sample data</button>
  </div>
  <section class="panel" id="empty">
    <h2>No live results yet</h2>
    <p>Community statistics appear once there are enough games between people. Each figure needs at least 50 games from 10 different players.</p>
    <div class="actions" id="offer" hidden>
      <p>Want to see how the dashboard works?</p>
      <button class="button" id="show" aria-controls="dashboard">${icon('chart')} Show sample data</button>
    </div>
    <noscript>Turn on JavaScript to use the filters, or download the files from <a href="/open-data/">Open data</a>.</noscript>
  </section>
  <div id="dashboard" hidden>
    <form id="filters" hidden>
      <label>Game rules version<select name="rules"><option value="">All versions</option></select></label>
      <label>Format<select name="format"><option value="">All formats</option></select></label>
      <label>From<input type="date" name="from"></label>
      <label>Through<input type="date" name="through"></label>
      <button class="reset" type="reset">${icon('refresh')}Reset filters</button>
    </form>
    <p class="fine" id="timezone" hidden>Dates are in UTC.</p>
    <p role="status" id="status"></p>
    <div id="results"></div>
  </div>
  <div class="guide">
    <section>
      <h2>How to read the charts</h2>
      <ul>
        <li><strong>Games, average length, average turns.</strong> How many games match your filters, and how long they took.</li>
        <li><strong>Leader popularity and deck popularity.</strong> Each game has two seats. These show what share of seats each leader or deck took.</li>
        <li><strong>Matchup win rates.</strong> Find a leader on the left, then read across to the opposing leader. Both seat orders count. Draws count as games.</li>
        <li><strong>How games end.</strong> How often games finished by a final hit, a concession or the clock.</li>
        <li><strong>Timer use.</strong> Which clocks players chose, and how often they played untimed.</li>
      </ul>
    </section>
    <section>
      <h2>Which games count</h2>
      <ul>
        <li>Only online games between two people count.</li>
        <li>Both players must have sharing switched on.</li>
        <li>Each figure needs at least <strong>50 games from 10 different players</strong> after your filters. Fewer than that and the figure stays blank. A blank cell means "not enough games", not zero wins.</li>
        <li>We also hold back a figure if it could point to a particular person.</li>
        <li>These are games played on TCGgym. They're not results from real tournaments.</li>
      </ul>
      <div class="links"><a href="/open-data/">See what goes into the numbers</a></div>
    </section>
  </div>
  <script type="module" src="/dashboard.js"></script>`
