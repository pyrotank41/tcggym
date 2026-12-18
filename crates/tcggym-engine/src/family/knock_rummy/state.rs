//! The knock-rummy match: deal, upcard offer, draw and discard, knock, lay-off, scoring and the match to a
//! target. One `Match` is the whole game; all randomness comes from its seeded generator, so the seed and
//! the recorded choices rebuild it exactly.

use super::cards::{self, DECK_SIZE};
use super::melds::{LaidMeld, best_arrangement, lay_off_target, min_deadwood};
use super::view::*;
use crate::pack::fnv1a;
use crate::rng::Rng;
use crate::state::{Choice, EndReason, GameResult, Handle};
use crate::view::{CardView, CounterView, PlayerView, View, ZoneView};
use serde::Deserialize;

/// Hands (void ones included) after which a match that has not reached its target is stopped.
pub const MAX_HANDS: u32 = 1000;

fn d_hand() -> usize {
    10
}
fn d_knock() -> u32 {
    10
}
fn d_25() -> i64 {
    25
}
fn d_game() -> i64 {
    100
}
fn d_shutout() -> i64 {
    200
}
fn d_target() -> Option<i64> {
    Some(100)
}
fn d_void() -> usize {
    2
}

/// The options of the `knock-rummy` family (the `family` object of the ruleset file, without `name`).
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    #[serde(default = "d_hand")]
    pub hand_size: usize,
    /// Most deadwood points a knock may leave. 0 means only going out with no deadwood (straight gin).
    #[serde(default = "d_knock")]
    pub knock_limit: u32,
    #[serde(default = "d_25")]
    pub gin_bonus: i64,
    #[serde(default = "d_25")]
    pub undercut_bonus: i64,
    #[serde(default = "d_25")]
    pub line_bonus: i64,
    #[serde(default = "d_game")]
    pub game_bonus: i64,
    #[serde(default = "d_shutout")]
    pub shutout_game_bonus: i64,
    /// Points that end the match; `null` plays a single scored hand.
    #[serde(default = "d_target")]
    pub target_score: Option<i64>,
    /// A hand with this many stock cards or fewer after a plain discard is void.
    #[serde(default = "d_void")]
    pub void_at_stock: usize,
    #[serde(default)]
    pub layoff_after_gin: bool,
}

