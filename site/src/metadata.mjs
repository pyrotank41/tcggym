import { leaderGameFull, rummyGame, showGameNames } from '../config.mjs'

const both = showGameNames ? `the ${leaderGameFull} and ${rummyGame}` : 'a leader battle game and a classic card game'

// Navigation label, page title and description.
export const pageMetadata = release => ({
  '': ["Home","TCGgym · Free, open-source practice for trading card games",
    `Practice ${both} for free on Mac and Windows. Build a deck, play offline and review your turns. Online play is open to anyone who signs in.`],
  'download': ["Download","Download TCGgym for Mac and Windows",`Get TCGgym ${release.version} for Apple Silicon and Intel Macs or Windows x64. Play ${both} offline for free, or sign in with Discord to play online.`],
  'statistics': ["Statistics","Community statistics · TCGgym","Each figure needs at least 50 games from 10 different players. Try sample charts for leader popularity, matchups and game length."],
  'open-data': ["Open data","Open data · TCGgym","What we'll publish under CC0, what we never publish and how to keep your games out. Download sample files with made-up games."],
  'support': ["Support","Support TCGgym","Report a problem or a rules mistake on GitHub. Donations to Solicia LLC are coming, voluntary and unlock nothing."],
  'about': ["About","Our goals · TCGgym","Why FinnaTCG and Karan Kochar are building TCGgym, what we promise players and who publishes it."],
  'faq': ["FAQ","FAQ · TCGgym",`Is it free, which games come with it, who sees my list, are private rooms recorded and how long are games kept. Plain answers.`],
  'privacy-summary': ["Privacy summary","Privacy summary · TCGgym","How TCGgym handles your games and account, in plain words. Read the full Privacy Policy and Terms of Use."],
  'privacy': ["Privacy Policy","TCGgym Privacy Policy","What Solicia LLC collects, who can see your games, how long records last and how to exercise your privacy rights."],
  '404': ["Page not found","Page not found · TCGgym","This page doesn't exist. Go back to the TCGgym home page."],
  'terms': ["Terms","TCGgym Terms of Use","The terms for TCGgym online play, accounts, recorded games, community data and conduct. Offline play needs no account."],
})
