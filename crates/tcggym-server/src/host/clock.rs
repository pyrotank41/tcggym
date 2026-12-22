//! Shared round clock, mirroring desktop round.ts for Life tiebreaks. All timestamps
//! are in referee uptime milliseconds. A restart resumes the committed uptime.
use super::*;
use tcggym_engine::view::CardPlace;

const CONTACT: u64 = 5_000;
const EXTRA: u64 = 300_000;
const GRACE: u64 = 90_000;
/// After time is up, an absent player to move forfeits finishing an open effect.
const ABSENT: u64 = EXTRA;
/// An untimed game ends without a winner once the player to move is this silent.
const IDLE: u64 = 1_800_000;
/// While a missing player's grace runs down, save the clock this often.
const SAVE: u64 = 5_000;

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Clock {
    pub view: ClockView,
    last: u64,
    seen: [u64; 2],
    pub(super) last_life: Option<usize>,
    /// The saved clock can't reproduce this one. Not part of the record.
    #[serde(skip)]
    unsaved: bool,
    #[serde(skip)]
    saved: u64,
}

impl Clock {
    pub fn new(timer: Timer, now: u64) -> Self {
        Self {
            view: ClockView {
                timer,
                elapsed_ms: 0,
                spent_ms: [0; 2],
                grace_ms: [GRACE; 2],
                paused: false,
                overtime_turn: None,
            },
            last: now,
            seen: [now; 2],
            last_life: None,
            unsaved: false,
            saved: now,
        }
    }
    /// Whether to save this clock between moves. A restart charges the time
    /// since the last save to the player to move, exactly as play would have,
    /// so a running clock needs no save. Grace spent on a missing player and
    /// the turn overtime began can't be derived again.
    pub fn take_unsaved(&mut self, now: u64) -> bool {
        let due = self.unsaved && now.saturating_sub(self.saved) >= SAVE;
        if due {
            self.unsaved = false;
            self.saved = now;
        }
        due
    }
    pub fn contact(&mut self, viewer: usize, now: u64, due: Option<usize>) {
        self.seen[viewer] = now;
        if due == Some(viewer) {
            self.view.paused = false;
        }
    }
    // A reader or pong may have arrived while this move was being saved.
    pub fn keep_contacts(&mut self, current: &Self) {
        for (seen, latest) in self.seen.iter_mut().zip(current.seen) {
            *seen = (*seen).max(latest);
        }
    }
    /// A referee restart drops every connection, so nobody is charged for
    /// reconnecting. The round resumes with the time it had (the referee's
    /// uptime excludes the downtime), contact restarts now, and each player
    /// has at least one full grace period again.
    pub fn resume(&mut self, now: u64) {
        self.seen = [now; 2];
        for grace in &mut self.view.grace_ms {
            *grace = (*grace).max(GRACE);
        }
    }
    /// Advance referee uptime only. Never spend round, player or grace time.
    pub fn hold(&mut self, until: u64) {
        self.last = self.last.max(until);
        self.view.paused = true;
    }
    pub fn now(&self) -> u64 {
        self.last
    }
    pub fn connected(&self, now: u64) -> bool {
        self.seen
            .iter()
            .all(|seen| now.saturating_sub(*seen) <= CONTACT)
    }
    pub fn budget(&self) -> Option<u64> {
        let main = self.view.timer.duration_ms()?;
        Some(
            (main
                + if self.view.overtime_turn.is_some() {
                    EXTRA
                } else {
                    0
                })
            .saturating_sub(self.view.elapsed_ms),
        )
    }
    pub fn advance(&mut self, state: &State, now: u64) -> Option<Timeout> {
        let delta = now.saturating_sub(self.last);
        let v = &mut self.view;
        let mut used = delta;
        if let Some(p) = state.decision_maker() {
            let silent = now.saturating_sub(self.last.max(self.seen[p] + CONTACT));
            let grace = silent.min(v.grace_ms[p]);
            used -= grace;
            v.grace_ms[p] -= grace;
            self.unsaved |= grace > 0;
            v.paused = grace > 0 && v.grace_ms[p] > 0;
            v.spent_ms[p] += used;
        }
        v.elapsed_ms += used;
        self.last = now;
        let silent = state
            .decision_maker()
            .map_or(0, |p| now.saturating_sub(self.seen[p]));
        let Some(main) = v.timer.duration_ms() else {
            // Nothing else ends an abandoned untimed game. No winner is
            // assigned, because either player may be the one who left.
            return (silent >= IDLE).then(|| Timeout {
                winner: None,
                reason: "time ran out".into(),
                cutoff: "No move for 30 minutes".into(),
                comparison: "No result".into(),
            });
        };
        if v.elapsed_ms >= main {
            if v.overtime_turn.is_none() {
                v.overtime_turn = Some(state.turn());
                (self.unsaved, self.saved) = (true, 0);
            }
            return self.limit(state, false, false, silent >= ABSENT);
        }
        None
    }
    pub fn after_move(
        &mut self,
        state: &State,
        prior_turn: u32,
        old: Vec<CardPlace>,
    ) -> Option<Timeout> {
        self.view.paused = false;
        if state.is_over() || !state.game().uses_life_tiebreaks() {
            return None;
        }
        let rs = &state.game().ruleset;
        let life = &rs.zones[rs.damage_zone?].name;
        let mut removed = [false; 2];
        let mut draw = false;
        let active = state.view(0).active;
        let places = state.card_places();
        let library = |cards: &[CardPlace]| {
            cards
                .iter()
                .filter(|c| c.seat == active && c.zone == rs.zones[rs.roles.library].name)
                .count()
        };
        let deck_decreased = library(&places) < library(&old);
        for from in old {
            if let Some(to) = places.iter().find(|p| p.handle == from.handle) {
                if &from.zone == life && &to.zone != life {
                    removed[from.seat] = true;
                }
                if from.seat == active
                    && from.zone == rs.zones[rs.roles.library].name
                    && to.zone == rs.zones[rs.roles.hand].name
                {
                    draw = true;
                }
            }
        }
        self.last_life = match removed {
            [true, false] => Some(0),
            [false, true] => Some(1),
            [true, true] => None,
            _ => self.last_life,
        };
        self.limit(
            state,
            state.turn() > prior_turn,
            draw && deck_decreased,
            false,
        )
    }
    fn limit(&self, state: &State, crossed: bool, draw: bool, absent: bool) -> Option<Timeout> {
        let zero = self.view.overtime_turn?;
        let end = |winner, cutoff: &str, comparison: &str| {
            Some(Timeout {
                winner,
                reason: "time ran out".into(),
                cutoff: cutoff.into(),
                comparison: comparison.into(),
            })
        };
        if !state.game().uses_life_tiebreaks() {
            return end(None, "Round ended", "Unscored game");
        }
        let turns = state.turn() > zero + 3;
        if !turns {
            if self.budget()? > 0 {
                return None;
            }
            let o = state.observe(state.decision_maker().unwrap_or(0));
            // A present player may finish the effect in progress. One who
            // has been away for the whole extra time cannot hold the room.
            if !crossed && !absent && (o.view.prompt.is_some() || !o.pending.is_empty()) {
                return None;
            }
        }
        let cutoff = if turns {
            "End of extra turn 3"
        } else {
            "Five minutes elapsed"
        };
        let rs = &state.game().ruleset;
        let view = state.view(0);
        for (zone, label) in [
            (rs.damage_zone?, "Life"),
            (rs.roles.library, "cards in deck"),
            (rs.roles.board, "Characters"),
        ] {
            let mut counts = [0usize; 2];
            for p in &view.players {
                counts[p.seat] = p.zones[zone].count;
            }
            if zone == rs.roles.library && crossed && draw {
                counts[view.active] += 1;
            }
            if counts[0] != counts[1] {
                let w = usize::from(counts[0] < counts[1]);
                return end(
                    Some(w),
                    cutoff,
                    &format!("{label} · {} to {}", counts[w], counts[1 - w]),
                );
            }
        }
        end(
            self.last_life,
            cutoff,
            if self.last_life.is_some() {
                "Last to remove a Life card"
            } else {
                "No deciding tiebreak"
            },
        )
    }
}
