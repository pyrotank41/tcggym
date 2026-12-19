//! Conditions of the "If ..." kind, turned into engine conditions.

use crate::obj::{parse_obj, Count, Ctx, Side};
use crate::text::re;
use crate::{needs, unparsed, Fail, R};
use serde_json::{json, Value};

fn op_of(word: &str) -> &'static str {
    match word.to_lowercase().as_str() {
        "less" => "<=",
        "more" => ">=",
        _ => "==",
    }
}

/// "you" / "your opponent" (and "their") as a filter side.
fn side_of(who: &str) -> &'static str {
    if who.to_lowercase().contains("opponent") || who.eq_ignore_ascii_case("they") || who.eq_ignore_ascii_case("their") { "opponent" } else { "self" }
}

/// The DON!! cards on a player's field (rule 3-1-2: the cost area, plus the DON!! given to the Leader and Characters, 6-5-5).
pub fn don_on_field(side: &str) -> Value {
    json!({"sum": [{"cards": {"side": side, "zone": "cost-area"}}, {"attached": {"side": side, "zones": ["leader", "character"]}}]})
}

/// Active / rested DON!! are the cost area's cards in that state (rule 4-4-2: given DON!! are neither).
fn don_in_state(side: &str, rested: bool) -> Value {
    json!({"cards": {"side": side, "zone": "cost-area", "rested": rested}})
}

fn given_don(side: &str) -> Value {
    json!({"attached": {"side": side, "zones": ["leader", "character"]}})
}

fn cmp(left: Value, op: &str, right: Value) -> Value {
    json!({"cond": "compare", "left": left, "op": op, "right": right})
}

fn val(n: i64) -> Value {
    json!({"value": n})
}

/// "N or more" / "N or less" / "N" as an operator and a number.
fn amount_op(n: &str, rel: Option<&str>) -> (&'static str, i64) {
    (rel.map(op_of).unwrap_or("=="), n.parse().unwrap())
}

/// Counts of the DON!! kind ("you have 3 or more DON!! cards on your field", "the number of DON!! cards on your field is
/// equal to or less than the number on your opponent's field", "you have a total of 2 or more given DON!! cards").
fn don_cond(s: &str) -> Option<Value> {
    if let Some(c) = re!(r"(?i)^the number of don!! cards on your field is equal to or less than the number on your opponent's field$").captures(s) {
        let _ = c;
        return Some(cmp(don_on_field("self"), "<=", don_on_field("opponent")));
    }
    if let Some(c) = re!(r"(?i)^the number of don!! cards on your field is at least (\d+) less than the number on your opponent's field$").captures(s) {
        let n: i64 = c[1].parse().unwrap();
        return Some(cmp(don_on_field("self"), "<=", json!({"sum": [don_on_field("opponent"), val(-n)]})));
    }
    if re!(r"(?i)^your opponent has more don!! cards on their field than you$").is_match(s) {
        return Some(cmp(don_on_field("opponent"), ">", don_on_field("self")));
    }
    if let Some(c) = re!(r"(?i)^(you|your opponent) (?:has|have) (\d+)(?: or (less|more))? don!! cards? on (?:your|their|the) field$").captures(s) {
        let (op, n) = amount_op(&c[2], c.get(3).map(|m| m.as_str()));
        return Some(cmp(don_on_field(side_of(&c[1])), op, val(n)));
    }
    if let Some(c) = re!(r"(?i)^(you|your opponent) (?:has|have) (\d+)(?: or (less|more))? (active|rested) don!! cards?$").captures(s) {
        let (op, n) = amount_op(&c[2], c.get(3).map(|m| m.as_str()));
        return Some(cmp(don_in_state(side_of(&c[1]), c[4].eq_ignore_ascii_case("rested")), op, val(n)));
    }
    if let Some(c) = re!(r"(?i)^(you|your opponent) (?:has|have) a total of (\d+)(?: or (less|more))? given don!! cards?$").captures(s) {
        let (op, n) = amount_op(&c[2], c.get(3).map(|m| m.as_str()));
        return Some(cmp(given_don(side_of(&c[1])), op, val(n)));
    }
    if let Some(c) = re!(r"(?i)^(you|your opponent) (?:has|have) any don!! cards? given$").captures(s) {
        return Some(cmp(given_don(side_of(&c[1])), ">=", val(1)));
    }
    if let Some(c) = re!(r"(?i)^either you or your opponent has (\d+)(?: or (less|more))? don!! cards? on the field$").captures(s) {
        let (op, n) = amount_op(&c[1], c.get(2).map(|m| m.as_str()));
        return Some(json!({"cond": "any", "of": [[cmp(don_on_field("self"), op, val(n))], [cmp(don_on_field("opponent"), op, val(n))]]}));
    }
    None
}

