//! Clauses: one verb phrase of an effect ("draw 2 cards", "K.O. up to 1 of ...") turned into engine blocks.

use crate::obj::{parse_obj, Count, Ctx, Obj, Side};
use crate::text::re;
use crate::{needs, unparsed, Fail, R};
use serde_json::{json, Map, Value};

/// What the sentence sits in.
#[derive(Clone, Copy, Debug, Default)]
pub struct Cx {
    /// The timing tag of the ability (`Counter`, `Trigger`, ...), if any.
    pub timing: Option<&'static str>,
}

fn n(s: &str) -> i64 {
    s.parse().unwrap()
}

fn with_pick(mut b: Map<String, Value>, o: &Obj) -> R<Value> {
    for (k, v) in o.chooser_pick()? {
        b.insert(k.to_string(), v);
    }
    Ok(Value::Object(b))
}

fn block(name: &str) -> Map<String, Value> {
    let mut m = Map::new();
    m.insert("block".into(), json!(name));
    m
}

pub(crate) fn board_obj(s: &str, allowed: &[&str], feature: &str) -> R<Obj> {
    let mut o = parse_obj(s, Ctx::Board)?;
    if o.self_ref.is_some() {
        return Ok(o);
    }
    // a phrase with no kind word ("your [Name] cards") reaches the Stage area too when the action can act on a Stage (rule 3-1-2)
    if allowed.contains(&"stage") {
        o.reach_stage();
    }
    if !o.zones.iter().all(|z| allowed.contains(&z.as_str())) {
        return needs(if o.any_card { "target-any-card-on-field" } else { feature });
    }
    Ok(o)
}

pub fn flag_name(w: &str) -> &'static str {
    match w.to_lowercase().as_str() {
        "blocker" => "blocker",
        "rush" => "rush",
        "double attack" => "double-attack",
        "banish" => "banish",
        _ => "unblockable",
    }
}

/// Provisional reading (open question 51, owner to confirm): a one-shot effect that gives a bonus or a keyword and names no duration
/// lasts for as long as the card stays on the field (rule 8-1-4-2 names no default). Set to `None` to make such sentences
/// untranslated again (`needs-block:duration-unspecified`), or to another engine duration name to change the reading.
pub const NO_DURATION: Option<&str> = Some("while-on-field");

/// The engine duration of a bonus or keyword sentence: the one it names, else the provisional default.
fn duration_or_default(d: Option<&str>) -> Option<&'static str> {
    match d {
        None => NO_DURATION,
        d => duration_of(d),
    }
}

fn duration_of(d: Option<&str>) -> Option<&'static str> {
    match d.map(|x| x.to_lowercase()).as_deref() {
        Some("turn") => Some("end-of-turn"),
        Some("battle") => Some("until-end-of-battle"),
        _ => None,
    }
}

/// Split an explicit expiry clause from the instruction it qualifies.
pub fn long_duration(s: &str) -> Option<(String, &'static str)> {
    let c = re!(r"(?i)^(.+?),? until the (start of your next turn|end of your opponent's next (?:turn|end phase)|end of your next (?:turn|end phase)|end of the end phase|end of (?:this|the) turn)$").captures(s)?;
    let d = match c[2].to_lowercase().as_str() {
        "start of your next turn" => "until-your-next-turn",
        "end of your next turn" | "end of your next end phase" => "end-phase-of-your-next-turn",
        "end of your opponent's next turn" | "end of your opponent's next end phase" => "end-phase-of-opponent-turn",
        _ => "end-phase",
    };
    Some((c[1].trim().to_string(), d))
}

/// Give every block of a clause read "during this turn" a lasting duration instead. Only statuses and bonuses can last; any other
/// block (or a battle-long one) leaves the clause untranslated.
fn with_duration(v: Vec<Value>, d: &str) -> R<Vec<Value>> {
    let mut out = Vec::new();
    for mut b in v {
        let kind = b["block"].as_str().unwrap_or("");
        // a choice of statuses ("gains [A], [B] or [C] until ..."): each option lasts that long
        if kind == "choose" {
            let mut opts = Vec::new();
            for o in b["options"].as_array().cloned().unwrap_or_default() {
                opts.push(Value::Array(with_duration(o.as_array().cloned().unwrap_or_default(), d)?));
            }
            b["options"] = Value::Array(opts);
            out.push(b);
            continue;
        }
        if !matches!(kind, "bonus" | "grant-flag" | "set-base") || b.get("duration").is_some() {
            return needs("delayed-or-long-duration");
        }
        b["duration"] = json!(d);
        out.push(b);
    }
    Ok(out)
}

