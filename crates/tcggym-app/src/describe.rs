//! Event-log sentences. They are built only from the viewer's own views (before and after the
//! move), so a log line can never name a card the viewer is not allowed to see.

use tcggym_engine::state::{AttackTarget, Choice, Handle};
use tcggym_engine::observation::{Observation, PendingObs};
use tcggym_engine::view::{OptionView, View};
use tcggym_engine::catalog::{Trigger, Visibility};
use tcggym_engine::Game;
use super::MoveView;

fn find_id(v: &View, h: Handle) -> Option<String> {
    for p in &v.players {
        for z in &p.zones {
            for c in z.cards.iter().flatten().chain(z.face_up.iter().map(|f| &f.card)) {
                if let Some(found) = std::iter::once(c).chain(&c.attached).find(|item| item.handle == h) {
                    return Some(found.id.clone());
                }
            }
        }
    }
    if let Some(p) = &v.prompt {
        for o in &p.options {
            if let OptionView::Card { card, id: Some(id), .. } = o {
                if *card == h {
                    return Some(id.clone());
                }
            }
        }
    }
    None
}

// Preserve the exact printing when a public catalog has several cards with
// the same name. Call only with identities already visible to this viewer.
fn log_name(game: &Game, id: &str) -> String {
    let Some(card) = game.card(id) else { return id.to_owned() };
    if game.cards.iter().any(|other| other.name == card.name && other.id != id) {
        format!("{} ({id})", card.name)
    } else {
        card.name.clone()
    }
}

/// The card's name if either view shows it, else `None`.
fn card_name(game: &Game, pre: &View, post: &View, h: Handle) -> Option<String> {
    let id = find_id(post, h).or_else(|| find_id(pre, h))?;
    Some(log_name(game, &id))
}

pub fn actor_label(players: usize, viewer: usize, who: usize) -> String {
    if who == viewer { "You".to_string() } else if players == 2 { "Opponent".to_string() } else { format!("Seat {who}") }
}

fn seat_phrase(players: usize, viewer: usize, seat: usize) -> String {
    if seat == viewer { "you".to_string() } else if players == 2 { "the opponent".to_string() } else { format!("seat {seat}") }
}

// A visible card and a public choice are different facts. Never identify a
// private ordering choice, even if a card in that zone happens to be face up.
fn public_card(game: &Game, view: &View, h: Handle) -> bool {
    view.players.iter().flat_map(|p| &p.zones).any(|z| {
        z.cards.iter().flatten().any(|c| c.handle == h || c.attached.iter().any(|a| a.handle == h))
            && game.ruleset.zones.iter().any(|def| def.name == z.name && def.visibility == Visibility::Public)
    })
}

fn public_effect(game: &Game, before: &Observation) -> Option<String> {
    let PendingObs::Effect { detail: Some(detail), .. } = before.pending.last()? else { return None };
    let source = log_name(game, &detail.card);
    Some(format!("the effect of {source}"))
}

/// The game's word for the effect of a taken card (the pack's `terms`), or the generic word.
fn term_trigger(game: &Game) -> String {
    game.card_face.as_ref().and_then(|f| f.terms.as_ref()).and_then(|t| t.trigger.clone()).unwrap_or_else(|| "trigger".to_string())
}

fn term_trigger_none(game: &Game) -> String {
    game.card_face.as_ref().and_then(|f| f.terms.as_ref()).and_then(|t| t.trigger_none.clone()).unwrap_or_else(|| "no trigger".to_string())
}

// An effect may send several cards to the trash at once, or play the
// Trigger card directly. Only the transfer out of damage staging identifies it.
fn shown_trigger(game: &Game, seat: usize, moves: &[MoveView]) -> Option<Handle> {
    let rs = &game.ruleset;
    let damage = rs.zones[rs.damage_zone?].damage?;
    let from = &rs.zones[damage.check_in?].name;
    moves.iter().find(|m| m.from.seat == seat && &m.from.zone == from && m.face_to
        && rs.zones.iter().any(|z| z.name == m.to.zone && z.visibility == Visibility::Public))?.handle
}

