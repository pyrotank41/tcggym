//! Private transition observations and exact restoration for agreed practice games.
//! Disclosure does not affect eligibility. Never publish the trace or the private step.
use crate::{Choice, Game, GameError, Handle, State};
use std::collections::BTreeSet;

#[derive(Clone, Debug, PartialEq, Default)]
pub(crate) struct Trace {
    pub seen: Vec<BTreeSet<Handle>>,
    pub priority: BTreeSet<usize>,
    pub shuffle: bool,
}

pub struct Step {
    pub newly_seen: Vec<BTreeSet<Handle>>,
    pub priority: BTreeSet<usize>,
    pub random: bool,
    pub shuffle: bool,
    pub shuffled: Vec<Handle>,
}

impl Game {
    /// The zone interpreter exposes a precise boundary after setup.
    pub fn supports_rewind(&self) -> bool {
        self.supports_online_rooms() && self.family.is_none()
    }
}

impl State {
    pub fn in_play(&self) -> bool {
        self.setup_deck_outs.is_none() && !self.is_over()
    }

    /// Replay a prefix of this branch with the same rules, recipes and RNG.
    /// Never replace live state until the entire prefix has been checked.
    pub fn at_play_step(&self, step: usize) -> Result<Self, GameError> {
        if !self.in_play() || step >= self.history().len() || !self.game().supports_rewind() {
            return Err(GameError::IllegalChoice);
        }
        let mut restored = Self::new(self.game().clone(), self.seed(), &self.deck_names())?;
        for &choice in &self.history()[..step] {
            restored.apply(choice)?;
        }
        if !restored.in_play() {
            return Err(GameError::IllegalChoice);
        }
        Ok(restored)
    }

    /// Sample every task boundary, including automatic resolution. Comparing
    /// final views alone misses cards briefly turned up and put back.
    pub(crate) fn trace_visibility(&mut self) {
        let Some(mut trace) = self.audit.take() else {
            return;
        };
        for (seat, seen) in trace.seen.iter_mut().enumerate() {
            for (owner, player) in self.players.iter().enumerate() {
                if seat == owner {
                    seen.extend(player.known_top.iter().chain(&player.known_bottom).copied());
                }
                for (zone, cards) in player.zones.iter().enumerate() {
                    let open = self.can_see(seat, zone, owner);
                    for card in cards.iter().filter(|c| open || c.face_up) {
                        seen.insert(card.handle);
                        seen.extend(card.attached.iter().map(|c| c.handle));
                    }
                }
            }
        }
        self.audit = Some(trace);
    }