/// The count of "for every 2 Events in your trash", "for every card in your hand", "for every 2 of your rested DON!! cards",
/// "for each of your Characters" as a scale `{"by": amount, "every": n}`; `None` when the phrase is not one of these.
/// Whose field "for every [X]" counts (open question 69, owner to confirm): `self` (your field) or `any` (both fields).
pub const FOR_EVERY_NAMED_SIDE: &str = "self";

pub fn scale_of(s: &str) -> Option<Value> {
    let s = s.trim();
    let (every, what) = match re!(r"(?i)^(?:(\d+) )?(.+)$").captures(s) {
        Some(c) => (c.get(1).map(|m| m.as_str().parse::<i64>().unwrap()).unwrap_or(1), c[2].to_string()),
        None => return None,
    };
    if let Some(c) = re!(r"(?i)^of your (rested|active) don!! cards?$").captures(&what) {
        return Some(json!({"by": don_in_state("self", c[1].eq_ignore_ascii_case("rested")), "every": every}));
    }
    if re!(r"(?i)^of your characters$").is_match(&what) && every == 1 {
        return Some(json!({"by": zone_amount("self", "character"), "every": 1}));
    }
    // "for each of your Characters with a different card name" (open question 68, provisional reading): how many different card names
    // your Characters have, this card's own name counted (it is one of your Characters; the text says no "other")
    if re!(r"(?i)^of your characters with a different card name$").is_match(&what) && every == 1 {
        return Some(json!({"by": {"names": {"side": "self", "zone": "character"}}, "every": 1}));
    }
    // "for every [X]" (open question 69, provisional reading): the cards of that name on the side `FOR_EVERY_NAMED_SIDE` names (your
    // own field, as for "you have [X]", question 22), this card included
    if let Some(c) = re!(r"(?i)^\[([^\]]+)\]$").captures(&what) {
        return Some(json!({"by": {"cards": {"side": FOR_EVERY_NAMED_SIDE, "zones": ["character", "leader", "stage"], "names": {"any": [c[1].to_string()]}}}, "every": every}));
    }
    // "for every {X} type card on your field": your cards of the field with the test (rule 3-1-2: the Leader, Character, Stage and
    // cost areas; a DON!! card of the cost area has no type, name or colour, so a phrase with such a test counts Leader, Character
    // and Stage cards), this card included
    if let Some(c) = re!(r"(?i)^(.+ cards?) on your field$").captures(&what) {
        let mut o = parse_obj(&c[1], Ctx::Board).ok()?;
        let typed = ["names", "traits", "colors", "attributes", "trait_contains"].iter().any(|k| o.filter.contains_key(*k));
        if !matches!(o.count, Count::Implicit) || o.self_ref.is_some() || o.any_card || !typed || o.side == Side::Opp {
            return None;
        }
        o.side = Side::Mine;
        o.reach_stage();
        return Some(json!({"by": {"cards": o.board_filter()}, "every": every}));
    }
    if let Some(c) = re!(r"(?i)^(.+) in your (trash|hand)$").captures(&what) {
        let o = parse_obj(&c[1], Ctx::Source).ok()?;
        if !matches!(o.count, Count::Implicit) || o.self_ref.is_some() {
            return None;
        }
        let f = o.source_filter(&[&c[2].to_lowercase()]);
        return Some(json!({"by": {"cards": f}, "every": every}));
    }
    None
}