impl Config {
    pub fn validate(&self) -> Result<(), String> {
        if !(5..=10).contains(&self.hand_size) {
            return Err("hand_size must be between 5 and 10".into());
        }
        if self.knock_limit > 100 {
            return Err("knock_limit must be at most 100".into());
        }
        for (name, v) in [("gin_bonus", self.gin_bonus), ("undercut_bonus", self.undercut_bonus), ("line_bonus", self.line_bonus), ("game_bonus", self.game_bonus), ("shutout_game_bonus", self.shutout_game_bonus)] {
            if !(0..=10_000).contains(&v) {
                return Err(format!("{name} must be between 0 and 10000"));
            }
        }
        if let Some(t) = self.target_score {
            if !(1..=100_000).contains(&t) {
                return Err("target_score must be null or between 1 and 100000".into());
            }
        }
        if self.void_at_stock < 1 || self.void_at_stock + 2 * self.hand_size + 2 > DECK_SIZE {
            return Err("void_at_stock must be at least 1 and leave a stock after the deal".into());
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Offer,
    Draw { stock_only: bool },
    Discard,
    KnockDiscard,
    LayOff,
    Over,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct RoundSeat {
    pub(super) melds: Vec<LaidMeld>,
    pub(super) deadwood: Vec<u8>,
    pub(super) points: u32,
    pub(super) revealed: bool,
}

impl RoundSeat {
    fn hidden() -> RoundSeat {
        RoundSeat { melds: Vec::new(), deadwood: Vec::new(), points: 0, revealed: false }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Round {
    pub(super) hand: u32,
    pub(super) dealer: usize,
    pub(super) status: RoundStatus,
    pub(super) knocker: Option<usize>,
    pub(super) gin: bool,
    pub(super) knock_card: Option<u8>,
    pub(super) seats: [RoundSeat; 2],
    pub(super) lines: Vec<(usize, &'static str, i64)>,
    pub(super) winner: Option<usize>,
    pub(super) points: i64,
    pub(super) scores: [i64; 2],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Tally {
    pub(super) seats: [TallySeat; 2],
    pub(super) shutout: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Match {
    pub(super) cfg: Config,
    pub(super) rng: Rng,
    /// Handle of each card (indexed by card), a random permutation fixed by the seed.
    pub(super) handles: Vec<u32>,
    pub(super) hands: [Vec<u8>; 2],
    /// Face-down; the top is the last card.
    pub(super) stock: Vec<u8>,
    /// Face-up; the top is the last card.
    pub(super) discard: Vec<u8>,
    pub(super) phase: Phase,
    pub(super) actor: usize,
    pub(super) dealer: usize,
    pub(super) hand_no: u32,
    pub(super) turn: u32,
    pub(super) scores: [i64; 2],
    pub(super) hands_won: [u32; 2],
    pub(super) just_taken: Option<u8>,
    pub(super) knocker: Option<usize>,
    pub(super) round: Option<Round>,
    pub(super) tally: Option<Tally>,
    pub(super) result: Option<GameResult>,
}

fn sorted_without(hand: &[u8], card: u8) -> Vec<u8> {
    hand.iter().copied().filter(|&c| c != card).collect()
}

impl Match {
    pub fn new(cfg: Config, seed: u64) -> Match {
        let mut handles: Vec<u32> = (0..DECK_SIZE as u32).collect();
        Rng::new(seed ^ crate::state::HANDLE_STREAM).shuffle(&mut handles);
        let mut rng = Rng::new(seed);
        let dealer = rng.below(2) as usize;
        let mut m = Match {
            cfg,
            rng,
            handles,
            hands: [Vec::new(), Vec::new()],
            stock: Vec::new(),
            discard: Vec::new(),
            phase: Phase::Offer,
            actor: 1 - dealer,
            dealer,
            hand_no: 0,
            turn: 1,
            scores: [0; 2],
            hands_won: [0; 2],
            just_taken: None,
            knocker: None,
            round: None,
            tally: None,
            result: None,
        };
        m.deal();
        m
    }

    fn deal(&mut self) {
        let mut deck: Vec<u8> = (0..DECK_SIZE as u8).collect();
        self.rng.shuffle(&mut deck);
        let n = self.cfg.hand_size;
        let mut a = deck[..n].to_vec();
        let mut b = deck[n..2 * n].to_vec();
        a.sort_unstable();
        b.sort_unstable();
        self.hands = [a, b];
        self.discard = vec![deck[2 * n]];
        self.stock = deck[2 * n + 1..].to_vec();
        self.hand_no += 1;
        self.phase = Phase::Offer;
        self.actor = 1 - self.dealer;
        self.just_taken = None;
        self.knocker = None;
    }

    // ------------------------------------------------------------ reads

    pub fn turn(&self) -> u32 {
        self.turn
    }
    pub fn actor(&self) -> usize {
        self.actor
    }
    pub fn result(&self) -> Option<&GameResult> {
        self.result.as_ref()
    }
    pub fn decision_maker(&self) -> Option<usize> {
        self.result.is_none().then_some(self.actor)
    }
    pub fn phase_name(&self) -> &'static str {
        match self.phase {
            Phase::Offer => "offer-upcard",
            Phase::Draw { .. } => "draw",
            Phase::Discard => "discard",
            Phase::KnockDiscard => "knock-discard",
            Phase::LayOff => "lay-off",
            Phase::Over => "match-over",
        }
    }
    pub fn scores(&self) -> [i64; 2] {
        self.scores
    }
    pub fn hand_number(&self) -> u32 {
        self.hand_no
    }

    fn handle(&self, card: u8) -> Handle {
        Handle(self.handles[usize::from(card)])
    }

    fn face_of(&self, h: Handle) -> Option<u8> {
        self.handles.iter().position(|&x| x == h.0).map(|p| p as u8)
    }

    fn select(&self, card: u8) -> Choice {
        Choice::Select { card: self.handle(card) }
    }

    /// Discards that would leave a knock (deadwood within the limit), for the current hand.
    pub(super) fn knock_discards(&self) -> Vec<u8> {
        let hand = &self.hands[self.actor];
        hand.iter().copied().filter(|&c| Some(c) != self.just_taken && min_deadwood(&sorted_without(hand, c)) <= self.cfg.knock_limit).collect()
    }

    /// The defender's cards that can be laid off onto the knocker's melds right now.
    pub(super) fn layable(&self) -> Vec<u8> {
        let Some(round) = &self.round else { return Vec::new() };
        let Some(k) = self.knocker else { return Vec::new() };
        self.hands[1 - k].iter().copied().filter(|&c| lay_off_target(&round.seats[k].melds, c).is_some()).collect()
    }

    pub fn legal_choices(&self) -> Vec<Choice> {
        if self.result.is_some() {
            return Vec::new();
        }
        match self.phase {
            Phase::Offer => vec![Choice::Mode { index: 1 }, Choice::Pass],
            Phase::Draw { stock_only } => {
                let mut v = vec![Choice::Mode { index: 0 }];
                if !stock_only && !self.discard.is_empty() {
                    v.push(Choice::Mode { index: 1 });
                }
                v
            }
            Phase::Discard => {
                let mut v: Vec<Choice> = self.hands[self.actor].iter().copied().filter(|&c| Some(c) != self.just_taken).map(|c| self.select(c)).collect();
                if !self.knock_discards().is_empty() {
                    v.push(Choice::Answer { yes: true });
                }
                v
            }
            Phase::KnockDiscard => {
                let mut v: Vec<Choice> = self.knock_discards().into_iter().map(|c| self.select(c)).collect();
                v.push(Choice::Answer { yes: false });
                v
            }
            Phase::LayOff => {
                let mut v: Vec<Choice> = self.layable().into_iter().map(|c| self.select(c)).collect();
                v.push(Choice::EndPhase);
                v
            }
            Phase::Over => Vec::new(),
        }
    }

    // ------------------------------------------------------------ apply

    /// Apply a choice that is known to be in `legal_choices()`.
    pub fn apply(&mut self, choice: Choice) {
        let me = self.actor;
        match (self.phase, choice) {
            (Phase::Offer, Choice::Mode { index: 1 }) => {
                let c = self.discard.pop().expect("an upcard is offered");
                self.insert_card(me, c);
                self.just_taken = Some(c);
                self.phase = Phase::Discard;
            }
            (Phase::Offer, Choice::Pass) => {
                if me == self.dealer {
                    self.phase = Phase::Draw { stock_only: true };
                    self.actor = 1 - me;
                } else {
                    self.actor = self.dealer;
                }
            }
            (Phase::Draw { .. }, Choice::Mode { index: 0 }) => {
                let c = self.stock.pop().expect("the stock is not empty");
                self.insert_card(me, c);
                self.just_taken = None;
                self.phase = Phase::Discard;
            }
            (Phase::Draw { .. }, Choice::Mode { index: 1 }) => {
                let c = self.discard.pop().expect("the discard pile is not empty");
                self.insert_card(me, c);
                self.just_taken = Some(c);
                self.phase = Phase::Discard;
            }
            (Phase::Discard, Choice::Select { card }) => {
                let c = self.face_of(card).expect("a legal choice names a card");
                self.hands[me].retain(|&x| x != c);
                self.discard.push(c);
                self.just_taken = None;
                if self.stock.len() <= self.cfg.void_at_stock {
                    self.void_hand();
                } else {
                    self.actor = 1 - me;
                    self.phase = Phase::Draw { stock_only: false };
                    self.turn += 1;
                }
            }
            (Phase::Discard, Choice::Answer { yes: true }) => self.phase = Phase::KnockDiscard,
            (Phase::KnockDiscard, Choice::Answer { yes: false }) => self.phase = Phase::Discard,
            (Phase::KnockDiscard, Choice::Select { card }) => {
                let c = self.face_of(card).expect("a legal choice names a card");
                self.knock(c);
            }
            (Phase::LayOff, Choice::Select { card }) => {
                let c = self.face_of(card).expect("a legal choice names a card");
                let k = self.knocker.expect("a lay-off follows a knock");
                self.hands[1 - k].retain(|&x| x != c);
                let round = self.round.as_mut().expect("a lay-off has a round");
                let at = lay_off_target(&round.seats[k].melds, c).expect("a legal lay-off fits a meld");
                round.seats[k].melds[at].laid_off.push(c);
            }
            (Phase::LayOff, Choice::EndPhase) => self.score_hand(),
            _ => unreachable!("apply is called with a legal choice"),
        }
    }

    fn insert_card(&mut self, seat: usize, card: u8) {
        let hand = &mut self.hands[seat];
        let at = hand.partition_point(|&c| c < card);
        hand.insert(at, card);
    }

    fn knock(&mut self, card: u8) {
        let k = self.actor;
        self.hands[k].retain(|&x| x != card);
        self.just_taken = None;
        let arr = best_arrangement(&self.hands[k]);
        let gin = arr.points == 0;
        let mut seats = [RoundSeat::hidden(), RoundSeat::hidden()];
        seats[k] = RoundSeat { melds: arr.melds.iter().map(LaidMeld::from).collect(), deadwood: arr.deadwood, points: arr.points, revealed: true };
        self.round = Some(Round {
            hand: self.hand_no,
            dealer: self.dealer,
            status: RoundStatus::LayingOff,
            knocker: Some(k),
            gin,
            knock_card: Some(card),
            seats,
            lines: Vec::new(),
            winner: None,
            points: 0,
            scores: self.scores,
        });
        self.knocker = Some(k);
        if gin && !self.cfg.layoff_after_gin {
            self.score_hand();
        } else {
            self.phase = Phase::LayOff;
            self.actor = 1 - k;
        }
    }

    fn void_hand(&mut self) {
        // Each seat's best arrangement is kept so its owner can still see it; it is only ever shown to that seat.
        let kept = |hand: &[u8]| {
            let arr = best_arrangement(hand);
            RoundSeat { melds: arr.melds.iter().map(LaidMeld::from).collect(), deadwood: arr.deadwood, points: arr.points, revealed: false }
        };
        let seats = [kept(&self.hands[0]), kept(&self.hands[1])];
        self.round = Some(Round {
            hand: self.hand_no,
            dealer: self.dealer,
            status: RoundStatus::Void,
            knocker: None,
            gin: false,
            knock_card: None,
            seats,
            lines: Vec::new(),
            winner: None,
            points: 0,
            scores: self.scores,
        });
        self.next_hand();
    }

    fn score_hand(&mut self) {
        let k = self.knocker.expect("scoring follows a knock");
        let d = 1 - k;
        let arr = best_arrangement(&self.hands[d]);
        let cfg = self.cfg.clone();
        let round = self.round.as_mut().expect("scoring has a round");
        let k_dw = i64::from(round.seats[k].points);
        let d_dw = i64::from(arr.points);
        round.seats[d] = RoundSeat { melds: arr.melds.iter().map(LaidMeld::from).collect(), deadwood: arr.deadwood, points: arr.points, revealed: true };
        round.seats[k].revealed = true;
        let mut lines: Vec<(usize, &'static str, i64)> = Vec::new();
        let winner;
        if round.gin {
            winner = k;
            lines.push((k, "gin bonus", cfg.gin_bonus));
            if d_dw > 0 {
                lines.push((k, "opponent deadwood", d_dw));
            }
        } else if k_dw < d_dw {
            winner = k;
            lines.push((k, "deadwood difference", d_dw - k_dw));
        } else {
            winner = d;
            if k_dw > d_dw {
                lines.push((d, "deadwood difference", k_dw - d_dw));
            }
            lines.push((d, "undercut bonus", cfg.undercut_bonus));
        }
        let points: i64 = lines.iter().map(|l| l.2).sum();
        self.scores[winner] += points;
        self.hands_won[winner] += 1;
        round.lines = lines;
        round.winner = Some(winner);
        round.points = points;
        round.scores = self.scores;
        round.status = RoundStatus::Scored;
        let reached = match cfg.target_score {
            Some(t) => self.scores[winner] >= t,
            None => true,
        };
        if reached {
            self.finish_match(Some(winner), EndReason::Score);
        } else {
            self.dealer = winner;
            self.next_hand();
        }
    }

    fn next_hand(&mut self) {
        if self.hand_no >= MAX_HANDS {
            let w = match self.scores[0].cmp(&self.scores[1]) {
                std::cmp::Ordering::Greater => Some(0),
                std::cmp::Ordering::Less => Some(1),
                std::cmp::Ordering::Equal => None,
            };
            self.finish_match(w, EndReason::TurnLimit);
            return;
        }
        self.turn += 1;
        self.deal();
    }

    fn finish_match(&mut self, winner: Option<usize>, reason: EndReason) {
        if let (Some(target), Some(w)) = (self.cfg.target_score, winner) {
            if reason == EndReason::Score {
                let l = 1 - w;
                let shutout = self.scores[l] == 0;
                let game = if shutout { self.cfg.shutout_game_bonus } else { self.cfg.game_bonus };
                let _ = target;
                let seat = |s: usize| {
                    let line = self.cfg.line_bonus * i64::from(self.hands_won[s]);
                    let g = if s == w { game } else { 0 };
                    TallySeat { seat: s, points: self.scores[s], hands_won: self.hands_won[s], line_bonus: line, game_bonus: g, total: self.scores[s] + line + g }
                };
                self.tally = Some(Tally { seats: [seat(0), seat(1)], shutout });
            }
        }
        self.result = Some(GameResult { winner, reason });
        self.phase = Phase::Over;
    }

    // ------------------------------------------------------------ hash

    pub fn hash(&self, seed: u64) -> String {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mut w = |x: u64| fnv1a(&mut h, &x.to_le_bytes());
        w(0x6b72_0001);
        w(seed);
        for x in self.rng.state_words() {
            w(x);
        }
        for x in &self.handles {
            w(u64::from(*x));
        }
        for hand in &self.hands {
            w(hand.len() as u64);
            for &c in hand {
                w(u64::from(c));
            }
        }
        for pile in [&self.stock, &self.discard] {
            w(pile.len() as u64);
            for &c in pile {
                w(u64::from(c));
            }
        }
        w(match self.phase {
            Phase::Offer => 1,
            Phase::Draw { stock_only: false } => 2,
            Phase::Draw { stock_only: true } => 3,
            Phase::Discard => 4,
            Phase::KnockDiscard => 5,
            Phase::LayOff => 6,
            Phase::Over => 7,
        });
        for x in [self.actor as u64, self.dealer as u64, u64::from(self.hand_no), u64::from(self.turn), self.just_taken.map_or(99, u64::from), self.knocker.map_or(9, |k| k as u64)] {
            w(x);
        }
        for s in 0..2 {
            w(self.scores[s] as u64);
            w(u64::from(self.hands_won[s]));
        }
        if let Some(r) = &self.round {
            w(0x7264);
            w(u64::from(r.hand));
            w(r.status as u64);
            w(u64::from(r.gin));
            w(r.knock_card.map_or(99, u64::from));
            for seat in &r.seats {
                w(u64::from(seat.revealed));
                for m in &seat.melds {
                    w(m.kind as u64);
                    for &c in m.cards.iter().chain(&m.laid_off) {
                        w(u64::from(c));
                    }
                    w(m.laid_off.len() as u64);
                }
                for &c in &seat.deadwood {
                    w(u64::from(c));
                }
            }
            w(r.points as u64);
            w(r.winner.map_or(9, |x| x as u64));
        }
        match &self.result {
            None => w(0),
            Some(r) => {
                w(1);
                w(r.winner.map_or(u64::MAX, |x| x as u64));
                w(match r.reason {
                    EndReason::Score => 1,
                    _ => 2,
                });
            }
        }
        format!("{h:016x}")
    }

    // ------------------------------------------------------------ views

    fn card_view(&self, card: u8) -> CardView {
        CardView {
            handle: self.handle(card),
            id: cards::id(card),
            rested: false,
            face_up: false,
            mods: Vec::new(),
            attached: Vec::new(),
            entered: 0,
            effective: Vec::new(),
            flags: Vec::new(),
            grants: Vec::new(),
            bases: Vec::new(),
        }
    }

    fn card_views(&self, list: &[u8]) -> Vec<CardView> {
        list.iter().map(|&c| self.card_view(c)).collect()
    }

    fn round_view(&self, r: &Round, viewer: usize) -> RoundView {
        RoundView {
            hand: r.hand,
            dealer: r.dealer,
            status: r.status,
            knocker: r.knocker,
            gin: r.gin,
            // The knocker's face-down discard stays hidden from everyone else until the hand is scored.
            knock_card: r.knock_card.filter(|_| r.status != RoundStatus::LayingOff || r.knocker == Some(viewer)).map(|c| self.card_view(c)),
            seats: r
                .seats
                .iter()
                .enumerate()
                .map(|(seat, s)| {
                    // A void hand is never revealed, but its owner sees their own arrangement.
                    let own_void = r.status == RoundStatus::Void && seat == viewer;
                    if !s.revealed && !own_void {
                        return RoundSeatView { seat, melds: Vec::new(), deadwood: Vec::new(), deadwood_points: 0, revealed: false };
                    }
                    RoundSeatView {
                        seat,
                        melds: s.melds.iter().map(|m| MeldView { kind: m.kind, cards: self.card_views(&m.cards), laid_off: self.card_views(&m.laid_off) }).collect(),
                        deadwood: self.card_views(&s.deadwood),
                        deadwood_points: i64::from(s.points),
                        revealed: true,
                    }
                })
                .collect(),
            lines: r.lines.iter().map(|&(seat, label, points)| ScoreLine { seat, label: label.to_string(), points }).collect(),
            winner: r.winner,
            points: r.points,
            scores: r.scores.to_vec(),
        }
    }

    pub fn view(&self, viewer: usize) -> View {
        let seated = viewer < 2;
        let players = (0..2)
            .map(|seat| PlayerView {
                seat,
                alive: true,
                counters: vec![CounterView { name: "score".into(), value: self.scores[seat] }, CounterView { name: "hands-won".into(), value: i64::from(self.hands_won[seat]) }],
                zones: vec![ZoneView {
                    name: "hand".into(),
                    count: self.hands[seat].len(),
                    cards: (seat == viewer).then(|| self.card_views(&self.hands[seat])),
                    face_up: Vec::new(),
                }],
                rules: Vec::new(),
                delayed: Vec::new(),
                deck_out_pending: false,
                turn_log: Vec::new(),
                extra_turns: 0,
            })
            .collect();
        let table = vec![
            ZoneView { name: "stock".into(), count: self.stock.len(), cards: None, face_up: Vec::new() },
            ZoneView { name: "discard".into(), count: self.discard.len(), cards: Some(self.card_views(&self.discard)), face_up: Vec::new() },
        ];
        let melds = (seated && self.phase != Phase::Over).then(|| {
            let arr = best_arrangement(&self.hands[viewer]);
            MeldsView {
                melds: arr.melds.iter().map(|m| ArrangedMeld { kind: m.kind, cards: self.card_views(&m.cards) }).collect(),
                deadwood: self.card_views(&arr.deadwood),
                deadwood_points: i64::from(arr.points),
            }
        });
        let tally = self.tally.as_ref().map(|t| TallyView { target: self.cfg.target_score.unwrap_or(0), seats: t.seats.to_vec(), shutout: t.shutout });
        let dm = self.decision_maker();
        View {
            viewer,
            turn: self.turn,
            active: self.actor,
            phase: self.phase_name().to_string(),
            decision_maker: dm,
            result: self.result.clone(),
            players,
            prompt: None,
            legal_choices: if dm == Some(viewer) { self.legal_choices() } else { Vec::new() },
            table,
            melds,
            round: self.round.as_ref().map(|r| self.round_view(r, viewer)),
            deal: Some(DealView { hand: self.hand_no, dealer: self.dealer, target_score: self.cfg.target_score, knock_limit: i64::from(self.cfg.knock_limit) }),
            tally,
        }
    }
}
