//! Index the live branch, not the opponent's decisions. A point contains no
//! cards or snapshots. The existing seat stream serves every preview.
use super::*;
const WINDOW: u64 = 30_000;
const INTERVAL: u64 = 60_000;

#[derive(Clone)]
pub(super) struct Point {
    private: u64,
    frames: [u64; 2],
    step: usize,
    active: usize,
    turn: u32,
    phase: String,
    last_life: Option<usize>,
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
pub(super) struct Journal {
    version: u8,
    events: Vec<Attempt>,
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
struct Attempt {
    id: String,
    actor: usize,
    from: u64,
    target: u64,
    asked: u64,
    outcome: Option<Outcome>,
    reason: Option<String>,
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Outcome {
    Accepted {
        approver: usize,
        before: String,
        after: String,
        step: usize,
    },
    Declined,
    Muted,
    Expired,
    Cancelled,
}

impl Journal {
    pub fn new() -> Self {
        Self {
            version: 3,
            events: Vec::new(),
        }
    }
    fn pending(&self) -> Option<&Attempt> {
        self.events.last().filter(|e| e.outcome.is_none())
    }
    fn muted(&self, actor: usize) -> bool {
        self.events
            .iter()
            .any(|e| e.actor == actor && e.outcome == Some(Outcome::Muted))
    }
    fn cooldown(&self, actor: usize, now: u64) -> u64 {
        self.events
            .iter()
            .rev()
            .find(|e| e.actor == actor)
            .map_or(0, |e| e.asked.saturating_add(INTERVAL).saturating_sub(now))
    }
    pub fn count(&self) -> usize {
        self.events
            .iter()
            .filter(|e| matches!(e.outcome, Some(Outcome::Accepted { .. })))
            .count()
    }
    // Publish only the data a released, two-sided record needs to replay.
    pub fn restorations(&self) -> Vec<record::Restoration> {
        self.events
            .iter()
            .filter_map(|e| match &e.outcome {
                Some(Outcome::Accepted {
                    step,
                    before,
                    after,
                    ..
                }) => Some(record::Restoration {
                    revision: e.from + 1,
                    step: *step,
                    before: before.clone(),
                    after: after.clone(),
                }),
                _ => None,
            })
            .collect()
    }
}

impl Room {
    pub(super) fn with_rewind(mut self, enabled: bool, limit: Option<u8>) -> Self {
        self.meta.rewind = enabled;
        self.meta.rewind_limit = limit;
        self
    }
    pub(super) fn rewound(&self) -> usize {
        self.meta.take_backs.as_ref().map_or(0, Journal::count)
    }
    pub(super) fn mark_point(&mut self) {
        if !self.meta.rewind || self.ended() {
            return;
        }
        let Some(s) = self.state.as_ref().filter(|s| s.in_play()) else {
            return;
        };
        self.points.push(Point {
            private: self.meta.private_revision,
            frames: self
                .streams
                .each_ref()
                .map(|s| s.frames.last().unwrap().revision),
            step: s.history().len(),
            active: s.active_player(),
            turn: s.turn(),
            phase: s.phase_name().to_owned(),
            last_life: self.meta.clock.last_life,
        });
    }
    pub(super) fn previewable(&self, viewer: usize, revision: u64) -> bool {
        self.meta.rewind
            && (self.points.iter().any(|p| p.frames[viewer] == revision)
                || self.streams[viewer]
                    .rewind_events
                    .iter()
                    .any(|e| e.to_revision == revision))
    }
    pub(super) fn proposal_open(&self) -> bool {
        self.meta
            .take_backs
            .as_ref()
            .and_then(Journal::pending)
            .is_some()
    }
    pub(super) fn rewind_view(&self, viewer: usize) -> Option<RewindView> {
        if !self.meta.rewind || self.ended() {
            return None;
        }
        let journal = self.meta.take_backs.as_ref()?;
        let now = self.meta.clock.now();
        let revision = self.streams[viewer].frames.last()?.revision;
        // Never publish a hidden substep count or the other seat's cursor.
        let mut timeline: Vec<_> = self
            .points
            .iter()
            .map(|p| p.frames[viewer])
            .filter(|r| *r < revision)
            .collect();
        timeline.dedup();
        // Derive turn boundaries only from this viewer's positions on the
        // current branch. Keep a boundary even when it is the live revision.
        let mut turn_starts = Vec::new();
        let mut last_turn = None;
        for point in &self.points {
            let point_revision = point.frames[viewer];
            if point_revision > revision || !timeline.contains(&point_revision) && point_revision != revision {
                continue;
            }
            if last_turn != Some(point.turn) {
                turn_starts.push(point_revision);
                last_turn = Some(point.turn);
            }
        }
        turn_starts.dedup();
        let pending = journal.pending().and_then(|e| {
            let p = self.points.iter().find(|p| p.private == e.target)?;
            let target_revision = p.frames[viewer];
            let moves = timeline.iter().filter(|&&r| r >= target_revision).count();
            let who = if p.active == viewer {
                "your"
            } else {
                "your opponent’s"
            };
            let prefix = match moves {
                0 => String::new(),
                1 => "1 move · ".into(),
                n => format!("{n} moves · "),
            };
            Some(RewindPrompt {
                request: e.id.clone(),
                mine: e.actor == viewer,
                target_revision,
                left_ms: (e.asked + WINDOW).saturating_sub(now),
                description: format!("{prefix}Back to {who} turn {}, {} phase.", p.turn, p.phase),
            })
        });
        Some(RewindView {
            revision,
            timeline,
            turn_starts,
            pending,
            remaining: self
                .meta
                .rewind_limit
                .map(|limit| limit.saturating_sub(journal.count() as u8)),
            cooldown_ms: journal.cooldown(viewer, now),
        })
    }
    pub(super) fn advance_proposal(&mut self, now: u64) -> bool {
        let Some(e) = self.meta.take_backs.as_ref().and_then(Journal::pending) else {
            return false;
        };
        let deadline = e.asked + WINDOW;
        self.meta.clock.hold(now.min(deadline));
        if now < deadline {
            return true;
        }
        self.finish(Outcome::Expired, None);
        false
    }
    pub(super) fn cancel_request(&mut self) {
        if self.proposal_open() {
            self.finish(Outcome::Cancelled, None);
        }
    }
    fn finish(&mut self, outcome: Outcome, reason: Option<String>) {
        self.meta.clock.view.paused = false;
        let journal = self.meta.take_backs.as_mut().unwrap();
        let actor = journal.events.last().unwrap().actor;
        let silent = journal.muted(actor);
        let mut text = match outcome {
            Outcome::Accepted { .. } => "Rewind accepted. Returned to the agreed position.",
            Outcome::Declined | Outcome::Muted => "Rewind declined.",
            Outcome::Expired => "Rewind proposal expired.",
            Outcome::Cancelled => "Rewind proposal cancelled.",
        }
        .to_string();
        if let Some(reason) = &reason {
            text.push_str(" Program: ");
            text.push_str(reason);
        }
        let e = journal.events.last_mut().unwrap();
        e.outcome = Some(outcome);
        e.reason = reason;
        for (viewer, stream) in self.streams.iter_mut().enumerate() {
            if silent && viewer != actor {
                continue;
            }
            let revision = stream.frames.last().unwrap().revision;
            stream.lines.push((
                self.meta.private_revision,
                MatchLine {
                    revision,
                    seat: actor,
                    text: text.clone(),
                },
            ));
        }
    }
    fn restore(&mut self, approver: usize) -> Result<Outcome> {
        let e = self
            .meta
            .take_backs
            .as_ref()
            .and_then(Journal::pending)
            .ok_or(Status::CONFLICT)?;
        if approver != 1 - e.actor || self.ended() || e.from != self.meta.private_revision {
            return Err(Status::CONFLICT);
        }
        let i = self
            .points
            .iter()
            .position(|p| p.private == e.target)
            .ok_or(Status::CONFLICT)?;
        let point = &self.points[i];
        let step = point.step;
        let targets = point.frames;
        let state = self.state.as_mut().ok_or(Status::CONFLICT)?;
        let before = state.state_hash();
        let restored = state.at_play_step(step).map_err(|_| Status::CONFLICT)?;
        let after = restored.state_hash();
        self.meta.clock.last_life = point.last_life;
        // Keep time spent and the number of overtime turns already consumed.
        if let Some(zero) = &mut self.meta.clock.view.overtime_turn {
            *zero = zero.saturating_sub(state.turn().saturating_sub(restored.turn()));
        }
        *state = restored;
        self.points.truncate(i);
        self.meta.private_revision += 1;
        for (stream, target_revision) in self.streams.iter_mut().zip(targets) {
            // Keep the event on the filtered stream, independently of the
            // active branch. Rebuilding the journal reproduces it exactly.
            let from_revision = stream.frames.last().unwrap().revision;
            stream.rewind_events.push(RewindEvent {
                requested_by: e.actor,
                from_revision,
                target_revision,
                to_revision: from_revision + 1,
            });
            stream.refs.retire_all();
        }
        self.record(None);
        Ok(Outcome::Accepted {
            approver,
            before,
            after,
            step,
        })
    }
    pub(super) fn rewind_act(&mut self, viewer: usize, op: RewindAction, now: u64) -> Result<()> {
        let view = self.rewind_view(viewer).ok_or(Status::CONFLICT)?;
        let journal = self.meta.take_backs.as_mut().ok_or(Status::CONFLICT)?;
        if let RewindAction::Ask {
            revision,
            target_revision,
        } = op
        {
            if revision != view.revision
                || view.pending.is_some()
                || view.remaining == Some(0)
                || !self.meta.clock.connected(now)
                || !view.timeline.contains(&target_revision)
                || journal.cooldown(viewer, now) > 0
            {
                return Err(Status::CONFLICT);
            }
            let target = self
                .points
                .iter()
                .find(|p| p.frames[viewer] == target_revision)
                .ok_or(Status::CONFLICT)?
                .private;
            journal.events.push(Attempt {
                id: token()?,
                actor: viewer,
                from: self.meta.private_revision,
                target,
                asked: now,
                outcome: None,
                reason: None,
            });
            if journal.muted(viewer) {
                self.finish(Outcome::Declined, None);
            } else {
                self.meta.clock.view.paused = true;
            }
            return Ok(());
        }
        let pending = view.pending.ok_or(Status::CONFLICT)?;
        let (id, reason) = match &op {
            RewindAction::Accept { request, reason }
            | RewindAction::Decline { request, reason } => (request, reason.clone()),
            RewindAction::Mute { request } | RewindAction::Cancel { request } => (request, None),
            _ => unreachable!(),
        };
        let e = journal.pending().ok_or(Status::CONFLICT)?;
        if id != &pending.request || now >= e.asked + WINDOW || e.from != self.meta.private_revision
        {
            return Err(Status::CONFLICT);
        }
        let program = self.meta.program_seat == Some(viewer);
        if program
            && !pending.mine
            && !matches!(
                op,
                RewindAction::Accept { .. } | RewindAction::Decline { .. }
            )
        {
            return Err(INVALID);
        }
        if (program && !pending.mine) != reason.is_some() {
            return Err(INVALID);
        }
        let reason = reason
            .map(|s| plain_text::<serde_json::Error>(s, 120).map_err(|_| INVALID))
            .transpose()?;
        let outcome = match op {
            RewindAction::Accept { .. } if !pending.mine => self.restore(viewer)?,
            RewindAction::Decline { .. } if !pending.mine => Outcome::Declined,
            RewindAction::Mute { .. } if !pending.mine => Outcome::Muted,
            RewindAction::Cancel { .. } if pending.mine => Outcome::Cancelled,
            _ => return Err(Status::FORBIDDEN),
        };
        self.finish(outcome, reason);
        Ok(())
    }
    // Rebuild every proposal in order, including multiple declines at the
    // same revision and another agreement immediately after a restore.
    pub(super) fn replay_amendment(&mut self, saved: &Meta) -> Result<()> {
        let Some(log) = &saved.take_backs else {
            return Ok(());
        };
        if log.version != 3
            || !saved.rewind
            || saved
                .rewind_limit
                .is_some_and(|limit| log.count() > limit as usize)
        {
            return Err(INVALID);
        }
        loop {
            let journal = self.meta.take_backs.as_mut().ok_or(INVALID)?;
            let Some(event) = log.events.get(journal.events.len()) else {
                break;
            };
            if event.from != self.meta.private_revision {
                break;
            }
            if event.actor > 1
                || journal.pending().is_some()
                || journal.cooldown(event.actor, event.asked) > 0
                || !self
                    .points
                    .iter()
                    .any(|p| p.private == event.target && p.private < event.from)
            {
                return Err(INVALID);
            }
            journal.events.push(Attempt {
                outcome: None,
                reason: None,
                ..event.clone()
            });
            let Some(outcome) = &event.outcome else { break };
            if let Outcome::Accepted { approver, .. } = outcome
                && (journal.muted(event.actor) || self.restore(*approver)? != *outcome)
            {
                return Err(INVALID);
            }
            self.finish(outcome.clone(), event.reason.clone());
        }
        Ok(())
    }
}