/// One line per decision, from the viewer's observation and the public action category.
pub fn describe(game: &Game, who: usize, before: &Observation, post: &View, choice: &Choice, decision: Option<&str>, moves: &[MoveView]) -> String {
    let viewer = before.view.viewer;
    let pre = &before.view;
    let purpose = pre.prompt.as_ref().map(|p| p.purpose.as_str()).or(decision);
    let a = actor_label(game.ruleset.players, viewer, who);
    let you = who == viewer;
    let verb = |second: &str, third: &str| if you { second.to_string() } else { third.to_string() };
    let name = |h: Handle| card_name(game, pre, post, h);
    match choice {
        Choice::Play { card, .. } => format!("{a} {} {}.", verb("play", "plays"), name(*card).unwrap_or_else(|| "a card".into())),
        Choice::Attack { attacker, target, .. } => {
            let t = match target {
                AttackTarget::Player { seat } => seat_phrase(game.ruleset.players, viewer, *seat),
                AttackTarget::Unit { card } => name(*card).unwrap_or_else(|| "a creature".into()),
            };
            format!("{a} {} {t} with {}.", verb("attack", "attacks"), name(*attacker).unwrap_or_else(|| "a creature".into()))
        }
        Choice::EndPhase => format!("{a} {} the {} phase.", verb("end", "ends"), pre.phase),
        Choice::Pass => format!("{a} {}.", verb("pass", "passes")),
        Choice::Select { card } if you => format!("{a} {} {}.", verb("choose", "chooses"), name(*card).unwrap_or_else(|| "a card".into())),
        Choice::Select { card } if matches!(purpose, Some("discard" | "cost-discard")) && public_card(game, post, *card) =>
            format!("{a} discards {}.", name(*card).unwrap_or_else(|| "a card".into())),
        Choice::Select { card } if matches!(purpose, Some("target" | "pick" | "replace" | "cost-pick"))
            && (public_card(game, pre, *card) || public_card(game, post, *card)) =>
            format!("{a} chooses {}.", name(*card).unwrap_or_else(|| "a card".into())),
        Choice::Select { .. } => {
            // A public reveal may already be over by the time a replay frame is built.
            let marks = |view: &View| view.players.iter().find(|p| p.seat == who)
                .map(|p| p.turn_log.iter().filter(|m| m.kind == "revealed").map(|m| m.card.clone()).collect::<Vec<_>>()).unwrap_or_default();
            let skip = if pre.turn == post.turn { marks(pre).len() } else { 0 };
            let reveals = marks(post).into_iter().skip(skip).map(|id| {
                game.card(&id).map(|d| format!("{} ({id})", d.name)).unwrap_or(id)
            }).collect::<Vec<_>>();
            if reveals.is_empty() { format!("{a} makes a choice.") }
            else { format!("{a} revealed {}.", reveals.join(", ")) }
        }
        Choice::Answer { yes } if purpose == Some("mulligan") => match (you, yes) {
            (true, true) => "You shuffle your hand back and draw a new one.".into(),
            (true, false) => "You keep your hand.".into(),
            (false, true) => format!("{a} takes a mulligan."),
            (false, false) => format!("{a} keeps their opening hand."),
        },
        Choice::Answer { yes } if purpose == Some("taken") => {
            let taken = before.pending.iter().rev().find_map(|p| match p {
                PendingObs::Taken { card, .. } => card.as_deref(),
                _ => None,
            });
            let (trig, none) = (term_trigger(game), term_trigger_none(game));
            let zone = game.ruleset.damage_zone.map(|z| game.ruleset.zones[z].name.clone()).unwrap_or_else(|| "damage zone".into());
            let def = taken.and_then(|id| game.card(id));
            if you {
                let nm = def.map(|d| log_name(game, &d.id)).unwrap_or_else(|| "A card".into());
                let has = def.is_some_and(|d| d.effects.iter().any(|e| e.trigger == Trigger::OnTaken));
                let shown = shown_trigger(game, who, moves).is_some() || game.ruleset.damage_zone
                    .and_then(|z| game.ruleset.zones[z].damage).is_some_and(|d| d.check_in.is_none() && d.reveal_to.is_some());
                match (*yes && has, has) {
                    (true, _) if !shown => format!("You cannot use the {trig} of {nm} (its cost cannot be paid). It stays in your hand; nothing is shown."),
                    (true, _) => format!("You use the {trig} of {nm}, taken from your {zone}. It is shown to everyone."),
                    (false, true) => format!("{nm} revealed from your {zone}: you do not use its {trig}. It stays in your hand."),
                    (false, false) => format!("{nm} revealed from your {zone}: {none}. It is added to your hand."),
                }
            } else if let Some(h) = shown_trigger(game, who, moves) {
                let nm = name(h).unwrap_or_else(|| "a card".into());
                format!("{a} uses the {trig} of {nm}, taken from their {zone}. It is shown to everyone.")
            } else {
                format!("{a} takes a card from their {zone} without using a {trig}.")
            }
        }
        Choice::Answer { yes } if matches!(purpose, Some("may" | "pay-cost" | "replace-may"))
            && (you || matches!(before.pending.last(), Some(PendingObs::Effect { detail: Some(_), .. } | PendingObs::Replace { .. }))) => {
            let effect = public_effect(game, before).unwrap_or_else(|| "the effect".into());
            let action = if *yes { verb("use", "uses") } else { verb("decline to use", "declines to use") };
            format!("{a} {action} {effect}.")
        }
        Choice::Answer { yes } if you => format!("{a} answer {}.", if *yes { "yes" } else { "no" }),
        Choice::Answer { .. } => format!("{a} answers a question."),
        Choice::Attach { card, target, .. } => format!(
            "{a} {} {} to {}.",
            verb("attach", "attaches"),
            name(*card).unwrap_or_else(|| "a resource".into()),
            name(*target).unwrap_or_else(|| "a unit".into())
        ),
        Choice::Redirect { card } => format!("{a} {} in front with {}.", verb("step", "steps"), name(*card).unwrap_or_else(|| "a unit".into())),
        Choice::Counter { card } => format!("{a} {} {} as a counter.", verb("discard", "discards"), name(*card).unwrap_or_else(|| "a card".into())),
        Choice::CounterTo { card, target } => format!("{a} {} {} as a counter to boost {}.", verb("discard", "discards"), name(*card).unwrap_or_else(|| "a card".into()), name(*target).unwrap_or_else(|| "a unit".into())),
        Choice::Seat { seat } if *seat == who => format!("{a} {} to go first.", verb("decide", "decides")),
        Choice::Seat { seat } => {
            let other = seat_phrase(game.ruleset.players, viewer, *seat);
            let go = if *seat == viewer { "go" } else { "goes" };
            format!("{a} {} that {other} {go} first.", verb("decide", "decides"))
        }
        Choice::Trigger { .. } if you => format!("{a} {} the order of your effects.", verb("choose", "chooses")),
        Choice::Trigger { .. } => format!("{a} orders their effects."),
        Choice::Activate { card, .. } => format!("{a} {} an ability of {}.", verb("activate", "activates"), name(*card).unwrap_or_else(|| "a card".into())),
        Choice::Mode { index } if matches!(purpose, Some("how-many" | "choose-number")) => format!("{a} {} {}.", verb("choose", "chooses"), index),
        Choice::Mode { .. } if !you && purpose.is_none() => format!("{a} makes a choice."),
        Choice::Mode { index } => format!("{a} {} option {}.", verb("choose", "chooses"), index + 1),
    }
}