/// The cards of one zone of a player, as an amount.
fn zone_amount(side: &str, zone: &str) -> Value {
    json!({"cards": {"side": side, "zone": zone}})
}

/// Comparisons between counts and totals ("you have less Life cards than your opponent", "the number of your Life cards is
/// equal to or less than the number of your opponent's Life cards", "you and your opponent have a total of 4 or less Life cards").
fn compare_cond(s: &str) -> Option<Value> {
    if let Some(c) = re!(r"(?i)^you have (less|more|fewer) characters than your opponent$").captures(s) {
        return Some(cmp(zone_amount("self", "character"), if c[1].eq_ignore_ascii_case("more") { ">" } else { "<" }, zone_amount("opponent", "character")));
    }
    // "you have 0 or 3 or more DON!! cards on your field": either number (rule 3-1-2: the field)
    if let Some(c) = re!(r"(?i)^you have (\d+) or (\d+) or more don!! cards on your field$").captures(s) {
        let (a, b): (i64, i64) = (c[1].parse().unwrap(), c[2].parse().unwrap());
        return Some(json!({"cond": "any", "of": [[cmp(crate::cond::don_on_field("self"), "==", val(a))], [cmp(crate::cond::don_on_field("self"), ">=", val(b))]]}));
    }
    if let Some(c) = re!(r"(?i)^you have (less|more) life cards than your opponent$").captures(s) {
        return Some(cmp(zone_amount("self", "life"), if c[1].eq_ignore_ascii_case("less") { "<" } else { ">" }, zone_amount("opponent", "life")));
    }
    if let Some(c) = re!(r"(?i)^you and your opponent have a total of (\d+)(?: or (less|more))? life cards$").captures(s) {
        let (op, n) = amount_op(&c[1], c.get(2).map(|m| m.as_str()));
        return Some(cmp(json!({"sum": [zone_amount("self", "life"), zone_amount("opponent", "life")]}), op, val(n)));
    }
    if re!(r"(?i)^the number of your life cards is equal to or less than the number of your opponent's life cards$").is_match(s) {
        return Some(cmp(zone_amount("self", "life"), "<=", zone_amount("opponent", "life")));
    }
    if let Some(c) = re!(r"(?i)^the number of cards in your hand is at least (\d+) less than the number in your opponent's hand$").captures(s) {
        let n: i64 = c[1].parse().unwrap();
        return Some(cmp(zone_amount("self", "hand"), "<=", json!({"sum": [zone_amount("opponent", "hand"), val(-n)]})));
    }
    if let Some(c) = re!(r"(?i)^the number of your characters is at least (\d+) less than the number of your opponent's characters$").captures(s) {
        let n: i64 = c[1].parse().unwrap();
        return Some(cmp(zone_amount("self", "character"), "<=", json!({"sum": [zone_amount("opponent", "character"), val(-n)]})));
    }
    None
}

/// The cards a named-card condition looks at. Rule 3-1-2-1: "if you have" refers to the field (Leader, Character, Stage and
/// cost areas; a named card can only lie in the first three).
fn field_named(names: Vec<String>, side: &str) -> Value {
    json!({"side": side, "zones": ["character", "leader", "stage"], "names": {"any": names}})
}