/// The patterns. `Err(NoMatch)` when no pattern fits.
pub fn strict(s: &str, cx: &Cx) -> R<Vec<Value>> {
    let s = s.trim().trim_end_matches('.').trim();
    // shapes added for the sentences the grammar did not recognise
    match crate::clause_f::extra(s, cx) {
        Ok(v) => return Ok(v),
        Err(Fail::NoMatch) => {}
        Err(e) => return Err(e),
    }
    match crate::clause_l::extra(s, cx) {
        Ok(v) => return Ok(v),
        Err(Fail::NoMatch) => {}
        Err(e) => return Err(e),
    }
    match crate::clause_h::extra(s, cx) {
        Ok(v) => return Ok(v),
        Err(Fail::NoMatch) => {}
        Err(e) => return Err(e),
    }
    match crate::clause_j::extra(s, cx) {
        Ok(v) => return Ok(v),
        Err(Fail::NoMatch) => {}
        Err(e) => return Err(e),
    }
    match crate::clause_i::extra(s, cx) {
        Ok(v) => return Ok(v),
        Err(Fail::NoMatch) => {}
        Err(e) => return Err(e),
    }
    // Rule 10-2-3-1-1: an effect can invoke an Event's Main ability without the printed play cost.
    if let Some(c) = re!(r"(?i)^activate (?:the \[main\] effect of )?(up to 1 .+?) (?:from|in) your (hand|trash)$").captures(s) {
        let event = parse_obj(&c[1], Ctx::Source)?;
        if event.kind.as_deref() == Some("event") {
            return Ok(vec![json!({"block": "invoke", "filter": event.source_filter(&[&c[2].to_ascii_lowercase()])})]);
        }
        return needs("activate-event-by-effect");
    }
    // a status or bonus that outlasts the turn (rules 6-2-1, 6-6-1-2): read the clause as "during this turn", then lengthen it
    if let Some((rest, d)) = long_duration(s) {
        if !re!(r"(?i)during this (turn|battle)$").is_match(&rest) {
            return with_duration(strict(&format!("{rest} during this turn"), cx)?, d);
        }
    }
    // "..., at the end of this turn" / "at the end of this turn, ...": one clause kept for the end of the turn (rule 6-6-1-2). Only a
    // single clause: what comes before a "then" or another sentence happens now.
    if let Some(c) = re!(r"(?i)^(?:at the end of this turn, (.+)|(.+?),? at the end of this turn)$").captures(s) {
        let inner = c.get(1).or(c.get(2)).map(|m| m.as_str().trim()).unwrap_or("");
        if !inner.contains('.') && !re!(r"(?i)(^then\b|, then\b)").is_match(inner) {
            // "add 1 DON!! card ... and set it as active at the end of this turn": whether the time belongs to both verbs is not read
            if inner.to_lowercase().contains(" and ") && !re!(r"(?i)^add (?:up to )?\d+ don!! cards? from your don!! deck and set (?:it|them) as active$").is_match(inner) {
                return needs("delayed-or-long-duration");
            }
            let v = strict(inner, cx)?;
            if v.iter().any(|b| b["block"] == "delayed") {
                return needs("delayed-or-long-duration");
            }
            return Ok(vec![json!({"block": "delayed", "actions": v})]);
        }
    }
    // Rule 8-1-3-4: "If any of your Characters would be K.O.'d (in battle) during this turn, you may trash 1 card from your hand
    // instead": qa_eb02 p3/r3 fixes the recipients of the battle protection when the rule starts.
    if let Some(c) = re!(r"(?i)^if any of your characters would be (k\.?o\.?'d in battle|k\.?o\.?'d|removed from the field) during this turn, you may trash 1 card from your hand instead$").captures(s) {
        let what = c[1].to_lowercase();
        let instead_of = if what.starts_with("removed") {
            "instead-of-leave"
        } else if what.ends_with("in battle") {
            "instead-of-ko-in-battle"
        } else {
            "instead-of-ko"
        };
        let mut block = json!({"block": "player-rule", "rule": "replace", "instead_of": instead_of, "filter": {"kind": "character"}, "discard": 1});
        if what.ends_with("in battle") {
            block["snapshot"] = json!(true);
        }
        return Ok(vec![block]);
    }
    // rule 8-2: the card's own effects are negated for the turn
    if re!(r"(?i)^this character's effects? (?:is|are) negated during this turn$").is_match(s) {
        return Ok(vec![json!({"block": "grant-flag", "flag": "effects-negated", "target": "self"})]);
    }
    // One selection grants both statuses for the duration supplied by long_duration (question 65).
    if let Some(c) = re!(r"(?i)^negate the effects? of (up to 1 of your opponent's characters) and that character cannot attack during this turn$").captures(s) {
        let mut actions = grant(&c[1], "effects-negated", Some("turn"))?;
        actions[0]["also"] = json!(["cannot-attack"]);
        return Ok(actions);
    }
    // Rule 8-2: "Negate the effect(s) of <cards> during this turn", optionally followed by what happens to that card
    if let Some(c) = re!(r"(?i)^negate the effects? of (.+?)(?: during this turn)?(?:,? and (k\.?o\.? it|return it to the owner's hand|give that card ([+-]\d+) power))?(?: during this turn)?$").captures(s) {
        if !re!(r"(?i)during this turn").is_match(s) {
            return needs("negate-effect");
        }
        let what = c[1].trim();
        let mut v = if let Some(k) = re!(r"(?i)^your opponent's leader and all of their characters$").captures(what) {
            let _ = k;
            vec![json!({"block": "grant-flag", "flag": "effects-negated", "target": "chosen", "filter": {"side": "opponent", "zones": ["leader", "character"]}, "chooser": "all"})]
        } else if let Some(k) = re!(r"(?i)^up to (\d+) of each of your opponent's leader and character cards$").captures(what) {
            let n = n(&k[1]);
            vec![
                json!({"block": "grant-flag", "flag": "effects-negated", "target": "chosen", "filter": {"side": "opponent", "zone": "leader"}, "chooser": "self", "pick": {"min": 0, "max": n}}),
                json!({"block": "grant-flag", "flag": "effects-negated", "target": "chosen", "filter": {"side": "opponent", "zone": "character"}, "chooser": "self", "pick": {"min": 0, "max": n}}),
            ]
        } else {
            grant(what, "effects-negated", Some("turn"))?
        };
        if let Some(then) = c.get(2) {
            // "it" / "that card": the one card just chosen
            if v.len() != 1 || v[0]["pick"]["max"] != 1 {
                return needs("negate-effect");
            }
            let t = then.as_str().to_lowercase();
            v.push(if t.starts_with("return") {
                json!({"block": "move", "target": "that-card", "to": "hand"})
            } else if t.starts_with("give") {
                json!({"block": "bonus", "stat": "power", "amount": c[3].parse::<i64>().unwrap_or(0), "target": "that-card"})
            } else {
                json!({"block": "remove", "target": "that-card"})
            });
        }
        return Ok(v);
    }
    // "Look at all of your (opponent's) Life cards (; place 1 at the top of your deck) and place them (the rest) back in your (their)
    // Life area in any order" (rule 3-1-7: the order is the player's)
    if let Some(c) = re!(r"(?i)^look at all (?:of )?(your|your opponent's) life cards(?:; place (\d+)(?: cards?)? at the top of your deck)? and place (?:them|the rest) back in (?:your|their) life area in any order$").captures(s) {
        let theirs = c[1].to_lowercase() != "your";
        let to_deck = c.get(2).map_or(0, |m| n(m.as_str()));
        if theirs && to_deck > 0 {
            return needs("look-at-life");
        }
        let mut b = json!({"block": "arrange-life"});
        if theirs {
            b["whose"] = json!("opponent");
        }
        if to_deck > 0 {
            b["to_deck"] = json!(to_deck);
        }
        return Ok(vec![b]);
    }
    // "Look at up to 1 card from the top of your or your opponent's Life cards and place it at the top or bottom of the Life cards"
    if re!(r"(?i)^look at up to 1 card from the top of (your or your opponent's|yours or your opponent's|your|your opponent's) life cards,? and place it at the top or bottom of the life cards$").is_match(s) {
        let c = re!(r"(?i)^look at up to 1 card from the top of (.+?) life cards").captures(s).unwrap();
        let whose = match c[1].to_lowercase().as_str() {
            "your" => "self",
            "your opponent's" => "opponent",
            _ => "either",
        };
        return Ok(vec![json!({"block": "look-life", "whose": whose})]);
    }
    // "trash this Character": the card itself leaves the field for the trash (a move, not a K.O., rule 10-2-1-3)
    if re!(r"(?i)^trash this character$").is_match(s) {
        return Ok(vec![json!({"block": "move", "target": "self", "to": "trash"})]);
    }
    // "trash 1 of your {X} type Characters": chosen Characters of yours go to the trash (a move, not a K.O.)
    if let Some(c) = re!(r"(?i)^trash ((?:up to )?\d+ of your .+characters?)$").captures(s) {
        let o = board_obj(&c[1], &["character"], "cost-trash-own-card-variant")?;
        if o.self_ref.is_some() || o.side != Side::Mine || o.zones != ["character"] {
            return needs("cost-trash-own-card-variant");
        }
        let mut b = block("move");
        b.insert("filter".into(), o.board_filter());
        b.insert("to".into(), json!("trash"));
        return Ok(vec![with_pick(b, &o)?]);
    }
    // the Character an earlier step of the effect played ("that card", rule 3-1-6: only while it stays on the field)
    if re!(r"(?i)^place the (?:\d+ )?characters? played by this effect at the bottom of the owner's deck$").is_match(s) {
        return Ok(vec![json!({"block": "move", "target": "that-card", "to": "deck"})]);
    }
    // ---- cards
    if let Some(c) = re!(r"(?i)^draw (\d+) cards?$").captures(s) {
        return Ok(vec![json!({"block": "draw", "count": n(&c[1])})]);
    }
    // rule 4-5-4: before each card the player may stop
    if let Some(c) = re!(r"(?i)^draw up to (\d+) cards?$").captures(s) {
        return Ok(vec![json!({"block": "draw", "count": n(&c[1]), "up_to": true})]);
    }
    if let Some(c) = re!(r"(?i)^trash (\d+) cards? from your hand$").captures(s) {
        return Ok(vec![json!({"block": "discard", "count": n(&c[1])})]);
    }
    // "trash up to 2 cards from your hand", "trash 1 {X} type card from your hand": chosen cards of your hand go to the trash
    if let Some(c) = re!(r"(?i)^trash ((?:up to )?\d+ .*?) from your hand$").captures(s) {
        let o = parse_obj(&c[1], Ctx::Source)?;
        if o.self_ref.is_some() || matches!(o.count, Count::All | Count::Implicit) {
            return needs("discard-filtered-or-up-to");
        }
        let mut b = block("move");
        b.insert("filter".into(), o.source_filter(&["hand"]));
        b.insert("to".into(), json!("trash"));
        return Ok(vec![with_pick(b, &o)?]);
    }
    if let Some(c) = re!(r"(?i)^your opponent trashes (\d+) cards? from their hand$").captures(s) {
        return Ok(vec![json!({"block": "discard", "count": n(&c[1]), "who": "opponent"})]);
    }
    if let Some(c) = re!(r"(?i)^(?:randomly trash (\d+) cards? from your opponent's hand|trash (\d+) cards? from your opponent's hand at random)$").captures(s) {
        return Ok(vec![json!({"block": "discard", "count": n(c.get(1).or(c.get(2)).unwrap().as_str()), "who": "opponent", "mode": "random"})]);
    }
    if let Some(c) = re!(r"(?i)^trash (\d+) cards? from your opponent's hand$").captures(s) {
        let count = n(&c[1]);
        if !(1..=2).contains(&count) { return needs("blind-hand-count"); }
        return Ok(vec![json!({"block": "blind-hand", "count": count, "discard": true})]);
    }
    if let Some(c) = re!(r"(?i)^your opponent chooses (\d+) cards? from your hand; trash (?:that card|those cards)$").captures(s) {
        let count = n(&c[1]);
        if !(1..=2).contains(&count) { return needs("blind-hand-count"); }
        return Ok(vec![json!({"block": "blind-hand", "count": count, "discard": true, "self_owns": true})]);
    }
    if let Some(c) = re!(r"(?i)^choose (\d+) cards? from your opponent's hand; your opponent reveals (?:that card|those cards)$").captures(s) {
        let count = n(&c[1]);
        if !(1..=2).contains(&count) { return needs("blind-hand-count"); }
        return Ok(vec![json!({"block": "blind-hand", "count": count, "reorder": count == 2})]);
    }
    // "your opponent trashes 1 card from their hand and reveals their hand": every card of the hand is shown until the effect is over
    if let Some(c) = re!(r"(?i)^your opponent trashes (\d+) cards? from their hand and reveals their hand$").captures(s) {
        return Ok(vec![
            json!({"block": "discard", "count": n(&c[1]), "who": "opponent"}),
            json!({"block": "reveal", "filter": {"side": "opponent", "zone": "hand"}, "chooser": "all"}),
        ]);
    }
    if let Some(c) = re!(r"(?i)^your opponent draws (\d+) cards?$").captures(s) {
        return Ok(vec![json!({"block": "draw", "count": n(&c[1]), "who": "opponent"})]);
    }
    // Rule 3-1-7 and question 39: the player whose hand it is selects and orders the cards.
    if let Some(c) = re!(r"(?i)^(?:place (\d+) cards? from your hand at the (top or bottom|top|bottom) of your deck|(?:your opponent|they) places? (\d+) cards? from their hand at the bottom of their deck) in any order$").captures(s) {
        let own = c.get(1).is_some();
        let count = c.get(1).or(c.get(3)).map_or(0, |m| n(m.as_str()));
        if !(2..=60).contains(&count) {
            return needs("place-variant");
        }
        let side = if own { "self" } else { "opponent" };
        let place = |top| json!({"block": "move", "filter": {"side": side, "zone": "hand"}, "chooser": side,
            "pick": {"min": count, "max": count}, "to": "deck", "top": top, "order": true, "private": true});
        return Ok(match c.get(2).map(|m| m.as_str().to_ascii_lowercase()).as_deref() {
            Some("top") => vec![place(true)],
            Some("top or bottom") => vec![json!({"block": "if",
                "conditions": [{"cond": "zone-count", "zone": "hand", "op": ">", "value": 0}],
                "actions": [{"block": "choose", "options": [[place(true)], [place(false)]]}]})],
            _ => vec![place(false)],
        });
    }
    // one card of your hand to the top or the bottom of your deck (revealed as it moves, rule 11-2-1; several cards placed together
    // are open question 39)
    if let Some(c) = re!(r"(?i)^place (\d+) cards? from your hand at the (top or bottom|top|bottom) of your deck(?: in any order)?$").captures(s) {
        if n(&c[1]) != 1 {
            return needs("place-variant");
        }
        let mv = |top: bool| {
            let mut b = json!({"block": "move", "filter": {"side": "self", "zone": "hand"}, "chooser": "self", "pick": {"min": 1, "max": 1}, "to": "deck"});
            if top {
                b["top"] = json!(true);
            }
            b
        };
        return Ok(match c[2].to_lowercase().as_str() {
            "top" => vec![mv(true)],
            "bottom" => vec![mv(false)],
            // the same player chooses the card and the end; every combination is offered either way
            _ => vec![json!({"block": "choose", "options": [[mv(true)], [mv(false)]]})],
        });
    }
    // the opponent chooses from their own hand or field (a hand card moved to the deck is revealed, rule 11-2-1)
    if let Some(c) = re!(r"(?i)^(?:your opponent|they) places? (\d+) cards? from their hand at the bottom of their deck(?: in any order)?$").captures(s) {
        if n(&c[1]) != 1 {
            // several cards placed together: whether the other player may see their order is open (question 39)
            return needs("opponent-hand-manipulation");
        }
        return Ok(vec![json!({"block": "move", "filter": {"side": "opponent", "zone": "hand"}, "chooser": "opponent", "pick": {"min": 1, "max": 1}, "to": "deck"})]);
    }
    if let Some(c) = re!(r"(?i)^your opponent chooses (\d+) cards? from their hand and trashes (?:it|them)$").captures(s) {
        return Ok(vec![json!({"block": "discard", "count": n(&c[1]), "who": "opponent"})]);
    }
    if let Some(c) = re!(r"(?i)^your opponent returns (\d+) of their (active )?characters to the owner's hand$").captures(s) {
        let mut f = json!({"side": "opponent", "zone": "character"});
        if c.get(2).is_some() {
            f["rested"] = json!(false);
        }
        let k = n(&c[1]);
        if !(1..=8).contains(&k) {
            return needs("pick-more-than-8");
        }
        return Ok(vec![json!({"block": "move", "filter": f, "chooser": "opponent", "pick": {"min": k, "max": k}, "to": "hand"})]);
    }
    if let Some(c) = re!(r"(?i)^your opponent places (\d+) of their characters at the bottom of the owner's deck$").captures(s) {
        if n(&c[1]) != 1 {
            return needs("opponent-hand-manipulation");
        }
        return Ok(vec![json!({"block": "move", "filter": {"side": "opponent", "zone": "character"}, "chooser": "opponent", "pick": {"min": 1, "max": 1}, "to": "deck"})]);
    }
    // rule 3-1-7: the owner of the cards orders them
    if let Some(c) = re!(r"(?i)^trash (up to )?(\d+) cards? from the top of your deck$").captures(s) {
        let mut b = json!({"block": "mill", "count": n(&c[2])});
        if c.get(1).is_some() {
            b["up_to"] = json!(true);
        }
        return Ok(vec![b]);
    }
    // "you may trash 1 card from the top of your deck" in the middle of an effect: 0 or 1, the same as "up to 1"
    if let Some(c) = re!(r"(?i)^you may trash (\d+) cards? from the top of your deck$").captures(s) {
        if n(&c[1]) != 1 {
            // "you may trash 2 cards": all of them or none (a `may` around the trash)
            return Ok(vec![json!({"block": "may", "actions": [{"block": "mill", "count": n(&c[1])}]})]);
        }
        return Ok(vec![json!({"block": "mill", "count": 1, "up_to": true})]);
    }
    // "reveal up to 1 [X] from your deck and add it to your hand": a search of your deck (the card is revealed as it moves between
    // secret areas, rule 11-2-1); the shuffle is the next sentence
    if let Some(c) = re!(r"(?i)^reveal (up to 1 .+?) from your deck and add it to your hand$").captures(s) {
        let o = parse_obj(&c[1], Ctx::Source)?;
        if o.self_ref.is_some() || o.max_picks() != 1 {
            return needs("reveal-card");
        }
        let mut f = o.filter.clone();
        if let Some(k) = &o.kind {
            f.insert("kind".into(), json!(k));
        }
        return Ok(vec![json!({"block": "find", "filter": Value::Object(f), "to": "hand"})]);
    }
    if re!(r"(?i)^shuffle your deck$").is_match(s) {
        return Ok(vec![json!({"block": "shuffle"})]);
    }
    // "Reveal 1 card from the top of your deck": shown to both players (rule 11-2-2), remembered as "that card"
    // "Choose a cost and reveal 1 card from the top of your opponent's deck": a number (printed costs run from 0 to 10), then the
    // opponent's top card shown to both players (11-2-2) and remembered
    if re!(r"(?i)^choose a cost and reveal 1 card from the top of your opponent's deck$").is_match(s) {
        return Ok(vec![json!({"block": "choose-number", "min": 0, "max": 10}), json!({"block": "reveal-top", "count": 1, "remember": true, "whose": "opponent"})]);
    }
    // "Look at 1 card from the top of your opponent's deck" and nothing more: shown to you, it stays where it is (rule 11-3-3)
    if let Some(c) = re!(r"(?i)^look at (\d+) cards? from the top of your opponent's deck$").captures(s) {
        let k = n(&c[1]);
        if !(1..=8).contains(&k) {
            return needs("look-top-variant");
        }
        return Ok(vec![json!({"block": "peek", "count": k, "whose": "opponent"})]);
    }
    if re!(r"(?i)^reveal 1 card from the top of your deck$").is_match(s) {
        return Ok(vec![json!({"block": "reveal-top", "count": 1, "remember": true})]);
    }
    if let Some(c) = re!(r"(?i)^reveal 1 card from the top of your deck and place it at the (top or bottom|top|bottom) of your deck$").captures(s) {
        let mv = |top: bool| {
            let mut b = json!({"block": "move", "target": "that-card", "to": "deck"});
            if top {
                b["top"] = json!(true);
            }
            b
        };
        let place = match c[1].to_lowercase().as_str() {
            "top" => mv(true),
            "bottom" => mv(false),
            _ => json!({"block": "choose", "options": [[mv(true)], [mv(false)]]}),
        };
        return Ok(vec![json!({"block": "reveal-top", "count": 1, "remember": true}), place]);
    }
    // "set up to 1 of your {X} type Characters and up to 1 of your DON!! cards as active": two steps
    if let Some(c) = re!(r"(?i)^set (up to \d+ of your .+?characters?) and up to (\d+) of your don!! cards? as active$").captures(s) {
        let mut v = strict(&format!("set {} as active", &c[1]), cx)?;
        v.push(json!({"block": "ready-resources", "count": n(&c[2]), "up_to": true}));
        return Ok(v);
    }
    // "set this Character or up to 1 of your DON!! cards as active": the player chooses which
    if let Some(c) = re!(r"(?i)^set this character or up to (\d+) of your don!! cards? as active$").captures(s) {
        return Ok(vec![json!({"block": "choose", "options": [[{"block": "ready", "target": "self"}], [{"block": "ready-resources", "count": n(&c[1]), "up_to": true}]]})]);
    }
    // "K.O. up to 1 of ... and up to 1 of ...": two picks
    if let Some(c) = re!(r"(?i)^ko (up to \d+ of .+?) and (up to \d+ of .+)$").captures(s) {
        let mut v = strict(&format!("KO {}", &c[1]), cx)?;
        v.extend(strict(&format!("KO {}", &c[2]), cx)?);
        return Ok(v);
    }
    // "trash cards from the top of your Life cards until you have 1 Life card" (rule 3-10-2: from the top)
    if let Some(c) = re!(r"(?i)^trash cards from the top of your life cards until you have (\d+) life cards?$").captures(s) {
        return Ok(vec![json!({"block": "take-life", "count": 1000, "keep": n(&c[1]), "to": "trash"})]);
    }
    // a keyword of the player's choice ("gains [Rush], [Banish] or [Unblockable]"): one option per keyword
    if let Some(c) = re!(r"(?i)^(.+?) gains? \[(Blocker|Rush|Double Attack|Banish|Unblockable)\], \[(Blocker|Rush|Double Attack|Banish|Unblockable)\] or \[(Blocker|Rush|Double Attack|Banish|Unblockable)\] during this (turn|battle)$").captures(s) {
        let mut options = Vec::new();
        for k in [&c[2], &c[3], &c[4]] {
            options.push(Value::Array(grant(&c[1], flag_name(k), Some(&c[5]))?));
        }
        return Ok(vec![json!({"block": "choose", "options": options})]);
    }
    // ---- DON!!
    // DON!! cards of a player's field (cost area, given ones) back to their DON!! deck: that player chooses which (rule 8-3-1-6 for
    // the same choice in a cost; 3-1-2: the field)
    if let Some(c) = re!(r"(?i)^(your opponent returns|return) (\d+) don!! cards? from (?:their|your) field to (?:their|your) don!! deck$").captures(s) {
        let theirs = c[1].to_lowercase().starts_with("your opponent");
        let mut b = json!({"block": "return-resources", "from": "field", "count": n(&c[2])});
        if theirs {
            b["who"] = json!("opponent");
        }
        return Ok(vec![b]);
    }
    if re!(r"(?i)^set all (?:of )?your don!! cards as active$").is_match(s) {
        return Ok(vec![json!({"block": "ready-resources", "count": 1000})]);
    }
    // "up to N": the player chooses 0 to N (rule 4-8-1); without "up to" it is exactly N, or as many as there are (rule 1-3-2)
    if let Some(c) = re!(r"(?i)^set (up to )?(\d+) of your don!! cards? as active$").captures(s) {
        let mut b = json!({"block": "ready-resources", "count": n(&c[2])});
        if c.get(1).is_some() {
            b["up_to"] = json!(true);
        }
        return Ok(vec![b]);
    }
    if let Some(c) = re!(r"(?i)^rest (up to )?(\d+) of your opponent's don!! cards?$").captures(s) {
        let mut b = json!({"block": "rest-resources", "count": n(&c[2]), "who": "opponent"});
        if c.get(1).is_some() {
            b["up_to"] = json!(true);
        }
        return Ok(vec![b]);
    }
    // The receiving unit and the resource always have the same owner (rule 6-5-5, question 64).
    if let Some(c) = re!(r"(?i)^give up to 1 (rested don!! card|don!! card from its owner's cost area) to its owner's leader or 1 of their characters$").captures(s) {
        let mut effect = json!({"block": "give-resource", "count": 1, "filter": {"side": "any", "zones": ["leader", "character"]}, "chooser": "self", "pick": {"min": 0, "max": 1}});
        if c[1].eq_ignore_ascii_case("don!! card from its owner's cost area") {
            effect["any_state"] = json!(true);
        }
        return Ok(vec![effect]);
    }
    if let Some(c) = re!(r"(?i)^give (?:this leader|your leader) or 1 of your characters up to (\d+) rested don!! cards?$").captures(s) {
        return Ok(vec![give_don(n(&c[1]), json!({"side": "self", "zones": ["character", "leader"]}))]);
    }
    // "give your Leader and 1 Character up to 1 rested DON!! card each": two gives (each as the single-target give above)
    if let Some(c) = re!(r"(?i)^give your leader and 1 characters? up to (\d+) rested don!! cards? each$").captures(s) {
        let count = n(&c[1]);
        return Ok(vec![give_don(count, json!({"side": "self", "zone": "leader"})), give_don(count, json!({"side": "self", "zone": "character"}))]);
    }
    // the effect's own Leader or Character ("give this Character up to 2 rested DON!! cards")
    if let Some(c) = re!(r"(?i)^give this (character|leader) up to (\d+) rested don!! cards?$").captures(s) {
        return Ok(vec![give_self(n(&c[2]), &c[1].to_lowercase())]);
    }
    // "give up to 2 of your Characters up to 1 rested DON!! card each", "give your Leader and all of your Characters up to 1 rested
    // DON!! card each", "give up to a total of 2 of your Leader or Characters 1 rested DON!! card each": one pick per unit, each unit
    // once (rule 8-4-4-1), `count` cards to each; with "all" the player still picks one unit at a time, since fewer rested DON!! than
    // units leaves the choice of which get one to the player
    if let Some(c) = re!(r"(?i)^give (your leader and all of your characters|(?:up to (?:a total of )?\d+) of .+?) (up to )?(\d+) rested don!! cards? each$").captures(s) {
        let count = n(&c[3]);
        let up_to = c.get(2).is_some();
        let what = c[1].trim();
        if re!(r"(?i)^your leader and all of your characters$").is_match(what) {
            return Ok(vec![json!({"block": "give-resource", "count": count, "up_to": up_to, "filter": {"side": "self", "zones": ["character", "leader"]}, "chooser": "self", "pick": {"min": 0, "max": 8}})]);
        }
        let what = re!(r"(?i)^up to a total of ").replace(what, "up to ").to_string();
        let o = board_obj(&what, &["character", "leader"], "give-don-to-stage")?;
        if o.self_ref.is_some() || o.side != Side::Mine || !matches!(o.count, Count::UpTo(_)) {
            return needs("don-manipulation");
        }
        let mut b = block("give-resource");
        b.insert("count".into(), json!(count));
        b.insert("up_to".into(), json!(up_to));
        b.insert("filter".into(), o.board_filter());
        return Ok(vec![with_pick(b, &o)?]);
    }
    // the opponent's rested DON!! cards given to one of the opponent's Characters (each unit takes cards of its owner's cost area)
    if let Some(c) = re!(r"(?i)^give up to (\d+) of your opponent's rested don!! cards? to 1 of your opponent's (.+)$").captures(s) {
        let o = board_obj(&format!("up to 1 of your opponent's {}", &c[2]), &["character", "leader"], "don-manipulation")?;
        if o.self_ref.is_some() || o.side != Side::Opp {
            return needs("don-manipulation");
        }
        return Ok(vec![give_don(n(&c[1]), o.board_filter())]);
    }
    if let Some(c) = re!(r"(?i)^give up to (\d+) rested don!! cards? to (.+)$").captures(s) {
        let count = n(&c[1]);
        let t = c[2].trim();
        if re!(r"(?i)^(your|this) leader or 1 of your characters$").is_match(t) {
            return Ok(vec![give_don(count, json!({"side": "self", "zones": ["character", "leader"]}))]);
        }
        if re!(r"(?i)^(your|this) leader$").is_match(t) {
            return Ok(vec![give_don(count, json!({"side": "self", "zone": "leader"}))]);
        }
        let o = board_obj(t, &["character", "leader"], "give-don-to-stage")?;
        if o.side != Side::Mine && o.self_ref.is_none() {
            return Err(Fail::NoMatch);
        }
        if let Some(r) = &o.self_ref {
            if r != "character" && r != "leader" {
                return needs("give-don-to-self");
            }
            return Ok(vec![give_self(count, r)]);
        }
        return Ok(vec![give_don(count, o.board_filter())]);
    }
    // DON!! from the DON!! deck to the cost area (rules 3-3, 3-9-3: active unless the text says rested; 4-8-1: "up to")
    if let Some(c) = re!(r"(?i)^add (up to )?(\d+) don!! cards? from your don!! deck and set (?:it|them) as active, and add (up to )?(\d+) additional don!! cards? and rest (?:it|them)$").captures(s) {
        return Ok(vec![add_don(n(&c[2]), false, c.get(1).is_some(), "self"), add_don(n(&c[4]), true, c.get(3).is_some(), "self")]);
    }
    let don_re = re!(r"(?i)^(your opponent may add|add) (up to )?(\d+) don!! cards? (?:as (rested|active) from (?:your|their) don!! deck|from (?:your|their) don!! deck(?: and (rest|set) (?:it|them)(?: as active)?)?)$");
    if let Some(c) = don_re.captures(s) {
        let theirs = c[1].to_lowercase().starts_with("your opponent");
        let state = c.get(4).or(c.get(5)).map(|m| m.as_str().to_lowercase());
        let rested = matches!(state.as_deref(), Some("rested") | Some("rest"));
        let count = n(&c[3]);
        // "your opponent may add 1": the opponent chooses 0 or 1 (the same as up to 1)
        if theirs && (count != 1 || c.get(2).is_some()) {
            return needs("add-don-from-deck");
        }
        return Ok(vec![add_don(count, rested, c.get(2).is_some() || theirs, if theirs { "opponent" } else { "self" })]);
    }
    if re!(r"(?i)^(?:your opponent may )?add (up to )?\d+ (?:additional )?don!! cards?").is_match(s) {
        return needs("add-don-from-deck");
    }
    // ---- field: K.O., rest, set active
    if let Some(c) = re!(r"(?i)^ko (.+)$").captures(s) {
        // K.O. reaches Characters and, where a card says so, Stages (rule 1-3-1: the card's text takes precedence).
        let o = board_obj(&c[1], &["character", "stage"], "ko-leader-or-stage")?;
        if o.self_ref.is_some() {
            return needs("ko-self");
        }
        let mut b = block("remove");
        b.insert("filter".into(), o.board_filter());
        return Ok(vec![with_pick(b, &o)?]);
    }
    let rest_or_set = re!(r"(?i)^rest (.+)$").captures(s).map(|c| (true, c[1].to_string())).or_else(|| re!(r"(?i)^set (.+) as active$").captures(s).map(|c| (false, c[1].to_string())));
    if let Some((rest, what)) = rest_or_set {
        // "up to 1 of your opponent's DON!! cards or Characters with a cost of 4 or less": a DON!! card of the cost area, or a
        // Character passing the tests (`either`; the tests belong to the Characters, rule 3-9: DON!! cards have no cost)
        if let Some(c) = re!(r"(?i)^up to (?:a total of )?(\d+) of your opponent's (?:don!! cards or (.+)|(.+?) or don!! cards)$").captures(&what) {
            let chars = c.get(2).or(c.get(3)).map(|m| m.as_str()).unwrap_or("");
            let o = parse_obj(&format!("up to {} of your opponent's {chars}", &c[1]), Ctx::Board)?;
            if !rest || o.self_ref.is_some() || o.zones != ["character"] || o.side != Side::Opp || o.filter.contains_key("either") {
                return needs("don-manipulation");
            }
            let mut ch = o.filter.clone();
            ch.insert("zone".into(), json!("character"));
            let mut b = block("rest");
            b.insert("filter".into(), json!({"side": "opponent", "either": [{"zone": "cost-area"}, Value::Object(ch)]}));
            return Ok(vec![with_pick(b, &o)?]);
        }
        // DON!! cards themselves are rested by other patterns; "Characters with a DON!! card given" are Characters
        if re!(r"(?i)don!!").is_match(&re!(r"(?i)(?:with|that has|that have) (?:a|\d+ or more) don!! cards? given").replace_all(&what, "")) {
            return Err(Fail::NoMatch);
        }
        let o = board_obj(&what, &["character", "leader", "stage", "cost-area"], "rest-or-ready-stage")?;
        let name = if rest { "rest" } else { "ready" };
        if o.self_ref.is_some() {
            return Ok(vec![json!({"block": name, "target": "self"})]);
        }
        let mut b = block(name);
        b.insert("filter".into(), o.board_filter());
        return Ok(vec![with_pick(b, &o)?]);
    }
    // ---- power and cost changes
    if let Some(c) = re!(r"(?i)^(.+?) (?:gains?|gets?) ([+-]\d+) (power|cost) for (?:every|each) (.+?) during this (turn|battle)$").captures(s) {
        let Some(scale) = crate::cond::scale_of(&c[4]) else { return needs("scaled-amount") };
        let mut v = bonus(&c[1], n(&c[2]), &c[3].to_lowercase(), Some(&c[5]))?;
        if v.len() != 1 || v[0]["target"] == "attacked-unit" {
            return needs("scaled-amount");
        }
        v[0]["scale"] = scale;
        return Ok(v);
    }
    // "For every {X} type card on your field, give up to 1 of your opponent's Characters -1000 power during this turn": one choice of
    // card, its amount the given one times the count when the effect resolves (the same reading as "gains +2000 power ... for every")
    if let Some(c) = re!(r"(?i)^for (?:every|each) (.+?), give (.+?) ([+-]\d+) (power|cost) during this (turn|battle)$").captures(s) {
        let Some(scale) = crate::cond::scale_of(&c[1]) else { return needs("scaled-amount") };
        let mut v = bonus(&c[2], n(&c[3]), &c[4].to_lowercase(), Some(&c[5]))?;
        if v.len() != 1 || v[0]["target"] != "chosen" || v[0]["pick"]["max"] != 1 {
            return needs("scaled-amount");
        }
        v[0]["scale"] = scale;
        return Ok(v);
    }
    // "give -2000 power during this turn to up to 1 of ...": the same with the target last
    if let Some(c) = re!(r"(?i)^give ([+-]\d+) (power|cost) during this (turn|battle) to (.+)$").captures(s) {
        return bonus(&c[4], n(&c[1]), &c[2].to_lowercase(), Some(&c[3]));
    }
    if let Some(c) = re!(r"(?i)^give (.+?) ([+-]\d+) (power|cost)(?: during this (turn|battle))?$").captures(s) {
        return bonus(&c[1], n(&c[2]), &c[3].to_lowercase(), c.get(4).map(|m| m.as_str()));
    }
    if let Some(c) = re!(r"(?i)^(.+?) (?:gains?|gets?) ([+-]\d+) (power|cost)(?: during this (turn|battle))?$").captures(s) {
        return bonus(&c[1], n(&c[2]), &c[3].to_lowercase(), c.get(4).map(|m| m.as_str()));
    }
    // ---- base values copied from another card ("becomes the same as ...'s power"): its power when the effect resolves (8-1-4-1)
    if let Some(c) = re!(r"(?i)^this character's base power becomes the same as (your opponent's leader(?:'s power)?|the power of your opponent's attacking leader or character|the selected character's power) during this (turn)$").captures(s) {
        let w = c[1].to_lowercase();
        let copy = if w.starts_with("your opponent's leader") {
            "opponent-leader"
        } else if w.contains("attacking") {
            if cx.timing != Some("On Your Opponent's Attack") {
                return needs("set-stat-to-value");
            }
            "attacking-unit"
        } else {
            "that-card"
        };
        return Ok(vec![json!({"block": "set-base", "stat": "power", "copy": copy, "target": "self"})]);
    }
    // "Select 1 of your Characters" / "Select your Leader or 1 of your {X} type Characters": exactly one card, remembered
    if let Some(c) = re!(r"(?i)^select (your leader or )?1 of your (.+)$").captures(s) {
        let o = board_obj(&format!("up to 1 of your {}", &c[2]), &["character"], "select-then-refer")?;
        if o.self_ref.is_some() || o.filter.contains_key("either") {
            return needs("select-then-refer");
        }
        let mut f = o.board_filter();
        if c.get(1).is_some() {
            let mut chars = f.as_object().cloned().unwrap_or_default();
            chars.remove("side");
            f = json!({"side": "self", "either": [{"zone": "leader"}, Value::Object(chars)]});
        }
        return Ok(vec![json!({"block": "select", "filter": f, "chooser": "self", "pick": {"min": 1, "max": 1}})]);
    }
    // "Change the attack target to the selected Character / card" (rule 1-3-1: the text takes precedence; not a block)
    if re!(r"(?i)^change the attack target to the selected (?:character|card)$").is_match(s) {
        return Ok(vec![json!({"block": "retarget", "target": "that-card"})]);
    }
    // rule 4-12: "set the power of ... to 0": minus its power when the effect resolves
    if let Some(c) = re!(r"(?i)^set the power of (up to \d+ of .+?) to 0 during this (turn|battle)$").captures(s) {
        let mut v = bonus(&c[1], 0, "power", Some(&c[2]))?;
        if v.len() != 1 || v[0]["target"] == "attacked-unit" {
            return needs("set-stat-to-value");
        }
        v[0]["to_zero"] = json!(true);
        return Ok(v);
    }
    // "your opponent cannot activate [Blocker] whenever your Leader attacks during this turn": your Leader is unblockable this turn
    if re!(r"(?i)^your opponent cannot activate \[Blocker\] whenever your leader attacks during this turn$").is_match(s) {
        return Ok(vec![json!({"block": "grant-flag", "flag": "unblockable", "target": "chosen", "filter": {"side": "self", "zone": "leader"}, "chooser": "all"})]);
    }
    // "Select up to 1 of ...": the card is only remembered, for a later "the selected card"
    if let Some(c) = re!(r"(?i)^select (up to 1 of .+)$").captures(s) {
        let o = board_obj(&c[1], &["character", "leader"], "select-then-refer")?;
        if o.self_ref.is_some() || o.max_picks() != 1 {
            return needs("select-then-refer");
        }
        let mut b = block("select");
        b.insert("filter".into(), o.board_filter());
        return Ok(vec![with_pick(b, &o)?]);
    }
    // ---- base values (rules 4-9-2, 4-9-2-1: the printed value is replaced; with several, the highest applies)
    if let Some(c) = re!(r"(?i)^(.+?)(?:'s|') base power becomes (\d+) during this (turn)$").captures(s) {
        let value = n(&c[2]);
        if re!(r"(?i)^your leader and this character$").is_match(&c[1]) {
            return Ok(vec![
                json!({"block": "set-base", "stat": "power", "value": value, "target": "chosen", "filter": {"side": "self", "zone": "leader"}, "chooser": "all"}),
                json!({"block": "set-base", "stat": "power", "value": value, "target": "self"}),
            ]);
        }
        let o = board_obj(&c[1], &["character", "leader"], "set-stat-to-value")?;
        if let Some(r) = &o.self_ref {
            if r == "stage" {
                return needs("set-stat-to-value");
            }
            return Ok(vec![json!({"block": "set-base", "stat": "power", "value": value, "target": "self"})]);
        }
        let mut b = block("set-base");
        b.insert("stat".into(), json!("power"));
        b.insert("value".into(), json!(value));
        b.insert("target".into(), json!("chosen"));
        b.insert("filter".into(), o.board_filter());
        let mut v = with_pick(b, &o)?;
        // "your Leader": there is exactly one, so it is the one (no question)
        if v.get("chooser").is_none() {
            v["chooser"] = json!("all");
        }
        return Ok(vec![v]);
    }
    // ---- keywords and restrictions
    // "gains [Blocker] and +1000 power": both to the same card (a chosen card is "that card" for the bonus)
    if let Some(c) = re!(r"(?i)^(.+?) gains? \[(Blocker|Rush|Double Attack|Banish|Unblockable)\] and ([+-]\d+) (power|cost) during this (turn|battle)$").captures(s) {
        let mut v = grant(&c[1], flag_name(&c[2]), Some(&c[5]))?;
        let mut b = json!({"block": "bonus", "stat": c[4].to_lowercase(), "amount": n(&c[3]), "target": if v[0]["target"] == "self" { "self" } else { "that-card" }});
        if let Some(d) = duration_of(Some(&c[5])).filter(|d| *d != "end-of-turn") {
            b["duration"] = json!(d);
        }
        v.push(b);
        return Ok(v);
    }
    if let Some(c) = re!(r"(?i)^(.+?) gains? \[(Blocker|Rush|Double Attack|Banish|Unblockable)\](?: during this (turn|battle))?$").captures(s) {
        return grant(&c[1], flag_name(&c[2]), c.get(3).map(|m| m.as_str()));
    }
    // rule 6-2-4: the card stays rested in its owner's next Refresh Phase (the refresh uses the status up)
    if let Some(c) = re!(r"(?i)^(.+?) (?:will not|do not|does not) become active in (your opponent's|your|the) next refresh phase$").captures(s) {
        let mut v = grant(&c[1], "stays-rested", Some("turn"))?;
        let side = v[0]["filter"]["side"].as_str().unwrap_or("self").to_string();
        let whose = c[2].to_lowercase();
        // only the owner's refresh sets a card active, so the text names the owner's Refresh Phase
        if (whose == "your" && side != "self") || (whose == "your opponent's" && side != "opponent") {
            return needs("refresh-lock");
        }
        v[0]["duration"] = json!("owner-next-refresh");
        return Ok(v);
    }
    // rule 10-1-6-1: may attack Characters on the turn it is played
    if let Some(c) = re!(r"(?i)^(.+?) gains? \[Rush: Character\](?: during this (turn))?$").captures(s) {
        return grant(&c[1], "rush-character", c.get(2).map(|m| m.as_str()));
    }
    if re!(r"(?i)gains? \[Rush: Character\]").is_match(s) {
        return needs("rush-character");
    }
    // only meaningful on the turn the Character is played, so a status until the end of this turn is exactly the text
    if let Some(c) = re!(r"(?i)^(up to \d+ of .+?) can attack characters on the turn in which (?:it is|they are) played$").captures(s) {
        return grant(&c[1], "rush-character", Some("turn"));
    }
    // rule 1-3-1: the card's text takes precedence over 7-1-1-2 (only rested Characters may be attacked)
    if let Some(c) = re!(r"(?i)^(this (?:character|leader)|up to \d+ of .+?) can also attack (?:your opponent's )?active characters during this (turn)$").captures(s) {
        return grant(&c[1], "can-attack-active", Some(&c[2]));
    }
    if let Some(c) = re!(r"(?i)^(this (?:character|leader)) cannot attack(?: during this (turn))?$").captures(s) {
        return grant(&c[1], "cannot-attack", c.get(2).map(|m| m.as_str()));
    }
    if let Some(c) = re!(r"(?i)^(up to \d+ of .+?) cannot attack during this (turn|battle)$").captures(s) {
        return grant(&c[1], "cannot-attack", Some(&c[2]));
    }
    // chosen Characters that cannot block for a while ("cannot activate [Blocker]")
    if let Some(c) = re!(r"(?i)^((?:up to \d+|all) of your opponent's .+?) cannot activate \[Blocker\] during this (turn)$").captures(s) {
        // a status on the Characters that match when the effect resolves (open questions 37 and 48: a group is fixed then)
        return grant(&c[1], "cannot-block", Some(&c[2]));
    }
    // protections for a while (rules 10-2-1-3, 1-3-3, 4-11): "cannot be K.O.'d by effects / by your opponent's effects / in battle",
    // "cannot be removed from the field by your opponent's effects", "cannot be rested"; "none of your ... can be ..." is all of them
    let none_can = re!(r"(?i)^none of (your .+?) can be (.+)$").captures(s).map(|c| format!("all of {} cannot be {}", &c[1], &c[2]));
    let s2 = none_can.as_deref().unwrap_or(s);
    if let Some(c) = re!(r"(?i)^(.+?) cannot be (ko'd by effects|ko'd by your opponent's effects|ko'd in battle|removed from the field by your opponent's effects|rested) during this (turn|battle)$").captures(s2) {
        let Some(flag) = protection_flag(&c[2]) else { return needs("ko-immunity-variant") };
        return grant(&c[1], flag, Some(&c[3]));
    }
    // "cannot be K.O.'d" covers battle and effects (rule 10-2-1-3): both statuses to the same card
    if let Some(c) = re!(r"(?i)^((?:up to 1|all) of .+?) cannot be ko'd during this (turn|battle)$").captures(s2) {
        let mut v = grant(&c[1], "cannot-be-koed-in-battle", Some(&c[2]))?;
        v[0]["also"] = json!(["cannot-be-koed-by-effects"]);
        return Ok(v);
    }
    // a rule on the opponent for the battle (rule 10-1-4: [Blocker] is activated at the Block Step, so the Character's power or cost
    // is read then; open question 37)
    if let Some(c) = re!(r"(?i)^your opponent cannot activate (?:an? \[Blocker\] characters? (?:that has|with)|the \[Blocker\] of any characters? with) (?:(\d+) or (more|less) power|(\d+) power or (more|less)|a cost of (\d+) or (more|less)|a cost of (\d+)) during this battle$").captures(s) {
        let (stat, value, op) = if let Some(v) = c.get(1).or(c.get(3)) {
            ("power", v.as_str(), c.get(2).or(c.get(4)).unwrap().as_str())
        } else if let Some(v) = c.get(5) {
            ("cost", v.as_str(), c[6].as_ref())
        } else {
            ("cost", &c[7], "equal")
        };
        let op = match op.to_lowercase().as_str() {
            "less" => "<=",
            "more" => ">=",
            _ => "==",
        };
        return Ok(vec![json!({"block": "player-rule", "rule": "no-block", "who": "opponent", "duration": "until-end-of-battle",
            "filter": {"kind": "character", "stats": [{"stat": stat, "op": op, "value": n(value)}]}})]);
    }
    // "cannot activate up to 1 [Blocker] Character that has 4000 power or less during this turn": the card is chosen when the
    // effect resolves (rule 8-4-4) and keeps the status for the turn.
    if let Some(c) = re!(r"(?i)^your opponent cannot activate up to (\d+) \[Blocker\] characters? (?:that has|with) (\d+) power or (less|more) during this turn$").captures(s) {
        let op = if c[3].eq_ignore_ascii_case("less") { "<=" } else { ">=" };
        if n(&c[1]) < 1 || n(&c[1]) > 8 {
            return needs("pick-more-than-8");
        }
        return Ok(vec![json!({"block": "grant-flag", "flag": "cannot-block", "target": "chosen", "chooser": "self", "pick": {"min": 0, "max": n(&c[1])},
            "filter": {"side": "opponent", "zone": "character", "flags": {"any": ["blocker"]}, "stats": [{"stat": "power", "op": op, "value": n(&c[2])}]}})]);
    }
    // rules on the player for the turn (8-1-4-2), read literally: Life cards to the hand by your own effects (and their costs, which
    // are part of the effect); DON!! set active by Character effects (a DON!! placed active from the DON!! deck is placed, not set
    // active, rule 3-9-3; open question 60); cards played from the hand
    if re!(r"(?i)^you cannot add life cards to your hand using your own effects during this turn$").is_match(s) {
        return Ok(vec![json!({"block": "player-rule", "rule": "no-life-to-hand"})]);
    }
    if re!(r"(?i)^you cannot set don!! cards as active using character effects during this turn$").is_match(s) {
        return Ok(vec![json!({"block": "player-rule", "rule": "no-ready-resources", "by_kind": "character"})]);
    }
    if re!(r"(?i)^you cannot play cards from your hand during this turn$").is_match(s) {
        return Ok(vec![json!({"block": "player-rule", "rule": "no-play", "filter": {}, "from": ["hand"]})]);
    }
    // a rule on a player for the turn (8-1-4-2): it also binds cards that come later
    if let Some(c) = re!(r"(?i)^you cannot play (?:any )?(.+?)(?: on your field)? during this turn$").captures(s) {
        let what = c[1].trim();
        let filter = if re!(r"(?i)^character cards?$").is_match(what) {
            json!({"kind": "character"})
        } else {
            let o = parse_obj(what, Ctx::Source)?;
            if o.self_ref.is_some() || o.count != Count::Implicit || o.kind.as_deref() != Some("character") || o.filter.contains_key("stats") {
                return needs("restriction-effect");
            }
            let mut f = o.filter.clone();
            f.insert("kind".into(), json!("character"));
            Value::Object(f)
        };
        return Ok(vec![json!({"block": "player-rule", "rule": "no-play", "filter": filter})]);
    }
    // rule 10-1-4: [Blocker] is activated by its owner; the rule binds the opponent (Characters played later included)
    if let Some(c) = re!(r"(?i)^your opponent cannot activate \[Blocker\] during this (turn|battle)$").captures(s) {
        if c[1].eq_ignore_ascii_case("turn") {
            return Ok(vec![json!({"block": "player-rule", "rule": "no-block", "who": "opponent"})]);
        }
        if cx.timing == Some("When Attacking") {
            return Ok(vec![json!({"block": "grant-flag", "flag": "unblockable", "target": "self", "duration": "until-end-of-battle"})]);
        }
        return Ok(vec![json!({"block": "grant-flag", "flag": "cannot-block", "target": "chosen", "chooser": "all", "duration": "until-end-of-battle",
            "filter": {"side": "opponent", "zone": "character", "flags": {"any": ["blocker"]}}})]);
    }
    // ---- playing and moving cards
    // "play up to 1 [A], up to 1 [B], and up to 1 [C], with a cost of 4 or less from your trash": one play per name
    if let Some(c) = re!(r"(?i)^play ((?:up to 1 \[[^\]]+\], )+and up to 1 \[[^\]]+\]),? (with a cost of \d+ or less) from your (hand|trash)$").captures(s) {
        let mut v = Vec::new();
        for m in re!(r"\[([^\]]+)\]").captures_iter(&c[1]) {
            v.extend(strict(&format!("play up to 1 [{}] {} from your {}", &m[1], &c[2], &c[3]), cx)?);
        }
        return Ok(v);
    }
    if re!(r"(?i)^play this card$").is_match(s) {
        return Ok(vec![json!({"block": "play", "source": "self"})]);
    }
    if let Some(c) = re!(r"(?i)^play this (?:character|card)(?: card)? from your (?:trash|hand)( rested)?$").captures(s) {
        let mut b = json!({"block": "play", "source": "self"});
        if c.get(1).is_some() {
            b["rested"] = json!(true);
        }
        return Ok(vec![b]);
    }
    if let Some(c) = re!(r"(?i)^play (.+?) from your (hand|trash|deck|hand or trash|trash or hand|deck or trash)( rested)?$").captures(s) {
        let rested = c.get(3).is_some();
        let o = parse_obj(&c[1], Ctx::Source)?;
        let zones: Vec<&str> = match c[2].to_lowercase().as_str() {
            "hand" => vec!["hand"],
            "trash" => vec!["trash"],
            "deck" => vec!["deck"],
            "deck or trash" => vec!["deck", "trash"],
            _ => vec!["hand", "trash"],
        };
        // a card played from the deck is searched for: an "up to" pick of your own hidden deck (the deck is then shuffled by
        // the text that follows)
        if zones.contains(&"deck") && !matches!(o.count, Count::UpTo(_)) {
            return needs("play-variant");
        }
        if let Some(k) = &o.kind {
            if k == "event" || k == "leader" {
                return needs("play-event-or-leader-by-effect");
            }
        }
        if let Some(ks) = o.filter.get("kinds").and_then(|v| v.as_array()) {
            if ks.iter().any(|k| k == "event" || k == "leader") {
                return needs("play-event-or-leader-by-effect");
            }
        }
        let mut b = block("play");
        let mut o = o;
        if o.kind.is_none() && !o.filter.contains_key("kinds") {
            // "play ... card": a Character or a Stage (rules 3-7-3, 3-8-3: those are played; an Event is activated, 8-5-2)
            o.filter.insert("kinds".into(), json!(["character", "stage"]));
        }
        b.insert("cost".into(), json!({"free": true}));
        if o.distinct && o.total.is_some() && matches!(o.count, Count::UpTo(2..=8)) {
            b.insert("together".into(), json!(true));
        }
        b.insert("filter".into(), o.source_filter(&zones));
        if rested {
            b.insert("rested".into(), json!(true));
        }
        return Ok(vec![with_pick(b, &o)?]);
    }
    if let Some(c) = re!(r"(?i)^add (.+?) from your trash to your hand$").captures(s) {
        let o = parse_obj(&c[1], Ctx::Source)?;
        let mut b = block("move");
        b.insert("filter".into(), o.source_filter(&["trash"]));
        b.insert("to".into(), json!("hand"));
        return Ok(vec![with_pick(b, &o)?]);
    }
    // "return up to 1 Character ... to the owner's hand or the bottom of their deck": one card, the player's choice of where
    if let Some(c) = re!(r"(?i)^return (up to \d+ .+?) to the owner's hand or the bottom of (?:their|the owner's) deck$").captures(s) {
        let a = strict(&format!("return {} to the owner's hand", &c[1]), cx)?;
        let b = strict(&format!("place {} at the bottom of the owner's deck", &c[1]), cx)?;
        return Ok(vec![json!({"block": "choose", "options": [a, b]})]);
    }
    if let Some(c) = re!(r"(?i)^return (up to \d+ .+?) to the bottom of the owner's deck$").captures(s) {
        return strict(&format!("place {} at the bottom of the owner's deck", &c[1]), cx);
    }
    if let Some(c) = re!(r"(?i)^your opponent chooses (.+?) and returns?(?: (?:it|them|that card|those cards))? to the owner's hand$").captures(s) {
        let object = board_obj(&c[1].replace(" of their ", " of your opponent's "), &["character", "stage"], "return-leader")?;
        let mut action = block("move");
        action.insert("filter".into(), object.board_filter());
        action.insert("to".into(), json!("hand"));
        let mut action = with_pick(action, &object)?;
        action["chooser"] = json!("opponent");
        return Ok(vec![action]);
    }
    if let Some(c) = re!(r"(?i)^return (.+?) to (?:the owner's|your) hand$").captures(s) {
        let o = board_obj(&c[1], &["character", "stage"], "return-leader")?;
        if let Some(r) = &o.self_ref {
            // "return this Character to the owner's hand": the effect's own card leaves the field (a Leader cannot, rule 3-6-3)
            if r != "character" && r != "stage" {
                return needs("move-self-to-hand");
            }
            return Ok(vec![json!({"block": "move", "target": "self", "to": "hand"})]);
        }
        let mut b = block("move");
        b.insert("filter".into(), o.board_filter());
        b.insert("to".into(), json!("hand"));
        return Ok(vec![with_pick(b, &o)?]);
    }
    // several cards of the field placed at the bottom of their owners' decks "in any order": each owner orders theirs (rules 3-1-7,
    // 3-1-8: the other player cannot see the order)
    if let Some(c) = re!(r"(?i)^place ((?:up to \d+|all) .+?) at the bottom of (?:the owner's|your) deck in any order(?: of the owner's choosing)?$").captures(s) {
        let o = board_obj(&c[1], &["character", "stage"], "place-leader")?;
        if o.self_ref.is_some() || o.filter.contains_key("either") {
            return needs("place-variant");
        }
        let mut b = block("move");
        b.insert("filter".into(), o.board_filter());
        b.insert("to".into(), json!("deck"));
        if o.count == Count::All || o.max_picks() >= 2 {
            b.insert("order".into(), json!(true));
        }
        return Ok(vec![with_pick(b, &o)?]);
    }
    // the opponent places cards of their trash (an open area) at the bottom of their deck and orders them (3-1-7, 3-1-8)
    if let Some(c) = re!(r"(?i)^your opponent places (\d+) (cards?|events?|characters?(?: cards?)?) from their trash at the bottom of their deck in any order$").captures(s) {
        let k = n(&c[1]);
        if !(1..=8).contains(&k) {
            return needs("pick-more-than-8");
        }
        let mut f = json!({"side": "opponent", "zone": "trash"});
        let w = c[2].to_lowercase();
        if w.starts_with("event") {
            f["kind"] = json!("event");
        } else if w.starts_with("character") {
            f["kind"] = json!("character");
        }
        let mut b = json!({"block": "move", "filter": f, "chooser": "opponent", "pick": {"min": k, "max": k}, "to": "deck"});
        if k >= 2 {
            b["order"] = json!(true);
        }
        return Ok(vec![b]);
    }
    if let Some(c) = re!(r"(?i)^place (.+?) at the (bottom|top) of (?:the owner's|your) deck$").captures(s) {
        let o = board_obj(&c[1], &["character", "stage"], "place-leader")?;
        if let Some(r) = &o.self_ref {
            if r != "character" && r != "stage" {
                return needs("move-self-to-deck");
            }
            let mut b = json!({"block": "move", "target": "self", "to": "deck"});
            if c[2].eq_ignore_ascii_case("top") {
                b["top"] = json!(true);
            }
            return Ok(vec![b]);
        }
        let mut b = block("move");
        b.insert("filter".into(), o.board_filter());
        b.insert("to".into(), json!("deck"));
        if c[2].eq_ignore_ascii_case("top") {
            b.insert("top".into(), json!(true));
        } else if o.count == Count::All {
            b.insert("order".into(), json!(true));
        }
        return Ok(vec![with_pick(b, &o)?]);
    }
    // ---- Life
    // rule 3-10-2: the top card unless the text says otherwise; a move by effect, so no [Trigger] question (4-6-3, 10-1-5)
    if let Some(c) = re!(r"(?i)^(you may )?(add|trash) (up to )?(\d+) cards? from the (top|bottom) of (your|your opponent's) life cards(?: to (?:your|the owner's) hand)?$").captures(s) {
        let to_hand = c[2].eq_ignore_ascii_case("add");
        let theirs = c[6].to_lowercase().contains("opponent");
        if to_hand != s.to_lowercase().contains("hand") || (c.get(1).is_some() && (c.get(3).is_some() || n(&c[4]) != 1)) {
            return needs(if to_hand { "life-to-hand" } else { "life-to-trash" });
        }
        let mut b = json!({"block": "take-life", "count": n(&c[4]), "to": if to_hand { "hand" } else { "trash" }});
        if c[5].eq_ignore_ascii_case("bottom") {
            b["from"] = json!("bottom");
        }
        if theirs {
            b["who"] = json!("opponent");
        }
        // "you may add 1" in the middle of an effect: 0 or 1, the same as "up to 1"
        if c.get(3).is_some() || c.get(1).is_some() {
            b["up_to"] = json!(true);
        }
        return Ok(vec![b]);
    }
    if let Some(c) = re!(r"(?i)^trash (up to )?(\d+) of your opponent's cards? from the (top|bottom) of their life cards$").captures(s) {
        return strict(&format!("trash {}{} cards from the {} of your opponent's life cards", c.get(1).map_or("", |prefix| prefix.as_str()), &c[2], &c[3]), cx);
    }
    // "add 1 card from the top or bottom of your Life cards to your hand": the player chooses the end (rule 3-10-2: unless the text
    // says otherwise, the top)
    if re!(r"(?i)^add 1 card from the top or bottom of your life cards to your hand$").is_match(s) {
        return Ok(vec![json!({"block": "choose", "options": [[{"block": "take-life", "count": 1, "to": "hand"}], [{"block": "take-life", "count": 1, "from": "bottom", "to": "hand"}]]})]);
    }
    if let Some(c) = re!(r"(?i)^trash (up to )?(\d+) of your opponent's life cards$").captures(s) {
        let mut b = json!({"block": "take-life", "count": n(&c[2]), "to": "trash", "who": "opponent"});
        if c.get(1).is_some() {
            b["up_to"] = json!(true);
        }
        return Ok(vec![b]);
    }
    if let Some(c) = re!(r"(?i)^your opponent adds (\d+) cards? from the top of their life cards to their hand$").captures(s) {
        return Ok(vec![json!({"block": "take-life", "count": n(&c[1]), "to": "hand", "who": "opponent"})]);
    }
    if let Some(c) = re!(r"(?i)^reveal (up to 1 .+?) from your hand$").captures(s) {
        let o = parse_obj(&c[1], Ctx::Source)?;
        return Ok(vec![with_pick(json!({"block": "reveal", "filter": o.source_filter(&["hand"])}).as_object().unwrap().clone(), &o)?]);
    }
    // Explicitly reveal the selected hand card, then put it into Life face down (rules 11-2-1 and 3-10-2).
    if let Some(c) = re!(r"(?i)^reveal (up to 1 .+?) from your hand and add it to the top of your life cards face-down$").captures(s) {
        let o = parse_obj(&c[1], Ctx::Source)?;
        return Ok(vec![with_pick(json!({"block": "move", "to": "life", "top": true, "reveal": true,
            "filter": o.source_filter(&["hand"])}).as_object().unwrap().clone(), &o)?]);
    }
    // a card of your hand to the top of your Life (face down)
    if let Some(c) = re!(r"(?i)^add (up to \d+ .+?) from your hand to the top of your life cards$").captures(s) {
        let o = parse_obj(&c[1], Ctx::Source)?;
        if o.self_ref.is_some() || !matches!(o.count, Count::UpTo(_)) {
            return needs("hand-to-life");
        }
        let mut b = block("move");
        b.insert("filter".into(), o.source_filter(&["hand"]));
        b.insert("to".into(), json!("life"));
        b.insert("top".into(), json!(true));
        return Ok(vec![with_pick(b, &o)?]);
    }
    // Life cards turned face up or down, or trashed while face up (rule 3-10-2-1: a face-up Life card is an open card)
    if let Some(c) = re!(r"(?i)^turn all of your life cards face-(up|down)$").captures(s) {
        return Ok(vec![json!({"block": "turn-face", "face_up": c[1].eq_ignore_ascii_case("up"), "filter": {"side": "self", "zone": "life"}, "chooser": "all"})]);
    }
    if re!(r"(?i)^trash all (?:of )?your face-up life cards$").is_match(s) {
        return Ok(vec![json!({"block": "move", "filter": {"side": "self", "zone": "life", "face_up": true}, "chooser": "all", "to": "trash"})]);
    }
    // a card of the field, the hand or the trash to the top or bottom of Life, face up or face down
    if let Some(c) = re!(r"(?i)^(?:add|place) (up to \d+ .+?)(?: from your (hand or trash|hand|trash))? (?:to|at) the (top or bottom|top|bottom) of (your|your opponent's|their|the owner's) life cards face-(up|down)$").captures(s) {
        let up = c[5].eq_ignore_ascii_case("up");
        let whose = c[4].to_lowercase();
        let filter = match c.get(2).map(|m| m.as_str().to_lowercase()) {
            Some(zone) => {
                // only your own Life (the card is yours)
                let o = parse_obj(&c[1], Ctx::Source)?;
                if o.self_ref.is_some() || whose != "your" || !matches!(o.count, Count::UpTo(_)) {
                    return needs("life-face-up-down");
                }
                if face_down_hidden_move(up, &zone) || (!up && zone == "hand or trash") {
                    // a hidden card placed face down in Life: whether it is shown as it moves is open (question 47)
                    return needs("hand-to-life");
                }
                let zones: Vec<&str> = if zone == "hand or trash" { vec!["hand", "trash"] } else { vec![zone.as_str()] };
                (o.source_filter(&zones), o)
            }
            None => {
                let o = board_obj(&c[1], &["character"], "life-face-up-down")?;
                if o.self_ref.is_some() {
                    return needs("life-face-up-down");
                }
                // each card goes to its owner's Life: the text must name that owner
                let ok = match whose.as_str() {
                    "your" => o.side == Side::Mine,
                    "your opponent's" | "their" => o.side == Side::Opp,
                    _ => true,
                };
                if !ok {
                    return needs("life-face-up-down");
                }
                (o.board_filter(), o)
            }
        };
        let (filter, o) = filter;
        let mv = |top: bool| -> R<Value> {
            let mut b = block("move");
            b.insert("filter".into(), filter.clone());
            b.insert("to".into(), json!("life"));
            if top {
                b.insert("top".into(), json!(true));
            }
            if up {
                b.insert("face_up".into(), json!(true));
            }
            with_pick(b, &o)
        };
        return Ok(match c[3].to_lowercase().as_str() {
            "top" => vec![mv(true)?],
            "bottom" => vec![mv(false)?],
            // the same player chooses the end and the card; every combination is offered either way
            _ => vec![json!({"block": "choose", "options": [[mv(true)?], [mv(false)?]]})],
        });
    }
    if let Some(c) = re!(r"(?i)^add (up to )?(\d+) cards? from the top of your deck to the top of your life cards$").captures(s) {
        let mut b = json!({"block": "add-to-damage", "from": "deck", "count": n(&c[2])});
        // rule 4-8-1: the player chooses 0 to N
        if c.get(1).is_some() {
            b["up_to"] = json!(true);
        }
        return Ok(vec![b]);
    }
    Err(Fail::NoMatch)
}

