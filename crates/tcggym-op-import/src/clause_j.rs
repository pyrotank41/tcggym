//! sentence shapes for the engine pieces built last. Each reader answers
//! `Err(Fail::NoMatch)` / `Ok(None)` / `None` for anything it does not read, so the older readers still see it.

use crate::clause::Cx;
use crate::text::re;
use crate::{needs, Fail, R};
use serde_json::{json, Map, Value};

/// A key a block carries while the effect is built: the card it refers to is the one picked, trashed or revealed by the cost
/// ("the trashed card", "the revealed card"); `ability` moves it to the effect as `remember_cost`.
pub const COST_CARD: &str = "§cost-card";

/// A single play of up to 1 card read by the older readers, with a test against "that card" added to its filter.
fn play_with(s: &str, cx: &Cx, rel: Value) -> R<Vec<Value>> {
    let mut v = crate::clause::strict(s, cx)?;
    match v.as_mut_slice() {
        [b] if b["block"] == "play" && b["filter"].is_object() && b["pick"]["max"] == 1 => {
            b["filter"]["that_card"] = rel;
            Ok(v)
        }
        _ => needs("play-variant"),
    }
}

/// Single clauses (tried by `clause::strict` before the older readers' extra shapes).
pub fn extra(s: &str, cx: &Cx) -> R<Vec<Value>> {
    // "play up to 1 X from your hand that is a different color than the returned Character": a card sharing no colour with the card
    // the effect returned (rule 2-3: a card's colours; "different" read as no colour in common)
    if let Some(c) = re!(r"(?i)^(play up to 1 .+? from your (?:hand|trash)) that is a different colou?r than the returned character$").captures(s) {
        return play_with(&c[1], cx, json!({"other_colors": true}));
    }
    // "play up to 1 X and the same card name as the trashed card from your trash": the card the cost trashed
    if let Some(c) = re!(r"(?i)^play (up to 1 .+?) and the same card name as the trashed card from your (hand|trash)$").captures(s) {
        let mut v = play_with(&format!("play {} from your {}", &c[1], &c[2]), cx, json!({"same_name": true}))?;
        v[0][COST_CARD] = json!(true);
        return Ok(v);
    }
    // "return DON!! cards from your field to your DON!! deck until you have the same number of DON!! cards on your field as your
    // opponent": one card at a time (each chosen, rule 8-3-1-6) while you have more than the opponent's number
    if re!(r"(?i)^return don!! cards from your field to your don!! deck until you have the same number of don!! cards on your field as your opponent$").is_match(s) {
        return Ok(vec![json!({"block": "return-resources", "from": "field", "down_to": crate::cond::don_on_field("opponent")})]);
    }
    // "Your opponent cannot activate [Blocker] when the card given these DON!! cards attacks during this turn": the card the cost gave
    // the DON!! cards to cannot be blocked this turn
    if re!(r"(?i)^your opponent cannot activate \[blocker\] when the card given these don!! cards attacks during this turn$").is_match(s) {
        return Ok(vec![json!({"block": "grant-flag", "flag": "unblockable", "target": "that-card", COST_CARD: true})]);
    }
    // "trash all Characters and play up to a total of N X Character cards with different card names from your deck or trash": the
    // trash first (rule 10-2-1-3: not a K.O.), then the plays
    if let Some(c) = re!(r"(?i)^(trash all characters) and play up to a total of (\d+) (.+? with different card names from your deck or trash)$").captures(s) {
        let mut v = crate::clause::parse_clauses(&c[1], cx, true)?;
        v.extend(crate::clause::parse_clauses(&format!("play up to {} {}", &c[2], &c[3]), cx, true)?);
        return Ok(v);
    }
    // "trash all Characters": the Characters of both players are trashed from the field (not a K.O., rule 10-2-1-3)
    if re!(r"(?i)^trash all characters$").is_match(s) {
        return Ok(vec![json!({"block": "move", "filter": {"side": "any", "zone": "character"}, "chooser": "all", "to": "trash"})]);
    }
    // "take an extra turn after this one" (open question 84)
    if re!(r"(?i)^take an extra turn after this one$").is_match(s) {
        return Ok(vec![json!({"block": "extra-turn"})]);
    }
    // "place all of your Characters except this Character at the bottom of your deck in any order": read as "other than this Character"
    if let Some(c) = re!(r"(?i)^(place all of your characters) except this character( at the bottom of your deck in any order)$").captures(s) {
        return crate::clause::strict(&format!("{} other than this Character{}", &c[1], &c[2]), cx);
    }
    // "place the revealed card at the top / bottom of your deck": the hand card the cost revealed (still in the hand)
    if let Some(c) = re!(r"(?i)^place the revealed card at the (top|bottom) of your deck$").captures(s) {
        return Ok(vec![json!({"block": "move", "target": "that-card", "from": "hand", "to": "deck", "top": c[1].eq_ignore_ascii_case("top"), COST_CARD: true})]);
    }
    // "place up to N card(s) from your opponent's Life area at the bottom of the owner's deck": the top Life card (rule 3-10-2: Life
    // cards are taken from the top unless the text says otherwise), moved to the bottom of the deck
    if let Some(c) = re!(r"(?i)^place (up to )?(\d+) cards? from your (opponent's )?life area at the bottom of the owner's deck$").captures(s) {
        let n: i64 = c[2].parse().unwrap_or(1);
        let mut b = json!({"block": "take-life", "count": n, "to": "deck", "who": if c.get(3).is_some() { "opponent" } else { "self" }});
        if c.get(1).is_some() {
            b["up_to"] = json!(true);
        }
        return Ok(vec![b]);
    }
    // "Select up to 2 of your opponent's Characters, and give 1 Character -A power and the other -B power <duration>": two bonuses,
    // the second to a card other than the first and only once a first card was given its bonus (rule 8-4-4-1: different cards)
    if let Some(c) = re!(r"(?i)^select up to 2 of (your opponent's characters), and give 1 character ([−-]\d+) power and the other ([−-]\d+) power (.+)$").captures(s) {
        let one = |amount: &str| -> R<Value> {
            let v = crate::clause::strict(&format!("give up to 1 of {} {amount} power {}", &c[1], &c[4]), cx)?;
            match v.as_slice() {
                [b] if b["block"] == "bonus" && b["target"] == "chosen" && b["pick"]["max"] == 1 => Ok(b.clone()),
                _ => needs("select-then-refer"),
            }
        };
        let (a, mut b) = (one(&c[2])?, one(&c[3])?);
        b["filter"]["that_card"] = json!({"not": true});
        return Ok(vec![a, json!({"block": "if", "conditions": [{"cond": "that-card-in-play"}], "actions": [b]})]);
    }
    // "this Leader cannot attack your opponent's Characters with a base cost of N or less during this turn": a rule on you for the
    // turn about your Leader's attacks (rule 1-3-1)
    if let Some(c) = re!(r"(?i)^this leader cannot attack (your opponent's characters with a base cost of \d+ or less) during this turn$").captures(s) {
        let o = crate::obj::parse_obj(&c[1], crate::obj::Ctx::Board)?;
        if o.self_ref.is_some() || o.zones != ["character"] {
            return needs("restriction-effect");
        }
        return Ok(vec![json!({"block": "player-rule", "rule": "no-attack", "filter": {"side": "self", "zone": "leader"}, "target": o.board_filter()})]);
    }
    // "you cannot attack a Leader during this turn": a rule on you for the turn about all your attackers (rule 1-3-1)
    if re!(r"(?i)^you cannot attack a leader during this turn$").is_match(s) {
        return Ok(vec![json!({"block": "player-rule", "rule": "no-attack", "filter": {"side": "self", "zones": ["leader", "character"]}, "target": {"side": "opponent", "zone": "leader"}})]);
    }
    // "reveal up to 1 card from the top of your Life cards": the top Life card shown (rule 11-2-2) and remembered, or none
    if re!(r"(?i)^reveal up to 1 card from the top of your life cards$").is_match(s) {
        return Ok(vec![json!({"block": "may", "actions": [{"block": "reveal-top", "count": 1, "remember": true, "from": "life"}]})]);
    }
    Err(Fail::NoMatch)
}

