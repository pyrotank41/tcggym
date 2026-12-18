//! Terminal play: a person plays one seat against random programs.
//!
//! Everything shown comes from `State::view`, exactly what that seat may see. The programs pick
//! legal choices at random with their own generator (they read the real state, as a program
//! opponent must; nothing they know is printed). Choices are listed by number.

use std::collections::BTreeMap;
use std::io::{BufRead, Write};
use std::sync::Arc;
use tcggym_engine::state::{AttackTarget, Choice, Handle};
use tcggym_engine::view::{CardView, OptionView, View};
use tcggym_engine::{EndReason, Game, Rng, State};

/// What the player sees of one card by handle.
struct Seen<'a> {
    seat: usize,
    zone: &'a str,
    card: &'a CardView,
}

fn index_cards(v: &View) -> BTreeMap<Handle, Seen<'_>> {
    let mut m = BTreeMap::new();
    for p in &v.players {
        for z in &p.zones {
            for c in z.cards.iter().flatten() {
                m.insert(c.handle, Seen { seat: p.seat, zone: &z.name, card: c });
            }
        }
    }
    m
}

fn card_text(game: &Game, c: &CardView) -> String {
    let def = game.card(&c.id);
    let name = def.map(|d| d.name.as_str()).unwrap_or("?");
    let stats = def
        .map(|d| game.ruleset.stats.iter().zip(&d.stats).map(|(n, v)| format!("{n} {v}")).collect::<Vec<_>>().join(", "))
        .unwrap_or_default();
    let mut s = format!("{name} ({}) [{stats}]", c.id);
    if c.rested {
        s.push_str(" rested");
    }
    for m in &c.mods {
        s.push_str(&format!(" {:+} {}", m.amount, m.stat));
    }
    if !c.attached.is_empty() {
        s.push_str(&format!(" ({} attached)", c.attached.len()));
    }
    if !c.effective.is_empty() {
        let now = c.effective.iter().filter(|e| e.amount != 0).map(|e| format!("{} {}", e.stat, e.amount)).collect::<Vec<_>>().join(", ");
        s.push_str(&format!(" now [{now}]"));
    }
    s
}

/// The whole table as the viewer may see it.
pub fn render_view(game: &Game, v: &View) -> String {
    let mut out = String::new();
    out.push_str(&format!("\n=== Turn {}, seat {} to play, phase: {} ===\n", v.turn, v.active, v.phase));
    for p in &v.players {
        let who = if p.seat == v.viewer { "You".to_string() } else { format!("Opponent (seat {})", p.seat) };
        let counters = p.counters.iter().map(|c| format!("{} {}", c.name, c.value)).collect::<Vec<_>>().join(", ");
        out.push_str(&format!("{who}{}: {counters}\n", if p.alive { "" } else { " (out of the game)" }));
        for z in &p.zones {
            match &z.cards {
                Some(cards) if cards.is_empty() => out.push_str(&format!("  {}: (empty)\n", z.name)),
                Some(cards) => {
                    out.push_str(&format!("  {}:\n", z.name));
                    for c in cards {
                        out.push_str(&format!("    - {}\n", card_text(game, c)));
                    }
                }
                None => {
                    out.push_str(&format!("  {}: {} card(s), hidden\n", z.name, z.count));
                    for f in &z.face_up {
                        out.push_str(&format!("    - face up at position {}: {}\n", f.pos + 1, card_text(game, &f.card)));
                    }
                }
            }
        }
    }
    out
}

/// Words for one of the viewer's legal choices. Cards the viewer cannot see are not named.
fn describe(game: &Game, v: &View, cards: &BTreeMap<Handle, Seen<'_>>, c: &Choice) -> String {
    let name = |h: &Handle| match cards.get(h) {
        Some(s) => format!("{} (seat {}, {})", game.card(&s.card.id).map(|d| d.name.as_str()).unwrap_or("?"), s.seat, s.zone),
        None => "a card".to_string(),
    };
    match c {
        Choice::EndPhase => format!("End the {} phase", v.phase),
        Choice::Play { card, .. } => match cards.get(card) {
            Some(s) => format!("Play {}", card_text(game, s.card)),
            None => "Play a card".to_string(),
        },
        Choice::Attack { attacker, target, .. } => {
            let t = match target {
                AttackTarget::Player { seat } => format!("player in seat {seat}"),
                AttackTarget::Unit { card } => name(card),
            };
            format!("Attack with {} -> {t}", name(attacker))
        }
        Choice::Select { card } => {
            let opt = v.prompt.as_ref().and_then(|p| {
                p.options.iter().find_map(|o| match o {
                    OptionView::Card { card: h, seat, zone, id } if h == card => Some((*seat, zone.clone(), id.clone())),
                    _ => None,
                })
            });
            match opt {
                Some((seat, zone, Some(id))) => {
                    format!("{} (seat {seat}, {zone})", game.card(&id).map(|d| d.name.clone()).unwrap_or(id))
                }
                Some((seat, zone, None)) => format!("a card in seat {seat}'s {zone}"),
                None => "a card".to_string(),
            }
        }
        Choice::Answer { yes } => if *yes { "Yes" } else { "No" }.to_string(),
        Choice::Pass => "Pass".to_string(),
        Choice::Attach { card, target, .. } => format!("Attach {} to {}", name(card), name(target)),
        Choice::Redirect { card } => format!("Block: redirect the attack to {}", name(card)),
        Choice::Counter { card } => format!("Counter: discard {}", name(card)),
        Choice::CounterTo { card, target } => format!("Counter: discard {} to boost {}", name(card), name(target)),
        Choice::Seat { seat } => format!("Seat {seat} moves first"),
        Choice::Trigger { card, effect } => format!("Resolve next: effect {} of {}", effect + 1, name(card)),
        Choice::Activate { card, effect } => format!("Activate ability {} of {}", effect + 1, name(card)),
        Choice::Mode { index } => format!("Option {}", index + 1),
    }
}

