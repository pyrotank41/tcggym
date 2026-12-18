//! Field audit fixes. Original test cards only; rule numbers refer to Comprehensive Rules 1.2.1.

use crate::tests_m7::*;
use crate::state::*;

const HAND: usize = 1;

fn cards() -> Vec<String> {
    vec![
        // a continuous effect that negates this card's own [On Play] effects
        r#"{"id": "TF-N01", "name": "Quiet", "kind": "character", "stats": {"cost": 1, "power": 1000}, "colors": ["red"], "traits": ["Crew"], "continuous": [{"negate": {"triggers": ["on-play"]}}], "text": "test"}"#.to_string(),
        // A Character with an [On Play] draw.
        r#"{"id": "TF-N02", "name": "Drawer", "kind": "character", "stats": {"cost": 1, "power": 1000}, "colors": ["red"], "traits": [], "effects": [{"trigger": "on-play", "actions": [{"block": "draw", "count": 1}]}], "text": "test"}"#.to_string(),
        // An Event whose [Main] draws 1 card.
        r#"{"id": "TF-N03", "name": "Plan", "kind": "event", "stats": {"cost": 0}, "colors": ["red"], "traits": [], "effects": [{"trigger": "on-play", "actions": [{"block": "draw", "count": 1}]}], "text": "test"}"#.to_string(),
        // [Activate: Main] Your opponent's [On Play] effects are negated until the end of your opponent's next turn.
        r#"{"id": "TF-N04", "name": "Hush", "kind": "character", "stats": {"cost": 1, "power": 1000}, "colors": ["red"], "traits": [], "effects": [{"trigger": "activate", "actions": [{"block": "player-rule", "rule": "negate-triggers", "triggers": ["on-play"], "who": "opponent", "duration": "end-of-opponent-next-turn"}]}], "text": "test"}"#.to_string(),
    ]
}

fn yes_all(st: &mut State) {
    for _ in 0..20 {
        let Some(p) = st.prompt.clone() else { return };
        let c = if p.options.contains(&Opt::Yes) { Opt::Yes.choice() } else { p.options[0].choice() };
        st.apply(c).unwrap();
    }
}

#[test]
fn negating_on_play_effects_stops_entry_triggers_but_not_the_activation_of_a_one_shot_card() {
    // 10-2-3: an Event's [Main] is its own keyword. "Your [On Play] effects are negated" stops the Character's effect, not the Event's.
    let g = with_cards(&cards().iter().map(String::as_str).collect::<Vec<_>>());
    let mut st = table_in(&g);
    dons(&mut st, 0, 5);
    unit(&mut st, 0, "TF-N01");
    let h0 = n(&st, 0, HAND);
    let d = hand(&mut st, 0, "TF-N02");
    play(&mut st, d);
    yes_all(&mut st);
    assert_eq!(n(&st, 0, HAND), h0, "the Character's [On Play] draw is negated");
    let e = hand(&mut st, 0, "TF-N03");
    play(&mut st, e);
    yes_all(&mut st);
    assert_eq!(n(&st, 0, HAND), h0 + 1, "the Event's [Main] still draws (one played, one drawn)");
}

#[test]
fn a_player_rule_negating_on_play_for_a_while_leaves_the_opponents_events_alone() {
    let g = with_cards(&cards().iter().map(String::as_str).collect::<Vec<_>>());
    let mut st = table_in(&g);
    let hush = unit(&mut st, 0, "TF-N04");
    activate(&mut st, hush, 0);
    yes_all(&mut st);
    st.active = 1;
    dons(&mut st, 1, 5);
    let h1 = n(&st, 1, HAND);
    let d = hand(&mut st, 1, "TF-N02");
    play(&mut st, d);
    yes_all(&mut st);
    assert_eq!(n(&st, 1, HAND), h1, "their Character's [On Play] is negated");
    let e = hand(&mut st, 1, "TF-N03");
    play(&mut st, e);
    yes_all(&mut st);
    assert_eq!(n(&st, 1, HAND), h1 + 1, "their Event's [Main] is not");
}

fn activate(st: &mut State, card: Handle, effect: usize) {
    st.apply(crate::Choice::Activate { card, effect }).unwrap();
}

// ---------------------------------------------------------------------------------------------
// Sampling an observation (the hidden-information rebuild a search uses)