/// One sentence of an effect, given the blocks of the sentences before it (`Ok(None)`: not read here).
pub fn sentence(sent: &str, cx: &Cx, actions: &mut [Value]) -> R<Option<Vec<Value>>> {
    let s = sent.trim().trim_end_matches('.');
    // "Add up to 1 DON!! card from your DON!! deck and rest it, and play up to 1 X from your hand": the DON!! card first, then the play
    if let Some(c) = re!(r"(?is)^(add up to \d+ don!! cards? from your don!! deck and rest (?:it|them)), and (play .+)$").captures(s) {
        let mut v = crate::clause::parse_clauses(&c[1], cx, true)?;
        v.extend(crate::clause::parse_clauses(&c[2], cx, true)?);
        return Ok(Some(v));
    }
    // "Choose 1 card from your opponent's hand; your opponent reveals that card. If the revealed card is an Event, X": the card shown
    // (a blind pick, open question 59) is "that card", tested by its printed data
    if let Some(c) = re!(r"(?i)^if the revealed card (is (?:an? )?[^,]+), (.+)$").captures(s) {
        if !actions.last().is_some_and(|a| a["block"] == "blind-hand" && a["count"] == 1 && a["discard"] != true) {
            return Ok(None);
        }
        let test = crate::ability::that_card_test(&format!(" {}", &c[1]))?;
        let then = crate::clause::parse_clauses(&c[2], cx, true)?;
        return Ok(Some(vec![json!({"block": "if", "conditions": [{"cond": "that-card", "filter": test}], "actions": then})]));
    }
    // "Select up to 1 X. If the chosen Character has a cost equal to the number of DON!! cards given to it, K.O. it": its cost as it
    // is now compared with its given DON!! cards (rule 6-5-5)
    if re!(r"(?i)^if the (?:chosen|selected) character has a cost equal to the number of don!! cards given to it, k\.?o\.? it$").is_match(s) {
        if !actions.last().is_some_and(|a| a["block"] == "select") {
            return Ok(None);
        }
        return Ok(Some(vec![json!({"block": "if", "conditions": [{"cond": "that-card", "filter": {"attached_vs": [{"stat": "cost", "op": "=="}]}}], "actions": [{"block": "remove", "target": "that-card"}]})]));
    }
    // "This Character gains +N power during this turn per 1 cost on the revealed card": scaled by the revealed card's printed cost
    if let Some(c) = re!(r"(?i)^this character gains \+(\d+) power during this (turn|battle) per (\d+) cost on the revealed card$").captures(s) {
        let revealed = actions.last().is_some_and(|a| a["block"] == "may" && a["actions"][0]["block"] == "reveal-top" && a["actions"][0]["remember"] == true);
        if !revealed {
            return Ok(None);
        }
        let mut b = crate::clause::strict(&format!("this Character gains +{} power during this {}", &c[1], &c[2]), cx)?;
        if b.len() != 1 || b[0]["block"] != "bonus" {
            return needs("scaled-amount");
        }
        b[0]["scale"] = json!({"by": {"that_card": "cost"}, "every": c[3].parse::<i64>().unwrap_or(1)});
        return Ok(Some(b));
    }
    Ok(None)
}