/// The status a protection phrase names ("ko'd by effects", "rested", ...).
pub fn protection_flag(what: &str) -> Option<&'static str> {
    Some(match what.to_lowercase().as_str() {
        "ko'd by effects" => "cannot-be-koed-by-effects",
        "ko'd by your opponent's effects" => "cannot-be-koed-by-opponent-effects",
        "ko'd in battle" => "cannot-be-koed-in-battle",
        "removed from the field by your opponent's effects" => "cannot-be-removed-by-opponent-effects",
        "rested" => "cannot-be-rested",
        "rested by your opponent's effects" => "cannot-be-rested-by-opponent-effects",
        _ => return None,
    })
}

/// A card of a hidden zone (the hand) placed face down in Life.
fn face_down_hidden_move(up: bool, zone: &str) -> bool {
    !up && zone == "hand"
}

fn add_don(count: i64, rested: bool, up_to: bool, who: &str) -> Value {
    let mut b = json!({"block": "add-resources", "count": count});
    if rested {
        b["rested"] = json!(true);
    }
    if up_to {
        b["up_to"] = json!(true);
    }
    if who != "self" {
        b["who"] = json!(who);
    }
    b
}

fn give_self(count: i64, what: &str) -> Value {
    give_don(count, json!({"side": "self", "zone": what, "only_source": true}))
}