/// One condition (no "and" joining several).
fn single(s: &str) -> R<Value> {
    let s = s.trim().trim_end_matches('.');
    // shapes of the one-off cards
    if let Some(v) = crate::clause_l::cond(s) {
        return Ok(v);
    }
    // shapes of the very last missing features
    if let Some(v) = crate::clause_j::cond(s) {
        return Ok(v);
    }
    // shapes of the final sweep
    if let Some(v) = crate::clause_i::cond(s) {
        return Ok(v);
    }
    if let Some(v) = crate::clause_h::cond(s)? {
        return Ok(v);
    }
    // the effect's own card arrived on the field this turn
    if re!(r"(?i)^this character was played on this turn$").is_match(s) {
        return Ok(json!({"cond": "played-this-turn"}));
    }
    if let Some(v) = don_cond(s) {
        return Ok(v);
    }
    if let Some(v) = compare_cond(s) {
        return Ok(v);
    }
    // face-up Life cards are open (rule 3-10-2-1), so their number is known to both players
    if let Some(c) = re!(r"(?i)^(you|your opponent) (?:has|have) (?:a|(\d+) or more) face-up life cards?$").captures(s) {
        let n: i64 = c.get(2).map_or(1, |m| m.as_str().parse().unwrap());
        return Ok(json!({"cond": "count", "filter": {"side": side_of(&c[1]), "zone": "life", "face_up": true}, "op": ">=", "value": n}));
    }
    // A named card on the field (rule 3-1-2-1): "you have [A]", "you don't have [A]", "you have no other [A] Characters".
    if let Some(c) = re!(r"(?i)^(you|your opponent) (?:has|have) (?:an? )?((?:\[[^\]]+\])(?: or \[[^\]]+\])*)(?: on (?:your|their) field)?$").captures(s) {
        let w: Vec<String> = re!(r"\[([^\]]+)\]").captures_iter(&c[2]).map(|m| m[1].to_string()).collect();
        return Ok(json!({"cond": "count", "filter": field_named(w, side_of(&c[1])), "op": ">=", "value": 1}));
    }
    if let Some(c) = re!(r"(?i)^(you|your opponent) (?:do not|don't|does not|doesn't) have (?:an? )?((?:\[[^\]]+\])(?: or \[[^\]]+\])*)$").captures(s) {
        let w: Vec<String> = re!(r"\[([^\]]+)\]").captures_iter(&c[2]).map(|m| m[1].to_string()).collect();
        return Ok(json!({"cond": "count", "filter": field_named(w, side_of(&c[1])), "op": "==", "value": 0}));
    }
    if let Some(c) = re!(r"(?i)^you have no other ((?:\[[^\]]+\])(?: or \[[^\]]+\])*)( characters?)?$").captures(s) {
        let w: Vec<String> = re!(r"\[([^\]]+)\]").captures_iter(&c[1]).map(|m| m[1].to_string()).collect();
        let mut f = field_named(w, "self");
        if c.get(2).is_some() {
            f["zones"] = json!(["character"]);
        }
        f["other_than_source"] = json!(true);
        return Ok(json!({"cond": "count", "filter": f, "op": "==", "value": 0}));
    }
    // The effect's own card: "this Character has 7000 power or more".
    if let Some(c) = re!(r"(?i)^this (character|leader) has (\d+) power or (less|more)$").captures(s) {
        let zone = c[1].to_lowercase();
        return Ok(json!({"cond": "count", "filter": {"side": "self", "zone": zone, "only_source": true, "stats": [{"stat": "power", "op": op_of(&c[3]), "value": c[2].parse::<i64>().unwrap()}]}, "op": ">=", "value": 1}));
    }
    // A Leader's power, state, colours.
    if let Some(c) = re!(r"(?i)^(your|your opponent's) leader has (\d+) power or (less|more)$").captures(s) {
        return Ok(json!({"cond": "count", "filter": {"side": side_of(&c[1]), "zone": "leader", "stats": [{"stat": "power", "op": op_of(&c[3]), "value": c[2].parse::<i64>().unwrap()}]}, "op": ">=", "value": 1}));
    }
    if let Some(c) = re!(r#"(?i)^your leader's (?:card )?name includes "([^"]+)"$"#).captures(s) {
        return Ok(json!({"cond": "count", "filter": {"side": "self", "zone": "leader", "name_contains": [c[1].to_string()]}, "op": ">=", "value": 1}));
    }
    if let Some(c) = re!(r"(?i)^your leader is (active|rested)$").captures(s) {
        return Ok(json!({"cond": "count", "filter": {"side": "self", "zone": "leader", "rested": c[1].eq_ignore_ascii_case("rested")}, "op": ">=", "value": 1}));
    }
    if let Some(c) = re!(r"(?i)^your leader's colors include (red|green|blue|purple|black|yellow)$").captures(s) {
        return Ok(json!({"cond": "count", "filter": {"side": "self", "zone": "leader", "colors": {"any": [c[1].to_lowercase()]}}, "op": ">=", "value": 1}));
    }
    if let Some(c) = re!(r"(?i)^(your|your opponent's) leader has the <([^>]+)> attribute$").captures(s) {
        return Ok(json!({"cond": "count", "filter": {"side": side_of(&c[1]), "zone": "leader", "attributes": {"any": [c[2].to_lowercase()]}}, "op": ">=", "value": 1}));
    }
    if let Some(c) = re!(r"(?i)^(you|your opponent) (?:has|have) (\d+)(?: or (less|more))? cards in (?:your|their) deck$").captures(s) {
        let (op, n) = amount_op(&c[2], c.get(3).map(|m| m.as_str()));
        return Ok(json!({"cond": "zone-count", "zone": "deck", "op": op, "value": n, "who": side_of(&c[1])}));
    }
    // The Leader's type or name.
    if let Some(c) = re!(r"(?i)^your leader has the ((?:\{[^}]+\})(?: or \{[^}]+\})*) types?$").captures(s) {
        let w: Vec<String> = re!(r"\{([^}]+)\}").captures_iter(&c[1]).map(|m| m[1].to_string()).collect();
        return Ok(json!({"cond": "count", "filter": {"side": "self", "zone": "leader", "traits": {"any": w}}, "op": ">=", "value": 1}));
    }
    if let Some(c) = re!(r#"(?i)^your leader(?:'s)? (?:has a type including|type includes) "([^"]+)"$"#).captures(s) {
        return Ok(json!({"cond": "count", "filter": {"side": "self", "zone": "leader", "trait_contains": [c[1].to_string()]}, "op": ">=", "value": 1}));
    }
    if let Some(c) = re!(r"(?i)^your leader is (not )?((?:\[[^\]]+\])(?:(?:,| or|, or) \[[^\]]+\])*)$").captures(s) {
        let w: Vec<String> = re!(r"\[([^\]]+)\]").captures_iter(&c[2]).map(|m| m[1].to_string()).collect();
        let how = if c.get(1).is_some() { "not" } else { "any" };
        return Ok(json!({"cond": "count", "filter": {"side": "self", "zone": "leader", "names": {how: w}}, "op": ">=", "value": 1}));
    }
    if re!(r"(?i)^your leader is multicolou?red$").is_match(s) {
        // Rule 2-3-6: a card with several colours.
        return Ok(json!({"cond": "count", "filter": {"side": "self", "zone": "leader", "multicolored": true}, "op": ">=", "value": 1}));
    }
    if let Some(m) = re!(r"(?i)^this (?:character|leader|stage|card) is (rested|active)$").captures(s) {
        return Ok(if m[1].eq_ignore_ascii_case("rested") { json!({"cond": "rested"}) } else { json!({"cond": "rested", "is": false}) });
    }
    // Life, hand and trash counts.
    if let Some(c) = re!(r"(?i)^(you|your opponent) (?:has|have) (\d+)(?: or (less|more))? (life|cards in (?:your|their) hand|cards in (?:your|their) trash)(?: cards)?$").captures(s) {
        let who = if c[1].eq_ignore_ascii_case("you") { "self" } else { "opponent" };
        let zone = if c[4].to_lowercase().starts_with("life") {
            "life"
        } else if c[4].to_lowercase().contains("hand") {
            "hand"
        } else {
            "trash"
        };
        let op = c.get(3).map(|m| op_of(m.as_str())).unwrap_or("==");
        return Ok(json!({"cond": "zone-count", "zone": zone, "op": op, "value": c[2].parse::<i64>().unwrap(), "who": who}));
    }
    if re!(r"(?i)^you and your opponent have a total of").is_match(s) {
        return needs("cond-total-life");
    }
    if re!(r"(?i)\bdon!! cards\b").is_match(s) {
        return needs("cond-don-count");
    }
    // "you have N or more <objects>" and "you have a <object>".
    if let Some(c) = re!(r"(?i)^(you|your opponent) (?:has|have) (\d+) or (less|more) (.+)$").captures(s) {
        let side = if c[1].eq_ignore_ascii_case("you") { Side::Mine } else { Side::Opp };
        return counted(&c[4], side, op_of(&c[3]), c[2].parse().unwrap(), s);
    }
    if let Some(c) = re!(r"(?i)^(you|your opponent) (?:has|have) (?:an?|1) (.+)$").captures(s) {
        let side = if c[1].eq_ignore_ascii_case("you") { Side::Mine } else { Side::Opp };
        return counted(&c[2], side, ">=", 1, s);
    }
    // "you do not have 2 Characters with ...": fewer than 2
    if let Some(c) = re!(r"(?i)^(you|your opponent) (?:do not|don't|does not|doesn't) have (\d+) (.+)$").captures(s) {
        let n: i64 = c[2].parse().unwrap();
        if n >= 2 && !re!(r"(?i)^or (less|more)\b").is_match(&c[3]) {
            let side = if c[1].eq_ignore_ascii_case("you") { Side::Mine } else { Side::Opp };
            return counted(&c[3], side, "<", n, s);
        }
    }
    if let Some(c) = re!(r"(?i)^(you|your opponent) (?:do not|don't) have (?:an?|any)? ?(.+)$").captures(s) {
        let side = if c[1].eq_ignore_ascii_case("you") { Side::Mine } else { Side::Opp };
        return counted(&c[2], side, "==", 0, s);
    }
    if let Some(c) = re!(r"(?i)^there is an? (.+)$").captures(s) {
        return counted(&c[1], Side::Any, ">=", 1, s);
    }
    if let Some(c) = re!(r"(?i)^there are (\d+) or (less|more) (.+)$").captures(s) {
        return counted(&c[3], Side::Any, op_of(&c[2]), c[1].parse().unwrap(), s);
    }
    if let Some(c) = re!(r"(?i)^(you|your opponent) (?:has|have) no (.+)$").captures(s) {
        let side = if c[1].eq_ignore_ascii_case("you") { Side::Mine } else { Side::Opp };
        return counted(&c[2], side, "==", 0, s);
    }
    if re!(r"(?i)^it is your (opponent's )?turn$").is_match(s) {
        return Ok(json!({"cond": "turn", "whose": if s.to_lowercase().contains("opponent") { "theirs" } else { "yours" }}));
    }
    // Known shapes the engine cannot test.
    if re!(r"(?i)^that card").is_match(s) || re!(r"(?i)^the (revealed|selected|chosen) ").is_match(s) {
        return needs("cond-on-revealed-card");
    }
    if re!(r"(?i)\bwould\b").is_match(s) {
        return needs("replacement-effect");
    }
    if re!(r"(?i)^the number of ").is_match(s) {
        return needs("cond-compare-counts");
    }
    if re!(r"(?i)^you (?:do|did) ").is_match(s) {
        return needs("if-you-do");
    }
    Err(Fail::NoMatch)
}

