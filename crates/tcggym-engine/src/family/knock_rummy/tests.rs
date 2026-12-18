//! Unit tests of the knock-rummy family: the optimiser, lay-offs, scoring and the match flow on hand-built
//! positions, and the hidden-information checks (they need to change private fields).

use super::cards::{self, parse_id, rank, suit, value};
use super::melds::*;
use super::state::{Config, Match, Phase};
use super::view::RoundStatus;
use crate::rng::Rng;
use crate::state::{Choice, EndReason, Handle};
use std::collections::BTreeSet;

fn ids(s: &str) -> Vec<u8> {
    s.split_whitespace().map(|x| parse_id(x).unwrap_or_else(|| panic!("bad card {x}"))).collect()
}

fn gin_cfg() -> Config {
    serde_json::from_str("{}").unwrap()
}

/// A match with the given hands, upcard pile and phase; the stock is every other card in a fixed order.
fn rig(cfg: Config, h0: &str, h1: &str, discard: &str, phase: Phase, actor: usize, dealer: usize) -> Match {
    let mut m = Match::new(cfg, 77);
    let (mut a, mut b, d) = (ids(h0), ids(h1), ids(discard));
    a.sort_unstable();
    b.sort_unstable();
    let used: BTreeSet<u8> = a.iter().chain(&b).chain(&d).copied().collect();
    assert_eq!(used.len(), a.len() + b.len() + d.len(), "rigged cards are distinct");
    m.hands = [a, b];
    m.discard = d;
    m.stock = (0..52u8).filter(|c| !used.contains(c)).collect();
    m.phase = phase;
    m.actor = actor;
    m.dealer = dealer;
    m.just_taken = None;
    m
}

fn sel(m: &Match, card: &str) -> Choice {
    Choice::Select { card: Handle(m.handles[usize::from(parse_id(card).unwrap())]) }
}

fn step(m: &mut Match, c: Choice) {
    assert!(m.legal_choices().contains(&c), "{c:?} is not legal in {:?}; legal: {:?}", m.phase, m.legal_choices());
    m.apply(c);
}

// ------------------------------------------------------------ optimiser

fn dw(s: &str) -> u32 {
    min_deadwood(&ids(s))
}

#[test]
fn optimiser_trivial_hands() {
    assert_eq!(dw(""), 0);
    assert_eq!(dw("KS"), 10);
    assert_eq!(dw("AS 2S 3S"), 0);
    assert_eq!(dw("AS 2H 3S"), 6);
    // aces are low only: Q K A is not a run
    assert_eq!(dw("QS KS AS"), 21);
    assert_eq!(dw("JS QS KS"), 0);
    assert_eq!(dw("7S 7H 7D 7C"), 0);
}

#[test]
fn optimiser_card_in_set_or_run() {
    // 7H could join the sevens or the hearts run; the set is better here
    assert_eq!(dw("7S 7D 7H 5H 6H"), 11);
    // with an 8H the run is better
    assert_eq!(dw("7S 7D 7H 5H 6H 8H"), 14);
    // with the 4H both melds fit at once
    assert_eq!(dw("7S 7D 7H 4H 5H 6H"), 0);
}

#[test]
fn optimiser_four_card_set_gives_one_card_to_a_run() {
    let a = best_arrangement(&ids("7S 7D 7H 7C 5C 6C"));
    assert_eq!(a.points, 0);
    assert_eq!(a.melds.len(), 2);
    assert!(a.melds.iter().any(|m| m.kind == MeldKind::Run && m.cards.contains(&parse_id("7C").unwrap())));
}

#[test]
fn optimiser_runs_split_and_sets_overlap() {
    // two sets and the run left between them
    assert_eq!(dw("3S 4S 5S 6S 7S 8S 3H 3D 8H 8D"), 0);
    // a run is cut so that one of its cards can sit in a set
    assert_eq!(dw("2S 3S 4S 5S 6S 7S 5H 5D"), 10);
    assert_eq!(dw("2S 3S 4S 5S 6S 5H 5D"), 6);
    // the three of spades leaves the run to make a set, the rest stays a run
    assert_eq!(dw("3S 4S 5S 6S 7S 3H 3D"), 0);
    assert_eq!(dw("3S 4S 5S 6S 7S 3H"), 3);
}