/// A short line for a choice a program made, using only what the viewer may see.
fn describe_program(game: &Game, v: &View, who: usize, c: &Choice) -> String {
    let cards = index_cards(v);
    match c {
        Choice::Play { .. } => format!("Seat {who} plays a card."),
        Choice::Pass => format!("Seat {who} passes."),
        Choice::EndPhase => format!("Seat {who} ends their {} phase.", v.phase),
        Choice::Attack { .. } => format!("Seat {who}: {}.", describe(game, v, &cards, c).to_lowercase()),
        Choice::Select { .. } | Choice::Answer { .. } | Choice::Seat { .. } | Choice::Trigger { .. } => format!("Seat {who} answers a question."),
        Choice::Mode { index } => format!("Seat {who} chooses option {}.", index + 1),
        Choice::Attach { .. } => format!("Seat {who} attaches a resource."),
        Choice::Redirect { .. } => format!("Seat {who} blocks."),
        Choice::Counter { .. } | Choice::CounterTo { .. } => format!("Seat {who} discards a card as a counter."),
        Choice::Activate { .. } => format!("Seat {who} activates an ability."),
    }
}

fn result_text(v: &View, seat: usize) -> String {
    match &v.result {
        None => "The game is not finished.".to_string(),
        Some(r) => {
            let how = match &r.reason {
                EndReason::CounterLoss { counter } => format!("a player's {counter} ran out"),
                EndReason::DeckOut => "a player could not draw".to_string(),
                EndReason::TurnLimit => "the turn limit was reached".to_string(),
                EndReason::DamageOut => "a player was hit with nothing left to lose".to_string(),
                EndReason::Effect => "a card's effect decided the game".to_string(),
                EndReason::Loop => "effects looped without end, so the game is a draw".to_string(),
                EndReason::Score => "a player reached the target score".to_string(),
            };
            match r.winner {
                Some(w) if w == seat => format!("You win! ({how})"),
                Some(w) => format!("Seat {w} wins. ({how})"),
                None => format!("The game is a draw. ({how})"),
            }
        }
    }
}

/// Play one game in the terminal. `seat` is the human's seat; every other seat is a random
/// program. Returns the finished (or abandoned) state so the caller can save a replay.
pub fn run_human(
    game: &Arc<Game>,
    seat: usize,
    decks: &[String],
    seed: u64,
    input: &mut dyn BufRead,
    out: &mut dyn Write,
) -> Result<State, String> {
    let w = |e: std::io::Error| format!("cannot write: {e}");
    let mut st = State::new(game.clone(), seed, decks).map_err(|e| e.to_string())?;
    let mut program = Rng::new(seed ^ 0xb07_b07_b07_b07);
    // The seed decides every hidden card, so it is not shown until the game is over.
    writeln!(out, "You are seat {seat}. Decks: {}. Type a number to choose, q to quit.", decks.join(", ")).map_err(w)?;
    while !st.is_over() {
        let dm = st.decision_maker().ok_or("no decision maker")?;
        if dm != seat {
            let legal = st.legal_choices();
            let c = legal[program.below(legal.len() as u64) as usize];
            // Describe with the human's view from before the program moves (so nothing new is revealed).
            let before = st.view(seat);
            writeln!(out, "{}", describe_program(game, &before, dm, &c)).map_err(w)?;
            st.apply(c).map_err(|e| e.to_string())?;
            continue;
        }
        let v = st.view(seat);
        // Show the table before every choice, so the effect of the last move is visible.
        write!(out, "{}", render_view(game, &v)).map_err(w)?;
        if let Some(p) = &v.prompt {
            writeln!(out, "Question ({}):", p.purpose).map_err(w)?;
        }
        let cards = index_cards(&v);
        let choices = v.legal_choices.clone();
        for (i, c) in choices.iter().enumerate() {
            writeln!(out, "  {}) {}", i + 1, describe(game, &v, &cards, c)).map_err(w)?;
        }
        let picked = loop {
            write!(out, "> ").map_err(w)?;
            out.flush().map_err(w)?;
            let mut line = String::new();
            if input.read_line(&mut line).map_err(|e| format!("cannot read: {e}"))? == 0 {
                writeln!(out, "\nInput ended; stopping the game.").map_err(w)?;
                return Ok(st);
            }
            let t = line.trim();
            if t.eq_ignore_ascii_case("q") || t.eq_ignore_ascii_case("quit") {
                writeln!(out, "You left the game.").map_err(w)?;
                return Ok(st);
            }
            match t.parse::<usize>() {
                Ok(n) if n >= 1 && n <= choices.len() => break choices[n - 1],
                _ => writeln!(out, "Please type a number from 1 to {}, or q to quit.", choices.len()).map_err(w)?,
            }
        };
        st.apply(picked).map_err(|e| e.to_string())?;
    }
    let v = st.view(seat);
    write!(out, "{}", render_view(game, &v)).map_err(w)?;
    writeln!(out, "{}", result_text(&v, seat)).map_err(w)?;
    writeln!(out, "Seed {seed}. To play this exact game again, use --seed {seed}.").map_err(w)?;
    Ok(st)
}