/// Moves the `COST_CARD` marker of the actions to the effect (`remember_cost`); an effect with no cost that picks or reveals a
/// card cannot carry it.
pub fn take_cost_card(e: &mut serde_json::Map<String, Value>) -> R<()> {
    fn strip(v: &mut Value) -> bool {
        match v {
            Value::Object(m) => {
                let mut hit = m.remove(COST_CARD).is_some();
                for (_, x) in m.iter_mut() {
                    hit |= strip(x);
                }
                hit
            }
            Value::Array(a) => a.iter_mut().fold(false, |h, x| strip(x) | h),
            _ => false,
        }
    }
    let Some(actions) = e.get_mut("actions") else { return Ok(()) };
    if !strip(actions) {
        return Ok(());
    }
    let cost = e.get("cost").cloned().unwrap_or(Value::Null);
    let picks = cost.get("discard").is_some() || cost["choose"].as_array().is_some_and(|c| c.len() == 1);
    if !picks {
        return needs("select-then-refer");
    }
    e.insert("remember_cost".into(), json!(true));
    Ok(())
}

/// Conditions of the very last missing features.
pub fn cond(s: &str) -> Option<Value> {
    // what happened earlier in this turn (the record of the turn): an Event activated, a Character K.O.'d, a battle of this card
    if let Some(c) = re!(r"(?i)^you have activated an event with a base cost of (\d+) or more during this turn$").captures(s.trim()) {
        return Some(json!({"cond": "this-turn", "event": "activated", "filter": {"side": "self", "kind": "event", "base_stats": [{"stat": "cost", "op": ">=", "value": c[1].parse::<i64>().ok()?}]}}));
    }
    // a card of your hand was trashed by an effect (a cost is part of an effect; the rules' own discards are not): the turn's record
    if re!(r"(?i)^a card in your hand is trashed by an effect$").is_match(s.trim()) {
        return Some(json!({"cond": "this-turn", "event": "hand-trashed", "filter": {"side": "self"}}));
    }
    if re!(r"(?i)^your opponent's character has been ko'd during this turn$").is_match(s.trim()) {
        return Some(json!({"cond": "this-turn", "event": "ko", "filter": {"side": "opponent", "kind": "character"}}));
    }
    if re!(r"(?i)^this (?:leader|character) battles your opponent's character during this turn$").is_match(s.trim()) {
        return Some(json!({"cond": "this-turn", "event": "battled", "filter": {"side": "opponent", "kind": "character"}}));
    }
    // "you have [A] with 10000 power or more on your field": a named Leader or Character of yours at that power now (rule 3-1-2-1)
    if let Some(c) = re!(r"(?i)^you have \[([^\]]+)\] with (\d+) power or (more|less) on your field$").captures(s.trim()) {
        let op = if c[3].eq_ignore_ascii_case("more") { ">=" } else { "<=" };
        return Some(json!({"cond": "count", "filter": {"side": "self", "zones": ["character", "leader"], "names": {"any": [c[1].to_string()]}, "stats": [{"stat": "power", "op": op, "value": c[2].parse::<i64>().ok()?}]}, "op": ">=", "value": 1}));
    }
    // "there are no other [A] cards": no other card of either player's field has that name (the field: Leader, Character, Stage)
    if let Some(c) = re!(r"(?i)^there are no other \[([^\]]+)\] cards$").captures(s.trim()) {
        return Some(json!({"cond": "count", "filter": {"side": "any", "zones": ["character", "leader", "stage"], "names": {"any": [c[1].to_string()]}, "other_than_source": true}, "op": "==", "value": 0}));
    }
    // "you have 5 Characters": exactly that many of your Characters (no "or more"/"or less": the number itself)
    if let Some(c) = re!(r"(?i)^you have (\d+) characters$").captures(s.trim()) {
        return Some(json!({"cond": "count", "filter": {"side": "self", "zone": "character"}, "op": "==", "value": c[1].parse::<i64>().ok()?}));
    }
    None
}