#[test]
fn optimiser_result_is_valid_and_ignores_input_order() {
    let hand = ids("7S 7D 7H 4H 5H 6H KC KD 2C 2D 2S");
    let a = best_arrangement(&hand);
    let mut shuffled = hand.clone();
    Rng::new(5).shuffle(&mut shuffled);
    assert_eq!(a, best_arrangement(&shuffled));
    check_arrangement(&hand, &a);
}

fn is_meld(cs: &[u8]) -> Option<MeldKind> {
    if cs.len() < 3 {
        return None;
    }
    if cs.len() <= 4 && cs.iter().all(|&c| rank(c) == rank(cs[0])) {
        let mut s: Vec<u8> = cs.iter().map(|&c| suit(c)).collect();
        s.sort_unstable();
        s.dedup();
        return (s.len() == cs.len()).then_some(MeldKind::Set);
    }
    if cs.iter().all(|&c| suit(c) == suit(cs[0])) {
        let mut r: Vec<u8> = cs.iter().map(|&c| rank(c)).collect();
        r.sort_unstable();
        if r.windows(2).all(|w| w[1] == w[0] + 1) {
            return Some(MeldKind::Run);
        }
    }
    None
}

fn check_arrangement(hand: &[u8], a: &Arrangement) {
    let mut seen: Vec<u8> = Vec::new();
    for m in &a.melds {
        assert_eq!(is_meld(&m.cards), Some(m.kind), "{m:?}");
        seen.extend(&m.cards);
    }
    seen.extend(&a.deadwood);
    seen.sort_unstable();
    let mut want = hand.to_vec();
    want.sort_unstable();
    assert_eq!(seen, want, "the arrangement uses every card exactly once");
    assert_eq!(a.points, a.deadwood.iter().map(|&c| value(c)).sum::<u32>());
}

/// An independent optimiser: dynamic programming over subsets, checking melds straight from the rules.
fn brute_min(hand: &[u8]) -> u32 {
    let n = hand.len();
    let full = (1usize << n) - 1;
    let valid: Vec<bool> = (0..=full)
        .map(|mask| {
            let cs: Vec<u8> = (0..n).filter(|i| mask >> i & 1 == 1).map(|i| hand[i]).collect();
            is_meld(&cs).is_some()
        })
        .collect();
    let mut best = vec![0u32; full + 1];
    for mask in 1..=full {
        let low = mask.trailing_zeros() as usize;
        let rest = mask & (mask - 1);
        let mut b = best[rest] + value(hand[low]);
        let mut sub = rest;
        loop {
            let meld = sub | (1 << low);
            if valid[meld] {
                b = b.min(best[mask & !meld]);
            }
            if sub == 0 {
                break;
            }
            sub = (sub - 1) & rest;
        }
        best[mask] = b;
    }
    best[full]
}

#[test]
fn optimiser_matches_brute_force_on_random_hands() {
    let mut rng = Rng::new(2024);
    let mut checked = 0;
    for i in 0..150 {
        let mut deck: Vec<u8> = (0..52).collect();
        rng.shuffle(&mut deck);
        let size = 7 + (i % 4);
        // Half the hands come from a narrow pool (few ranks, few suits) so melds overlap a lot.
        let hand: Vec<u8> = if i % 2 == 0 {
            deck[..size].to_vec()
        } else {
            let mut pool: Vec<u8> = (0..52u8).filter(|&c| rank(c) >= 3 && rank(c) <= 9 && suit(c) < 3).collect();
            rng.shuffle(&mut pool);
            pool[..size].to_vec()
        };
        let a = best_arrangement(&hand);
        check_arrangement(&hand, &a);
        assert_eq!(a.points, brute_min(&hand), "hand {hand:?}");
        checked += 1;
    }
    assert_eq!(checked, 150);
}

// ------------------------------------------------------------ lay-off rule

fn laid(kind: MeldKind, cards: &str) -> LaidMeld {
    LaidMeld { kind, cards: ids(cards), laid_off: Vec::new() }
}