fn give_don(count: i64, filter: Value) -> Value {
    json!({"block": "give-resource", "count": count, "up_to": true, "filter": filter, "chooser": "self", "pick": {"min": 1, "max": 1}})
}

fn bonus(target: &str, amount: i64, stat: &str, dur: Option<&str>) -> R<Vec<Value>> {
    let Some(duration) = duration_or_default(dur) else { return needs("duration-unspecified") };
    let o = board_obj(target, &["character", "leader"], "bonus-on-stage")?;
    if let Some(r) = &o.self_ref {
        if r == "stage" {
            return needs("bonus-on-stage");
        }
        let mut b = json!({"block": "bonus", "stat": stat, "amount": amount, "target": "self"});
        if duration != "end-of-turn" {
            b["duration"] = json!(duration);
        }
        return Ok(vec![b]);
    }
    if o.max_picks() > 8 && o.count != Count::All {
        return needs("pick-more-than-8");
    }
    let mut b = block("bonus");
    b.insert("stat".into(), json!(stat));
    b.insert("amount".into(), json!(amount));
    b.insert("target".into(), json!("chosen"));
    if duration != "end-of-turn" {
        b.insert("duration".into(), json!(duration));
    }
    b.insert("filter".into(), o.board_filter());
    Ok(vec![with_pick(b, &o)?])
}