/// The names a rules-family game's log uses, in seat order: with a seat given, that seat is `You` and the other is the
/// built-in program; with none (pass and play, replays) the seats are `Player 1` and `Player 2`.
pub fn family_names(players: usize, you: Option<usize>) -> Vec<String> {
    (0..players)
        .map(|seat| match you {
            Some(y) if seat == y => "You".to_string(),
            Some(_) if players == 2 => "Built-in program".to_string(),
            _ => format!("Player {}", seat + 1),
        })
        .collect()
}

fn name_of(names: &[String], seat: usize) -> String {
    names.get(seat).cloned().unwrap_or_else(|| format!("Player {}", seat + 1))
}

/// The line a seat gets when it gives up.
pub fn concede_text(names: &[String], seat: usize) -> String {
    let who = name_of(names, seat);
    if who == "You" { "You concede.".to_string() } else { format!("{who} concedes.") }
}

/// Scores as "a–b": the seat called `You` first when there is one, else seat order.
pub fn score_pair(names: &[String], scores: &[i64]) -> String {
    let first = names.iter().position(|n| n == "You").unwrap_or(0);
    let mut order: Vec<usize> = vec![first];
    order.extend((0..scores.len()).filter(|&s| s != first));
    order.iter().map(|&s| scores.get(s).copied().unwrap_or(0).to_string()).collect::<Vec<_>>().join("\u{2013}")
}

fn deal_line(hand: u32, dealer: usize, names: &[String]) -> String {
    { let who = name_of(names, dealer); if who == "You" { format!("Hand {hand} \u{2014} You deal.") } else { format!("Hand {hand} \u{2014} {who} deals.") } }
}

/// The opening line of a rules-family game (who deals the first hand). Other games have none.
pub fn describe_start(state: &tcggym_engine::State, names: &[String]) -> Vec<super::LogEntry> {
    if state.family_name().is_none() {
        return Vec::new();
    }
    let view = state.view(0);
    view.deal.map(|d| vec![super::LogEntry { seat: d.dealer, text: deal_line(d.hand, d.dealer, names) }]).unwrap_or_default()
}

