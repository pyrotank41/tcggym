//! clause shapes the grammar did not recognise. `extra` is tried first by `clause::strict`; it answers
//! `Err(NoMatch)` for anything it does not read.

use crate::clause::strict;
use crate::clause::Cx;
use crate::obj::{parse_obj, Ctx, Side};
use crate::text::re;
use crate::{Fail, R};
use serde_json::{json, Value};

/// Read `s` with `strict`, mapping any failure to `NoMatch` (for trying several readings).
fn try_strict(s: &str, cx: &Cx) -> Option<Vec<Value>> {
    strict(s, cx).ok()
}

pub fn extra(s: &str, cx: &Cx) -> R<Vec<Value>> {
    // ---- one predicate for two subjects: "Your Leader and all of your Characters gain +1000 power ...", "This Character and up
    // to 1 of your Leader gain ...", "give your opponent's Leader and all of their Characters -1000 power ...": the same to each
    // (two blocks; both happen when the effect resolves)
    if let Some(c) = re!(r"(?i)^(.+?) and (.+?) (gains?) (.+)$").captures(s) {
        if let Some(v) = two_subjects(&c[1], &c[2], |x| format!("{x} gains {}", &c[4]), cx) {
            return Ok(v);
        }
    }
    if let Some(c) = re!(r"(?i)^give (.+?) and (.+?) ([+-]\d+ (?:power|cost).*)$").captures(s) {
        if let Some(v) = two_subjects(&c[1], &c[2], |x| format!("give {x} {}", &c[3]), cx) {
            return Ok(v);
        }
    }
    // "give up to 1 each of your opponent's Leader and Character cards -2000 power ...": one of each
    if let Some(c) = re!(r"(?i)^give up to (\d+) each of (your opponent's|your) leader and character cards (.+)$").captures(s) {
        let a = format!("give up to {} of {} Leader {}", &c[1], &c[2], &c[3]);
        let b = format!("give up to {} of {} Characters {}", &c[1], &c[2], &c[3]);
        if let (Some(mut x), Some(y)) = (try_strict(&a, cx), try_strict(&b, cx)) {
            x.extend(y);
            return Ok(x);
        }
    }
    // ---- "K.O. or rest up to 1 of ...": the player chooses which, then the card (the same cards are offered either way)
    if let Some(c) = re!(r"(?i)^ko or rest (up to \d+ .+)$").captures(s) {
        let a = strict(&format!("KO {}", &c[1]), cx)?;
        let b = strict(&format!("rest {}", &c[1]), cx)?;
        return Ok(vec![json!({"block": "choose", "options": [a, b]})]);
    }
    // ---- "trash up to 1 of your opponent's Characters ...": they go to the trash (a move by effect, not a K.O., rule 10-2-1-3)
    if let Some(c) = re!(r"(?i)^trash ((?:up to )?\d+ of your opponent's .+)$").captures(s) {
        let Ok(o) = parse_obj(&c[1], Ctx::Board) else { return Err(Fail::NoMatch) };
        if o.self_ref.is_some() || o.side != Side::Opp || o.zones != ["character"] {
            return Err(Fail::NoMatch);
        }
        let mut b = serde_json::Map::new();
        b.insert("block".into(), json!("move"));
        b.insert("filter".into(), o.board_filter());
        b.insert("to".into(), json!("trash"));
        for (k, v) in o.chooser_pick()? {
            b.insert(k.into(), v);
        }
        return Ok(vec![Value::Object(b)]);
    }
    // ---- Life cards (rule 3-10-2: the top card unless the text says otherwise)
    if let Some(c) = re!(r"(?i)^add (\d+) cards? from your life area to your hand$").captures(s) {
        return Ok(vec![json!({"block": "take-life", "count": c[1].parse::<i64>().unwrap(), "to": "hand"})]);
    }
    if let Some(c) = re!(r"(?i)^your opponent adds (\d+) cards? from (?:their life area|the top of their life cards) to their hand$").captures(s) {
        return Ok(vec![json!({"block": "take-life", "count": c[1].parse::<i64>().unwrap(), "to": "hand", "who": "opponent"})]);
    }
    // ---- "they trash 4 cards from their hand" (the opponent named just before): the opponent chooses (rule 3-4-3)
    if let Some(c) = re!(r"(?i)^they trash (\d+) cards? from their hand$").captures(s) {
        return Ok(vec![json!({"block": "discard", "count": c[1].parse::<i64>().unwrap(), "who": "opponent"})]);
    }
    // ---- "It gains +1000 power during this turn": the card the step before acted on
    if let Some(c) = re!(r"(?i)^it gains ([+-]\d+) power during this turn$").captures(s) {
        return Ok(vec![json!({"block": "bonus", "stat": "power", "amount": c[1].parse::<i64>().unwrap(), "target": "that-card"})]);
    }
    if cx.timing == Some("Trigger") && re!(r"(?i)^add this (?:character )?card to your hand$").is_match(s) {
        return Ok(vec![json!({"block": "move", "chooser": "all", "filter": {"side": "self", "zones": ["resolving", "life"], "only_source": true}, "to": "hand"})]);
    }
    // ---- "add this card / this Character card to your hand": the card itself, after destruction or from an explicit trash source
    if re!(r"(?i)^(?:add this (?:character )?card(?: from (?:your )?trash)?|return this (?:character )?card from (?:your )?trash) to your hand$").is_match(s) {
        return Ok(vec![json!({"block": "move", "target": "self", "from": "trash", "to": "hand"})]);
    }
    // ---- hands kept to a number (rules 4-5, 3-4): "trash cards from your hand until you have 5 cards in your hand", "you and your
    // opponent trash cards from your hands until you each have 5 cards in your hands", "draw cards so that you have 2 cards in your
    // hand"; "trash all cards from your hand" (every card, no choice)
    if let Some(c) = re!(r"(?i)^trash cards from your hand until you have (\d+) cards? in your hand$").captures(s) {
        return Ok(vec![json!({"block": "discard-to", "keep": c[1].parse::<u32>().unwrap()})]);
    }
    if let Some(c) = re!(r"(?i)^you and your opponent trash cards from your hands until you each have (\d+) cards? in your hands$").captures(s) {
        return Ok(vec![json!({"block": "discard-to", "keep": c[1].parse::<u32>().unwrap(), "who": "each-player"})]);
    }
    if let Some(c) = re!(r"(?i)^draw cards so that you have (\d+) cards? in your hand$").captures(s) {
        return Ok(vec![json!({"block": "draw-to", "keep": c[1].parse::<u32>().unwrap()})]);
    }
    if re!(r"(?i)^trash all cards from your hand$").is_match(s) {
        return Ok(vec![json!({"block": "move", "filter": {"side": "self", "zone": "hand"}, "chooser": "all", "to": "trash"})]);
    }
    // ---- damage by an effect (rule 4-6: a Life card is taken for each point, its [Trigger] may be used)
    if let Some(c) = re!(r"(?i)^(?:you may )?deal (\d+) damage to your opponent$").captures(s) {
        let b = json!({"block": "damage", "amount": c[1].parse::<i64>().unwrap(), "who": "opponent"});
        return Ok(if s.to_lowercase().starts_with("you may") { vec![json!({"block": "may", "actions": [b]})] } else { vec![b] });
    }
    if let Some(c) = re!(r"(?i)^you take (\d+) damage$").captures(s) {
        return Ok(vec![json!({"block": "damage", "amount": c[1].parse::<i64>().unwrap(), "who": "self"})]);
    }
    // ---- two picks with their own tests: "return up to 1 Character with a cost of 8 or less and up to 1 Character with a cost of 3
    // or less to the owner's hand", "play up to 1 A and up to 1 B from your hand", "up to 1 A and up to 1 B cannot attack until ...":
    // one block each; the second never takes the first card (it has left, or it already has the status for as long)
    if let Some(c) = re!(r"(?i)^(return|play|ko|rest) (up to \d+ .+?) and (up to \d+ .+?) ((?:to the owner's hand|from your (?:hand or trash|hand|trash)(?: rested)?))$").captures(s) {
        let v = &c[1];
        if let (Some(mut a), Some(b)) = (try_strict(&format!("{v} {} {}", &c[2], &c[4]), cx), try_strict(&format!("{v} {} {}", &c[3], &c[4]), cx)) {
            a.extend(b);
            return Ok(a);
        }
    }
    if let Some(c) = re!(r"(?i)^(up to \d+ of your opponent's .+?) and (up to \d+ of your opponent's .+?) (cannot attack .+)$").captures(s) {
        if let (Some(mut a), Some(b)) = (try_strict(&format!("{} {}", &c[1], &c[3]), cx), try_strict(&format!("{} {}", &c[2], &c[3]), cx)) {
            a.extend(b);
            return Ok(a);
        }
    }
    // ---- "..., and that Character cannot attack until ... / will not become active in your opponent's next Refresh Phase": a status
    // for the card the first part chose
    if let Some(c) = re!(r"(?i)^(.+?),? and that character cannot attack (until the .+)$").captures(s) {
        if let (Some(mut a), Some((_, d))) = (try_strict(&c[1], cx), crate::clause::long_duration(&format!("x {}", &c[2]))) {
            if one_pick(&a) {
                a.push(json!({"block": "grant-flag", "flag": "cannot-attack", "target": "that-card", "duration": d}));
                return Ok(a);
            }
        }
    }
    if let Some(c) = re!(r"(?i)^(.+?),? and that character will not become active in your opponent's next refresh phase$").captures(s) {
        if let Some(mut a) = try_strict(&c[1], cx) {
            if one_pick(&a) && a.last().is_some_and(|b| b["filter"]["side"] == "opponent") {
                a.push(json!({"block": "grant-flag", "flag": "stays-rested", "target": "that-card", "duration": "owner-next-refresh"}));
                return Ok(a);
            }
        }
    }
    // ---- "Select up to 1 of your ... and that card gains +2000 power during this turn"
    if let Some(c) = re!(r"(?i)^select (up to 1 of .+?) and that card gains ([+-]\d+) power during this turn$").captures(s) {
        if let Some(mut a) = try_strict(&format!("select {}", &c[1]), cx) {
            a.push(json!({"block": "bonus", "stat": "power", "amount": c[2].parse::<i64>().unwrap(), "target": "that-card"}));
            return Ok(a);
        }
    }
    // ---- "Change the target of that attack to this Leader or to one of your {X} type Character cards": exactly one card selected,
    // then the attack is aimed at it (rule 1-3-1; on a Leader card "this Leader" is your Leader)
    if let Some(c) = re!(r"(?i)^change the target of that attack to this leader or to one of your (.+)$").captures(s) {
        let Ok(o) = parse_obj(&format!("up to 1 of your {}", &c[1]), Ctx::Board) else { return Err(Fail::NoMatch) };
        if o.self_ref.is_some() || o.zones != ["character"] {
            return Err(Fail::NoMatch);
        }
        let mut chars = o.filter.clone();
        chars.insert("zone".into(), json!("character"));
        return Ok(vec![
            json!({"block": "select", "filter": {"side": "self", "either": [{"zone": "leader"}, Value::Object(chars)]}, "chooser": "self", "pick": {"min": 1, "max": 1}}),
            json!({"block": "retarget", "target": "that-card"}),
        ]);
    }
    // ---- "Change the target of the attack to your [Name] with 5000 base power or more": exactly one such card of yours (a Leader
    // or a Character: the phrase names no kind), selected, then the attack is aimed at it (rule 1-3-1); with none, nothing changes
    if let Some(c) = re!(r"(?i)^change the target of (?:the|that) attack to your (.+)$").captures(s) {
        let Ok(o) = parse_obj(&format!("up to 1 of your {}", &c[1]), Ctx::Board) else { return Err(Fail::NoMatch) };
        if o.self_ref.is_some() || o.max_picks() != 1 || o.side != Side::Mine || o.zones.iter().any(|z| z != "character" && z != "leader") {
            return Err(Fail::NoMatch);
        }
        return Ok(vec![
            json!({"block": "select", "filter": o.board_filter(), "chooser": "self", "pick": {"min": 1, "max": 1}}),
            json!({"block": "retarget", "target": "that-card"}),
        ]);
    }
    // ---- "make this Character the new target of the attack": the card itself, while it is still on the field (rule 1-3-1)
    if re!(r"(?i)^make this character the new target of (?:the|that) attack$").is_match(s) {
        return Ok(vec![
            json!({"block": "select", "filter": {"side": "self", "zone": "character", "only_source": true}, "chooser": "self", "pick": {"min": 1, "max": 1}}),
            json!({"block": "retarget", "target": "that-card"}),
        ]);
    }
    // ---- unions of two areas: "K.O. up to 1 of your opponent's Characters with a cost of 0 or your opponent's Stages with a cost
    // of 3 or less"; "give up to 1 rested DON!! card to your Leader with a type including "X" or 1 Character with a type including "X""
    if let Some(c) = re!(r"(?i)^ko up to 1 of your opponent's (characters? .+?) or your opponent's (stages? .+)$").captures(s) {
        if let (Ok(a), Ok(b)) = (parse_obj(&format!("up to 1 of your opponent's {}", &c[1]), Ctx::Board), parse_obj(&format!("up to 1 of your opponent's {}", &c[2]), Ctx::Board)) {
            if a.zones == ["character"] && b.zones == ["stage"] {
                let mut x = a.filter.clone();
                x.insert("zone".into(), json!("character"));
                let mut y = b.filter.clone();
                y.insert("zone".into(), json!("stage"));
                return Ok(vec![json!({"block": "remove", "filter": {"side": "opponent", "zones": ["character", "stage"], "either": [Value::Object(x), Value::Object(y)]}, "chooser": "self", "pick": {"min": 0, "max": 1}})]);
            }
        }
    }
    if let Some(c) = re!(r"(?i)^give up to (\d+) rested don!! cards? to your leader (with .+?) or 1 character (with .+)$").captures(s) {
        if let (Ok(a), Ok(b)) = (parse_obj(&format!("your Leader {}", &c[2]), Ctx::Board), parse_obj(&format!("up to 1 of your Characters {}", &c[3]), Ctx::Board)) {
            let mut x = a.filter.clone();
            x.insert("zone".into(), json!("leader"));
            let mut y = b.filter.clone();
            y.insert("zone".into(), json!("character"));
            return Ok(vec![json!({"block": "give-resource", "count": c[1].parse::<i64>().unwrap(), "up_to": true, "filter": {"side": "self", "zones": ["character", "leader"], "either": [Value::Object(x), Value::Object(y)]}, "chooser": "self", "pick": {"min": 1, "max": 1}})]);
        }
    }
    // ---- "Give up to 1 rested DON!! card to each of your {X} type Characters": each of them one card (one pick per unit, as for
    // "give your Leader and all of your Characters ... each")
    if let Some(c) = re!(r"(?i)^give up to (\d+) rested don!! cards? to each of your (.+)$").captures(s) {
        if let Ok(o) = parse_obj(&format!("all of your {}", &c[2]), Ctx::Board) {
            if o.self_ref.is_none() && o.zones == ["character"] {
                return Ok(vec![json!({"block": "give-resource", "count": c[1].parse::<i64>().unwrap(), "up_to": true, "filter": o.board_filter(), "chooser": "self", "pick": {"min": 0, "max": 8}})]);
            }
        }
    }
    // ---- "set up to 2 of your {X} type Characters and your Leader as active", "rest this Character and up to 1 of your opponent's
    // Characters": one verb for two objects
    if let Some(c) = re!(r"(?i)^set (.+?) and (your leader|this character) as active$").captures(s) {
        if let (Some(mut a), Some(b)) = (try_strict(&format!("set {} as active", &c[1]), cx), try_strict(&format!("set {} as active", &c[2]), cx)) {
            a.extend(b);
            return Ok(a);
        }
    }
    if let Some(c) = re!(r"(?i)^rest this character and (up to \d+ of .+)$").captures(s) {
        if let (Some(mut a), Some(b)) = (try_strict("rest this Character", cx), try_strict(&format!("rest {}", &c[1]), cx)) {
            a.extend(b);
            return Ok(a);
        }
    }
    // ---- "place up to 1 card from your opponent's trash at the bottom of the owner's deck" (an open area: the player picks it)
    if let Some(c) = re!(r"(?i)^place up to (\d+) cards? from your opponent's trash at the bottom of the owner's deck$").captures(s) {
        let k = c[1].parse::<i64>().unwrap();
        if k == 1 {
            return Ok(vec![json!({"block": "move", "filter": {"side": "opponent", "zone": "trash"}, "chooser": "self", "pick": {"min": 0, "max": 1}, "to": "deck"})]);
        }
    }
    // ---- "this Character cannot be K.O.'d in battle and gains +2000 power until ...": both to the card
    if let Some(c) = re!(r"(?i)^(this character) (cannot be .+?) and (gains .+)$").captures(s) {
        let tail = re!(r"(?i)(,? until the .+| during this (?:turn|battle))$").find(&c[3]).map(|m| m.as_str().to_string()).unwrap_or_default();
        if !tail.is_empty() {
            if let (Some(mut a), Some(b)) = (try_strict(&format!("{} {}{}", &c[1], &c[2], tail), cx), try_strict(&format!("{} {}", &c[1], &c[3]), cx)) {
                a.extend(b);
                return Ok(a);
            }
        }
    }
    // ---- "The base power of your Leader with a type including "X" becomes 7000 during this turn"
    if let Some(c) = re!(r"(?i)^the base power of (.+?) becomes (\d+) during this turn$").captures(s) {
        return strict(&format!("{}'s base power becomes {} during this turn", &c[1], &c[2]), cx);
    }
    // ---- "Play up to 1 each of [A], [B], and [C] with a cost of 2 from your hand": one play per name
    if let Some(c) = re!(r"(?i)^play up to 1 each of ((?:\[[^\]]+\],? )+and \[[^\]]+\]) (with .+?) (from your hand)$").captures(s) {
        let names: Vec<String> = re!(r"\[([^\]]+)\]").captures_iter(&c[1]).map(|m| m[1].to_string()).collect();
        let mut out = Vec::new();
        for n in names {
            let Some(v) = try_strict(&format!("play up to 1 [{n}] {} {}", &c[2], &c[3]), cx) else { return Err(Fail::NoMatch) };
            out.extend(v);
        }
        return Ok(out);
    }
    // ---- "rest up to 1 of ... and, if you don't have [X], play up to 1 [X] from your hand": the second part runs only if the
    // condition holds, and nothing after it does otherwise (rules 4-10-1, 4-10-2: a `check`)
    if let Some(c) = re!(r"(?i)^(.+?) and, if (.+?), (.+)$").captures(s) {
        if let (Some(mut a), Ok(cond), Some(b)) = (try_strict(&c[1], cx), crate::cond::parse_cond(&c[2]), try_strict(&c[3], cx)) {
            a.push(json!({"block": "check", "conditions": cond}));
            a.extend(b);
            return Ok(a);
        }
    }
    // ---- "draw 1 card if you have 3 or less cards in your hand": a condition on this part and what follows it (rules 4-10-1,
    // 4-10-2: a `check`)
    if let Some(c) = re!(r"(?i)^(.+?),? if ((?:you|your|there) .+)$").captures(s) {
        if let (Some(a), Ok(cond)) = (try_strict(&c[1], cx), crate::cond::parse_cond(&c[2])) {
            let mut v = vec![json!({"block": "check", "conditions": cond})];
            v.extend(a);
            return Ok(v);
        }
    }
    Err(Fail::NoMatch)
}