fn counted(what: &str, side: Side, op: &str, value: i64, whole: &str) -> R<Value> {
    // cards of a zone: "3 or more Events in your trash"
    if let Some(c) = re!(r"(?i)^(.+) in (?:your|their) (trash|hand)$").captures(what) {
        let o = match parse_obj(&c[1], Ctx::Source) {
            Ok(o) => o,
            Err(Fail::Unparsed(_)) | Err(Fail::NoMatch) => return Err(Fail::NoMatch),
            Err(e) => return Err(e),
        };
        let zone = c[2].to_lowercase();
        let mut f = o.source_filter(&[zone.as_str()]);
        f["side"] = json!(if side == Side::Opp { "opponent" } else { "self" });
        return Ok(json!({"cond": "count", "filter": f, "op": op, "value": value}));
    }
    // a lone card name: the area it must be in is a rules question
    if re!(r"^\[[^\]]+\]$").is_match(what.trim()) {
        return needs("cond-have-named-card-area");
    }
    let mut o = match parse_obj(what, Ctx::Board) {
        Ok(o) => o,
        Err(Fail::Unparsed(_)) | Err(Fail::NoMatch) => return Err(Fail::NoMatch),
        Err(e) => return Err(e),
    };
    let _ = whole;
    if o.count != Count::Implicit && !matches!(o.count, Count::Exact(1)) && o.count != Count::All {
        return Err(Fail::NoMatch);
    }
    o.side = side;
    if o.zones.len() == 2 && o.bare {
        o.zones = vec!["character".into()];
    } else {
        // "you have 3 {X} type cards": a card of the field is a Leader, a Character or a Stage (rule 3-1-2)
        o.reach_stage();
    }
    Ok(json!({"cond": "count", "filter": o.board_filter(), "op": op, "value": value}))
}