fn hand_result(r: &tcggym_engine::family::knock_rummy::view::RoundView, names: &[String]) -> String {
    match (r.status, r.winner) {
        (RoundStatus::Scored, Some(w)) => {
            let you = name_of(names, w) == "You";
            let verb = match (r.gin, r.knocker == Some(w), you) {
                (true, _, true) => "go gin",
                (true, _, false) => "goes gin",
                (false, true, true) => "knock",
                (false, true, false) => "knocks",
                (false, false, true) => "undercut",
                (false, false, false) => "undercuts",
            };
            let multi = r.lines.len() > 1;
            let parts: Vec<String> = r
                .lines
                .iter()
                .map(|l| if multi && l.label == "deadwood difference" { l.points.to_string() } else { format!("{} {}", l.points, l.label) })
                .collect();
            let sum = if multi { format!("{} = {}", parts.join(" + "), r.points) } else { parts.join("") };
            format!("Hand {}: {} {verb} \u{2014} {sum}. Score {}.", r.hand, name_of(names, w), score_pair(names, &r.scores))
        }
        (RoundStatus::Void, _) => format!("Hand {} is void (the stock ran down to two cards): nobody scores. Score {}.", r.hand, score_pair(names, &r.scores)),
        _ => format!("Hand {} is over.", r.hand),
    }
}

fn match_over(after: &View, names: &[String]) -> Option<String> {
    let res = after.result.as_ref()?;
    let scores: Vec<i64> = after.round.as_ref().map(|r| r.scores.clone()).unwrap_or_default();
    let Some(w) = res.winner else { return Some(format!("Match over: a draw, {}.", score_pair(names, &scores))) };
    if let Some(t) = &after.tally {
        let seat = |s: usize| t.seats.iter().find(|x| x.seat == s);
        let (win, lose) = (seat(w)?, seat(1 - w)?);
        let unit = |x: &tcggym_engine::family::knock_rummy::view::TallySeat| if x.hands_won > 0 { x.line_bonus / i64::from(x.hands_won) } else { 0 };
        let mut notes = vec![format!("game bonus {}{}", win.game_bonus, if t.shutout { " for the shutout" } else { "" })];
        notes.push(format!("line bonus {} \u{d7} {}", win.hands_won, unit(win)));
        if lose.hands_won > 0 {
            notes.push(format!("{} line bonus {} \u{d7} {}", name_of(names, 1 - w), lose.hands_won, unit(lose)));
        }
        return Some(format!("Match over: {} {}\u{2013}{} ({}).", wins(name_of(names, w)), win.total, lose.total, notes.join(", ")));
    }
    let high = scores.get(w).copied().unwrap_or(0);
    let low = scores.get(1 - w).copied().unwrap_or(0);
    Some(format!("Match over: {} {high}\u{2013}{low}.", wins(name_of(names, w))))
}

/// Log lines for a rules-family game, from the viewer's own views only (a card drawn from the stock is named only to
/// the player who drew it; starting or cancelling a knock is not a public act and has no line). `names` are the seat names.
use tcggym_engine::family::knock_rummy::view::RoundStatus;

pub fn describe_family(who: usize, before: &View, choice: &Choice, after: &View, names: &[String]) -> Vec<super::LogEntry> {
    let mut out = Vec::new();
    if let Some(note) = tcggym_engine::knock_rummy_describe_move(before, choice, after) {
        let actor = name_of(names, note.seat);
        out.push(super::LogEntry { seat: who, text: format!("{actor} {}.", note.text) });
    }
    // A hand that has just finished (scored or void) gets one summary line.
    if let Some(r) = after.round.as_ref() {
        let fresh = before.round.as_ref().is_none_or(|b| (b.hand, b.status) != (r.hand, r.status));
        if fresh && r.status != RoundStatus::LayingOff {
            out.push(super::LogEntry { seat: who, text: hand_result(r, names) });
        }
    }
    if before.result.is_none() {
        if let Some(text) = match_over(after, names) {
            out.push(super::LogEntry { seat: who, text });
        }
    }
    if let (Some(b), Some(a)) = (&before.deal, &after.deal) {
        if a.hand != b.hand && after.result.is_none() {
            out.push(super::LogEntry { seat: a.dealer, text: deal_line(a.hand, a.dealer, names) });
        }
    }
    out
}

/// "You win" / "Player 2 wins".
fn wins(name: impl AsRef<str>) -> String {
    let name = name.as_ref();
    if name == "You" { "You win".to_string() } else { format!("{name} wins") }
}
