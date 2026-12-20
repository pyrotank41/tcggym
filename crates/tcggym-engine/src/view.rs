//! What one player is allowed to see. `State::view(player)` is the only way a player
//! (person or program) should read the game; it never contains hidden contents.

use crate::catalog::{Block, Visibility};
use crate::state::{Choice, GIVE_PICK, GameResult, Handle, Opt, Purpose, State, Task, give_rested_options, split_deadline};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatMod {
    pub stat: String,
    pub amount: i64,
    /// For a temporary bonus: it ends with the battle in progress, not with the turn.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub until_battle: bool,
    /// For a lasting bonus: the turn number at whose start it has ended.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until_turn: Option<u32>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub until_end_phase: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fixed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<crate::state::ExpiryOrigin>,
}

/// A keyword flag granted to a unit for a while (until the end of the turn or of the battle, or a lasting one).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GrantView {
    pub flag: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub until_battle: bool,
    /// For a lasting grant: the turn number at whose start it has ended.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until_turn: Option<u32>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub until_end_phase: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<crate::state::ExpiryOrigin>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardView {
    /// The card's stable handle (see [`Handle`]).
    pub handle: Handle,
    pub id: String,
    pub rested: bool,
    /// The card lies face up even if the rest of its zone is hidden.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub face_up: bool,
    pub mods: Vec<StatMod>,
    /// Cards attached to this one (visible together with it).
    #[serde(default)]
    pub attached: Vec<CardView>,
    /// The turn in which the card arrived on the board (0: never).
    #[serde(default)]
    pub entered: u32,
    /// For units and the viewer's hand: the visible value of every stat, continuous effects included.
    #[serde(default)]
    pub effective: Vec<StatMod>,
    /// For units: the names of every keyword flag the unit has (printed, granted for a while, or given by a
    /// continuous effect the viewer may see), so statuses such as "cannot attack" can be shown.
    #[serde(default)]
    pub flags: Vec<String>,
    /// Flags granted for a while (an input of the flag computation, like a temporary bonus).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub grants: Vec<GrantView>,
    /// Base values set by effects (`amount` is the value; `until_turn` when it has ended), an input like a bonus.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bases: Vec<StatMod>,
}