/// Parse a condition phrase, possibly several joined by "and".
pub fn parse_cond(s: &str) -> R<Vec<Value>> {
    let only = re!(r"(?i)^the only characters on your field are (.+)$").captures(s)
        .or_else(|| re!(r"(?i)^you only have (.+)$").captures(s));
    if let Some(c) = only {
        if let Ok(mut matching) = parse_obj(c[1].trim_end_matches('.'), Ctx::Board) {
            if matching.zones == ["character"] && matching.count == Count::Implicit && matching.side != Side::Opp {
                matching.side = Side::Mine;
                let field = zone_amount("self", "character");
                return Ok(vec![cmp(json!({"cards": matching.board_filter()}), "==", field.clone()), cmp(field, ">", val(0))]);
            }
        }
    }
    // Rule 4-4-2: a given card is on the field but is not rested.
    if re!(r"(?i)^all of your don!! cards are rested$").is_match(s) {
        let rested = don_in_state("self", true);
        return Ok(vec![cmp(rested.clone(), ">", val(0)), cmp(rested, "==", don_on_field("self"))]);
    }
    if let Some(v) = crate::clause_h::conds(s) {
        return Ok(v);
    }
    // "you have [A] and [B] in your trash": both cards there (the place belongs to both names, so it is read before any split)
    if let Some(c) = re!(r"(?i)^you have \[([^\]]+)\] and \[([^\]]+)\] in your trash$").captures(s) {
        return Ok([&c[1], &c[2]].iter().map(|n| json!({"cond": "count", "filter": {"side": "self", "zone": "trash", "names": {"any": [n]}}, "op": ">=", "value": 1})).collect());
    }
    let mut gap: Option<Fail> = None;
    match single(s) {
        Ok(v) => return Ok(vec![v]),
        Err(Fail::NoMatch) => {}
        Err(Fail::Needs(f)) => gap = Some(Fail::Needs(f)),
        Err(e) => return Err(e),
    }
    // try joining by " and "; the right side may leave out the subject it shares with the left ("you have [A] and [B]")
    let parts: Vec<&str> = s.split(" and ").collect();
    for i in 1..parts.len() {
        let left = parts[..i].join(" and ");
        let right = parts[i..].join(" and ");
        let a = parse_cond(&left);
        let mut b = parse_cond(&right);
        if a.is_ok() && b.is_err() {
            let mut tries: Vec<String> = Vec::new();
            if let Some(c) = re!(r"(?i)^(you have|your opponent has)\b").captures(&left) {
                tries.push(format!("{} {right}", &c[1]));
            }
            if re!(r"(?i)^your leader\b").is_match(&left) {
                tries.push(format!("your Leader {right}"));
                tries.push(format!("your Leader has {right}"));
            }
            for t in tries {
                if let Ok(v) = parse_cond(&t) {
                    b = Ok(v);
                    break;
                }
            }
        }
        match (a, b) {
            (Ok(mut a), Ok(b)) => {
                a.extend(b);
                return Ok(a);
            }
            (Err(Fail::Needs(f)), Ok(_)) | (Ok(_), Err(Fail::Needs(f))) => {
                gap.get_or_insert(Fail::Needs(f));
            }
            _ => {}
        }
    }
    if let Some(v) = or_cond(s)? {
        return Ok(vec![v]);
    }
    if re!(r"(?i)\b(you|your|there)\b.*\bor\b.*\b(you|your|there|has|have)\b").is_match(s) && !re!(r"(?i)\bor (less|more)\b").is_match(s) {
        return needs("cond-or");
    }
    unparsed(s)
}