#[test]
fn layoff_extends_sets_and_runs() {
    let set3 = laid(MeldKind::Set, "7S 7D 7H");
    assert!(set3.accepts(parse_id("7C").unwrap()));
    assert!(!set3.accepts(parse_id("8C").unwrap()));
    let set4 = laid(MeldKind::Set, "7S 7D 7H 7C");
    assert!(!set4.accepts(parse_id("7C").unwrap()));
    let run = laid(MeldKind::Run, "4H 5H 6H");
    assert!(run.accepts(parse_id("3H").unwrap()));
    assert!(run.accepts(parse_id("7H").unwrap()));
    assert!(!run.accepts(parse_id("8H").unwrap()));
    assert!(!run.accepts(parse_id("7S").unwrap()));
    let mut run = run;
    run.laid_off.push(parse_id("7H").unwrap());
    assert!(run.accepts(parse_id("8H").unwrap()), "extends a card laid off earlier");
    run.laid_off.push(parse_id("3H").unwrap());
    assert!(run.accepts(parse_id("2H").unwrap()));
    assert!(!run.accepts(parse_id("9H").unwrap()));
}

#[test]
fn layoff_aces_are_low_only() {
    let high = laid(MeldKind::Run, "JS QS KS");
    assert!(!high.accepts(parse_id("AS").unwrap()));
    assert!(high.accepts(parse_id("10S").unwrap()));
    let low = laid(MeldKind::Run, "AS 2S 3S");
    assert!(!low.accepts(parse_id("KS").unwrap()));
    assert!(low.accepts(parse_id("4S").unwrap()));
}

#[test]
fn layoff_prefers_the_run_when_both_fit() {
    let melds = vec![laid(MeldKind::Set, "7S 7D 7H"), laid(MeldKind::Run, "4C 5C 6C")];
    let c = parse_id("7C").unwrap();
    assert_eq!(lay_off_target(&melds, c), Some(1));
    assert_eq!(lay_off_target(&melds, parse_id("8D").unwrap()), None);
    // with no run to join, the set takes it
    assert_eq!(lay_off_target(&melds[..1], c), Some(0));
}

// ------------------------------------------------------------ hand flow

const KNOCKER: &str = "7S 7D 7H 4C 5C 6C 9S 9D 9H 2D KD";

/// Seat 0 holds KNOCKER (11 cards) in the discard step; seat 1 holds a defender hand.
fn knock_position(defender: &str) -> Match {
    rig(gin_cfg(), KNOCKER, defender, "QH", Phase::Discard, 0, 1)
}

fn knock_with(m: &mut Match, discard: &str) {
    step(m, Choice::Answer { yes: true });
    assert_eq!(m.phase, Phase::KnockDiscard);
    let c = sel(m, discard);
    step(m, c);
}

#[test]
fn knock_scores_the_deadwood_difference() {
    // knocker keeps 2D (deadwood 2); defender's best arrangement leaves 26
    let mut m = knock_position("AS 3H 5D 10C KS QS JH 2S 4S 6D");
    let before = m.scores;
    knock_with(&mut m, "KD");
    assert_eq!(m.phase, Phase::LayOff);
    assert_eq!(m.actor, 1);
    let dd = min_deadwood(&m.hands[1]);
    step(&mut m, Choice::EndPhase);
    let r = m.round.as_ref().unwrap();
    assert_eq!(r.points, i64::from(dd) - 2);
    assert_eq!(r.winner, Some(0));
    assert_eq!(m.scores[0], before[0] + i64::from(dd) - 2);
    assert_eq!(m.scores[1], 0);
    assert_eq!(m.hands_won, [1, 0]);
    // the winner deals the next hand; a new hand is on
    assert_eq!(m.dealer, 0);
    assert_eq!(m.hand_no, 2);
    assert_eq!(m.phase, Phase::Offer);
    assert_eq!(m.actor, 1);
}

#[test]
fn undercut_gives_the_defender_the_difference_and_a_bonus() {
    // defender: runs/sets leaving only 1 deadwood (AS)
    let mut m = knock_position("AS 3H 3D 3C 10S JS QS 8H 8D 8C");
    knock_with(&mut m, "KD");
    step(&mut m, Choice::EndPhase);
    let r = m.round.clone().unwrap();
    assert_eq!(r.winner, Some(1));
    assert_eq!(r.points, 1 + 25, "knocker has 2, defender 1 (difference 1) plus the undercut bonus");
    assert_eq!(m.scores, [0, 26]);
    assert_eq!(m.dealer, 1);
    assert!(r.lines.iter().any(|l| l.1 == "undercut bonus" && l.2 == 25 && l.0 == 1));
}