/// Whole effects of two sentences the sentence reader does not join: "Choose up to 1 of A and K.O. it. If C, choose up to 1 of B
/// instead of A": either one K.O. or the other (an `if` with an `else`).
pub fn effect_extra(s: &str, cx: &Cx) -> R<Option<Vec<Value>>> {
    if let Some(c) = re!(r"(?i)^choose (up to \d+ of .+?) and ko it\. if (.+?), choose (up to \d+ of .+?) instead of an? (?:character|card) with .+?\.?$").captures(s) {
        let a = strict(&format!("KO {}", &c[1]), cx)?;
        let cond = crate::cond::parse_cond(&c[2])?;
        let b = strict(&format!("KO {}", &c[3]), cx)?;
        return Ok(Some(vec![json!({"block": "if", "conditions": cond, "actions": b, "else": a})]));
    }
    Ok(None)
}

/// The blocks end with a pick of exactly one card at most (so "that Character" is that card).
fn one_pick(v: &[Value]) -> bool {
    v.last().is_some_and(|b| b["chooser"] == "self" && b["pick"]["max"] == 1)
}

/// Both subjects read with the same predicate, or `None`.
fn two_subjects(a: &str, b: &str, with: impl Fn(&str) -> String, cx: &Cx) -> Option<Vec<Value>> {
    let a = a.trim();
    // "your opponent's Leader and all of their Characters": "their" is the opponent's; "all your" is "all of your"
    let b = if a.to_lowercase().starts_with("your opponent's") { re!(r"(?i)\btheir\b").replace_all(b, "your opponent's").to_string() } else { b.to_string() };
    let b = re!(r"(?i)^all your\b").replace(&b, "all of your").to_string();
    // each half must be a subject on its own (no verb): a chain such as "Draw 1 card and this Character gains ..." is read elsewhere;
    // and the second must name its own cards ("all of ...", "up to N of ...", "your ...", "this ..."), so that "your Leader and
    // Character cards" stays one subject
    if re!(r"(?i)^(draw|ko|rest|set|give|play|add|trash|return|place|look|reveal)\b").is_match(a) || !re!(r"(?i)^(all of|up to \d+ of|your|this)\b").is_match(&b) {
        return None;
    }
    let mut x = try_strict(&with(a), cx)?;
    let y = try_strict(&with(&b), cx)?;
    x.extend(y);
    Some(x)
}