fn grant(target: &str, flag: &str, dur: Option<&str>) -> R<Vec<Value>> {
    let Some(duration) = duration_or_default(dur) else { return needs("duration-unspecified") };
    let o = board_obj(target, &["character", "leader"], "grant-on-stage")?;
    if let Some(r) = &o.self_ref {
        if r == "stage" {
            return needs("grant-on-stage");
        }
        let mut b = json!({"block": "grant-flag", "flag": flag, "target": "self"});
        if duration != "end-of-turn" {
            b["duration"] = json!(duration);
        }
        return Ok(vec![b]);
    }
    // "up to 2 of ...": one pick at a time; a unit that already has the status (for at least as long) is not offered again, so no
    // unit is picked twice
    if o.max_picks() > 8 && o.count != Count::All {
        return needs("pick-more-than-8");
    }
    let mut b = block("grant-flag");
    b.insert("flag".into(), json!(flag));
    b.insert("target".into(), json!("chosen"));
    if duration != "end-of-turn" {
        b.insert("duration".into(), json!(duration));
    }
    b.insert("filter".into(), o.board_filter());
    Ok(vec![with_pick(b, &o)?])
}

/// Features the engine lacks, recognised by their words, for a clause no pattern fits.
pub fn classify(s: &str) -> Option<&'static str> {
    const TABLE: &[(&str, &str)] = &[
        (r"(?i)can also attack", "attack-active-characters"),
        (r"(?i)can attack characters on the turn", "rush-character"),
        (r"(?i)cannot be removed from the field", "cannot-be-removed-by-effects"),
        (r"(?i)cannot be ko'd", "ko-immunity-variant"),
        (r"(?i)cannot activate \[blocker\]", "opponent-cannot-block-this-turn"),
        (r"(?i)cannot activate (?:an? |the )\[blocker\]", "blocker-restriction-by-stat"),
        (r"(?i)^activate (?:up to \d+ |the \[main\] effect of up to \d+ )", "activate-event-by-effect"),
        (r"(?i)are negated|negates?\b", "negate-effect"),
        (r"(?i)\bswap\b|exchange", "swap-effect"),
        (r"(?i)^turn .*face-(up|down)|face-(up|down)", "life-face-up-down"),
        (r"(?i)your opponent (places|trashes|returns|reveals|chooses)|from your opponent's hand|opponent's hand", "opponent-hand-manipulation"),
        (r"(?i)^under the rules of this game", "deck-rule-effect"),
        (r"(?i)^(\[[^\]]+\] )*(when|whenever) .*attack deals damage", "trigger-on-damage-to-life"),
        (r"(?i)^(\[[^\]]+\] )*(when|whenever) .*activates", "trigger-on-opponent-activation"),
        (r"(?i)^(\[[^\]]+\] )*(when|whenever) .*(trashed|removed|returned|added|placed|drawn)", "trigger-on-card-moved"),
        (r"(?i)^(\[[^\]]+\] )*(when|whenever) .*(battles|rested|active|set)", "trigger-on-battle-or-rest-change"),
        (r"(?i)^(when|whenever) ", "untagged-trigger-timing"),
        (r"(?i)\bor (rest|ko|give|draw|add|place|return|play)\b", "modal-choice-inline"),
        (r"(?i)\binstead\b|\bwould be (removed|k\.?o|trashed|rested|returned)|\bwould (leave|be)\b", "replacement-effect"),
        (r"(?i)\bnegate\b", "negate-effect"),
        (r"(?i)^choose one|chooses one|^•|^- ", "modal-choice"),
        (r"(?i)\bif you do\b|\bif that card\b|\bif the (revealed|selected|chosen)\b|\bif it is\b", "if-you-do"),
        (r"(?i)^(then, )?if ", "mid-effect-condition"),
        (r"(?i)will not become active|cannot be set as active|refresh phase", "refresh-lock"),
        (r"(?i)cannot be rested", "cannot-be-rested"),
        (r"(?i)at the end of (this|your|the) turn|until the end of your opponent's|until the start of|next turn|end phase", "delayed-or-long-duration"),
        (r"(?i)set the power|base power becomes|power of .* to \d+|base cost becomes|set .* cost", "set-stat-to-value"),
        (r"(?i)select ", "select-then-refer"),
        (r"(?i)\bfor every\b|\bfor each\b|\bequal to the number\b|\bthe number of\b|additional \+", "scaled-amount"),
        (r"(?i)cannot (play|add|set|be played|draw|attack|use)", "restriction-effect"),
        (r"(?i)reveal", "reveal-card"),
        (r"(?i)life cards? to your hand|life cards? to the owner's hand", "life-to-hand"),
        (r"(?i)to the top of your life|top or bottom of your life", "hand-to-life"),
        (r"(?i)trash .*life cards?|life cards? .*trash", "life-to-trash"),
        (r"(?i)look at .*life cards?", "look-at-life"),
        (r"(?i)\blife cards?\b", "life-manipulation"),
        (r"(?i)look at", "look-top-variant"),
        (r"(?i)shuffle", "shuffle-deck"),
        (r"(?i)don!!", "don-manipulation"),
        (r"(?i)add this card|add it to your hand|add that card", "move-self-to-hand"),
        (r"(?i)^trash this|^trash it\b", "trash-self"),
        (r"(?i)trash .*from the top of your", "trash-from-deck-top"),
        (r"(?i)\bplay\b", "play-variant"),
        (r"(?i)\bplace\b", "place-variant"),
        (r"(?i)\breturn\b", "return-variant"),
        (r"(?i)\bactivate\b", "activate-other-effect"),
        (r"(?i)\bgains?\b|\bgive\b", "stat-or-keyword-variant"),
    ];
    for (p, f) in TABLE {
        if regex::Regex::new(p).unwrap().is_match(s) {
            return Some(f);
        }
    }
    None
}

