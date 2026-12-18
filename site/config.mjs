export const source = 'https://github.com/pyrotank41/tcggym'
export const generalEmail = 'hello@tcggym.org'
export const policyEmail = 'contact@tcggym.org'
const mailto = address => `<a href="mailto:${address}">${address}</a>`
export const emailLink = mailto(generalEmail)
export const policyEmailLink = mailto(policyEmail)
export const finnaUrl = null
export const finna = finnaUrl ? `<a href="${finnaUrl}">FinnaTCG</a>` : 'FinnaTCG'
export const showGameNames = true
export const leaderGame = showGameNames ? 'One Piece' : 'Leader battles'
export const rummyGame = showGameNames ? 'Gin Rummy' : 'Two-player rummy'
export const games = showGameNames ? `${leaderGame} and classic ${rummyGame}` : 'a leader battle game and a classic card game'
export const leaderRules = showGameNames ? `${leaderGame} rules` : 'rules for leader battles'
export const rulesRepo = showGameNames ? 'https://github.com/pyrotank41/tcggym-onepiece' : null
// Ruling reports go to the rules repository; app bugs stay on TCGgym.
export const rulingIssues = (rulesRepo ?? source) + '/issues'
// Names say only which games TCGgym supports. Plain text: no logos, art or official styling.
export const leaderGameFull = showGameNames ? 'One Piece Card Game' : 'Leader battles'
export const leaderCards = showGameNames ? `the full ${leaderGame} card list` : 'the full card list'
export const cardsRepo = showGameNames ? 'https://github.com/pyrotank41/tcggym-onepiece-cards' : null
export const trademark = showGameNames ? `${leaderGameFull} is a trademark of its respective owners. TCGgym is not affiliated with, endorsed or sponsored by them.` : null

export const effectiveDate = 'December 17, 2026'
export const mailingAddress = null
export const onlineStatus = 'Online play is open to anyone who signs in. At busy times there may be a short queue.'
export const statsStatus = 'Community statistics appear once there are enough games.'
export const locale = 'en-US'
export const positioning = 'A free, open-source practice table for trading card games.'
export const hero = {
  title: 'Test your deck <span>before locals.</span>',
  text: "Build your list, play it by the rules and step back through the turns that decided the game. TCGgym is free and open source. There's no paid version and nothing to unlock.",
}

// The pages carry no version number. /api/latest (functions/api/latest.js) reads
// the latest published GitHub release, and public/latest.js shows its number.
export const downloads = source + '/releases/latest'
export const release = {
  latest: downloads,
  mac: {
    asset: 'TCGgym-mac-universal.zip',
    url: downloads + '/download/TCGgym-mac-universal.zip',
    signedAndNotarized: true,
  },
  windows: {
    asset: 'TCGgym-windows-x64-setup.exe',
    url: downloads + '/download/TCGgym-windows-x64-setup.exe',
  },
}