#[test]
fn equal_deadwood_is_an_undercut() {
    // defender also ends with 2 deadwood (2S)
    let mut m = knock_position("2S 3H 3D 3C 10S JS QS 8H 8D 8C");
    knock_with(&mut m, "KD");
    step(&mut m, Choice::EndPhase);
    let r = m.round.clone().unwrap();
    assert_eq!(r.winner, Some(1));
    assert_eq!(r.points, 25);
    assert_eq!(r.lines.len(), 1);
    assert_eq!(m.scores, [0, 25]);
}

#[test]
fn gin_hand_scores_without_layoffs() {
    // 10 cards that are all melded after throwing KD
    let mut m = rig(gin_cfg(), "7S 7D 7H 4C 5C 6C 9S 9D 9H 9C KD", "AS 3H 5D 10C KS QS JH 2S 4S 6D", "QH", Phase::Discard, 0, 1);
    let dd = min_deadwood(&m.hands[1]);
    knock_with(&mut m, "KD");
    // gin: no lay-off step, the hand is scored at once and the next one dealt
    assert_eq!(m.hand_no, 2);
    let r = m.round.clone().unwrap();
    assert!(r.gin);
    assert_eq!(r.status, super::view::RoundStatus::Scored);
    assert_eq!(r.points, 25 + i64::from(dd));
    assert_eq!(m.scores, [25 + i64::from(dd), 0]);
    assert_eq!(r.lines[0], (0, "gin bonus", 25));
}

#[test]
fn gin_cannot_be_undercut() {
    // the defender has no deadwood at all, the knocker still wins with the gin bonus
    let mut m = rig(gin_cfg(), "7S 7D 7H 4C 5C 6C 9S 9D 9H 9C KD", "AS 2S 3S 4S 5S 6S 8H 8D 8C QH", "2C", Phase::Discard, 0, 1);
    m.hands[1].retain(|&c| c != parse_id("QH").unwrap());
    m.hands[1].push(parse_id("7C").unwrap());
    m.hands[1].sort_unstable();
    // defender: AS-6S run, 8H 8D 8C set, 7C leftover => deadwood 7
    knock_with(&mut m, "KD");
    let r = m.round.clone().unwrap();
    assert!(r.gin && r.winner == Some(0));
    assert_eq!(r.points, 25 + 7);
}

#[test]
fn layoffs_extend_earlier_layoffs_and_lower_the_defenders_deadwood() {
    let defender = "7C 8C 9C 3C KS QS JH 2S 4S 6D";
    let mut m = knock_position(defender);
    knock_with(&mut m, "KD");
    assert_eq!(m.phase, Phase::LayOff);
    let layable = |m: &Match| -> Vec<String> { m.layable().into_iter().map(cards::id).collect() };
    let mut l = layable(&m);
    l.sort();
    // 8C does not fit yet; 9C fits the nines
    assert_eq!(l, vec!["3C", "7C", "9C"]);
    let c = sel(&m, "7C");
    step(&mut m, c);
    assert!(layable(&m).contains(&"8C".to_string()), "8C extends the 7C just laid off");
    let c = sel(&m, "8C");
    step(&mut m, c);
    // 9C now continues the run (preferred over the set of nines)
    let c = sel(&m, "9C");
    step(&mut m, c);
    let c = sel(&m, "3C");
    step(&mut m, c);
    let round = m.round.as_ref().unwrap();
    let run = round.seats[0].melds.iter().find(|x| x.kind == MeldKind::Run).unwrap();
    assert_eq!(run.laid_off, ids("7C 8C 9C 3C"));
    let nines = round.seats[0].melds.iter().find(|x| x.kind == MeldKind::Set && rank(x.cards[0]) == 9).unwrap();
    assert!(nines.laid_off.is_empty());
    step(&mut m, Choice::EndPhase);
    let r = m.round.as_ref().unwrap();
    // defender keeps KS QS JH 2S 4S 6D: 10+10+10+2+4+6 = 42 deadwood, knocker has 2
    assert_eq!(r.seats[1].points, 42);
    assert_eq!(r.points, 40);
    assert_eq!(r.winner, Some(0));
}

#[test]
fn a_nine_goes_to_the_set_when_no_run_fits() {
    let mut m = knock_position("9C KS QS JH 2S 4S 6D AH 3D 8D");
    knock_with(&mut m, "KD");
    let c = sel(&m, "9C");
    step(&mut m, c);
    let round = m.round.as_ref().unwrap();
    let nines = round.seats[0].melds.iter().find(|x| x.kind == MeldKind::Set && rank(x.cards[0]) == 9).unwrap();
    assert_eq!(nines.laid_off, ids("9C"));
}

