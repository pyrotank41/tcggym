//! Standard 52-card deck helpers. A card is a `u8` index: `suit * 13 + (rank - 1)` with the suit order
//! spades, hearts, diamonds, clubs. Ranks run 1 (ace, always low) to 13 (king).

pub const SUIT_LETTERS: [char; 4] = ['S', 'H', 'D', 'C'];
pub const DECK_SIZE: usize = 52;

pub fn rank(card: u8) -> u8 {
    card % 13 + 1
}

pub fn suit(card: u8) -> u8 {
    card / 13
}

pub fn make(rank: u8, suit: u8) -> u8 {
    suit * 13 + (rank - 1)
}

/// Deadwood value: ace 1, pips as printed, court cards 10.
pub fn value(card: u8) -> u32 {
    u32::from(rank(card).min(10))
}

pub fn rank_text(rank: u8) -> &'static str {
    ["A", "2", "3", "4", "5", "6", "7", "8", "9", "10", "J", "Q", "K"][usize::from(rank - 1)]
}

/// The card id used in packs and views, such as `AS`, `10H`, `QD`.
pub fn id(card: u8) -> String {
    format!("{}{}", rank_text(rank(card)), SUIT_LETTERS[usize::from(suit(card))])
}

pub fn parse_id(id: &str) -> Option<u8> {
    let last = id.chars().last()?;
    let s = SUIT_LETTERS.iter().position(|&c| c == last)? as u8;
    let head = &id[..id.len() - 1];
    let r = (1..=13u8).find(|&r| rank_text(r) == head)?;
    Some(make(r, s))
}

pub fn total_value(cards: &[u8]) -> u32 {
    cards.iter().map(|&c| value(c)).sum()
}