    pub fn apply_audited(&mut self, choice: Choice) -> Result<Step, GameError> {
        let before = self.clone();
        let actor = self.decision_maker().ok_or(GameError::GameOver)?;
        self.audit = Some(Box::new(Trace {
            seen: vec![BTreeSet::new(); self.players.len()],
            ..Default::default()
        }));
        self.trace_visibility();
        let initial = self.audit.as_ref().unwrap().seen.clone();
        let result = self.apply_tracking_shuffles(choice);
        self.trace_visibility();
        let mut trace = *self.audit.take().unwrap();
        let shuffled = result?;
        if let Some(next) = self.decision_maker() {
            trace.priority.insert(next);
        }
        trace.priority.remove(&actor);
        for (seat, seen) in trace.seen.iter_mut().enumerate() {
            // Include cards named only by a private question, e.g. a search.
            let exposed = |s: &Self| {
                s.observe(seat)
                    .exposed
                    .into_iter()
                    .flatten()
                    .flatten()
                    .collect::<BTreeSet<_>>()
            };
            let known = exposed(&before);
            // A previously selectable face-down handle is not knowledge of its
            // identity. Subtract old references only from other references.
            seen.extend(exposed(self).difference(&known).copied());
            seen.retain(|h| !initial[seat].contains(h));
        }
        let random = before.rng != self.rng;
        Ok(Step {
            newly_seen: trace.seen,
            priority: trace.priority,
            random,
            shuffle: trace.shuffle,
            shuffled,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests_m7::*;

    fn fixture(effect: &str) -> (State, Choice) {
        let extra = format!(
            r#"{{"id":"TX-AUD","name":"Sample","kind":"event","stats":{{"cost":0}},"colors":["red"],"traits":[],"effects":[{{"trigger":"on-play","actions":[{effect}]}}],"text":"test"}}"#
        );
        let mut s = table_in(&with_cards(&[&extra]));
        let h = hand(&mut s, 0, "TX-AUD");
        let c = s
            .legal_choices()
            .into_iter()
            .find(|c| matches!(c,Choice::Play{card,..} if *card==h))
            .unwrap();
        (s, c)
    }

    #[test]
    fn nested_draw_search_and_transient_reveals() {
        for effect in [
            r#"{"block":"draw","count":1}"#,
            r#"{"block":"look-top","count":3,"take":1,"order_rest":true}"#,
            r#"{"block":"reveal-top","count":1,"remember":true,"from":"life"}"#,
            r#"{"block":"reveal-top","count":1,"remember":true}"#,
        ] {
            let (mut s, c) = fixture(effect);
            let step = s.apply_audited(c).unwrap();
            assert!(!step.newly_seen[0].is_empty(), "{effect}");
        }
    }

    #[test]
    fn random_discard_and_opponent_revelations_are_traced() {
        let (mut s, c) =
            fixture(r#"{"block":"discard","count":1,"who":"opponent","mode":"random"}"#);
        hand(&mut s, 1, "TC-R01");
        hand(&mut s, 1, "TC-R23");
        let step = s.apply_audited(c).unwrap();
        assert!(step.random && !step.shuffle);
        assert!(!step.newly_seen[0].is_empty());
    }

    #[test]
    fn search_traces_both_hidden_deck_permutations() {
        let (mut s, c) = fixture(
            r#"{"block":"look-top","count":3,"take":1,"filter":{"traits":{"any":["Crew"]}},"order_rest":true}"#,
        );
        let mut other = s.clone();
        let alternative = other.game().card_index["TC-R23"];
        for card in other.players[0].zones[0].iter_mut().take(3) {
            card.def = alternative;
        }
        assert_eq!(s.view(0), other.view(0));
        assert_eq!(s.view(1), other.view(1));
        for position in [&mut s, &mut other] {
            let step = position.apply_audited(c).unwrap();
            assert!(step.newly_seen[0].len() >= 3);
        }
    }

    #[test]
    fn shuffle_including_a_singleton_is_traced() {
        for n in [1, 12] {
            let (mut s, c) = fixture(r#"{"block":"shuffle"}"#);
            s.players[0].zones[0].truncate(n);
            let step = s.apply_audited(c).unwrap();
            assert!(step.shuffle);
            assert_eq!(step.random, n > 1);
        }
    }

    #[test]
    fn only_the_opponent_learns_the_played_card() {
        for other in ["TC-R01", "TC-R23"] {
            let mut s = table();
            dons(&mut s, 0, 2);
            let h = hand(&mut s, 0, "TC-R01");
            hand(&mut s, 1, other);
            let c = s
                .legal_choices()
                .into_iter()
                .find(|c| matches!(c,Choice::Play{card,..} if *card==h))
                .unwrap();
            let step = s.apply_audited(c).unwrap();
            assert!(step.newly_seen[0].is_empty());
            assert!(step.newly_seen[1].contains(&h));
        }
    }

    #[test]
    fn opponent_priority_and_opening_decisions_are_distinct() {
        let mut s = State::new(op(), 3, &["test-red", "test-green"]).unwrap();
        for _ in 0..3 {
            let c = s.legal_choices()[0];
            assert!(!s.in_play());
            s.apply_audited(c).unwrap();
        }
        let mut s = table();
        hand(&mut s, 1, "TC-R01");
        let c = s
            .legal_choices()
            .into_iter()
            .find(|c| matches!(c, Choice::Attack { .. }))
            .unwrap();
        let step = s.apply_audited(c).unwrap();
        assert!(step.priority.contains(&1));
    }

    #[test]
    fn exact_prefix_across_turns_preserves_the_next_draw_and_rng() {
        let mut s = State::new(op(), 3, &["test-red", "test-green"]).unwrap();
        while !s.in_play() {
            s.apply(s.legal_choices()[0]).unwrap();
        }
        let prior = s.clone();
        let step = s.history().len();
        for _ in 0..8 {
            let c = s
                .legal_choices()
                .into_iter()
                .find(|c| matches!(c, Choice::EndPhase))
                .unwrap_or_else(|| s.legal_choices()[0]);
            s.apply(c).unwrap();
        }
        assert!(s.turn() > prior.turn());
        assert!(s.at_play_step(step - 1).is_err());
        assert!(s.at_play_step(s.history().len()).is_err());
        let mut rewound = s.at_play_step(step).unwrap();
        assert_eq!(rewound, prior);
        for &c in &s.history()[step..] {
            rewound.apply(c).unwrap();
        }
        assert_eq!(rewound, s);
        assert_eq!(rewound.rng.next_u64(), s.rng.next_u64());
    }
}