#[test]
fn a_laid_off_hand_can_empty_and_still_score() {
    // the defender lays off everything: deadwood 0 against the knocker's 2 is an undercut
    let mut m = knock_position("3C 7C 8C 9C 10C JC QC KC AC 2C");
    // the clubs 3..KC, AC 2C: all lie on the 4-6C run
    knock_with(&mut m, "KD");
    for card in ["3C", "7C", "8C", "9C", "2C", "10C", "JC", "QC", "KC", "AC"] {
        let c = sel(&m, card);
        if m.legal_choices().contains(&c) {
            step(&mut m, c);
        }
    }
    assert!(m.hands[1].is_empty() || m.legal_choices().len() >= 1);
    step(&mut m, Choice::EndPhase);
    let r = m.round.as_ref().unwrap();
    assert_eq!(r.winner, Some(1));
}

#[test]
fn the_card_just_taken_from_the_discard_pile_cannot_be_discarded() {
    let mut m = rig(gin_cfg(), "7S 4C 5C 6C 9S 9D 9H 2D KD AH", "AS 3H 5D 10C KS QS JH 2S 4S 6D", "7D", Phase::Draw { stock_only: false }, 0, 1);
    step(&mut m, Choice::Mode { index: 1 });
    let taken = sel(&m, "7D");
    let legal = m.legal_choices();
    assert!(!legal.contains(&taken));
    assert_eq!(legal.iter().filter(|c| matches!(c, Choice::Select { .. })).count(), 10);
    // after drawing from the stock the restriction is gone on the next turn: take it again later
    let mut m = rig(gin_cfg(), "7S 4C 5C 6C 9S 9D 9H 2D KD AH", "AS 3H 5D 10C KS QS JH 2S 4S 6D", "7D", Phase::Draw { stock_only: false }, 0, 1);
    step(&mut m, Choice::Mode { index: 0 });
    assert_eq!(m.legal_choices().iter().filter(|c| matches!(c, Choice::Select { .. })).count(), 11);
}

#[test]
fn knock_discard_also_excludes_the_taken_card_and_can_be_cancelled() {
    // taking 9C makes the hand 7S 7D 7H + 4C 5C 6C + 9S 9D 9H + 9C ... knock leaves 9C or another card out
    let mut m = rig(gin_cfg(), "7S 7D 7H 4C 5C 6C 9S 9D 9H 2D", "AS 3H 5D 10C KS QS JH 2S 4S 6D", "9C", Phase::Draw { stock_only: false }, 0, 1);
    step(&mut m, Choice::Mode { index: 1 });
    step(&mut m, Choice::Answer { yes: true });
    let taken = sel(&m, "9C");
    assert!(!m.legal_choices().contains(&taken));
    // cancel returns to the plain discard step with the same hand
    step(&mut m, Choice::Answer { yes: false });
    assert_eq!(m.phase, Phase::Discard);
    assert_eq!(m.hands[0].len(), 11);
}

#[test]
fn first_upcard_offer_order_and_stock_only_after_two_passes() {
    let mut m = rig(gin_cfg(), "7S 4C 5C 6C 9S 9D 9H 2D KD AH", "AS 3H 5D 10C KS QS JH 2S 4S 6D", "7D", Phase::Offer, 0, 1);
    assert_eq!(m.legal_choices(), vec![Choice::Mode { index: 1 }, Choice::Pass]);
    step(&mut m, Choice::Pass);
    assert_eq!((m.phase, m.actor), (Phase::Offer, 1), "the dealer is asked next");
    step(&mut m, Choice::Pass);
    assert_eq!(m.phase, Phase::Draw { stock_only: true });
    assert_eq!(m.actor, 0);
    assert_eq!(m.legal_choices(), vec![Choice::Mode { index: 0 }]);
    // taking the upcard: discard step with the upcard barred
    let mut m = rig(gin_cfg(), "7S 4C 5C 6C 9S 9D 9H 2D KD AH", "AS 3H 5D 10C KS QS JH 2S 4S 6D", "7D", Phase::Offer, 0, 1);
    step(&mut m, Choice::Mode { index: 1 });
    assert_eq!(m.phase, Phase::Discard);
    assert!(!m.legal_choices().contains(&sel(&m, "7D")));
    let c = sel(&m, "KD");
    step(&mut m, c);
    assert_eq!((m.phase, m.actor), (Phase::Draw { stock_only: false }, 1));
}