/// A card that lies face up inside a zone whose contents are otherwise hidden (a damage zone card
/// added face up); `pos` is its position in the zone (0 is the top).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FaceUpCard {
    pub pos: usize,
    pub card: CardView,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZoneView {
    pub name: String,
    pub count: usize,
    /// `None` when the viewer may not see the contents (only the count is shown).
    pub cards: Option<Vec<CardView>>,
    /// Face-up cards of a zone whose contents are hidden (empty for a zone the viewer sees in full).
    #[serde(default)]
    pub face_up: Vec<FaceUpCard>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CounterView {
    pub name: String,
    pub value: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayerView {
    pub seat: usize,
    /// False once the player has lost and is out of the game.
    pub alive: bool,
    pub counters: Vec<CounterView>,
    pub zones: Vec<ZoneView>,
    /// Rules the player is bound by for a while (public: they came from effects resolved in the open).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rules: Vec<crate::save::RuleSave>,
    /// Effects of the player kept for the end of the turn (public: they came from effects resolved in the open), in the order they
    /// were made. The cards they name are given only where the viewer may see them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub delayed: Vec<DelayedView>,
    /// The library ran out this turn under a primary unit's rule that the player loses at the end of the turn (public).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub deck_out_pending: bool,
    /// What happened to the player this turn that a condition reads (public: it happened in the open).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub turn_log: Vec<crate::save::MarkSave>,
    /// Turns the player takes right after this one (public).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub extra_turns: u32,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

/// An effect kept for the end of the turn, as a viewer sees it: `source` and `chosen` are `None` when the card lies where the viewer
/// may not look (`hidden` then says a card was named).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DelayedView {
    pub card: String,
    pub effect: usize,
    pub action: usize,
    pub source: Option<Handle>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chosen: Option<Handle>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
    pub turn: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum OptionView {
    Yes,
    No,
    /// Pass in a response window.
    Pass,
    /// A card option, named by handle, with where it is (`seat`, `zone` name). `id` is
    /// `None` when the viewer may not see that zone's contents. The cards of a "look at
    /// the top cards" question are shown to the viewer by design.
    Card { card: Handle, seat: usize, zone: String, id: Option<String> },
    /// Redirect the attack to this unit of yours.
    Redirect { card: Handle, seat: usize, zone: String, id: Option<String> },
    /// Discard this card as a counter; `bonus` is the defence it adds.
    Counter { card: Handle, seat: usize, zone: String, id: Option<String>, bonus: i64 },
    CounterTo { card: Handle, seat: usize, zone: String, id: Option<String>, bonus: i64, target: Handle },
    /// Setup question: this seat moves first.
    Seat { seat: usize },
    /// Trigger ordering: resolve this effect of this card next. `id` is `None` when the viewer
    /// may not see the card.
    Trigger { card: Handle, effect: usize, id: Option<String> },
    /// An option of a "choose one" question (0 is the first).
    Mode {
        index: usize,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        card_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        source: Option<Handle>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        effect: Option<usize>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        process: Option<String>,
    },
    /// An option whose card is no longer there (should not happen; shown instead of
    /// panicking).
    Missing,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PromptView {
    #[serde(deserialize_with = "read_purpose_name")]
    pub purpose: String,
    pub options: Vec<OptionView>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub give_rested: Option<GiveRestedView>,
    /// For a `resource-pick` question: what the rule did and how many cards are still to choose.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resource_pick: Option<ResourcePickView>,
}

/// A `resource-pick` question: a rule rested, readied, gave or returned `left` more of the DON!! cards (resource cards) of seat
/// `owner`, and some of them differ; the options are one card of each kind.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResourcePickView {
    /// All eligible cards before a cost was provisionally rested. Absent for effects and other seats.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub payment_cards: Vec<Handle>,
    /// `rest`, `ready`, `give` or `return`.
    pub kind: String,
    pub owner: usize,
    pub left: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GiveRestedView {
    pub target: Handle,
    pub cards: Vec<Handle>,
    /// Present at the amount prompt. Absent while the chosen amount is being picked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<usize>,
}

fn read_purpose_name<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    let name = String::deserialize(deserializer)?;
    Ok(crate::save::purpose_of(&name).map_or(name, |purpose| crate::save::purpose_name(purpose).into()))
}

/// Where one card is, for the interface's move animations (see `State::card_places`). Not a view: it names
/// cards the viewer may not see, so the app layer filters it before anything leaves the engine's owner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CardPlace {
    pub handle: Handle,
    pub seat: usize,
    pub zone: String,
    /// The card this one is attached to, if it is attached.
    pub host: Option<Handle>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct View {
    pub viewer: usize,
    pub turn: u32,
    pub active: usize,
    pub phase: String,
    pub decision_maker: Option<usize>,
    pub result: Option<GameResult>,
    pub players: Vec<PlayerView>,
    /// The open question, shown only to the player who must answer it.
    pub prompt: Option<PromptView>,
    /// Legal choices, shown only to the player who must choose.
    pub legal_choices: Vec<Choice>,
    /// Zones shared by all seats (the stock and the discard pile of a card game with a rules family), in order.
    /// Empty for ordinary packs.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub table: Vec<ZoneView>,
    /// A rules-family game: the viewer's own best arrangement of melds and deadwood (about the viewer's own cards only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub melds: Option<crate::family::knock_rummy::view::MeldsView>,
    /// A rules-family game: the most recent finished (or finishing) hand.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub round: Option<crate::family::knock_rummy::view::RoundView>,
    /// A rules-family game: public facts about the deal in progress.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deal: Option<crate::family::knock_rummy::view::DealView>,
    /// A rules-family game played to a target score: the final tally, once the match is over.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tally: Option<crate::family::knock_rummy::view::TallyView>,
}

impl State {
    /// May `viewer` see the contents of zone `zone` owned by seat `owner`?
    pub(crate) fn can_see(&self, viewer: usize, zone: usize, owner: usize) -> bool {
        match self.game.0.ruleset.zones[zone].visibility {
            Visibility::Public => true,
            Visibility::Owner => owner == viewer,
            Visibility::Hidden => false,
        }
    }

    /// The defence a card would add as a counter in the window that is open (0 if none).
    pub(crate) fn counter_bonus(&self, inst: &crate::state::CardInst) -> i64 {
        let g = &self.game.0;
        let Some(crate::state::Task::Window { window, .. }) = self.stack.last() else { return 0 };
        let Some(dc) = &g.ruleset.windows[*window].counter else { return 0 };
        self.locate(inst.handle).map_or(0, |(owner, _, _)| crate::state::counter_value(&self.ctx(), owner, dc, inst))
    }

    /// Where every card of the game is right now (cards attached to a unit are listed with that unit as `host`).
    /// A plain read of the state: it changes nothing, so saves and replays are unaffected.
    pub fn card_places(&self) -> Vec<CardPlace> {
        let rs = &self.game.0.ruleset;
        let mut out = Vec::new();
        for (seat, ps) in self.players.iter().enumerate() {
            for (zi, zone) in ps.zones.iter().enumerate() {
                for c in zone {
                    out.push(CardPlace { handle: c.handle, seat, zone: rs.zones[zi].name.clone(), host: None });
                    for a in &c.attached {
                        out.push(CardPlace { handle: a.handle, seat, zone: rs.zones[zi].name.clone(), host: Some(c.handle) });
                    }
                }
            }
        }
        out
    }

    /// Context for the public action log. Never forward another player's options,
    /// a private ordering decision, or the outcome of a hidden inspection.
    pub fn public_decision(&self) -> Option<&'static str> {
        let purpose = self.prompt.as_ref()?.purpose;
        match purpose {
            Purpose::Mulligan | Purpose::Taken | Purpose::Target | Purpose::Pick |
            Purpose::Discard | Purpose::CostDiscard | Purpose::CostPick | Purpose::Replace |
            Purpose::ReplaceMay | Purpose::May | Purpose::PayCost | Purpose::HowMany |
            Purpose::ChooseNumber | Purpose::ChooseOne | Purpose::CostAlternative => Some(crate::save::purpose_name(purpose)),
            _ => None,
        }
    }

    pub fn view(&self, viewer: usize) -> View {
        if let Some(f) = &self.family {
            return f.view(viewer);
        }
        let game = self.game.0.clone();
        let rs = &game.ruleset;
        fn card_view(game: &crate::catalog::Game, c: &crate::state::CardInst, effective: Vec<StatMod>, flags: Vec<String>) -> CardView {
            CardView {
                handle: c.handle,
                id: game.cards[c.def].id.clone(),
                rested: c.rested,
                face_up: c.face_up,
                mods: c
                    .mods
                    .iter()
                    .map(|(s, a)| StatMod { stat: game.ruleset.stats[*s].clone(), amount: *a, until_battle: false, until_turn: None, until_end_phase: false, fixed: false, origin: None })
                    .chain(c.battle_mods.iter().map(|(s, a)| StatMod { stat: game.ruleset.stats[*s].clone(), amount: *a, until_battle: true, until_turn: None, until_end_phase: false, fixed: false, origin: None }))
                    .chain(c.lasting_mods.iter().map(|(s, a, u, origin)| {
                        let (turn, until_end_phase) = split_deadline(*u);
                        StatMod { stat: game.ruleset.stats[*s].clone(), amount: *a, until_battle: false, until_turn: Some(turn), until_end_phase, fixed: false, origin: *origin }
                    }))
                    .collect(),
                attached: c.attached.iter().map(|a| card_view(game, a, Vec::new(), Vec::new())).collect(),
                entered: c.entered,
                effective,
                flags,
                grants: c
                    .grants
                    .iter()
                    .map(|(f, b)| GrantView { flag: game.ruleset.flags[*f].name.clone(), until_battle: *b, until_turn: None, until_end_phase: false, origin: None })
                    .chain(c.lasting_grants.iter().map(|(f, u, origin)| {
                        let (turn, until_end_phase) = split_deadline(*u);
                        GrantView { flag: game.ruleset.flags[*f].name.clone(), until_battle: false, until_turn: Some(turn), until_end_phase, origin: *origin }
                    }))
                    .collect(),
                bases: c.base_sets.iter().map(|set| {
                    let (turn, until_end_phase) = split_deadline(set.until);
                    let until_battle = set.until == crate::state::BASE_UNTIL_BATTLE;
                    StatMod { stat: game.ruleset.stats[set.stat].clone(), amount: set.value, until_battle, until_turn: (!until_battle).then_some(turn), until_end_phase, fixed: set.fixed, origin: set.origin }
                }).collect(),
            }
        }
        let ctx = self.ctx();
        // The owner may also see current hand costs, which effects can change while a card is in hand.
        let card_view_in = |seat: usize, zi: usize, c: &crate::state::CardInst| {
            let unit = ctx.is_unit_zone(zi);
            let effective = if unit || (seat == viewer && zi == rs.roles.hand) {
                rs.stats.iter().enumerate().map(|(si, n)| StatMod { stat: n.clone(), amount: ctx.stat_as_seen_by(Some(viewer), seat, zi, c, si), until_battle: false, until_turn: None, until_end_phase: false, fixed: false, origin: None }).collect()
            } else {
                Vec::new()
            };
            let flags = if unit { ctx.flag_names(Some(viewer), seat, zi, c) } else { Vec::new() };
            card_view(&game, c, effective, flags)
        };
        // May `viewer` see the contents of zone `zi` owned by `owner`?
        let can_see = |zi: usize, owner: usize| self.can_see(viewer, zi, owner);
        let players = (0..self.players.len())
            .map(|seat| {
                let ps = &self.players[seat];
                PlayerView {
                    seat,
                    alive: self.alive[seat],
                    counters: rs
                        .counters
                        .iter()
                        .enumerate()
                        .map(|(i, c)| CounterView { name: c.name.clone(), value: ps.counters[i] })
                        .collect(),
                    zones: rs
                        .zones
                        .iter()
                        .enumerate()
                        .map(|(zi, z)| {
                            let visible = can_see(zi, seat);
                            ZoneView {
                                name: z.name.clone(),
                                count: ps.zones[zi].len(),
                                cards: visible.then(|| ps.zones[zi].iter().map(|c| card_view_in(seat, zi, c)).collect()),
                                face_up: if visible {
                                    Vec::new()
                                } else {
                                    ps.zones[zi].iter().enumerate().filter(|(_, c)| c.face_up).map(|(pos, c)| FaceUpCard { pos, card: card_view_in(seat, zi, c) }).collect()
                                },
                            }
                        })
                        .collect(),
                    rules: ps.rules.iter().map(|r| r.save(&game)).collect(),
                    deck_out_pending: ps.deck_out_pending,
                    turn_log: ps.turn_log.iter().map(|m| crate::save::MarkSave::of(&game, m)).collect(),
                    extra_turns: ps.extra_turns,
                    delayed: ps
                        .delayed
                        .iter()
                        .map(|d| {
                            let seen = |h: Handle| self.locate(h).is_some_and(|(o, z, i)| can_see(z, o) || self.players[o].zones[z][i].face_up);
                            let chosen_hidden = d.chosen.is_some_and(|h| !seen(h));
                            DelayedView {
                                card: game.cards[d.def].id.clone(),
                                effect: d.effect,
                                action: d.action,
                                source: Some(d.source).filter(|h| seen(*h)),
                                chosen: d.chosen.filter(|h| seen(*h)),
                                hidden: chosen_hidden || !seen(d.source),
                                turn: d.turn,
                            }
                        })
                        .collect(),
                }
            })
            .collect();
        let dm = self.decision_maker();
        let prompt = match &self.prompt {
            Some(p) if p.player == viewer => {
                // Both lists depend only on the state, not on the option: build them once per question.
                let replacement_choices = (p.purpose == Purpose::ReplacementOrder).then(|| self.replacement_order()).flatten();
                let end_choices = (p.purpose == Purpose::EndPhaseOrder).then(|| crate::state::ending_processes(&ctx)).flatten();
                Some(PromptView {
                resource_pick: (p.purpose == Purpose::ResourcePick).then(|| self.resource_picks.first()).flatten().map(|pick| ResourcePickView {
                    kind: match pick.kind {
                        crate::state::PickKind::Rest => "rest",
                        crate::state::PickKind::Ready => "ready",
                        crate::state::PickKind::Give => "give",
                        crate::state::PickKind::Return => "return",
                    }.into(),
                    owner: pick.owner,
                    left: pick.taken.len().saturating_sub(pick.chosen.len()),
                    payment_cards: if pick.payment && pick.owner == viewer && pick.chosen.is_empty()
                        && self.pool_zone().is_some_and(|z| can_see(z, viewer) && pick.candidates.iter().all(|h|
                            self.players[viewer].zones[z].iter().any(|c| c.handle == *h))) {
                        pick.candidates.clone()
                    } else { Vec::new() },
                }),
                give_rested: (|| {
                    let Some(Task::Effect(task)) = self.stack.last() else { return None };
                    let block = game.cards[task.def].effects[task.effect].actions.get(task.action)?;
                    if !matches!(block, Block::Give { rested_only: true, any_state: false, up_to: true, .. }) {
                        return None;
                    }
                    let target = task.chosen?;
                    let (seat, zone, _) = self.locate(target)?;
                    if !can_see(zone, seat) { return None; }
                    let (max, options) = match p.purpose {
                        Purpose::HowMany if task.sub & crate::state::GIVE_AMOUNT != 0 => {
                            let max = p.options.iter().filter_map(|option| match option {
                                Opt::Mode(n) => Some(*n),
                                _ => None,
                            }).max().filter(|&n| n > 0)?;
                            let mut pick = *task;
                            pick.sub = GIVE_PICK | ((max as u32) << 6);
                            (Some(max), give_rested_options(&ctx, &pick, block))
                        }
                        Purpose::Pick if task.sub & GIVE_PICK != 0 => (None, p.options.clone()),
                        _ => return None,
                    };
                    let cards: Vec<_> = options.into_iter().filter_map(|option| match option {
                        Opt::Card(handle) => self.locate(handle).filter(|&(seat, zone, _)| can_see(zone, seat)).map(|_| handle),
                        _ => None,
                    }).collect();
                    (!cards.is_empty()).then_some(GiveRestedView { target, cards, max })
                })(),
                purpose: match p.purpose {
                    Purpose::PayCost => "pay-cost",
                    Purpose::Discard => "discard",
                    Purpose::Target => "target",
                    Purpose::TakeTop => "take-top",
                    Purpose::Respond => "respond",
                    Purpose::FirstPlayer => "first-player",
                    Purpose::Mulligan => "mulligan",
                    Purpose::Order => "order",
                    Purpose::Taken => "taken",
                    Purpose::Search => "search",
                    Purpose::BottomOrder => "bottom-order",
                    Purpose::Pick => "pick",
                    Purpose::Replace => "replace",
                    Purpose::CostDiscard => "cost-discard",
                    Purpose::CostPick => "cost-pick",
                    Purpose::TopOrBottom => "top-or-bottom",
                    Purpose::ChooseOne => "choose-one",
                    Purpose::DelayedOrder => "delayed-order",
                    Purpose::LookBuffer => "look-buffer",
                    Purpose::May => "may",
                    Purpose::ReturnResource => "return-resource",
                    Purpose::ChooseNumber => "choose-number",
                    Purpose::Peek => "peek",
                    Purpose::BufferToLibrary => "buffer-to-library",
                    Purpose::BufferOrder => "buffer-order",
                    Purpose::BufferPlace => "buffer-place",
                    Purpose::ReplaceInstead => "replace-instead",
                    Purpose::ReplaceMay => "replace-may",
                    Purpose::ReplacementOrder => "replacement-order",
                    Purpose::EndPhaseOrder => "end-phase-order",
                    Purpose::ResourcePick => "resource-pick",
                    Purpose::HowMany => "how-many",
                    Purpose::BlindHand => "blind-hand",
                    Purpose::ArrangeHand => "arrange-hand",
                    Purpose::TopOrder => "top-order",
                    Purpose::PlaceEnd => "place-top-or-bottom",
                    Purpose::CostAlternative => "cost-alternative",
                    Purpose::MoveGiven => "move-given",
                    Purpose::PlayFirst => "play-first",
                }
                .to_string(),
                options: p
                    .options
                    .iter()
                    .map(|o| {
                        let card_opt = |h: Handle| match self.locate(h) {
                            Some((seat, zi, i)) => Some((seat, zi, i)),
                            None => None,
                        };
                        let id_of = |seat: usize, zi: usize, i: usize| {
                            (can_see(zi, seat) || matches!(p.purpose, Purpose::TakeTop | Purpose::Search | Purpose::BottomOrder | Purpose::TopOrder | Purpose::Pick | Purpose::CostPick | Purpose::BufferPlace | Purpose::BufferToLibrary | Purpose::BufferOrder | Purpose::Peek)).then(|| game.cards[self.players[seat].zones[zi][i].def].id.clone())
                        };
                        match *o {
                            Opt::Yes => OptionView::Yes,
                            Opt::No => OptionView::No,
                            Opt::Pass => OptionView::Pass,
                            Opt::Seat(seat) => OptionView::Seat { seat },
                            Opt::Mode(index) => {
                                let replacement = replacement_choices.as_ref()
                                    .and_then(|(_, choices)| choices.get(index).copied());
                                let end_process = end_choices.as_ref()
                                    .and_then(|(owner, choices)| choices.get(index).map(|&choice| (*owner, choice)));
                                let (def, effect, process) = match end_process {
                                    Some((owner, crate::state::EndProcess::Delayed(choice))) => {
                                        let kept = &self.players[owner].delayed[choice];
                                        (Some(kept.def), Some(kept.effect), Some("resolve".into()))
                                    }
                                    Some((_, crate::state::EndProcess::Expiry(origin, _))) => (Some(origin.def), Some(origin.effect), Some("expire".into())),
                                    Some((_, crate::state::EndProcess::LegacyExpiry)) => (None, None, Some("expire".into())),
                                    None => (replacement.map(|(def, _, _)| def), replacement.and_then(|(_, effect, _)| effect), None),
                                };
                                let source = replacement.and_then(|(_, effect, source)| effect.and_then(|_| {
                                    self.locate(source).filter(|&(seat, zone, _)| can_see(zone, seat)).map(|_| source)
                                }));
                                OptionView::Mode { index, card_id: def.map(|def| game.cards[def].id.clone()), source, effect, process }
                            }
                            Opt::Card(h) => match card_opt(h) {
                                Some((seat, zi, i)) => OptionView::Card { card: h, seat, zone: rs.zones[zi].name.clone(), id: id_of(seat, zi, i) },
                                None => OptionView::Missing,
                            },
                            Opt::Redirect(h) => match card_opt(h) {
                                Some((seat, zi, i)) => OptionView::Redirect { card: h, seat, zone: rs.zones[zi].name.clone(), id: id_of(seat, zi, i) },
                                None => OptionView::Missing,
                            },
                            Opt::Counter(h) | Opt::CounterTo { card: h, .. } => match card_opt(h) {
                                Some((seat, zi, i)) => {
                                    let inst = &self.players[seat].zones[zi][i];
                                    let bonus = self.counter_bonus(inst);
                                    let zone = rs.zones[zi].name.clone();
                                    let id = id_of(seat, zi, i);
                                    match *o {
                                        Opt::CounterTo { target, .. } => OptionView::CounterTo { card: h, seat, zone, id, bonus, target },
                                        _ => OptionView::Counter { card: h, seat, zone, id, bonus },
                                    }
                                }
                                None => OptionView::Missing,
                            },
                            Opt::Trigger { card, effect } => match card_opt(card) {
                                Some((seat, zi, i)) => OptionView::Trigger { card, effect, id: id_of(seat, zi, i) },
                                None => OptionView::Missing,
                            },
                        }
                    })
                    .collect(),
            })
            }
            _ => None,
        };
        View {
            viewer,
            turn: self.turn,
            active: self.active,
            phase: rs.phases[self.phase].name.clone(),
            decision_maker: dm,
            result: self.result.clone(),
            players,
            prompt,
            legal_choices: if dm == Some(viewer) { self.legal_choices() } else { Vec::new() },
            table: Vec::new(),
            melds: None,
            round: None,
            deal: None,
            tally: None,
        }
    }
}

/// Free-function form of the core interface.
pub fn view(state: &State, player: usize) -> View {
    state.view(player)
}

/// Differential wire tests in tcggym-server need a counterfactual, not a
/// playable save. Leave the viewer, public reveals, counts and history alone.
#[cfg(feature = "leak-tests")]
#[doc(hidden)]
pub fn vary_opponent_hidden(state: &State, viewer: usize) -> State {
    let mut alt = state.clone();
    let other = 1 - viewer;
    let exposed = &state.observe(viewer).exposed[other];
    let mut hidden = Vec::new();
    for (zone, cards) in alt.players[other].zones.iter_mut().enumerate() {
        if state.can_see(viewer, zone, other) {
            continue;
        }
        for card in cards.iter_mut().filter(|c| !c.face_up) {
            card.def = (card.def + 1) % state.game().cards.len();
            if !exposed[zone].contains(&card.handle) {
                hidden.push(&mut card.handle);
            }
        }
    }
    if let Some((first, rest)) = hidden.split_first_mut() {
        for handle in rest {
            std::mem::swap(*first, *handle);
        }
    }
    alt
}
