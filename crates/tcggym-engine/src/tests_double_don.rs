//! Resource variants of a format (an event where one DON!! card of the ten gives +2000 instead of +1000), proven on **original**
//! test cards and an invented test format. The variant is a card of its own: it is told apart wherever a player chooses DON!!
//! cards, it is always the first card taken from the DON!! deck, and costs and conditions count it as one card.

use super::tests_m7::*;

use crate::catalog::Game;
use crate::state::*;
use crate::Choice;
use std::sync::Arc;

const DECK: usize = 0;
const HAND: usize = 1;
const TRASH: usize = 2;
const LIFE: usize = 3;
const LEADER: usize = 4;
const CHAR: usize = 5;
const DON_DECK: usize = 7;
const COST: usize = 8;
const ATTACH: usize = 1;

const FORMAT: &str = r#"{"id": "double-test", "version": "test", "name": "Double test", "beta": true,
    "notes": ["Invented test format."],
    "resource_variants": [{"id": "TX-DDON", "name": "Test Double", "kind": "don", "copies": 1, "attach_bonus": 2000, "first": true,
        "text": "Invented test variant."}]}"#;

fn card(id: &str, cost: i64, power: i64, extra: &str) -> String {
    format!(r#"{{"id": "{id}", "name": "Test {id}", "kind": "character", "stats": {{"cost": {cost}, "power": {power}, "counter": 1000}}, "colors": ["red"], "traits": [], {extra} "text": "Invented test card."}}"#)
}

fn cards() -> Vec<String> {
    vec![
        card("TD-PLAIN1", 1, 2000, ""),
        card("TD-PLAIN3", 3, 4000, ""),
        card("TD-ARRIVE", 2, 3000, r#""effects": [
            {"trigger": "on-play", "cost": {"discard": {"count": 1}}, "actions": [{"block": "add-to-damage", "from": "deck", "count": 1, "up_to": true}]},
            {"trigger": "on-taken", "actions": [{"block": "draw", "count": 1}]}
        ],"#),
        card("TD-WATCH", 1, 1000, r#""effects": [{"trigger": "on-card-played", "once_per_turn": "card", "optional": true,
            "when": {"side": "self", "kind": "character", "has_trigger": ["on-taken"]},
            "actions": [{"block": "give-resource", "count": 2, "up_to": true, "filter": {"side": "self", "zones": ["character", "leader"]},
                         "chooser": "self", "pick": {"min": 1, "max": 1}}]}],"#),
        // set 1 of your DON!! cards as active
        card("TD-READY", 1, 1000, r#""effects": [{"trigger": "activate", "once_per_turn": "card", "actions": [{"block": "ready-resources", "count": 1}]}],"#),
        // rest 1 of your opponent's DON!! cards
        card("TD-REST", 1, 1000, r#""effects": [{"trigger": "activate", "once_per_turn": "card", "actions": [{"block": "rest-resources", "count": 1, "who": "opponent"}]}],"#),
        // give your Leader 1 DON!! card
        card("TD-GIVE", 1, 1000, r#""effects": [{"trigger": "activate", "once_per_turn": "card", "actions": [{"block": "give-resource", "count": 1, "filter": {"side": "self", "zone": "leader"}, "chooser": "all"}]}],"#),
        // DON!! -2: draw 1
        card("TD-MINUS", 1, 1000, r#""effects": [{"trigger": "activate", "once_per_turn": "card", "cost": {"return_resources": 2}, "actions": [{"block": "draw", "count": 1}]}],"#),
        // return 1 active DON!!: draw 1
        card("TD-AMINUS", 1, 1000, r#""effects": [{"trigger": "activate", "once_per_turn": "card", "cost": {"return_active_resources": 1}, "actions": [{"block": "draw", "count": 1}]}],"#),
        // return 1 DON!! given to this card to the DON!! deck: draw 1
        card("TD-BACK", 1, 1000, r#""effects": [{"trigger": "activate", "once_per_turn": "card", "actions": [{"block": "return-resources", "from": "attached", "count": 1}, {"block": "draw", "count": 1}]}],"#),
        // [DON!! x2]: can attack active Characters
        card("TD-X2", 1, 1000, r#""continuous": [{"flag": "can-attack-active", "conditions": [{"cond": "attached", "op": ">=", "value": 2}]}],"#),
    ]
}

/// The test pack with the test format; `deck_format` is the format the two test decks name.
fn files(deck_format: &str) -> Vec<(String, String)> {
    let mut files = op_files();
    for c in cards() {
        let v: serde_json::Value = serde_json::from_str(&c).unwrap();
        files.push((format!("cards/test/{}.json", v["id"].as_str().unwrap()), c));
    }
    files.push(("formats/double-test.json".into(), FORMAT.into()));
    for (path, text) in &mut files {
        if path.starts_with("decks/") {
            *text = text.replace("cr-1.2.1", deck_format);
        }
    }
    files
}

fn game() -> Arc<Game> {
    Arc::new(Game::load(&files("double-test")).unwrap_or_else(|e| panic!("{e}")))
}

/// A deck of the effect cards above (and plain test cards) in the test format.
fn effect_game() -> Arc<Game> {
    let mut files = files("double-test");
    let mut entries = vec![r#"{"id": "TC-L01", "count": 1}"#.to_string(), r#"{"id": "TC-DON", "count": 10}"#.to_string()];
    let mut total = 0;
    for id in ["TD-PLAIN1", "TD-PLAIN3", "TD-READY", "TD-REST", "TD-GIVE", "TD-MINUS", "TD-AMINUS", "TD-BACK", "TD-X2", "TC-R23", "TC-R04", "TC-R02", "TC-E01"] {
        let k = (50 - total).min(4);
        if k == 0 {
            break;
        }
        entries.push(format!(r#"{{"id": "{id}", "count": {k}}}"#));
        total += k;
    }
    files.push(("decks/dd-1.json".into(), format!(r#"{{"id": "dd-1", "name": "DD", "format": "double-test", "cards": [{}]}}"#, entries.join(", "))));
    Arc::new(Game::load(&files).unwrap_or_else(|e| panic!("{e}")))
}

fn double(st: &mut State, p: usize) -> Handle {
    put(st, p, COST, "TX-DDON")
}

fn is_double(st: &State, h: Handle) -> bool {
    let (o, z, i, k) = st.card_path(h).unwrap();
    let c = &st.players[o].zones[z][i];
    let def = k.map_or(c.def, |k| c.attached[k].def);
    st.game.0.cards[def].id == "TX-DDON"
}

fn double_in(st: &State, p: usize, zone: usize) -> Option<&CardInst> {
    let def = st.game.0.card_index["TX-DDON"];
    st.players[p].zones[zone].iter().find(|c| c.def == def)
}

fn activate(st: &mut State, card: Handle, effect: usize) {
    st.apply(Choice::Activate { card, effect }).unwrap_or_else(|e| panic!("activate: {e}"));
}

/// The open resource question's options as (handle, is the variant), the variant first.
fn pick_options(st: &State) -> Vec<(Handle, bool)> {
    assert_eq!(purpose(st), Some(Purpose::ResourcePick), "a resource question is open");
    let mut v: Vec<(Handle, bool)> = card_options(st).into_iter().map(|h| (h, is_double(st, h))).collect();
    v.sort_by_key(|(_, d)| !*d);
    v
}

// ---------------------------------------------------------------------------------------------
// The format and the DON!! deck

#[test]
fn the_format_swaps_one_plain_don_for_the_variant_and_deals_it_first() {
    let g = game();
    let variant = g.card("TX-DDON").unwrap();
    assert_eq!((variant.attach_bonus, variant.resource_first, variant.supplied_by.as_deref()), (Some(2000), true, Some("double-test")));
    let fmt = g.formats.iter().find(|f| f.id == "double-test").unwrap();
    assert!(fmt.beta);
    assert_eq!(fmt.notes, vec!["Invented test format.".to_string()]);
    for d in &g.decks {
        let dons: Vec<&str> = d.cards.iter().filter(|&&c| g.cards[c].kind == variant.kind).map(|&c| g.cards[c].id.as_str()).collect();
        assert_eq!(dons.len(), 10, "still ten DON!! cards");
        assert_eq!(dons.iter().filter(|id| **id == "TX-DDON").count(), 1, "exactly one is the variant");
    }
    // in other formats the decks keep ten plain DON!! cards
    let plain = Arc::new(Game::load(&files("cr-1.2.1")).unwrap());
    let ddon = plain.card_index["TX-DDON"];
    assert!(plain.decks.iter().all(|d| !d.cards.contains(&ddon)));
    // a deck list never names the variant itself
    let mut bad = files("double-test");
    let (_, deck) = bad.iter_mut().find(|(p, _)| p == "decks/test-red.json").unwrap();
    *deck = deck.replace(r#""TC-DON""#, r#""TX-DDON""#);
    let e = Game::load(&bad).unwrap_err();
    assert!(e.message.contains("added by the format"), "{e}");
    // a variant must belong to a kind that starts in the DON!! deck
    let mut bad = files("double-test");
    let (_, f) = bad.iter_mut().find(|(p, _)| p == "formats/double-test.json").unwrap();
    *f = f.replace(r#""kind": "don""#, r#""kind": "character""#);
    assert!(Game::load(&bad).unwrap_err().field.contains("resource_variants[0].kind"));
}

#[test]
fn the_double_don_is_the_first_don_each_player_receives_on_either_seat() {
    let g = game();
    for seed in 0..6 {
        let mut st = start(&g, seed);
        let first = st.active;
        assert_eq!(n(&st, first, COST), 1, "the first player takes one DON!! on the first turn");
        assert!(double_in(&st, first, COST).is_some(), "seed {seed}: that one is the Double");
        end_phase(&mut st);
        while st.prompt.is_none() && !(st.phase_name() == "main" && st.active != first) {
            end_phase(&mut st);
        }
        let second = st.active;
        assert_ne!(first, second);
        assert_eq!(n(&st, second, COST), 2);
        assert!(double_in(&st, second, COST).is_some(), "seed {seed}: the second player's first DON!! is the Double too");
        // the opponent sees it: the cost area is open
        let view = st.view(first);
        let ids: Vec<String> = view.players[second].zones[COST].cards.as_ref().unwrap().iter().map(|c| c.id.clone()).collect();
        assert!(ids.iter().any(|id| id == "TX-DDON"));
    }
}

#[test]
fn a_double_returned_to_the_don_deck_is_again_the_next_don_taken() {
    let g = game();
    let mut st = table_in(&g);
    for _ in 0..4 {
        put(&mut st, 0, DON_DECK, "TC-DON");
    }
    let m = unit(&mut st, 0, "TD-MINUS");
    double(&mut st, 0);
    dons(&mut st, 0, 1);
    activate(&mut st, m, 0);
    // both DON!! go back (2 of 2): nothing to choose
    assert_eq!(n(&st, 0, COST), 0);
    assert!(double_in(&st, 0, DON_DECK).is_some());
    assert_ne!(st.players[0].zones[DON_DECK][0].def, g.card_index["TX-DDON"], "it went to the end of the DON!! deck");
    // the DON!! phase still takes it first
    st.players[0].zones[DECK].truncate(12);
    let mut guard = 0;
    while !(st.active == 0 && st.phase_name() == "main") || guard == 0 {
        end_phase(&mut st);
        guard += 1;
        assert!(guard < 40);
    }
    assert!(double_in(&st, 0, COST).is_some(), "the Double came out first again");
}

// ---------------------------------------------------------------------------------------------
// Giving DON!! and power

#[test]
fn giving_the_double_adds_2000_power_on_your_turn_only_and_counts_as_one_don() {
    let g = game();
    let mut st = table_in(&g);
    let a = unit(&mut st, 0, "TD-X2");
    let d = double(&mut st, 0);
    dons(&mut st, 0, 2);
    let base = power(&st, a);
    // the attach offers the Double and a plain DON!! separately; identical plain DON!! once
    let attaches: Vec<Handle> = st.legal_choices().iter().filter_map(|c| match c {
        Choice::Attach { card, target, .. } if *target == a => Some(*card),
        _ => None,
    }).collect();
    assert_eq!(attaches.len(), 2, "{attaches:?}");
    assert!(attaches.contains(&d));
    st.apply(Choice::Attach { action: ATTACH, card: d, target: a }).unwrap();
    assert_eq!(power(&st, a), base + 2000);
    // [DON!! x2] is not met by one Double
    assert!(!has_flag(&st, a, "can-attack-active"));
    let plain = st.players[0].zones[COST].iter().find(|c| !c.rested).unwrap().handle;
    st.apply(Choice::Attach { action: ATTACH, card: plain, target: a }).unwrap();
    assert_eq!(power(&st, a), base + 3000);
    assert!(has_flag(&st, a, "can-attack-active"), "two DON!! cards meet it");
    // on the opponent's turn the given cards add nothing
    st.active = 1;
    assert_eq!(power(&st, a), base);
}

#[test]
fn a_give_effect_asks_whether_the_double_or_a_plain_don_is_given() {
    let g = game();
    for pick_double in [true, false] {
        let mut st = table_in(&g);
        let giver = unit(&mut st, 0, "TD-GIVE");
        dons(&mut st, 0, 2);
        double(&mut st, 0);
        // the effect gives a rested DON!!: a rested Double may be given
        for c in st.players[0].zones[COST].iter_mut() {
            c.rested = true;
        }
        let l = leader(&st, 0);
        let base = power(&st, l);
        activate(&mut st, giver, 0);
        settle(&mut st);
        let opts = pick_options(&st);
        assert_eq!(opts.len(), 2);
        choose(&mut st, opts[if pick_double { 0 } else { 1 }].0);
        assert_eq!(purpose(&st), None);
        assert_eq!(power(&st, l), base + if pick_double { 2000 } else { 1000 });
        assert_eq!(double_in(&st, 0, COST).is_none(), pick_double);
        assert_eq!(n(&st, 0, COST), 2);
    }
}

// ---------------------------------------------------------------------------------------------
// Costs: the Double pays 1 like any DON!!, and which DON!! pays is the player's choice

#[test]
fn paying_a_cost_asks_which_don_to_rest_only_when_it_matters() {
    let g = game();
    for pick_double in [true, false] {
        let mut st = table_in(&g);
        double(&mut st, 0);
        dons(&mut st, 0, 2);
        let c = hand(&mut st, 0, "TD-PLAIN1");
        play(&mut st, c);
        let opts = pick_options(&st);
        assert_eq!(opts.len(), 2);
        assert_eq!(st.prompt.as_ref().unwrap().player, 0);
        choose(&mut st, opts[if pick_double { 0 } else { 1 }].0);
        settle(&mut st);
        assert_eq!(rested_dons(&st, 0), 1);
        assert_eq!(double_in(&st, 0, COST).unwrap().rested, pick_double);
        assert_eq!(where_is(&st, c), Some((0, CHAR)));
    }
    // all DON!! are needed: nothing to ask
    let mut st = table_in(&g);
    double(&mut st, 0);
    dons(&mut st, 0, 2);
    let c = hand(&mut st, 0, "TD-PLAIN3");
    play(&mut st, c);
    settle(&mut st);
    assert_ne!(purpose(&st), Some(Purpose::ResourcePick));
    assert_eq!(rested_dons(&st, 0), 3);
    // the Double pays 1, not 2: one Double and one plain DON!! cannot pay 3
    let mut st = table_in(&g);
    double(&mut st, 0);
    dons(&mut st, 0, 1);
    let c = hand(&mut st, 0, "TD-PLAIN3");
    assert!(!can_play(&st, c));
    // only plain DON!! ready: nothing to ask
    let mut st = table_in(&g);
    let d = double(&mut st, 0);
    dons(&mut st, 0, 3);
    st.players[0].zones[COST].iter_mut().find(|c| c.handle == d).unwrap().rested = true;
    let c = hand(&mut st, 0, "TD-PLAIN1");
    play(&mut st, c);
    settle(&mut st);
    assert_ne!(purpose(&st), Some(Purpose::ResourcePick));
}

#[test]
fn only_the_payer_sees_the_original_active_pool_for_card_selection() {
    let g = game();
    for payer in [0, 1] {
        let mut st = table_in(&g);
        double(&mut st, payer);
        dons(&mut st, payer, 3);
        st.players[payer].zones[COST][1].rested = true;
        let eligible: Vec<_> = st.players[payer].zones[COST].iter().filter(|c| !c.rested).map(|c| c.handle).collect();
        st.pay(payer, crate::catalog::Pay::Rest(COST), 2);
        st.run_tasks();
        let question = st.view(payer).prompt.unwrap().resource_pick.unwrap();
        assert_eq!(question.payment_cards, eligible);
        assert_eq!(question.left, 2);
        assert!(st.view(1 - payer).prompt.is_none());
    }
}

#[test]
fn resource_payment_survives_save_and_replay_with_a_pending_entry_effect() {
    let mut pack = files("double-test");
    let (_, deck) = pack.iter_mut().find(|(path, _)| path == "decks/test-red.json").unwrap();
    *deck = deck.replace("TC-R02", "TD-ARRIVE");
    let g = Arc::new(Game::load(&pack).unwrap());
    let mut st = (0..100).map(|seed| start(&g, seed)).find(|s| {
        s.active == 0 && s.players[0].zones[HAND].iter().any(|c| c.def == g.card_index["TD-ARRIVE"])
    }).expect("a starting hand with the test card");
    for _ in 0..12 {
        if st.active == 0 && st.phase_name() == "main" && ready_dons(&st, 0) >= 3 { break; }
        end_phase(&mut st);
    }
    let arriving = st.players[0].zones[HAND].iter().find(|c| c.def == g.card_index["TD-ARRIVE"]).unwrap().handle;
    play(&mut st, arriving);
    let payment = pick_options(&st)[0].0;
    let mut loaded = State::load_save_str(g.clone(), &st.save_string()).unwrap();
    let pick = st.view(0).prompt.unwrap().resource_pick.unwrap();
    assert_eq!(pick.payment_cards, st.players[0].zones[COST].iter().map(|c| c.handle).collect::<Vec<_>>());
    assert_eq!(loaded.view(0).prompt.unwrap().resource_pick.unwrap(), pick);
    assert!(st.view(1).prompt.is_none());
    assert!(!st.observe(0).resource_picks[0].payment);
    choose(&mut loaded, payment);
    assert_eq!(purpose(&loaded), Some(Purpose::PayCost));
    let replayed = loaded.replay().run(g).unwrap();
    assert_eq!(replayed.state_hash(), loaded.state_hash());
}

#[test]
fn resource_payment_keeps_the_played_cards_optional_effect() {
    let g = game();
    for spend_double in [false, true] {
        let mut st = table_in(&g);
        double(&mut st, 0);
        dons(&mut st, 0, 4);
        let arriving = hand(&mut st, 0, "TD-ARRIVE");
        let discard = hand(&mut st, 0, "TD-PLAIN1");
        hand(&mut st, 0, "TD-PLAIN3");
        let top = st.players[0].zones[DECK][0].handle;
        play(&mut st, arriving);
        let opts = pick_options(&st);
        let payment = opts.iter().find(|(_, d)| *d == spend_double).unwrap().0;
        choose(&mut st, payment);
        assert_eq!(purpose(&st), Some(Purpose::PayCost));
        say(&mut st, true);
        choose(&mut st, discard);
        assert_eq!(purpose(&st), Some(Purpose::HowMany));
        st.apply(Choice::Mode { index: 1 }).unwrap();
        assert_eq!(where_is(&st, discard), Some((0, TRASH)));
        assert_eq!(st.players[0].zones[LIFE][0].handle, top);
        assert_eq!(purpose(&st), None);
    }
}

#[test]
fn resource_payment_keeps_simultaneous_triggers_and_only_offers_rested_cards() {
    let g = game();
    for spend_double in [false, true] {
        let mut st = table_in(&g);
        let watcher = unit(&mut st, 0, "TD-WATCH");
        let d = double(&mut st, 0);
        dons(&mut st, 0, 4);
        let arriving = hand(&mut st, 0, "TD-ARRIVE");
        hand(&mut st, 0, "TD-PLAIN1");
        play(&mut st, arriving);
        let opts = pick_options(&st);
        let payment = opts.iter().find(|(_, variant)| *variant == spend_double).unwrap().0;
        choose(&mut st, payment);
        assert_eq!(purpose(&st), Some(Purpose::Order));
        st.apply(Choice::Trigger { card: watcher, effect: 0 }).unwrap();
        say(&mut st, true);
        choose(&mut st, arriving);
        let pool = &st.players[0].zones[COST];
        let active = pool.iter().find(|c| !c.rested).unwrap().handle;
        let rested: Vec<_> = pool.iter().filter(|c| c.rested).map(|c| c.handle).collect();
        assert_eq!(rested.len(), 2);
        assert_eq!(rested.contains(&d), spend_double);
        let gift = st.view(0).prompt.unwrap().give_rested.unwrap();
        assert_eq!(gift.cards, rested);
        assert_eq!(gift.max, Some(2));
        st.apply(Choice::Mode { index: 2 }).unwrap();
        assert_eq!(card_options(&st), rested);
        assert!(st.apply(Choice::Select { card: active }).is_err());
        choose(&mut st, rested[0]); // the remaining rested card is forced
        assert_eq!(inst(&st, arriving).attached.len(), 2);
        assert_eq!(power(&st, arriving), if spend_double { 6000 } else { 5000 });
        assert_eq!(ready_dons(&st, 0), 3);
        assert_eq!(purpose(&st), Some(Purpose::PayCost));
        say(&mut st, false);
        assert_eq!(purpose(&st), None);
    }
}

#[test]
fn a_don_minus_cost_offers_the_double_and_counts_it_as_one() {
    let g = game();
    let mut st = table_in(&g);
    let m = unit(&mut st, 0, "TD-MINUS");
    double(&mut st, 0);
    dons(&mut st, 0, 1);
    // two cards on the field: DON!! -2 can be paid with exactly those two, not with the Double "worth two"
    let mut st1 = st.clone();
    st1.players[0].zones[COST].pop();
    assert!(!st1.legal_choices().contains(&Choice::Activate { card: m, effect: 0 }), "one Double does not pay DON!! -2");
    dons(&mut st, 0, 2);
    activate(&mut st, m, 0);
    settle(&mut st);
    // which two of the four go back: the Double is offered apart from the plain DON!!
    let opts = pick_options(&st);
    assert_eq!(opts.len(), 2);
    choose(&mut st, opts[0].0);
    settle(&mut st);
    assert!(double_in(&st, 0, DON_DECK).is_some());
    assert_eq!((n(&st, 0, COST), n(&st, 0, DON_DECK)), (2, 2), "the Double and one plain DON!!: two cards for DON!! -2");
}

#[test]
fn returning_an_active_don_and_a_given_don_ask_which() {
    let g = game();
    // return 1 active DON!!
    let mut st = table_in(&g);
    let m = unit(&mut st, 0, "TD-AMINUS");
    double(&mut st, 0);
    dons(&mut st, 0, 1);
    activate(&mut st, m, 0);
    settle(&mut st);
    let opts = pick_options(&st);
    choose(&mut st, opts[1].0); // a plain one goes back
    settle(&mut st);
    assert!(double_in(&st, 0, COST).is_some_and(|c| !c.rested));
    assert_eq!(n(&st, 0, DON_DECK), 1);
    // return 1 of the DON!! given to this card
    let mut st = table_in(&g);
    let b = unit(&mut st, 0, "TD-BACK");
    dons(&mut st, 0, 1);
    give(&mut st, 0, b, 1);
    double(&mut st, 0);
    give(&mut st, 0, b, 1);
    let base = power(&st, b);
    activate(&mut st, b, 0);
    settle(&mut st);
    let opts = pick_options(&st);
    choose(&mut st, opts[1].0); // keep the Double on the card
    settle(&mut st);
    assert_eq!(power(&st, b), base - 1000);
    assert!(inst(&st, b).attached.iter().any(|c| c.def == g.card_index["TX-DDON"]));
}

#[test]
fn ready_and_rest_effects_ask_which_don_and_the_effects_controller_decides() {
    let g = game();
    // set 1 of your DON!! as active: the Double or a plain one
    let mut st = table_in(&g);
    let r = unit(&mut st, 0, "TD-READY");
    double(&mut st, 0);
    dons(&mut st, 0, 2);
    for c in st.players[0].zones[COST].iter_mut() {
        c.rested = true;
    }
    activate(&mut st, r, 0);
    settle(&mut st);
    let opts = pick_options(&st);
    choose(&mut st, opts[0].0);
    assert!(double_in(&st, 0, COST).is_some_and(|c| !c.rested));
    assert_eq!(rested_dons(&st, 0), 2);
    // rest 1 of the opponent's DON!!: the effect's controller chooses
    let mut st = table_in(&g);
    let r = unit(&mut st, 0, "TD-REST");
    double(&mut st, 1);
    dons(&mut st, 1, 2);
    activate(&mut st, r, 0);
    settle(&mut st);
    let opts = pick_options(&st);
    assert_eq!(st.prompt.as_ref().unwrap().player, 0, "the controller chooses");
    assert!(st.view(0).prompt.unwrap().resource_pick.unwrap().payment_cards.is_empty());
    choose(&mut st, opts[0].0);
    assert!(double_in(&st, 1, COST).is_some_and(|c| c.rested));
    assert_eq!(rested_dons(&st, 1), 1);
}

// ---------------------------------------------------------------------------------------------
// Whole games

#[test]
fn random_games_in_the_double_format_finish_replay_save_sample_and_hide_what_they_must() {
    let g = effect_game();
    let _ = crate::cov::take();
    let games: u64 = std::env::var("DOUBLE_DON_GAMES").ok().and_then(|v| v.parse().ok()).unwrap_or(60);
    let mut finished = 0;
    for seed in 0..games {
        let decks = if seed % 3 == 0 { ["dd-1", "test-green"] } else { ["dd-1", "dd-1"] };
        let mut st = State::new(g.clone(), seed, &decks).unwrap();
        let mut rng = crate::Rng::new(seed * 41 + 5);
        for step in 0..30000 {
            if st.is_over() {
                finished += 1;
                break;
            }
            let asking = st.prompt.as_ref().is_some_and(|p| p.purpose == Purpose::ResourcePick);
            if asking || step % 7 == 0 {
                for viewer in 0..2 {
                    assert_no_hidden_card_stated(&st, viewer);
                }
                let loaded = State::load_save_str(g.clone(), &st.save_string()).unwrap_or_else(|e| panic!("seed {seed} step {step}: {e}"));
                assert_eq!(loaded.state_hash(), st.state_hash(), "seed {seed} step {step}");
                assert_eq!(loaded.legal_choices(), st.legal_choices());
                if asking || step % 21 == 0 {
                    for viewer in 0..2 {
                        match st.observe(viewer).sample(g.clone(), step as u64) {
                            Ok(s) => assert_eq!(s.observe(viewer).view, st.observe(viewer).view, "seed {seed} step {step}"),
                            Err(crate::SampleError::Unsupported(_)) => {}
                            Err(e) => panic!("seed {seed} step {step} viewer {viewer}: {e}\nprompt {:?}", st.prompt),
                        }
                    }
                }
            }
            // every Double the player has is either in the DON!! deck, the cost area or given to a card
            for p in 0..2 {
                let def = g.card_index["TX-DDON"];
                let count = st.players[p].zones.iter().flatten().map(|c| (c.def == def) as usize + c.attached.iter().filter(|a| a.def == def).count()).sum::<usize>();
                assert_eq!(count, 1, "seed {seed} step {step} seat {p}: every deck of the format has one");
            }
            let legal = st.legal_choices();
            let c = legal[rng.below(legal.len() as u64) as usize];
            st.apply(c).unwrap_or_else(|e| panic!("seed {seed} step {step} {c:?}: {e}"));
        }
        let rec = st.replay();
        let back: crate::Replay = serde_json::from_str(&serde_json::to_string(&rec).unwrap()).unwrap();
        assert_eq!(back.run(g.clone()).unwrap().state_hash(), st.state_hash(), "seed {seed}: the replay reproduces the game");
    }
    assert_eq!(finished, games, "every game ended");
    let hits = crate::cov::take();
    assert!(hits.get("resource-pick").copied().unwrap_or(0) > 0, "no resource question was asked: {hits:?}");
}

#[test]
fn games_without_a_variant_never_ask_a_resource_question_and_keep_their_hashes() {
    // the plain One Piece decks: the same replay gives the same states as before the feature (no resource question)
    let g = op();
    for seed in 0..10u64 {
        let mut st = State::new(g.clone(), seed, &["test-red", "test-green"]).unwrap();
        let mut rng = crate::Rng::new(seed);
        for _ in 0..4000 {
            if st.is_over() {
                break;
            }
            assert_ne!(st.prompt.as_ref().map(|p| p.purpose), Some(Purpose::ResourcePick));
            assert!(st.resource_picks.is_empty());
            let legal = st.legal_choices();
            st.apply(legal[rng.below(legal.len() as u64) as usize]).unwrap();
        }
        assert!(!st.save_string().contains("resource_picks"));
    }
    let _ = LEADER;
}