#[test]
fn a_hand_is_void_when_the_stock_is_down_to_two() {
    let mut m = rig(gin_cfg(), "7S 4C 5C 6C 9S 9D 9H 2D KD AH QS", "AS 3H 5D 10C KS 8S JH 2S 4S 6D", "7D", Phase::Discard, 0, 1);
    m.stock.truncate(3);
    let c = sel(&m, "QS");
    step(&mut m, c);
    assert_eq!(m.phase, Phase::Draw { stock_only: false }, "three left: play on");
    let mut m = rig(gin_cfg(), "7S 4C 5C 6C 9S 9D 9H 2D KD AH QS", "AS 3H 5D 10C KS 8S JH 2S 4S 6D", "7D", Phase::Discard, 0, 1);
    m.stock.truncate(2);
    let c = sel(&m, "QS");
    step(&mut m, c);
    let r = m.round.as_ref().unwrap();
    assert_eq!(r.status, super::view::RoundStatus::Void);
    assert_eq!(r.winner, None);
    assert_eq!(m.scores, [0, 0]);
    assert_eq!(m.dealer, 1, "the same dealer deals again");
    assert_eq!(m.hand_no, 2);
    assert_eq!(m.phase, Phase::Offer);
    assert_eq!(m.stock.len() + m.discard.len() + m.hands[0].len() + m.hands[1].len(), 52);
}

#[test]
fn game_bonus_line_bonus_and_shutout() {
    // seat 0 at 90 with three hands won, seat 1 at 0: a knock worth 40 ends it
    let mut m = knock_position("7C 8C 9C 3C KS QS JH 2S 4S 6D");
    m.scores = [90, 0];
    m.hands_won = [3, 0];
    knock_with(&mut m, "KD");
    step(&mut m, Choice::EndPhase);
    assert_eq!(m.phase, Phase::Over);
    let result = m.result.clone().unwrap();
    assert_eq!((result.winner, result.reason), (Some(0), EndReason::Score));
    let t = m.tally.clone().unwrap();
    assert!(t.shutout);
    assert_eq!(t.seats[0].points, 90 + m.round.as_ref().unwrap().points);
    assert_eq!(t.seats[0].hands_won, 4);
    assert_eq!(t.seats[0].line_bonus, 100);
    assert_eq!(t.seats[0].game_bonus, 200);
    assert_eq!(t.seats[0].total, t.seats[0].points + 100 + 200);
    assert_eq!(t.seats[1].total, 0);
    assert!(m.legal_choices().is_empty());
    assert_eq!(m.view(0).tally.unwrap().target, 100);
    assert_eq!(m.view(0).phase, "match-over");
}

#[test]
fn game_bonus_without_shutout_and_loser_line_bonus() {
    let mut m = knock_position("7C 8C 9C 3C KS QS JH 2S 4S 6D");
    m.scores = [90, 30];
    m.hands_won = [3, 2];
    knock_with(&mut m, "KD");
    step(&mut m, Choice::EndPhase);
    let t = m.tally.clone().unwrap();
    assert!(!t.shutout);
    assert_eq!(t.seats[0].game_bonus, 100);
    assert_eq!(t.seats[1].game_bonus, 0);
    assert_eq!(t.seats[1].line_bonus, 50);
    assert_eq!(t.seats[1].total, 30 + 50);
    assert_eq!(t.seats[0].total, t.seats[0].points + 100 + 100);
}

#[test]
fn a_match_goes_on_below_the_target() {
    let mut m = knock_position("7C 8C 9C 3C KS QS JH 2S 4S 6D");
    m.scores = [10, 10];
    knock_with(&mut m, "KD");
    step(&mut m, Choice::EndPhase);
    assert_eq!(m.phase, Phase::Offer);
    assert!(m.result.is_none());
    assert!(m.tally.is_none());
}