/// A clause or a chain of clauses joined by "and" or ", then". With `fallback`, a clause no pattern fits is named by
/// `classify` (or reported unparsed).
pub fn parse_clauses(s: &str, cx: &Cx, fallback: bool) -> R<Vec<Value>> {
    let s = s.trim().trim_end_matches('.').trim();
    // a whole-clause reading whose subject the grammar does not know ("Draw 1 card and this Character gains ...") may still be a
    // chain of two clauses: the chains are tried, and the first error is kept if none reads
    let whole = match strict(s, cx) {
        Ok(v) => return Ok(v),
        Err(Fail::NoMatch) => None,
        Err(e @ Fail::Unparsed(_)) => Some(e),
        Err(e) => return Err(e),
    };
    // chains
    let mut first_needs: Option<Fail> = None;
    // "X and Y at the end of this turn": whether the time belongs to both is not read (the split would keep only Y for later)
    let kept_tail = re!(r"(?i)at the end of this turn$").is_match(s);
    for sep in [", then ", " and ", ", ", ". "] {
        if kept_tail && (sep == " and " || sep == ", ") {
            continue;
        }
        for (i, _) in s.match_indices(sep) {
            let (l, r) = (s[..i].trim_end_matches(','), &s[i + sep.len()..]);
            let (a, b) = (parse_clauses(l, cx, false), parse_clauses(r.trim_start_matches("then ").trim(), cx, false));
            match (a, b) {
                (Ok(mut a), Ok(b)) => {
                    a.extend(b);
                    return Ok(a);
                }
                (Err(Fail::Needs(f)), Ok(_)) | (Ok(_), Err(Fail::Needs(f))) | (Err(Fail::Needs(f)), Err(Fail::Needs(_))) => {
                    first_needs.get_or_insert(Fail::Needs(f));
                }
                _ => {}
            }
        }
    }
    if let Some(f) = first_needs {
        return Err(f);
    }
    if let Some(e) = whole {
        return Err(e);
    }
    if !fallback {
        return Err(Fail::NoMatch);
    }
    match classify(s) {
        Some(f) => needs(f),
        None => unparsed(s),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok(s: &str) -> Vec<Value> {
        parse_clauses(s, &Cx::default(), true).unwrap()
    }

    #[test]
    fn ko_with_cost() {
        let v = ok("KO up to 1 of your opponent's Characters with a cost of 3 or less.");
        assert_eq!(v[0]["block"], "remove");
        assert_eq!(v[0]["pick"], json!({"min": 0, "max": 1}));
        assert_eq!(v[0]["filter"]["stats"][0]["value"], 3);
    }

    #[test]
    fn lasting_durations_lengthen_statuses_and_bonuses_only() {
        // rules 6-2-1, 6-6-1-2: the duration is read off the end of the clause
        let v = ok("Up to 1 of your opponent's Characters with a cost of 5 or less cannot attack until the start of your next turn.");
        assert_eq!((v[0]["flag"].as_str(), v[0]["duration"].as_str()), (Some("cannot-attack"), Some("until-your-next-turn")));
        let v = ok("Your Leader gains +2000 power until the end of your opponent's next End Phase");
        assert_eq!(v[0]["duration"], "end-phase-of-opponent-turn");
        let v = ok("Up to 1 of your Characters gains +1 cost until the end of your opponent's next turn");
        assert_eq!((v[0]["stat"].as_str(), v[0]["duration"].as_str()), (Some("cost"), Some("end-phase-of-opponent-turn")));
        let v = ok("This Character gains [Blocker] and +2000 power until the end of your opponent's next End Phase");
        assert_eq!(v.len(), 2);
        assert!(v.iter().all(|b| b["duration"] == "end-phase-of-opponent-turn" && b["target"] == "self"));
        let v = ok("Up to 1 of your Leader gains +2000 power until the end of your next turn");
        assert_eq!(v[0]["duration"], "end-phase-of-your-next-turn");
        assert_eq!(ok("Your Leader gains +2000 power until the end of this turn")[0]["duration"], "end-phase");
        // a chosen card that gains a keyword and a bonus: the bonus goes to "that card"
        let v = ok("Up to 1 of your Characters gains [Blocker] and +1000 power during this turn");
        assert_eq!((v[0]["target"].as_str(), v[1]["target"].as_str()), (Some("chosen"), Some("that-card")));
    }

    #[test]
    fn a_refresh_lock_is_a_status_used_up_by_the_owners_next_refresh() {
        // rule 6-2-4
        let v = ok("Up to 2 of your opponent's rested Characters with a cost of 5 or less will not become active in your opponent's next Refresh Phase");
        assert_eq!((v[0]["flag"].as_str(), v[0]["duration"].as_str()), (Some("stays-rested"), Some("owner-next-refresh")));
        assert_eq!(v[0]["pick"]["max"], 2);
        assert_eq!(v[0]["filter"]["rested"], true);
        let v = ok("This Character will not become active in your next Refresh Phase");
        assert_eq!(v[0]["target"], "self");
        // the opponent's refresh never sets your card active: such a text is not read
        assert!(parse_clauses("This Character will not become active in your opponent's next Refresh Phase", &Cx::default(), true).is_err());
    }

    #[test]
    fn cards_go_to_life_face_up_and_life_cards_turn() {
        // rules 3-10-2, 3-10-2-1
        let v = ok("Add up to 1 of your opponent's Characters with a cost of 3 or less to the top or bottom of your opponent's Life cards face-up");
        assert_eq!(v[0]["block"], "choose");
        assert_eq!(v[0]["options"][0][0]["top"], true);
        assert_eq!(v[0]["options"][1][0]["face_up"], true);
        let v = ok("Add up to 1 {Crew} type Character card from your hand to the top of your Life cards face-up");
        assert_eq!((v[0]["filter"]["zone"].as_str(), v[0]["to"].as_str(), v[0]["face_up"].as_bool()), (Some("hand"), Some("life"), Some(true)));
        // a hand card placed face down: whether it is shown as it moves is open (question 47)
        assert!(parse_clauses("Add up to 1 Character card from your hand to the top of your Life cards face-down", &Cx::default(), true).is_err());
        // the text must name the owner's Life
        assert!(parse_clauses("Add up to 1 of your opponent's Characters to the top of your Life cards face-up", &Cx::default(), true).is_err());
        let v = ok("Turn all of your Life cards face-down");
        assert_eq!((v[0]["block"].as_str(), v[0]["face_up"].as_bool()), (Some("turn-face"), Some(false)));
        let v = ok("Trash all your face-up Life cards");
        assert_eq!(v[0]["filter"]["face_up"], true);
    }

    #[test]
    fn rules_on_a_player_for_the_turn() {
        // rule 8-1-4-2: a rule for the turn, also for cards that come later
        let v = ok("You cannot play Character cards with a base cost of 5 or more during this turn");
        assert_eq!(v[0]["block"], "player-rule");
        assert_eq!(v[0]["filter"]["kind"], "character");
        assert_eq!(v[0]["filter"]["base_stats"][0]["value"], 5);
        let v = ok("You cannot play Character cards during this turn");
        assert_eq!(v[0], json!({"block": "player-rule", "rule": "no-play", "filter": {"kind": "character"}}));
        let v = ok("Your opponent cannot activate [Blocker] during this turn");
        assert_eq!(v[0], json!({"block": "player-rule", "rule": "no-block", "who": "opponent"}));
        let v = ok("Up to 1 of your opponent's Characters with a base cost of 4 or less cannot activate [Blocker] during this turn");
        assert_eq!(v[0]["flag"], "cannot-block");
        // a group read by current power is fixed when the effect resolves (questions 37 and 48)
        assert_eq!(ok("All of your opponent's Characters with 2000 power or less cannot activate [Blocker] during this turn")[0]["chooser"], "all");
        // the player's activation is read at the Block Step (question 37)
        let v = ok("Your opponent cannot activate a [Blocker] Character that has 2000 or less power during this battle");
        assert_eq!((v[0]["rule"].as_str(), v[0]["duration"].as_str()), (Some("no-block"), Some("until-end-of-battle")));
    }

    #[test]
    fn base_power_set_for_a_while() {
        // rules 4-9-2, 4-9-2-1
        let v = ok("Your Leader's base power becomes 7000 until the end of your opponent's next End Phase");
        assert_eq!((v[0]["block"].as_str(), v[0]["value"].as_i64(), v[0]["duration"].as_str()), (Some("set-base"), Some(7000), Some("end-phase-of-opponent-turn")));
        let v = ok("Your Leader and this Character's base power becomes 7000 during this turn");
        assert_eq!((v.len(), v[1]["target"].as_str()), (2, Some("self")));
        // a base power copied from another card: read when the effect resolves
        assert_eq!(ok("This Character's base power becomes the same as your opponent's Leader's power during this turn")[0]["copy"], "opponent-leader");
        // the attacker's power only where there is an opposing attack
        assert!(parse_clauses("This Character's base power becomes the same as the power of your opponent's attacking Leader or Character during this turn", &Cx::default(), true).is_err());
    }

    #[test]
    fn a_clause_kept_for_the_end_of_the_turn() {
        // rule 6-6-1-2
        assert_eq!(ok("set up to 2 of your DON!! cards as active at the end of this turn"), vec![json!({"block": "delayed", "actions": [{"block": "ready-resources", "count": 2, "up_to": true}]})]);
        assert_eq!(ok("trash this Character at the end of this turn"), vec![json!({"block": "delayed", "actions": [{"block": "move", "target": "self", "to": "trash"}]})]);
        assert_eq!(ok("at the end of this turn, draw 1 card")[0]["actions"][0]["block"], "draw");
        let v = ok("place the 1 Character played by this effect at the bottom of the owner's deck at the end of this turn");
        assert_eq!(v[0]["actions"][0], json!({"block": "move", "target": "that-card", "to": "deck"}));
        let v = ok("trash 1 of your {Crew} type Characters at the end of this turn");
        assert_eq!(v[0]["actions"][0]["pick"], json!({"min": 1, "max": 1}));
        // two verbs: whether the time belongs to both is not read
        assert_eq!(ok("add up to 1 DON!! card from your DON!! deck and set it as active at the end of this turn")[0]["block"], "delayed");
        assert!(parse_clauses("draw 1 card and trash 1 card from your hand at the end of this turn", &Cx::default(), true).is_err());
    }

    #[test]
    fn arranging_the_life_cards() {
        assert_eq!(ok("Look at all of your Life cards and place them back in your Life area in any order"), vec![json!({"block": "arrange-life"})]);
        assert_eq!(ok("look at all your Life cards; place 1 card at the top of your deck and place the rest back in your Life area in any order")[0]["to_deck"], 1);
        assert_eq!(ok("Look at all of your opponent's Life cards and place them back in their Life area in any order")[0]["whose"], "opponent");
    }

    #[test]
    fn looking_at_a_life_card() {
        let v = ok("Look at up to 1 card from the top of your or your opponent's Life cards, and place it at the top or bottom of the Life cards");
        assert_eq!(v, vec![json!({"block": "look-life", "whose": "either"})]);
    }

    #[test]
    fn negated_effects() {
        // rule 8-2
        let v = ok("Negate the effect of up to 1 of your opponent's Characters during this turn");
        assert_eq!((v[0]["flag"].as_str(), v[0]["pick"]["max"].as_i64()), (Some("effects-negated"), Some(1)));
        let v = ok("Negate the effect of up to 1 of your opponent's Characters with a cost of 3 or less during this turn, and return it to the owner's hand");
        assert_eq!(v[1], json!({"block": "move", "target": "that-card", "to": "hand"}));
        let v = ok("Negate the effects of your opponent's Leader and all of their Characters during this turn");
        assert_eq!(v[0]["chooser"], "all");
        assert_eq!(ok("Negate the effect of up to 1 of each of your opponent's Leader and Character cards during this turn").len(), 2);
        let v = ok("Negate the effect of up to 1 of your opponent's Leader or Character cards and give that card -2000 power during this turn");
        assert_eq!(v[1]["target"], "that-card");
        assert!(parse_clauses("Your opponent's [On Play] effects are negated", &Cx::default(), true).is_err());
    }

    #[test]
    fn a_replacement_rule_for_the_turn() {
        // rule 8-1-3-4
        let v = ok("If any of your Characters would be KO'd in battle during this turn, you may trash 1 card from your hand instead");
        assert_eq!(v[0], json!({"block": "player-rule", "rule": "replace", "instead_of": "instead-of-ko-in-battle", "filter": {"kind": "character"}, "discard": 1, "snapshot": true}));
    }

    #[test]
    fn chains_split_on_and() {
        let v = ok("Draw 2 cards and trash 1 card from your hand");
        assert_eq!(v.len(), 2);
        assert_eq!(v[1], json!({"block": "discard", "count": 1}));
    }

    #[test]
    fn power_and_keywords() {
        let v = ok("this Character gains +1000 power during this turn");
        assert_eq!(v[0]["target"], "self");
        let v = ok("up to 1 of your opponent's Characters gets -2000 power during this turn");
        assert_eq!(v[0]["amount"], -2000);
        // open question 51 (provisional): no duration named means while the card stays on the field
        assert_eq!(ok("this Character gains [Rush]")[0]["duration"], "while-on-field");
        let v = ok("this Character gains [Rush] during this turn");
        assert_eq!(v[0]["flag"], "rush");
    }

    #[test]
    fn several_power_targets_are_picked_one_by_one() {
        // each picked once (the engine remembers the picks)
        assert_eq!(ok("give up to 2 of your opponent's Characters -1000 power during this turn")[0]["pick"], json!({"min": 0, "max": 2}));
    }

    #[test]
    fn don_deck_deck_top_life_and_play_rested_blocks() {
        assert_eq!(ok("add up to 1 DON!! card from your DON!! deck and rest it"), vec![json!({"block": "add-resources", "count": 1, "rested": true, "up_to": true})]);
        assert_eq!(ok("add up to 2 DON!! cards as active from your DON!! deck"), vec![json!({"block": "add-resources", "count": 2, "up_to": true})]);
        assert_eq!(ok("add 1 DON!! card from your DON!! deck and set it as active"), vec![json!({"block": "add-resources", "count": 1})]);
        assert_eq!(ok("your opponent may add 1 DON!! card from their DON!! deck and set it as active"), vec![json!({"block": "add-resources", "count": 1, "up_to": true, "who": "opponent"})]);
        let v = ok("add up to 1 DON!! card from your DON!! deck and set it as active, and add up to 1 additional DON!! card and rest it");
        assert_eq!(v.len(), 2);
        assert_eq!(v[1]["rested"], true);
        assert_eq!(ok("trash 2 cards from the top of your deck"), vec![json!({"block": "mill", "count": 2})]);
        assert_eq!(ok("you may trash 1 card from the top of your deck"), vec![json!({"block": "mill", "count": 1, "up_to": true})]);
        assert_eq!(ok("you may trash 2 cards from the top of your deck"), vec![json!({"block": "may", "actions": [{"block": "mill", "count": 2}]})]);
        assert_eq!(ok("add up to 1 card from the top of your deck to the top of your Life cards")[0]["up_to"], true);
        assert_eq!(ok("draw up to 2 cards"), vec![json!({"block": "draw", "count": 2, "up_to": true})]);
        assert_eq!(ok("shuffle your deck"), vec![json!({"block": "shuffle"})]);
        let v = ok("play up to 1 Character card with a cost of 3 or less from your trash rested");
        assert_eq!((v[0]["rested"].clone(), v[0]["filter"]["zone"].clone()), (json!(true), json!("trash")));
        assert_eq!(ok("play this Character card from your trash rested"), vec![json!({"block": "play", "source": "self", "rested": true})]);
        assert_eq!(ok("return this Character to the owner's hand"), vec![json!({"block": "move", "target": "self", "to": "hand"})]);
        let v = ok("trash up to 3 cards from your hand");
        assert_eq!((v[0]["to"].clone(), v[0]["pick"].clone()), (json!("trash"), json!({"min": 0, "max": 3})));
    }

    #[test]
    fn qa_op18_p4_r3_the_resource_cap_is_distinct_from_the_recipient_cap() {
        let optional = ok("give up to 3 of your Characters up to 2 rested DON!! cards each");
        let fixed = ok("give up to 3 of your Characters 2 rested DON!! cards each");
        assert_eq!(optional[0]["count"], 2);
        assert_eq!(optional[0]["pick"]["max"], 3);
        assert_eq!(optional[0]["up_to"], true);
        assert_eq!(fixed[0]["up_to"], false);
    }

    #[test]
    fn life_and_the_opponents_hand() {
        assert_eq!(ok("add 1 card from the top of your Life cards to your hand"), vec![json!({"block": "take-life", "count": 1, "to": "hand"})]);
        assert_eq!(ok("trash up to 1 card from the top of your opponent's Life cards"), vec![json!({"block": "take-life", "count": 1, "to": "trash", "who": "opponent", "up_to": true})]);
        let top = ok("trash up to 2 of your opponent's cards from the top of their Life cards");
        assert_eq!(top, vec![json!({"block": "take-life", "count": 2, "to": "trash", "who": "opponent", "up_to": true})]);
        let moved = ok("your opponent chooses 1 of their Character with a cost of 3 or less and returns it to the owner's hand");
        assert_eq!(moved[0]["chooser"], "opponent");
        assert_eq!(moved[0]["filter"]["side"], "opponent");
        assert_eq!(ok("you may add 1 card from the top of your Life cards to your hand")[0]["up_to"], true);
        assert_eq!(ok("add up to 1 card from the top of your opponent's Life cards to the owner's hand")[0]["who"], "opponent");
        let v = ok("add up to 1 card from your hand to the top of your Life cards");
        assert_eq!((v[0]["to"].clone(), v[0]["top"].clone()), (json!("life"), json!(true)));
        assert_eq!(ok("your opponent places 1 card from their hand at the bottom of their deck")[0]["chooser"], "opponent");
        assert_eq!(ok("your opponent places 2 cards from their hand at the bottom of their deck in any order")[0]["chooser"], "opponent");
        assert_eq!(ok("your opponent returns 1 of their active Characters to the owner's hand")[0]["filter"], json!({"side": "opponent", "zone": "character", "rested": false}));
    }

    #[test]
    fn hand_to_deck_and_don_unions() {
        assert_eq!(ok("place 1 card from your hand at the top of your deck")[0]["top"], true);
        assert_eq!(ok("place 1 card from your hand at the top or bottom of your deck")[0]["block"], "choose");
        assert_eq!(ok("place 2 cards from your hand at the bottom of your deck in any order")[0]["private"], true);
        let v = ok("rest up to 1 of your opponent's DON!! cards or Characters with a cost of 4 or less");
        assert_eq!(v[0]["filter"], json!({"side": "opponent", "either": [{"zone": "cost-area"}, {"zone": "character", "stats": [{"stat": "cost", "op": "<=", "value": 4}]}]}));
        assert_eq!(ok("rest up to a total of 2 of your opponent's Characters or DON!! cards")[0]["pick"], json!({"min": 0, "max": 2}));
        assert_eq!(ok("give your Leader and 1 Character up to 2 rested DON!! cards each").len(), 2);
    }

    #[test]
    fn unknown_wording_is_unparsed_or_classified() {
        assert_eq!(parse_clauses("negate the effect of up to 1 thing", &Cx::default(), true).unwrap_err(), Fail::Needs("negate-effect".into()));
        assert!(matches!(parse_clauses("do a flip", &Cx::default(), true), Err(Fail::Unparsed(_))));
    }
}