/// "A or B" between two whole conditions (rule 8-3-2-1 asks for all conditions; "or" makes alternatives). The right side
/// may leave out the subject it shares with the left ("your Leader has the {X} type or is [Y]").
fn or_cond(s: &str) -> R<Option<Value>> {
    for (i, _) in s.match_indices(" or ") {
        let (left, right) = (&s[..i], s[i + 4..].trim());
        if re!(r"(?i)^(less|more)\b").is_match(right) || left.matches('[').count() != left.matches(']').count() || left.matches('{').count() != left.matches('}').count() {
            continue;
        }
        let Ok(a) = parse_cond(left) else { continue };
        let mut tries: Vec<String> = vec![right.to_string()];
        if re!(r"(?i)^your leader\b").is_match(left) {
            tries.push(format!("your Leader {right}"));
            tries.push(format!("your Leader has {right}"));
            tries.push(format!("your Leader is {right}"));
        }
        if let Some(c) = re!(r"(?i)^(you have|your opponent has)\b").captures(left) {
            tries.push(format!("{} {right}", &c[1]));
        }
        for t in tries {
            if let Ok(b) = parse_cond(&t) {
                return Ok(Some(json!({"cond": "any", "of": [a, b]})));
            }
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leader_type_and_life() {
        let v = parse_cond("your Leader has the {Zork} type and you have 2 or less Life cards").unwrap();
        assert_eq!(v.len(), 2);
        assert_eq!(v[0]["filter"]["traits"]["any"], json!(["Zork"]));
        assert_eq!(v[1], json!({"cond": "zone-count", "zone": "life", "op": "<=", "value": 2, "who": "self"}));
    }

    #[test]
    fn field_counts() {
        let v = parse_cond("you have 3 or more rested Characters").unwrap();
        assert_eq!(v[0]["filter"]["rested"], true);
        assert_eq!(v[0]["value"], 3);
        let v = parse_cond("your opponent has a Character with a cost of 4 or more").unwrap();
        assert_eq!(v[0]["filter"]["side"], "opponent");
    }

    #[test]
    fn unknown_conditions_are_named_or_unparsed() {
        assert_eq!(parse_cond("your Leader is multicolored").unwrap()[0]["filter"]["multicolored"], true);
        assert!(matches!(parse_cond("the moon is full"), Err(Fail::Unparsed(_))));
    }
}