#[test]
fn single_hand_option_ends_after_one_scored_hand() {
    let cfg: Config = serde_json::from_str(r#"{"target_score": null}"#).unwrap();
    let mut m = rig(cfg.clone(), KNOCKER, "7C 8C 9C 3C KS QS JH 2S 4S 6D", "QH", Phase::Discard, 0, 1);
    knock_with(&mut m, "KD");
    step(&mut m, Choice::EndPhase);
    let r = m.result.clone().unwrap();
    assert_eq!((r.winner, r.reason), (Some(0), EndReason::Score));
    assert!(m.tally.is_none(), "no game or line bonuses in a single hand");
    // a void hand is dealt again instead of ending the game
    let mut m = rig(cfg, "7S 4C 5C 6C 9S 9D 9H 2D KD AH QS", "AS 3H 5D 10C KS 8S JH 2S 4S 6D", "7D", Phase::Discard, 0, 1);
    m.stock.truncate(2);
    let c = sel(&m, "QS");
    step(&mut m, c);
    assert!(m.result.is_none());
    assert_eq!(m.hand_no, 2);
}

#[test]
fn straight_gin_option_allows_only_going_out() {
    let cfg: Config = serde_json::from_str(r#"{"knock_limit": 0}"#).unwrap();
    let m = rig(cfg.clone(), KNOCKER, "7C 8C 9C 3C KS QS JH 2S 4S 6D", "QH", Phase::Discard, 0, 1);
    assert!(!m.legal_choices().contains(&Choice::Answer { yes: true }), "2 deadwood is not enough");
    let m = rig(cfg, "7S 7D 7H 4C 5C 6C 9S 9D 9H 3C KD", "7C 8C 9C JC KS QS JH 2S 4S 6D", "QH", Phase::Discard, 0, 1);
    assert!(m.legal_choices().contains(&Choice::Answer { yes: true }));
}

#[test]
fn config_rejects_bad_options() {
    assert!(serde_json::from_str::<Config>(r#"{"nope": 1}"#).is_err());
    let mut c = gin_cfg();
    c.hand_size = 3;
    assert!(c.validate().is_err());
    let mut c = gin_cfg();
    c.void_at_stock = 0;
    assert!(c.validate().is_err());
    assert!(gin_cfg().validate().is_ok());
}

// ------------------------------------------------------------ hidden information

fn handles_in(v: &serde_json::Value, out: &mut BTreeSet<u64>, texts: &mut BTreeSet<String>) {
    match v {
        serde_json::Value::Object(o) => {
            for (k, x) in o {
                if (k == "handle" || k == "card") && x.is_u64() {
                    out.insert(x.as_u64().unwrap());
                }
                if k == "id" {
                    if let Some(s) = x.as_str() {
                        texts.insert(s.to_string());
                    }
                }
                handles_in(x, out, texts);
            }
        }
        serde_json::Value::Array(a) => a.iter().for_each(|x| handles_in(x, out, texts)),
        _ => {}
    }
}

/// Another world the viewer cannot tell apart: the opponent's hand and the stock hold other cards, in another
/// order, and the generator that decides the future differs.
fn scramble(m: &Match, viewer: usize, rng: &mut Rng) -> Match {
    let mut alt = m.clone();
    let other = 1 - viewer;
    let mut pool: Vec<u8> = alt.hands[other].iter().chain(&alt.stock).copied().collect();
    rng.shuffle(&mut pool);
    let n = alt.hands[other].len();
    alt.hands[other] = pool[..n].to_vec();
    alt.hands[other].sort_unstable();
    alt.stock = pool[n..].to_vec();
    alt.rng = Rng::new(rng.next_u64());
    alt
}

#[test]
fn views_do_not_leak_hidden_cards_over_many_hands() {
    let mut rng = Rng::new(99);
    let mut positions = 0u32;
    let mut changed = 0u32;
    for seed in 0..20u64 {
        let mut m = Match::new(gin_cfg(), seed);
        let mut pick = Rng::new(seed + 1000);
        let mut steps = 0;
        while m.result.is_none() && steps < 400 {
            steps += 1;
            for viewer in 0..2 {
                let v = m.view(viewer);
                let base = serde_json::to_string(&v).unwrap();
                let alt = scramble(&m, viewer, &mut rng);
                changed += (alt.hands != m.hands) as u32;
                assert_eq!(base, serde_json::to_string(&alt.view(viewer)).unwrap(), "view leak, seed {seed}, viewer {viewer}, phase {:?}", m.phase);
                // The opponent's hand and the stock, minus whatever is public anyway, never show up.
                let mut legit: BTreeSet<u8> = m.discard.iter().chain(&m.hands[viewer]).copied().collect();
                if let Some(r) = &m.round {
                    if r.status != RoundStatus::LayingOff || r.knocker == Some(viewer) {
                        legit.extend(r.knock_card);
                    }
                    for (seat, s) in r.seats.iter().enumerate() {
                        if !s.revealed && !(r.status == RoundStatus::Void && seat == viewer) {
                            continue;
                        }
                        for mm in &s.melds {
                            legit.extend(mm.cards.iter().chain(&mm.laid_off));
                        }
                        legit.extend(&s.deadwood);
                    }
                }
                let forbidden: Vec<u8> = m.hands[1 - viewer].iter().chain(&m.stock).copied().filter(|c| !legit.contains(c)).collect();
                let json: serde_json::Value = serde_json::from_str(&base).unwrap();
                let (mut handles, mut texts) = (BTreeSet::new(), BTreeSet::new());
                handles_in(&json, &mut handles, &mut texts);
                for c in forbidden {
                    assert!(!handles.contains(&u64::from(m.handles[usize::from(c)])), "handle of hidden card {} shown", cards::id(c));
                    assert!(!texts.contains(&cards::id(c)), "hidden card {} named", cards::id(c));
                }
                positions += 1;
            }
            let legal = m.legal_choices();
            let c = legal[pick.below(legal.len() as u64) as usize];
            m.apply(c);
        }
    }
    assert!(positions > 800 && changed > 600, "{positions} {changed}");
}

/// Play random legal moves until `stop` says the position is the one wanted.
fn play_until(seed: u64, stop: impl Fn(&Match) -> bool) -> Option<Match> {
    for s in 0..60u64 {
        let mut m = Match::new(gin_cfg(), seed + s);
        let mut pick = Rng::new(seed + s + 7);
        for _ in 0..600 {
            if m.result.is_some() {
                break;
            }
            if stop(&m) {
                return Some(m);
            }
            let legal = m.legal_choices();
            let c = legal[pick.below(legal.len() as u64) as usize];
            m.apply(c);
        }
    }
    None
}

#[test]
fn the_knock_discard_is_hidden_from_the_defender_until_the_hand_is_scored() {
    let m = play_until(11, |m| m.phase == Phase::LayOff && !m.round.as_ref().unwrap().gin).expect("a knock with lay-off");
    let k = m.knocker.unwrap();
    let card = m.round.as_ref().unwrap().knock_card.unwrap();
    let own = m.view(k);
    assert_eq!(own.round.as_ref().unwrap().knock_card.as_ref().map(|c| c.id.clone()), Some(cards::id(card)));
    for viewer in [1 - k, 2] {
        let v = m.view(viewer);
        assert!(v.round.as_ref().unwrap().knock_card.is_none());
        let json = serde_json::to_string(&v).unwrap();
        assert!(!json.contains(&format!("\"handle\":{}", m.handles[usize::from(card)])), "knock card handle shown");
        assert!(!json.contains(&format!("\"id\":\"{}\"", cards::id(card))), "knock card named");
    }
    let mut after = m.clone();
    while after.phase == Phase::LayOff {
        after.apply(Choice::EndPhase);
    }
    if let Some(r) = after.view(1 - k).round {
        if r.hand == m.round.as_ref().unwrap().hand {
            assert_eq!(r.knock_card.map(|c| c.id), Some(cards::id(card)), "public once scored");
        }
    }
}

#[test]
fn a_void_hand_shows_only_the_viewers_own_arrangement() {
    let m = play_until(500, |m| m.round.as_ref().is_some_and(|r| r.status == RoundStatus::Void)).expect("a void hand");
    let r = m.round.as_ref().unwrap();
    for viewer in 0..2usize {
        let v = m.view(viewer).round.unwrap();
        let mine = &v.seats[viewer];
        assert!(mine.revealed);
        assert!(mine.melds.iter().map(|x| x.cards.len()).sum::<usize>() + mine.deadwood.len() >= 1);
        let theirs = &v.seats[1 - viewer];
        assert!(!theirs.revealed && theirs.melds.is_empty() && theirs.deadwood.is_empty() && theirs.deadwood_points == 0);
        let json = serde_json::to_string(&v).unwrap();
        let other = &r.seats[1 - viewer];
        for c in other.melds.iter().flat_map(|x| x.cards.iter()).chain(&other.deadwood) {
            assert!(!json.contains(&format!("\"id\":\"{}\"", cards::id(*c))), "opponent card shown");
        }
    }
}