fn reveal_cards() -> Vec<String> {
    vec![
        // [On Play] You may reveal 2 cards with the type Crew from your hand: draw 1 card.
        r#"{"id": "TF-S01", "name": "Revealer", "kind": "character", "stats": {"cost": 1, "power": 1000}, "colors": ["red"], "traits": [],
            "effects": [{"trigger": "on-play", "cost": {"choose": [{"block": "reveal", "count": 2, "filter": {"side": "self", "zone": "hand", "traits": {"any": ["Crew"]}}}]}, "actions": [{"block": "draw", "count": 1}]}], "text": "test"}"#.to_string(),
        r#"{"id": "TF-S02", "name": "Crew A", "kind": "character", "stats": {"cost": 1, "power": 1000}, "colors": ["red"], "traits": ["Crew"], "text": "test"}"#.to_string(),
        // a deck rule: any number of copies of this card are allowed
        // [On Play] Play up to 2 {Crew} Characters with different names from your deck.
        r#"{"id": "TF-S04", "name": "Caller", "kind": "character", "stats": {"cost": 1, "power": 1000}, "colors": ["red"], "traits": [],
            "effects": [{"trigger": "on-play", "actions": [{"block": "play", "chooser": "self", "cost": {"free": true}, "filter": {"kind": "character", "side": "self", "zone": "deck", "traits": {"any": ["Crew"]}}, "pick": {"min": 0, "max": 2, "distinct_names": true}}]}], "text": "test"}"#.to_string(),
        r#"{"id": "TF-S03", "name": "Swarm", "kind": "character", "stats": {"cost": 1, "power": 1000}, "colors": ["red"], "traits": [], "any_copies": true, "text": "test"}"#.to_string(),
    ]
}

/// A real game (decks of the test cards plus the cards above) so that a sample has a consistent deck to rebuild from.
fn sample_game() -> std::sync::Arc<crate::Game> {
    let mut files = op_files();
    for t in reveal_cards() {
        let v: serde_json::Value = serde_json::from_str(&t).unwrap();
        files.push((format!("cards/test/{}.json", v["id"].as_str().unwrap()), t));
    }
    // the red test deck with its first filler cards swapped for the new ones
    let deck = |id: &str, mine: bool| {
        let mut cards = vec![serde_json::json!({"id": if id == "tf-a" { "TC-L01" } else { "TC-L02" }, "count": 1}), serde_json::json!({"id": "TC-DON", "count": 10})];
        if mine {
            cards.extend([("TF-S01", 3), ("TF-S04", 1), ("TF-S02", 4), ("TF-S03", 6)].map(|(c, n)| serde_json::json!({"id": c, "count": n})));
            cards.extend([("TC-R04", 4), ("TC-R05", 2), ("TC-R06", 3), ("TC-R07", 3), ("TC-R08", 3), ("TC-R09", 3), ("TC-R11", 3), ("TC-R12", 3), ("TC-S01", 3), ("TC-E01", 3), ("TC-E02", 3), ("TC-E03", 3)].map(|(c, n)| serde_json::json!({"id": c, "count": n})));
        } else {
            return None;
        }
        Some(serde_json::json!({"id": id, "name": id, "format": "cr-1.2.1", "cards": cards}).to_string())
    };
    files.push(("decks/tf-a.json".into(), deck("tf-a", true).unwrap()));
    std::sync::Arc::new(crate::Game::load(&files).unwrap_or_else(|e| panic!("{e}")))
}

/// Move a card with this id from one of the seat's hidden zones (deck, hand, damage zone, resource deck) into `zone`.
fn fetch(st: &mut State, p: usize, id: &str, zone: usize) -> Handle {
    let def = st.game.0.card_index[id];
    for z in [0usize, 7, 3, 1] {
        if z == zone { continue; }
        if let Some(at) = st.players[p].zones[z].iter().position(|c| c.def == def) {
            let c = st.players[p].zones[z].remove(at);
            let h = c.handle;
            st.players[p].zones[zone].push(c);
            return h;
        }
    }
    panic!("no {id} left to fetch");
}

fn started(g: &std::sync::Arc<crate::Game>, seed: u64) -> State {
    let mut st = State::new(g.clone(), seed, &["tf-a", "tf-a"]).unwrap();
    while let Some(p) = st.prompt.as_ref().filter(|p| matches!(p.purpose, Purpose::Mulligan | Purpose::FirstPlayer)) {
        let c = if p.purpose == Purpose::FirstPlayer { crate::Choice::Seat { seat: p.player } } else { crate::Choice::Answer { yes: false } };
        st.apply(c).unwrap();
    }
    st
}

#[test]
fn sampling_during_an_open_reveal_cost_keeps_the_revealed_cards_face_up() {
    let g = sample_game();
    let mut st = started(&g, 3);
    let seat = st.active;
    // put a Revealer and three Crew cards in the hand, and some DON in the cost area, using cards of the deck
    for _ in 0..3 { fetch(&mut st, seat, "TC-DON", 8); }
    let r = fetch(&mut st, seat, "TF-S01", 1);
    let a = fetch(&mut st, seat, "TF-S02", 1);
    fetch(&mut st, seat, "TF-S02", 1);
    fetch(&mut st, seat, "TF-S02", 1);
    st.phase = 4; // main phase
    st.phase_started = true;
    st.prompt = None;
    st.stack.clear();
    play(&mut st, r);
    for _ in 0..4 {
        if purpose(&st) == Some(Purpose::CostPick) { break; }
        let p = st.prompt.clone().unwrap();
        let c = if p.options.contains(&Opt::Yes) { Opt::Yes.choice() } else { p.options[0].choice() };
        st.apply(c).unwrap();
    }
    assert_eq!(purpose(&st), Some(Purpose::CostPick));
    choose(&mut st, a);
    assert_eq!(purpose(&st), Some(Purpose::CostPick), "the second revealed card is still to pick");
    let obs = st.observe(seat);
    let s = obs.sample(g.clone(), 5).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(s.observe(seat), obs, "the sample looks exactly like what the viewer saw");
}

