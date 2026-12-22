//! A post-game record contains game data only. No keys, account IDs,
//! invitation state, or serialized server session.
use super::*;
use std::sync::Arc;
use tcggym_engine::{Loader, State};

pub(crate) const CUSTOM_IDS: [&str; 2] = ["room-seat-0", "room-seat-1"];

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PostGameRecord {
    pub version: u8,
    pub manifest: Manifest,
    pub timer: Timer,
    pub seed: String,
    pub decks: [Deck; 2],
    pub card_ids: [Vec<String>; 2],
    pub commands: Vec<RecordedCommand>,
    pub revision: u64,
    pub result: serde_json::Value,
    pub final_hash: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecordedCommand {
    pub revision: u64,
    pub seat: usize,
    pub id: String,
    pub decision_revision: u64,
    pub elapsed_ms: u64,
    pub decision: Decision,
    // Live choices have seat-local card references. This is the original
    // engine choice needed to reproduce the game from the initial deal.
    pub engine_choice: Option<Choice>,
}

pub(crate) fn append_reveals(
    reveals: &mut Vec<(usize, String)>,
    previous: Option<&Observation>,
    observation: &Observation,
) {
    for player in &observation.view.players {
        let seen = previous
            .filter(|last| last.view.turn == observation.view.turn)
            .map_or(0, |last| {
                last.view.players[player.seat]
                    .turn_log
                    .iter()
                    .filter(|mark| mark.kind == "revealed")
                    .count()
            });
        reveals.extend(
            player
                .turn_log
                .iter()
                .filter(|mark| mark.kind == "revealed")
                .skip(seen)
                .map(|mark| (player.seat, mark.card.clone())),
        );
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Restoration {
    pub revision: u64,
    pub step: usize,
    pub before: String,
    pub after: String,
}

pub(crate) enum RecordStep {
    Choose(Choice),
    Restore(Restoration),
}
impl RecordStep {
    pub fn apply(&self, state: &mut State) -> Result<(), String> {
        match self {
            Self::Choose(choice) => state.apply(*choice).map_err(|_| BAD.to_string()),
            Self::Restore(r) => {
                if state.state_hash() != r.before {
                    return Err(BAD.into());
                }
                *state = state.at_play_step(r.step).map_err(|_| BAD)?;
                if state.state_hash() != r.after {
                    return Err(BAD.into());
                }
                Ok(())
            }
        }
    }
}

impl PostGameReveal {
    /// Preserve the original sorted reveal for older desktop clients.
    pub(crate) fn from_zones(zones: &tcggym_engine::save::FinalZones) -> Self {
        let mut hand = zones.hand.clone();
        let mut life = zones.life.clone();
        hand.sort_unstable();
        life.sort_unstable();
        Self {
            deck: zones.deck_list.clone(),
            hand,
            life,
        }
    }
}

pub(crate) fn review_zones(state: &State) -> Option<Vec<tcggym_engine::save::FinalZones>> {
    (state.game().supports_online_rooms() && state.game().family_name().is_none())
        .then(|| tcggym_engine::save::FinalZones::from_finished(state))
}

pub struct RecordReplay {
    initial: State,
    choices: Vec<RecordStep>,
    pub messages: Vec<Annotation>,
    pub match_logs: Option<[Vec<MatchLine>; 2]>,
}

impl RecordReplay {
    /// Only constructed from an authorized, validated completed program record.
    pub fn final_zones(&self) -> Option<Vec<tcggym_engine::save::FinalZones>> {
        review_zones(&self.state(self.steps()).ok()?)
    }

    pub fn steps(&self) -> usize {
        self.choices.len()
    }

    pub fn frame(
        &self,
        step: usize,
        seat: usize,
    ) -> Result<(Observation, Vec<(usize, String)>), String> {
        if seat > 1 {
            return Err(BAD.into());
        }
        let mut state = self.initial.clone();
        let mut observation = state.observe(seat);
        let mut log = Vec::new();
        append_reveals(&mut log, None, &observation);
        for choice in self.choices.get(..step).ok_or(BAD)? {
            choice.apply(&mut state)?;
            let next = state.observe(seat);
            if matches!(choice, RecordStep::Choose(_)) {
                append_reveals(&mut log, Some(&observation), &next);
            }
            observation = next;
        }
        if step == self.steps() {
            observation.view.legal_choices.clear();
            observation.view.decision_maker = None;
            observation.view.prompt = None;
        }
        Ok((observation, log))
    }

    pub fn state(&self, step: usize) -> Result<State, String> {
        let mut state = self.initial.clone();
        for choice in self.choices.get(..step).ok_or(BAD)? {
            choice.apply(&mut state)?;
        }
        Ok(state)
    }
}

/// Compile the selected format into a deterministic, in-memory catalog.
/// No path, downloaded data or editable rule text comes from the room.
pub fn for_format(
    files: &[(String, String)],
    format: Option<&str>,
) -> Result<Vec<(String, String)>, String> {
    for_format_with(&mut Loader::default(), files, format)
}

/// `for_format` for a caller that loads several versions of a game.
pub(crate) fn for_format_with(
    loader: &mut Loader,
    files: &[(String, String)],
    format: Option<&str>,
) -> Result<Vec<(String, String)>, String> {
    let mut files = files.to_vec();
    let Some(id) = format else { return Ok(files) };
    let base = loader.load(&files).map_err(|e| e.to_string())?;
    if base.ruleset.deck_rules.default_format.as_deref() == Some(id)
        && base.decks.iter().all(|d| d.format.as_deref() == Some(id))
    {
        return Ok(files);
    }
    if !base.formats.iter().any(|f| f.id == id) {
        return Err("This game lacks the room format.".into());
    }
    for (name, body) in &mut files {
        if name != "ruleset/ruleset.json" && !name.starts_with("decks/") {
            continue;
        }
        let mut json: serde_json::Value = serde_json::from_str(body).map_err(|e| e.to_string())?;
        if name.starts_with("decks/") {
            json["format"] = id.into();
        } else {
            json["deck_rules"]["default_format"] = id.into();
        }
        *body = json.to_string();
    }
    // A previously registered recipe can become illegal in the new list.
    // Keep the other valid recipes. Never suppress a catalog or rule error.
    while let Err(e) = loader.load(&files) {
        let Some(i) = files
            .iter()
            .position(|(p, _)| p.starts_with("decks/") && p == &e.file)
        else {
            return Err(e.to_string());
        };
        files.remove(i);
    }
    Ok(files)
}

pub(crate) fn recipe_file(
    id: &str,
    format: &Option<String>,
    cards: &[(String, u32)],
) -> (String, String) {
    let entries = cards
        .iter()
        .map(|(card, count)| serde_json::json!({"id":card,"count":count}))
        .collect::<Vec<_>>();
    let recipe = serde_json::json!({"id":id,"name":"Player deck","format":format,"cards":entries});
    (format!("decks/{id}.json"), recipe.to_string())
}

// Use the same recipe loader for admission, recovery and the recipient.
pub(crate) fn match_game(
    base: &Arc<Game>,
    manifest: &Manifest,
    decks: [Option<&Deck>; 2],
) -> Result<Arc<Game>, String> {
    let mut additions = Vec::new();
    if !manifest.matches(base) {
        return Err(BAD.into());
    }
    let format = &manifest.format;
    for (seat, deck) in decks.into_iter().enumerate() {
        match deck {
            None => continue,
            Some(Deck::Registered(id)) => {
                let d = &base.decks[base.deck_index(id).ok_or(BAD)?];
                if &d.format != format {
                    return Err(BAD.into());
                }
            }
            Some(Deck::List { cards }) => {
                additions.push(recipe_file(CUSTOM_IDS[seat], format, cards));
            }
        }
    }
    if additions.is_empty() {
        return Ok(base.clone());
    }
    base.with_decks(&additions)
        .map(Arc::new)
        .map_err(|_| BAD.into())
}

pub(crate) fn deck_ids(decks: [&Deck; 2]) -> [&str; 2] {
    std::array::from_fn(|i| match decks[i] {
        Deck::Registered(id) => id.as_str(),
        Deck::List { .. } => CUSTOM_IDS[i],
    })
}

impl PostGameRecord {
    /// Ordered annotations on the engine-choice timeline, separate from commands.
    pub fn messages(&self) -> Result<Vec<Annotation>, String> {
        self.result
            .get("messages")
            .map(|v| serde_json::from_value(v.clone()).map_err(|_| BAD.to_string()))
            .unwrap_or_else(|| Ok(Vec::new()))
    }

    pub fn pack_id(&self) -> &str {
        &self.manifest.pack
    }

    pub fn rebuild(&self, files: &[(String, String)]) -> Result<RecordReplay, String> {
        let mut loader = Loader::default();
        let files = for_format_with(&mut loader, files, self.manifest.format_id())?;
        self.rebuild_with(&Arc::new(loader.load(&files).map_err(|_| BAD)?))
    }

    /// `rebuild` with the installed game of this record's version and format.
    pub fn rebuild_with(&self, base: &Arc<Game>) -> Result<RecordReplay, String> {
        if !matches!(self.version, 1 | 2)
            || !self.manifest.matches(base)
            || (self.version == 2) != (self.result["rewind_enabled"] == true)
        {
            return Err(BAD.into());
        }
        let game = match_game(base, &self.manifest, self.decks.each_ref().map(Some))?;
        let ids = deck_ids(self.decks.each_ref());
        for (i, id) in ids.iter().enumerate() {
            let deck = &game.decks[game.deck_index(id).ok_or(BAD)?];
            if deck
                .cards
                .iter()
                .map(|&n| &game.cards[n].id)
                .ne(&self.card_ids[i])
            {
                return Err(BAD.into());
            }
        }
        let initial =
            State::new(game, self.seed.parse().map_err(|_| BAD)?, &ids).map_err(|_| BAD)?;
        let mut state = initial.clone();
        let mut choices = Vec::new();
        let restorations: Vec<Restoration> = if self.version == 2 {
            let events: Vec<Restoration> =
                serde_json::from_value(self.result["restorations"].clone()).map_err(|_| BAD)?;
            if self.result["rewound"].as_u64() != Some(events.len() as u64) {
                return Err(BAD.into());
            }
            events
        } else {
            Vec::new()
        };
        let n = (self.commands.len() + restorations.len()) as u64;
        let mut restores = restorations.into_iter().peekable();
        let mut commands = self.commands.iter();
        for revision in 1..=n {
            let step = if restores.peek().is_some_and(|e| e.revision == revision) {
                RecordStep::Restore(restores.next().unwrap())
            } else {
                let c = commands.next().ok_or(BAD)?;
                if c.revision != revision || c.seat > 1 {
                    return Err(BAD.into());
                }
                match (c.decision, c.engine_choice) {
                    (Decision::Choose(_), Some(choice))
                        if state.decision_maker() == Some(c.seat) =>
                    {
                        RecordStep::Choose(choice)
                    }
                    (Decision::Concede | Decision::Abandon, None) if revision == self.revision => {
                        continue;
                    }
                    _ => return Err(BAD.into()),
                }
            };
            step.apply(&mut state)?;
            choices.push(step);
        }
        if (self.revision != n
            && !(self.revision == n + 1 && self.result["reason"] == "time ran out"))
            || state.state_hash() != self.final_hash
        {
            return Err(BAD.into());
        }
        Ok(RecordReplay {
            initial,
            choices,
            messages: self.messages()?,
            match_logs: self
                .result
                .get("match_logs")
                .map(|logs| serde_json::from_value(logs.clone()).map_err(|_| BAD))
                .transpose()?,
        })
    }
}