/// Events of the very last missing features: the trigger fields and the rest of the text.
pub fn event(body: &str) -> R<Option<(Map<String, Value>, String)>> {
    let mut e = Map::new();
    // rule 6-5-5-1: a DON!! card given to this Leader or one of your Characters (one event per card given)
    if let Some(c) = re!(r"(?i)^when this leader or any of your characters is given a don!! card, (.+)$").captures(body) {
        e.insert("trigger".into(), json!("on-given"));
        e.insert("when".into(), json!({"side": "self", "kinds": ["leader", "character"]}));
        return Ok(Some((e, c[1].to_string())));
    }
    // rule 6-3-1: a card drawn other than by the Draw Phase's draw (one event per card)
    if let Some(c) = re!(r"(?i)^when you draw a card outside of your draw phase, (.+)$").captures(body) {
        e.insert("trigger".into(), json!("on-draw"));
        return Ok(Some((e, c[1].to_string())));
    }
    // the last card of your Life area left it
    if let Some(c) = re!(r"(?i)^when your number of life cards becomes 0, (.+)$").captures(body) {
        e.insert("trigger".into(), json!("on-life-empty"));
        return Ok(Some((e, c[1].to_string())));
    }
    Ok(None)
}

/// "You may play 1 [X] from your hand" as the cost of an effect: the play block that stands for it (see `ability`).
pub fn play_cost(c: &str, cx: &Cx) -> R<Option<Value>> {
    let Some(k) = re!(r"(?i)^you may play (1 \[[^\]]+\]) from your hand$").captures(c.trim()) else { return Ok(None) };
    let v = crate::clause::strict(&format!("play up to {} from your hand", &k[1]), cx)?;
    match v.as_slice() {
        [b] if b["block"] == "play" && b["filter"].is_object() && b["pick"]["max"] == 1 => Ok(Some(b.clone())),
        _ => needs("cost-play"),
    }
}

/// Costs of the very last missing features.
pub fn cost(s: &str) -> Option<Value> {
    // "You may place this Character and 1 [X] with 0 power from your trash at the bottom of your deck in any order": the effect's own
    // card and a card of the trash, ordered together by their owner (rules 3-1-7, 3-1-8)
    if let Some(c) = re!(r"(?i)^(?:you may )?place this (character) and (1 \[[^\]]+\] with \d+ power) from your trash at the bottom of your deck in any order$").captures(s.trim()) {
        let o = crate::obj::parse_obj(&c[2], crate::obj::Ctx::Source).ok()?;
        if o.self_ref.is_some() || o.count != crate::obj::Count::Exact(1) {
            return None;
        }
        let m = json!({"block": "move", "count": 1, "to": "deck", "order": true, "filter": o.source_filter(&["trash"])});
        return Some(json!({"move_self": {"to": "deck"}, "choose": [m]}));
    }
    // "Place 1 of your opponent's Characters with a cost of 3 or less at the top or bottom of your opponent's Life cards face-up": the
    // player pays with either end (a cost of alternatives, each the same card put face up on that end of its owner's Life, rule 3-10-2-1)
    let c = re!(r"(?i)^(?:you may )?place (1 of your opponent's .+?) at the top or bottom of your opponent's life cards face-up$").captures(s.trim())?;
    let o = crate::obj::parse_obj(&c[1], crate::obj::Ctx::Board).ok()?;
    if o.self_ref.is_some() || o.side != crate::obj::Side::Opp || o.zones != ["character"] || o.count != crate::obj::Count::Exact(1) {
        return None;
    }
    let mv = |top: bool| {
        let mut m = json!({"block": "move", "count": 1, "to": "life", "face_up": true, "filter": o.board_filter()});
        if top {
            m["top"] = json!(true);
        }
        json!({"choose": [m]})
    };
    Some(json!({"either": [mv(true), mv(false)]}))
}