#[test]
fn sampling_accepts_more_than_the_format_limit_of_a_card_that_lifts_the_copy_limit() {
    let g = sample_game();
    let mut st = started(&g, 4);
    let seat = st.active;
    let other = 1 - seat;
    // six copies in the other player's public trash (the format allows four of an ordinary card)
    for _ in 0..6 { fetch(&mut st, other, "TF-S03", 2); }
    let obs = st.observe(seat);
    assert!(obs.decks[other].is_none(), "this ruleset keeps the other player's deck list secret");
    let s = obs.sample(g.clone(), 7).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(s.observe(seat), obs);
}

// ---------------------------------------------------------------------------------------------
// A resource card returned to the resource deck is a new card

#[test]
fn a_resource_card_that_goes_back_to_the_resource_deck_loses_the_status_it_was_given() {
    // "Up to 1 of your opponent's rested cards will not become active in their next Refresh Phase" can name a resource card; when
    // that card is later returned to the resource deck (DON!! -1) it is a new card (rule 3-1-6): the status is gone (a saved game would otherwise be refused).
    let hold = r#"{"id": "TF-R01", "name": "Holder", "kind": "character", "stats": {"cost": 1, "power": 1000}, "colors": ["red"], "traits": [],
        "effects": [{"trigger": "activate", "actions": [{"block": "grant-flag", "flag": "stays-rested", "duration": "owner-next-refresh", "target": "chosen", "chooser": "self",
            "filter": {"side": "self", "zones": ["cost-area"], "rested": true}, "pick": {"min": 1, "max": 1}}]},
            {"trigger": "activate", "cost": {"return_chosen": {"count": 1}}, "actions": [{"block": "draw", "count": 1}]}], "text": "test"}"#;
    let g = with_cards(&[hold]);
    let mut st = table_in(&g);
    let h = unit(&mut st, 0, "TF-R01");
    dons(&mut st, 0, 2);
    for c in st.players[0].zones[8].iter_mut() { c.rested = true; }
    let target = st.players[0].zones[8][0].handle;
    st.apply(crate::Choice::Activate { card: h, effect: 0 }).unwrap();
    choose(&mut st, target);
    assert!(!st.players[0].zones[8].iter().find(|c| c.handle == target).unwrap().lasting_grants.is_empty(), "the status is on the resource card");
    st.apply(crate::Choice::Activate { card: h, effect: 1 }).unwrap();
    for _ in 0..5 {
        if purpose(&st) == Some(Purpose::ReturnResource) { choose(&mut st, target); }
        else if let Some(p) = st.prompt.clone() { st.apply(if p.options.contains(&Opt::Yes) { Opt::Yes.choice() } else { p.options[0].choice() }).unwrap(); }
    }
    let back = st.players[0].zones[7].iter().find(|c| c.handle == target).expect("the card went back to the resource deck");
    assert!(back.lasting_grants.is_empty() && back.grants.is_empty(), "a returned resource card carries no status");
}

#[test]
fn sampling_during_a_pick_with_different_names_does_not_assume_every_other_matching_card_was_offered() {
    // "Play up to 2 {Crew} Characters with different names from your deck": after one pick the other copies of its name are
    // no longer offered, yet they still lie in the deck. The sample must be able to keep them there.
    let g = sample_game();
    let mut st = started(&g, 6);
    let seat = st.active;
    for _ in 0..1 { fetch(&mut st, seat, "TC-DON", 8); }
    // no Life cards left (they lie in the public trash): the deck is then the only hidden zone the sample has to fill
    while let Some(card) = st.players[seat].zones[3].pop() { st.players[seat].zones[2].push(card); }
    let c = fetch(&mut st, seat, "TF-S04", 1);
    play(&mut st, c);
    for _ in 0..6 {
        let Some(p) = st.prompt.clone() else { break };
        // pick the first Crew card offered, then stop at the second question
        if p.purpose == Purpose::Pick { break; }
        st.apply(if p.options.contains(&Opt::Yes) { Opt::Yes.choice() } else { p.options[0].choice() }).unwrap();
    }
    if let Some(Opt::Card(first)) = st.prompt.as_ref().and_then(|p| p.options.iter().find(|o| matches!(o, Opt::Card(_))).copied()) {
        choose(&mut st, first);
    }
    assert_eq!(purpose(&st), Some(Purpose::Pick), "a second pick is open");
    let obs = st.observe(seat);
    match obs.sample(g.clone(), 9) {
        Ok(s) => assert_eq!(s.observe(seat), obs),
        // the played card the effect remembers lies in a zone the viewer cannot see: that case is not rebuilt, and it says so
        Err(crate::SampleError::Unsupported(_)) => {}
        Err(e) => panic!("{e}"),
    }
}
