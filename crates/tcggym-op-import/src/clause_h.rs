//! sentence shapes for the engine pieces built last. `sentence` is tried by the sentence reader
//! of an effect before its other readings; it answers `Ok(None)` for anything it does not read. `extra` is tried first by
//! `clause::strict` for single clauses and answers `Err(NoMatch)` likewise.

use crate::clause::{parse_clauses, Cx};
use crate::obj::{parse_obj, Count, Ctx, Side};
use crate::text::re;
use crate::{needs, Fail, R};
use serde_json::{json, Value};

/// The most cards an "any number of" pick may take (the engine's limit; more than a deck holds of one kind in practice is never
/// reached by a hand or a field).
pub const ANY_NUMBER: i64 = 60;

/// Did an earlier block of the list count something for "the number" (a counting pick, also inside a `may`, or `set-number`)?
fn counting(actions: &[Value]) -> bool {
    actions.iter().any(|a| a["pick"]["count"] == true || a["block"] == "set-number" || (a["block"] == "may" && a["actions"].as_array().is_some_and(|v| counting(v))))
}

/// Mark the last picking block of the list as counting (`pick.count`): "trash up to 2 cards from your hand. Trash the same number
/// ...". Only a pick of cards that leave a zone of their owner's (a move or a K.O.) is counted.
fn mark_counting(actions: &mut [Value]) -> bool {
    let Some(a) = actions.last_mut() else { return false };
    if a["pick"]["count"] == true || a["block"] == "set-number" {
        return true;
    }
    if matches!(a["block"].as_str(), Some("move") | Some("remove")) && a["pick"].is_object() && a["chooser"] == "self" {
        a["pick"]["count"] = json!(true);
        return true;
    }
    false
}

/// One sentence of an effect, given the blocks of the sentences before it.
pub fn sentence(sent: &str, cx: &Cx, actions: &mut Vec<Value>) -> R<Option<Vec<Value>>> {
    let s = sent.trim().trim_end_matches('.');
    // ---- "(you may) trash / K.O. / rest / return any number of X": a pick of 0 or more (rule 4-8-1 reads "up to"; any number is
    // up to as many as there are) that remembers how many cards it acted on. "You may" adds nothing: picking none is declining.
    // "rest any number of your DON!! cards": active DON!! cards of the cost area, each picked (rule 4-4-2: a given card is neither)
    if re!(r"(?i)^(?:you may )?rest any number of your don!! cards$").is_match(s) {
        return Ok(Some(vec![json!({"block": "rest", "filter": {"side": "self", "zone": "cost-area", "rested": false}, "chooser": "self", "pick": {"min": 0, "max": ANY_NUMBER, "count": true}})]));
    }
    if let Some(c) = re!(r"(?i)^(?:you may )?(trash|ko|rest|return) any number of (.+)$").captures(s) {
        // "Characters on your field" are your Characters; "your X" is "of your X"
        let rest = re!(r"(?i)^characters on your field\b").replace(&c[2], "of your Characters").to_string();
        let rest = re!(r"(?i)^your\b").replace(&rest, "of your").to_string();
        let text = format!("{} up to 8 {rest}", &c[1]);
        let mut v = match parse_clauses(&text, cx, false) {
            Ok(v) => v,
            Err(Fail::NoMatch) => return Ok(None),
            Err(e) => return Err(e),
        };
        if v.len() != 1 || v[0]["pick"]["max"] != 8 || v[0]["pick"]["min"] != 0 || v[0]["chooser"] != "self" {
            return needs("pick-any-number");
        }
        let kind = v[0]["block"].as_str().unwrap_or("");
        if !matches!(kind, "move" | "remove" | "rest") {
            return needs("pick-any-number");
        }
        v[0]["pick"] = json!({"min": 0, "max": ANY_NUMBER, "count": true});
        return Ok(Some(v));
    }
    // ---- "<subject> gains +N power during this battle for every card trashed": a bonus scaled by the number an earlier pick counted
    // (fixed when given, rule 8-1-4-1)
    let every = re!(r"(?i)^(.+?) (?:for every|per) (?:(\d+) )?(?:cards? trashed|characters? ko'd|returned characters?|cards? placed at the bottom of your deck)$").captures(s).map(|c| (c[1].to_string(), c.get(2).map_or(1, |m| m.as_str().parse::<i64>().unwrap_or(1))));
    let every = every.or_else(|| re!(r"(?i)^for every don!! card rested this way, (.+)$").captures(s).map(|c| (c[1].to_string(), 1)));
    if let Some((rest, k)) = every {
        if !counting(actions) {
            return needs("scaled-amount");
        }
        let rest = re!(r"(?i)gains? an additional ").replace(&rest, "gains ").to_string();
        let mut v = parse_clauses(&rest, cx, true)?;
        if v.is_empty() || v.iter().any(|b| b["block"] != "bonus" || b.get("scale").is_some()) {
            return needs("scaled-amount");
        }
        for b in v.iter_mut() {
            b["scale"] = json!({"by": {"number": true}, "every": k});
        }
        return Ok(Some(v));
    }
    // ---- "Trash the same number of cards from the top of your deck as you did from your hand" / "trash the same number of cards
    // from your hand" / "draw cards equal to the number you returned to your deck": the number an earlier step counted
    if re!(r"(?i)^trash the same number of cards from the top of your deck as you did from your hand$").is_match(s) {
        if !mark_counting(actions) {
            return needs("scaled-amount");
        }
        return Ok(Some(vec![json!({"block": "mill", "amount": {"number": true}})]));
    }
    if re!(r"(?i)^trash the same number of cards from your hand$").is_match(s) {
        if !counting(actions) {
            return needs("scaled-amount");
        }
        return Ok(Some(vec![json!({"block": "discard", "amount": {"number": true}})]));
    }
    if re!(r"(?i)^draw cards equal to the number (?:you returned to your deck|of cards trashed)$").is_match(s) {
        if !counting(actions) {
            return needs("scaled-amount");
        }
        return Ok(Some(vec![json!({"block": "draw", "amount": {"number": true}})]));
    }
    // ---- "You may add up to 1 card ..." opening the effect: an "up to" count already lets the player do nothing (rule 4-8-1)
    if actions.is_empty() {
        if let Some(c) = re!(r"(?i)^you may (add up to \d+ cards? from the top of your deck to the top of your life cards)$").captures(s) {
            return Ok(Some(crate::clause::strict(&c[1], cx)?));
        }
    }
    // ---- "Then, the selected Character will not become active in your next Refresh Phase" / "That Character gains [Blocker] until
    // the end of your opponent's next turn": a status for the card the step before picked (one card)
    let one_pick = actions.iter().rev().find(|a| a["block"] != "check").is_some_and(|a| a["chooser"] == "self" && a["pick"]["max"] == 1 && matches!(a["block"].as_str(), Some("bonus") | Some("ready") | Some("rest")));
    if re!(r"(?i)^the selected character will not become active in your next refresh phase$").is_match(s) {
        if !one_pick {
            return needs("select-then-refer");
        }
        return Ok(Some(vec![json!({"block": "grant-flag", "flag": "stays-rested", "duration": "owner-next-refresh", "target": "that-card"})]));
    }
    if let Some(c) = re!(r"(?i)^that character gains \[(blocker|rush|double attack|banish|unblockable)\] until the end of your opponent's next turn$").captures(s) {
        if !one_pick {
            return needs("select-then-refer");
        }
        return Ok(Some(vec![json!({"block": "grant-flag", "flag": crate::clause::flag_name(&c[1]), "duration": "end-phase-of-opponent-turn", "target": "that-card"})]));
    }
    // ---- "Reveal 1 card from the top of your Life cards": shown to both players until the effect is over (rule 11-2-2), remembered
    // as "that card" for the sentences after it
    if re!(r"(?i)^reveal 1 card from the top of your life cards$").is_match(s) {
        return Ok(Some(vec![json!({"block": "reveal-top", "count": 1, "remember": true, "from": "life"})]));
    }
    // ---- "Draw a card for each of your {X} type Characters": the count now, remembered for "the same number" later
    if let Some(c) = re!(r"(?i)^draw a card for each of (your .+)$").captures(s) {
        let o = parse_obj(&format!("all of {}", &c[1]), Ctx::Board)?;
        if o.self_ref.is_some() || o.side != Side::Mine || !matches!(o.count, Count::All) {
            return needs("scaled-amount");
        }
        let mut f = o.board_filter();
        f["side"] = json!("self");
        return Ok(Some(vec![json!({"block": "set-number", "amount": {"cards": f}}), json!({"block": "draw", "amount": {"number": true}})]));
    }
    // ---- "Return all cards in your hand to your deck and shuffle your deck": every card moves (revealed as it moves between secret
    // areas, rule 11-2-1; the shuffle hides where), and the effect remembers how many
    if re!(r"(?i)^return all cards in your hand to your deck and shuffle your deck$").is_match(s) {
        return Ok(Some(vec![
            json!({"block": "set-number", "amount": {"cards": {"side": "self", "zone": "hand"}}}),
            json!({"block": "move", "filter": {"side": "self", "zone": "hand"}, "chooser": "all", "to": "deck"}),
            json!({"block": "shuffle"}),
        ]));
    }
    if re!(r"(?i)^your opponent returns all cards in their hand to their deck and shuffles their deck$").is_match(s) {
        return Ok(Some(vec![
            json!({"block": "move", "filter": {"side": "opponent", "zone": "hand"}, "chooser": "all", "to": "deck"}),
            json!({"block": "shuffle", "who": "opponent"}),
        ]));
    }
    let _ = cx;
    Ok(None)
}

/// Single clauses (tried first by `clause::strict`).
pub fn extra(s: &str, cx: &Cx) -> R<Vec<Value>> {
    // "you cannot draw cards using your own effects during this turn" (a rule on you for the turn)
    if re!(r"(?i)^you cannot draw cards using your own effects during this turn$").is_match(s) {
        return Ok(vec![json!({"block": "player-rule", "rule": "no-draw"})]);
    }
    // "Draw card(s) so that you have N cards in your hand" (the plural mark is reminder text)
    if let Some(c) = re!(r"(?i)^draw card so that (.+)$").captures(s) {
        return crate::clause::strict(&format!("draw cards so that {}", &c[1]), cx);
    }
    // "X and then Y": two clauses, one after the other
    if let Some((a, b)) = s.split_once(" and then ") {
        if let (Ok(mut x), Ok(y)) = (crate::clause::strict(a, cx), crate::clause::strict(b, cx)) {
            x.extend(y);
            return Ok(x);
        }
    }
    // "play up to 1 X from your hand with a cost ...": the place written before the tests
    if let Some(c) = re!(r"(?i)^play (up to \d+ .+?) from your hand (with .+)$").captures(s) {
        let t = c[2].replace(" that is equal to or less than ", " and a cost equal to or less than ");
        if let Ok(v) = crate::clause::strict(&format!("play {} {t} from your hand", &c[1]), cx) {
            return Ok(v);
        }
    }
    // "your opponent must place N cards from their hand at the bottom of their deck": the same as "places"
    if let Some(c) = re!(r"(?i)^your opponent must (place .+)$").captures(s) {
        return crate::clause::strict(&format!("your opponent {}", c[1].replacen("place", "places", 1)), cx);
    }
    // "place up to 1 card from your opponent's trash at the bottom of their deck": the owner's deck
    if let Some(c) = re!(r"(?i)^(place up to \d+ cards? from your opponent's trash at the bottom of) their deck$").captures(s) {
        return crate::clause::strict(&format!("{} the owner's deck", &c[1]), cx);
    }
    // "Set up to 1 of your {X} type cards and up to 1 of your DON!! cards as active": a card of your field (not DON!!) and DON!!
    if let Some(c) = re!(r"(?i)^set up to (\d+) of your (\{[^}]+\} type) cards and up to (\d+) of your don!! cards as active$").captures(s) {
        let o = parse_obj(&format!("all of your {} cards", &c[2]), Ctx::Source)?;
        let mut f = o.filter.clone();
        f.insert("side".into(), json!("self"));
        f.insert("zones".into(), json!(["leader", "character", "stage"]));
        f.insert("rested".into(), json!(true));
        let k: i64 = c[1].parse().unwrap();
        return Ok(vec![
            json!({"block": "ready", "filter": Value::Object(f), "chooser": "self", "pick": {"min": 0, "max": k}}),
            json!({"block": "ready-resources", "count": c[3].parse::<i64>().unwrap(), "up_to": true}),
        ]);
    }
    // "Your opponent's rested Leader or up to 1 of your opponent's Characters other than [A] cannot attack until ...": one pick
    // among the two
    if let Some(c) = re!(r"(?i)^your opponent's rested leader or up to 1 of your opponent's characters other than \[([^\]]+)\] cannot attack until the end of your opponent's next (?:turn|end phase)$").captures(s) {
        return Ok(vec![json!({"block": "grant-flag", "flag": "cannot-attack", "duration": "end-phase-of-opponent-turn", "target": "chosen", "chooser": "self", "pick": {"min": 0, "max": 1},
            "filter": {"side": "opponent", "either": [{"zone": "leader", "rested": true}, {"zone": "character", "names": {"not": [&c[1]]}}]}})]);
    }
    // "trash this Stage": the card itself to the trash (a move, rule 10-2-1-3)
    if re!(r"(?i)^trash this stage$").is_match(s) {
        return Ok(vec![json!({"block": "move", "target": "self", "to": "trash"})]);
    }
    // "set your Leader and all of your Characters as active"
    if re!(r"(?i)^set your leader and all of your characters as active$").is_match(s) {
        return Ok(vec![json!({"block": "ready", "filter": {"side": "self", "zones": ["leader", "character"]}, "chooser": "all"})]);
    }
    // "trash all of your Characters": every Character of yours goes to the trash (a move, not a K.O., rule 10-2-1-3)
    if re!(r"(?i)^trash all (?:of )?your characters$").is_match(s) {
        return Ok(vec![json!({"block": "move", "filter": {"side": "self", "zone": "character"}, "chooser": "all", "to": "trash"})]);
    }
    // "Your Leader or 1 of your Characters gains ...": one card of the two areas (exactly one: the text does not say "up to")
    if let Some(c) = re!(r"(?i)^your leader or 1 of your characters (gains? .+)$").captures(s) {
        return crate::clause::strict(&format!("1 of your Leader or Character cards {}", &c[1]), cx);
    }
    // "this Leader or up to 1 of your {X} type Characters gains ...": one pick among the Leader and those Characters
    if let Some(c) = re!(r"(?i)^this leader or (up to \d+ of your .+?characters?) (gains? .+)$").captures(s) {
        let Ok(mut v) = crate::clause::strict(&format!("{} {}", &c[1], &c[2]), cx) else { return Err(Fail::NoMatch) };
        if v.len() != 1 || v[0]["filter"]["zone"] != "character" || v[0]["filter"]["side"] != "self" {
            return Err(Fail::NoMatch);
        }
        let mut alt = v[0]["filter"].clone();
        alt.as_object_mut().unwrap().remove("side");
        v[0]["filter"] = json!({"side": "self", "either": [{"zone": "leader"}, alt]});
        return Ok(v);
    }
    Err(Fail::NoMatch)
}

/// The filter of a continuous effect's subject (`None`: the card itself), for the shapes read here.
fn cont_subject(subj: &str) -> R<Option<Value>> {
    if re!(r"(?i)^this (?:character|leader|card)$").is_match(subj.trim()) {
        return Ok(None);
    }
    let o = parse_obj(subj, Ctx::Board)?;
    if o.self_ref.is_some() || !matches!(o.count, Count::All | Count::Implicit) || o.zones.iter().any(|z| z == "stage") || o.side != Side::Mine {
        return needs("set-stat-to-value");
    }
    Ok(Some(o.board_filter()))
}

/// Continuous sentences (tried by `ability::continuous_clause` before its other readings): the base value of a stat set while the
/// effect holds (rules 4-9-2, 4-9-2-1).
pub fn continuous(s: &str, conds: &[Value]) -> R<Option<Vec<Value>>> {
    let mk = |filter: Option<Value>, set_base: Value| {
        let mut m = serde_json::Map::new();
        if !conds.is_empty() {
            m.insert("conditions".into(), json!(conds));
        }
        if let Some(f) = filter {
            m.insert("filter".into(), f);
        }
        m.insert("set_base".into(), set_base);
        Value::Object(m)
    };
    let power = |v: &str| json!({"stat": "power", "value": v.parse::<i64>().unwrap_or(0)});
    // "this Character gains [Blocker] and +1 cost for every 4 cards in your trash": the keyword, and the scaled amount
    if let Some(c) = re!(r"(?i)^this character gains \[(blocker|rush|double attack|banish|unblockable)\] and ([+-]\d+) (power|cost) for every (.+)$").captures(s) {
        let Some(scale) = crate::cond::scale_of(&c[4]) else { return needs("scaled-amount") };
        let mut a = serde_json::Map::new();
        let mut b = serde_json::Map::new();
        if !conds.is_empty() {
            a.insert("conditions".into(), json!(conds));
            b.insert("conditions".into(), json!(conds));
        }
        a.insert("flag".into(), json!(crate::clause::flag_name(&c[1])));
        b.insert("stat".into(), json!(c[3].to_lowercase()));
        b.insert("amount".into(), json!(c[2].parse::<i64>().unwrap()));
        b.insert("scale".into(), scale);
        return Ok(Some(vec![Value::Object(a), Value::Object(b)]));
    }
    let with_conds = |x: Value| -> Value {
        let mut m = x.as_object().unwrap().clone();
        if !conds.is_empty() {
            m.insert("conditions".into(), json!(conds));
        }
        Value::Object(m)
    };
    // "This Character cannot be rested by your opponent's Leader and Character effects (and gains [Blocker])": a protection against
    // those cards only (rule 1-3-3)
    if let Some(c) = re!(r"(?i)^this character cannot be rested by your opponent's leader and character effects(?: and gains \[(blocker|rush|double attack|banish|unblockable)\])?$").captures(s) {
        let mut v = vec![with_conds(json!({"flag": "cannot-be-rested-by-opponent-effects", "vs": {"side": "opponent", "kinds": ["leader", "character"]}}))];
        if let Some(k) = c.get(1) {
            v.push(with_conds(json!({"flag": crate::clause::flag_name(k.as_str())})));
        }
        return Ok(Some(v));
    }
    // "All of your opponent's Characters cannot be removed from the field by your effects" (for their owner, the opponent's effects)
    if re!(r"(?i)^all of your opponent's characters cannot be removed from the field by your effects$").is_match(s) {
        return Ok(Some(vec![with_conds(json!({"filter": {"side": "opponent", "zone": "character"}, "flag": "cannot-be-removed-by-opponent-effects"}))]));
    }
    // "all Characters with a cost of 5 or less do not become active in your and your opponent's Refresh Phases"
    if let Some(c) = re!(r"(?i)^all characters with a cost of (\d+) or less do not become active in your and your opponent's refresh phases$").captures(s) {
        return Ok(Some(vec![with_conds(json!({"filter": {"side": "any", "zone": "character", "stats": [{"stat": "cost", "op": "<=", "value": c[1].parse::<i64>().unwrap()}]}, "flag": "stays-rested"}))]));
    }
    // "all Characters with a cost of 3 or 4 cannot attack": every Character of both players with either cost
    if let Some(c) = re!(r"(?i)^all characters with a cost of (\d+) or (\d+) cannot attack$").captures(s) {
        let mut m = serde_json::Map::new();
        if !conds.is_empty() {
            m.insert("conditions".into(), json!(conds));
        }
        let v = |k: &str| json!({"stats": [{"stat": "cost", "op": "==", "value": k.parse::<i64>().unwrap()}]});
        m.insert("filter".into(), json!({"side": "any", "zone": "character", "either": [v(&c[1]), v(&c[2])]}));
        m.insert("flag".into(), json!("cannot-attack"));
        return Ok(Some(vec![Value::Object(m)]));
    }
    // ---- cards in your hand (rule 2-8-2: the text says it works there): counters and costs
    let mk_hand = |what: &str, extra: Value| -> R<Option<Vec<Value>>> {
        let o = parse_obj(what, Ctx::Source)?;
        if o.self_ref.is_some() || !matches!(o.count, Count::All | Count::Implicit) {
            return needs("hand-card-change");
        }
        let mut m = serde_json::Map::new();
        if !conds.is_empty() {
            m.insert("conditions".into(), json!(conds));
        }
        m.insert("filter".into(), o.source_filter(&["hand"]));
        for (k, v) in extra.as_object().unwrap() {
            if k == "without_counter" {
                let f = m.get_mut("filter").unwrap();
                f["base_stats"] = json!([{"stat": "counter", "op": "==", "value": 0}]);
            } else {
                m.insert(k.clone(), v.clone());
            }
        }
        Ok(Some(vec![Value::Object(m)]))
    };
    // "All Character cards in your hand without a Counter have a +1000 Counter", "All Stage cards in your hand have a +3000 Counter",
    // "All of your {X} type Character cards without a Counter have a +1000 Counter, according to the rules"
    if let Some(c) = re!(r"(?i)^all (?:of your )?(.+?) cards(?: in your hand)?( without a counter)?(?: in your hand)? have an? \+(\d+) counter(?:, according to the rules)?$").captures(s) {
        let mut extra = json!({"stat": "counter", "amount": c[3].parse::<i64>().unwrap()});
        if c.get(2).is_some() {
            extra["without_counter"] = json!(true);
        }
        return mk_hand(&format!("all {} cards", &c[1]), extra);
    }
    // "The counter of all of your Character cards with 8000 power in your hand becomes +2000": the value set (the highest applies)
    if let Some(c) = re!(r"(?i)^the counter of all of your (.+?) cards (with .+?) in your hand becomes \+(\d+)$").captures(s) {
        return mk_hand(&format!("all {} cards {}", &c[1], &c[2]), json!({"set_base": {"stat": "counter", "value": c[3].parse::<i64>().unwrap()}}));
    }
    // "Give blue Events in your hand -1 cost", "the cost of playing {X} type Character cards with a cost of 2 or more from your hand
    // will be reduced by 1" (a cost change of the cards there, applied when one is played)
    if let Some(c) = re!(r"(?i)^give (.+?) in your hand -(\d+) cost$").captures(s).filter(|c| !c[1].to_lowercase().starts_with("this ")) {
        return mk_hand(&format!("all {}", &c[1]), json!({"cost": -c[2].parse::<i64>().unwrap()}));
    }
    if let Some(c) = re!(r"(?i)^the cost of playing (.+?) from your hand will be reduced by (\d+)$").captures(s) {
        return mk_hand(&format!("all {}", &c[1]), json!({"cost": -c[2].parse::<i64>().unwrap()}));
    }
    // "this Character's base power becomes the same as your Leader's base power"
    if re!(r"(?i)^this character's base power becomes the same as your leader's base power$").is_match(s) {
        return Ok(Some(vec![mk(None, json!({"stat": "power", "copy": "own-leader"}))]));
    }
    // "All of your [A] cards' base power and this Character's base power become N": two subjects
    if let Some(c) = re!(r"(?i)^(.+?)'s? base power and this character's base power become (\d+)$").captures(s) {
        let f = cont_subject(&c[1].replace("cards'", "cards"))?;
        return Ok(Some(vec![mk(f, power(&c[2])), mk(None, power(&c[2]))]));
    }
    // "Your {X} type Leader's base power becomes N", "set the base power of all of your ... to N", "The base power of ... becomes N"
    let subj = re!(r"(?i)^(.+?)'s base power becomes (\d+)$").captures(s).or_else(|| re!(r"(?i)^set the base power of (.+?) to (\d+)$").captures(s)).or_else(|| re!(r"(?i)^the base power of (.+?) becomes (\d+)$").captures(s));
    if let Some(c) = subj {
        let f = cont_subject(&c[1])?;
        return Ok(Some(vec![mk(f, power(&c[2]))]));
    }
    Ok(None)
}

/// "Apply each of the following effects based on the number of cards in your trash / this Character's power: • If ..., X • ...":
/// each part is a continuous effect of its own, under its own condition (the parts are applied together, none excludes another).
pub fn apply_each(body: &str, conds0: &[Value]) -> R<Option<Vec<Value>>> {
    let Some(c) = re!(r"(?i)^apply each of the following effects based on (the number of cards in your trash|this character's power): §(.+?) §§$").captures(body) else {
        return Ok(None);
    };
    let trash = c[1].to_lowercase().starts_with("the number");
    let mut out = Vec::new();
    for part in c[2].split(" §") {
        let part = part.trim().trim_end_matches('.');
        let (cond, rest) = if trash {
            let Some(k) = re!(r"(?i)^if (?:there are|you have) (\d+) or more cards, (.+)$").captures(part) else { return needs("scaled-amount") };
            (json!({"cond": "zone-count", "zone": "trash", "op": ">=", "value": k[1].parse::<i64>().unwrap()}), k[2].to_string())
        } else {
            let Some(k) = re!(r"(?i)^if it has (\d+) power or more, (.+)$").captures(part) else { return needs("modal-choice") };
            let cs = crate::cond::parse_cond(&format!("this Character has {} power or more", &k[1]))?;
            let [one] = cs.as_slice() else { return needs("modal-choice") };
            (one.clone(), k[2].to_string())
        };
        let mut conds = conds0.to_vec();
        conds.push(cond);
        // "during your opponent's turn, ...": a further condition
        let rest = match re!(r"(?i)^during your opponent's turn, (.+)$").captures(&rest) {
            Some(k) => {
                conds.push(json!({"cond": "turn", "whose": "theirs"}));
                k[1].to_string()
            }
            None => rest,
        };
        // "this Character's base power becomes 9000 and it gains +10 cost": two parts on the same card
        let pieces: Vec<String> = match re!(r"(?i)^(this character)(.+?) and it (gains .+)$").captures(&rest) {
            Some(k) => vec![format!("{}{}", &k[1], &k[2]), format!("{} {}", &k[1], &k[3])],
            None => vec![rest.clone()],
        };
        for p in pieces {
            out.extend(crate::ability::continuous_text(&p, &conds)?);
        }
    }
    Ok(Some(out))
}

/// Conditions (tried first by `cond::single`).
pub fn cond(s: &str) -> R<Option<Value>> {
    // "you have 5 {X} type Characters with different card names": how many names (the area holds at most 5, so "5" is "5 or more")
    if let Some(c) = re!(r"(?i)^you have (\d+)(?: or more)? (.+?) with different card names$").captures(s) {
        let o = parse_obj(&format!("all of your {}", &c[2]), Ctx::Board)?;
        if o.self_ref.is_some() || o.zones != ["character"] {
            return needs("mid-effect-condition");
        }
        return Ok(Some(json!({"cond": "compare", "left": {"names": o.board_filter()}, "op": ">=", "right": {"value": c[1].parse::<i64>().unwrap()}})));
    }
    // "you have a total of 4 or less cards in your Life area and hand" (open counts, rule 3-1-4)
    if let Some(c) = re!(r"(?i)^you have a total of (\d+) or (less|more) cards in your life area and hand$").captures(s) {
        let op = if c[2].eq_ignore_ascii_case("less") { "<=" } else { ">=" };
        return Ok(Some(json!({"cond": "compare", "left": {"sum": [{"cards": {"side": "self", "zone": "life"}}, {"cards": {"side": "self", "zone": "hand"}}]}, "op": op, "right": {"value": c[1].parse::<i64>().unwrap()}})));
    }
    // "your opponent has 1 Life card" (one card, singular)
    if let Some(c) = re!(r"(?i)^(you|your opponent) (?:has|have) (\d+) life card$").captures(s) {
        let who = if c[1].eq_ignore_ascii_case("you") { "self" } else { "opponent" };
        return Ok(Some(json!({"cond": "zone-count", "zone": "life", "op": "==", "value": c[2].parse::<i64>().unwrap(), "who": who})));
    }
    // "the total cost of your Characters is 5 or more" (the current values, rule 3-1-4: the field is open)
    if let Some(c) = re!(r"(?i)^the total (cost|power) of your characters is (\d+) or (more|less)$").captures(s) {
        let op = if c[3].eq_ignore_ascii_case("more") { ">=" } else { "<=" };
        return Ok(Some(json!({"cond": "compare", "left": {"total": {"filter": {"side": "self", "zone": "character"}, "stat": c[1].to_lowercase()}}, "op": op, "right": {"value": c[2].parse::<i64>().unwrap()}})));
    }
    Ok(None)
}

/// Conditions of several parts (tried first by `cond::parse_cond`).
pub fn conds(s: &str) -> Option<Vec<Value>> {
    // "you have [A] and [B] Characters with 6000 base power": both, each with that base power
    if let Some(c) = re!(r"(?i)^you have \[([^\]]+)\] and \[([^\]]+)\] characters with (\d+) base power$").captures(s) {
        let v: i64 = c[3].parse().unwrap();
        let one = |n: &str| json!({"cond": "count", "filter": {"side": "self", "zone": "character", "names": {"any": [n]}, "base_stats": [{"stat": "power", "op": "==", "value": v}]}, "op": ">=", "value": 1});
        return Some(vec![one(&c[1]), one(&c[2])]);
    }
    None
}

/// Whole effects of several sentences (tried by the effect reader before its sentence loop).
pub fn effect(s: &str, cx: &Cx) -> R<Option<Vec<Value>>> {
    // "Your opponent may X. If they do not, Y": the opponent is asked (rule 8-4-4), and Y happens after a no.
    if let Some(c) = re!(r"(?is)^your opponent may ([^.]+?)\.\s+if they do not, (.+?)\.?$").captures(s.trim()) {
        let x = c[1].trim();
        let (cond, blocks) = if let Some(k) = re!(r"(?i)^trash (\d+) cards? from the top of their life cards$").captures(x) {
            let n: i64 = k[1].parse().unwrap();
            (json!({"cond": "zone-count", "zone": "life", "op": ">=", "value": n, "who": "opponent"}), vec![json!({"block": "take-life", "count": n, "to": "trash", "who": "opponent"})])
        } else if let Some(k) = re!(r"(?i)^trash (\d+) cards? from their hand$").captures(x) {
            let n: i64 = k[1].parse().unwrap();
            let enough = json!({"cond": "zone-count", "zone": "hand", "op": ">=", "value": n, "who": "opponent"});
            let nonempty = json!({"cond": "zone-count", "zone": "hand", "op": ">", "value": 0, "who": "opponent"});
            let discard = json!({"block": "discard", "count": n, "who": "opponent"});
            let fallback = parse_clauses(&c[2], cx, true)?;
            let mut partial = vec![json!({"block": "may", "chooser": "opponent", "conditions": [nonempty], "actions": [discard]})];
            partial.extend(fallback.iter().cloned());
            return Ok(Some(vec![json!({"block": "if", "conditions": [enough],
                "actions": [{"block": "may", "chooser": "opponent", "actions": [discard], "else": fallback}],
                "else": partial
            })]));
        } else {
            return needs("opponent-may");
        };
        let y = parse_clauses(&c[2], cx, true)?;
        return Ok(Some(vec![json!({"block": "may", "chooser": "opponent", "conditions": [cond], "actions": blocks, "else": y})]));
    }
    // "Reveal 1 card from the top of your deck. If the revealed card <test>, X. Then, place the revealed card at the bottom of your
    // deck": a failed "if" also stops the "then" part (rules 4-10-1, 4-10-2), so the card is placed only when the test holds; it is
    // placed before X (X acts on other cards, and what X sets off waits until the effect is over, so the order changes nothing)
    if let Some(c) = re!(r"(?is)^reveal 1 card from the top of your deck\.\s+if the revealed card (.+?), ([^.]+?)\.\s+then, place the revealed card at the bottom of your deck\.?$").captures(s.trim()) {
        let test = crate::ability::that_card_test(&format!(" {}", &c[1]))?;
        let x = parse_clauses(&c[2], cx, true)?;
        if x.iter().any(|b| b.to_string().contains("that-card")) {
            return needs("select-then-refer");
        }
        // when X acts on no card the sentence reader keeps the written order (only a step that picks or names a card would change
        // "that card" before the placing)
        if !x.iter().any(|b| b.get("chooser").is_some() || b.get("target").is_some()) {
            return Ok(None);
        }
        let mut v = vec![
            json!({"block": "reveal-top", "count": 1, "remember": true}),
            json!({"block": "check", "conditions": [{"cond": "that-card", "filter": test}]}),
            json!({"block": "move", "target": "that-card", "to": "deck", "from": "deck"}),
        ];
        v.extend(x);
        return Ok(Some(v));
    }
    // "Select 2 of ... . Swap the base power of the selected Characters with each other during this turn" (rules 4-9-2, 4-9-2-1)
    if let Some(c) = re!(r"(?is)^select (2 of .+?)\.\s+swap the base power of the selected (?:characters|cards) with each other during this turn\.?$").captures(s.trim()) {
        let o = parse_obj(&c[1], Ctx::Board)?;
        if o.self_ref.is_some() || o.zones.iter().any(|z| z != "character" && z != "leader") || o.count != Count::Exact(2) {
            return needs("select-then-refer");
        }
        return Ok(Some(vec![json!({"block": "set-base", "stat": "power", "copy": "each-other", "target": "chosen", "filter": o.board_filter(), "chooser": "self", "pick": {"min": 2, "max": 2}})]));
    }
    // "K.O. up to 1 of A with a cost of 4 or less. If C, you may select your opponent's Character with a cost of 6 or less instead":
    // under C the wider limit (every card of the narrower one is offered either way), otherwise the narrower one
    if let Some(c) = re!(r"(?is)^(ko up to (\d+) of your opponent's characters with a cost of (\d+) or less)\.\s+if (.+?), you may select your opponent's characters? with a cost of (\d+) or less instead\.?$").captures(s.trim()) {
        let narrow = parse_clauses(&c[1], cx, true)?;
        let wide = parse_clauses(&format!("KO up to {} of your opponent's Characters with a cost of {} or less", &c[2], &c[5]), cx, true)?;
        let cond = crate::cond::parse_cond(&c[4])?;
        return Ok(Some(vec![json!({"block": "if", "conditions": cond, "actions": wide, "else": narrow})]));
    }
    // "Draw 1 card. If C, you may X instead of drawing 1 card": under C a choice of the draw or X, otherwise the draw
    if let Some(c) = re!(r"(?is)^draw (\d+) cards?\.\s+if (.+?), you may (.+?) instead of drawing (\d+) cards?\.?$").captures(s.trim()) {
        if c[1] != c[4] {
            return needs("replacement-effect");
        }
        let draw = json!({"block": "draw", "count": c[1].parse::<i64>().unwrap()});
        let x = parse_clauses(&c[3], cx, true)?;
        let cond = crate::cond::parse_cond(&c[2])?;
        return Ok(Some(vec![json!({"block": "if", "conditions": cond, "actions": [{"block": "choose", "options": [[draw.clone()], x]}], "else": [draw]})]));
    }
    // "Add up to 1 DON!! card from your DON!! deck and rest it, look at 5 cards ...": the first clause, then the look
    if let Some(c) = re!(r"(?is)^(add up to \d+ don!! cards? from your don!! deck and rest (?:it|them)), (look at .+)$").captures(s.trim()) {
        let mut v = parse_clauses(&c[1], cx, true)?;
        v.extend(crate::ability::effect_blocks(&c[2], cx)?);
        return Ok(Some(v));
    }
    // "Select up to 1 of your ... and that card gains +N power during this turn. Then, if the selected card attacks during this
    // turn, your opponent cannot activate [Blocker]": the bonus, then the card cannot be blocked this turn
    if let Some(c) = re!(r"(?is)^(select up to 1 of .+? and that card gains [+-]\d+ power during this turn)\.\s+then, if the selected card attacks during this turn, your opponent cannot activate \[blocker\]\.?$").captures(s.trim()) {
        let mut v = parse_clauses(&c[1], cx, true)?;
        if v.first().is_none_or(|b| b["pick"]["max"] != 1) || v.iter().skip(1).any(|b| b["target"] != "that-card") {
            return needs("opponent-cannot-block-this-turn");
        }
        v.push(json!({"block": "grant-flag", "flag": "unblockable", "target": "that-card"}));
        return Ok(Some(v));
    }
    // "select up to 1 each of your opponent's rested Leader and Character cards. The selected cards will not become active in your
    // opponent's next Refresh Phase": one status for each picked card
    if let Some(c) = re!(r"(?is)^select up to (\d+) each of your opponent's rested leader and character cards\.\s+the selected cards will not become active in your opponent's next refresh phase\.?$").captures(s.trim()) {
        let n: i64 = c[1].parse().unwrap();
        let g = |zone: &str| json!({"block": "grant-flag", "flag": "stays-rested", "duration": "owner-next-refresh", "target": "chosen", "filter": {"side": "opponent", "zone": zone, "rested": true}, "chooser": "self", "pick": {"min": 0, "max": n}});
        return Ok(Some(vec![g("leader"), g("character")]));
    }
    Ok(None)
}

/// Event triggers (tried by `ability::event_trigger` before its last readings): the trigger fields and the effect text.
pub fn event(body: &str) -> R<Option<(serde_json::Map<String, Value>, String)>> {
    let mut e = serde_json::Map::new();
    // "When a card is removed from your (opponent's) Life cards" / "When a card is added to your hand from your Life": a card left
    // that Life area (damage, an effect or a cost; rule 4-11: removed is moved away)
    if let Some(c) = re!(r"(?i)^when a card is removed from (your or your opponent's|your opponent's|your) life cards, (.+)$").captures(body) {
        let side = match c[1].to_lowercase().as_str() {
            "your" => "self",
            "your opponent's" => "opponent",
            _ => "any",
        };
        e.insert("trigger".into(), json!("on-life-left"));
        e.insert("when".into(), json!({"side": side}));
        return Ok(Some((e, c[2].to_string())));
    }
    if let Some(c) = re!(r"(?i)^when a card is added to your hand from your life, (.+)$").captures(body) {
        e.insert("trigger".into(), json!("on-life-left"));
        e.insert("when".into(), json!({"side": "self"}));
        e.insert("to".into(), json!("hand"));
        return Ok(Some((e, c[1].to_string())));
    }
    // "When this Character battles and K.O.'s your opponent's Character" (rule 7-1-4-1-2: K.O.'d in that battle)
    if let Some(c) = re!(r"(?i)^when this character battles and ko's your opponent's character, (.+)$").captures(body) {
        e.insert("trigger".into(), json!("on-battle-ko"));
        return Ok(Some((e, c[1].to_string())));
    }
    // "When you play a Character with no base effect from your hand" / "when you play a Character with a [Trigger]" (rule 4-7)
    if let Some(c) = re!(r"(?i)^when you play a character (with no base effect|with a \[trigger\])( from your hand)?, (.+)$").captures(body) {
        let mut w = json!({"side": "self", "kind": "character"});
        if c[1].to_lowercase().contains("no base effect") {
            w["no_text"] = json!(true);
        } else {
            w["has_trigger"] = json!(["on-taken"]);
        }
        e.insert("trigger".into(), json!("on-card-played"));
        e.insert("when".into(), w);
        if c.get(2).is_some() {
            e.insert("from".into(), json!("hand"));
        }
        return Ok(Some((e, c[3].to_string())));
    }
    Ok(None)
}

/// "You may X" in the middle of an effect, for a following "If you do": the conditions under which X can be done in full, and X.
pub fn may_part(x: &str) -> R<Option<(Vec<Value>, Vec<Value>)>> {
    // "rest 1 of your Characters with a cost of 3 or more": active ones of yours that match
    if let Some(c) = re!(r"(?i)^rest (\d+) of (your .*characters?.*)$").captures(x) {
        let k: i64 = c[1].parse().unwrap();
        let o = parse_obj(&format!("all of {}", &c[2]), Ctx::Board)?;
        if o.self_ref.is_some() || o.side != Side::Mine || o.zones != ["character"] || !(1..=8).contains(&k) {
            return Ok(None);
        }
        let mut f = o.board_filter();
        f["rested"] = json!(false);
        return Ok(Some((
            vec![json!({"cond": "count", "filter": f, "op": ">=", "value": k})],
            vec![json!({"block": "rest", "filter": f, "chooser": "self", "pick": {"min": k, "max": k}})],
        )));
    }
    Ok(None)
}

/// "At the end of a battle in which this Character battles your opponent's Character (with a cost of N or less), X": an
/// `on-battle-end` effect; "the opponent's Character you battled with" is "that card", read as it is then (a cost on the field now).
pub fn battle_end(body: &str, conds0: &[Value], once: bool) -> R<Option<Value>> {
    let Some(c) = re!(r"(?i)^at the end of a battle in which this character battles your opponent's character(?: with a cost of (\d+) or less)?, (.+)$").captures(body) else {
        return Ok(None);
    };
    let mut actions = Vec::new();
    if let Some(k) = c.get(1) {
        actions.push(json!({"block": "check", "conditions": [{"cond": "that-card", "filter": {"stats": [{"stat": "cost", "op": "<=", "value": k.as_str().parse::<i64>().unwrap()}]}}]}));
    }
    let rest = c[2].trim().trim_end_matches('.');
    if re!(r"(?i)^place the opponent's character you battled with at the bottom of the owner's deck$").is_match(rest) {
        actions.push(json!({"block": "move", "target": "that-card", "to": "deck"}));
    } else if re!(r"(?i)^you may ko the opponent's character you battled with\. if you do, ko this character$").is_match(rest) {
        actions.push(json!({"block": "may", "conditions": [{"cond": "that-card-in-play"}], "actions": [
            {"block": "remove", "target": "that-card", "require_success": true},
            {"block": "remove", "filter": {"side": "self", "zone": "character", "only_source": true}, "chooser": "all"}
        ]}));
    } else {
        return needs("place-variant");
    }
    let mut e = serde_json::Map::new();
    e.insert("trigger".into(), json!("on-battle-end"));
    if !conds0.is_empty() {
        e.insert("conditions".into(), json!(conds0));
    }
    if once {
        e.insert("once_per_turn".into(), json!("card"));
    }
    e.insert("when".into(), json!({"side": "opponent", "kind": "character"}));
    e.insert("actions".into(), json!(actions));
    Ok(Some(Value::Object(e)))
}

/// Looks at the top of the deck read before the other look shapes.
pub fn look(s: &str) -> R<Option<Vec<Value>>> {
    // "Look at 5 cards from the top of your deck and add up to 1 X to the top of your Life cards face-up. Then, place the rest at the
    // bottom of your deck in any order": the taken card goes face up on top of Life (open, rule 3-10-2-1); the rest in the order the
    // player chooses (rule 3-1-7)
    if let Some(c) = re!(r"(?is)^look at (\d+) cards from the top of your deck and add up to 1 (.+?) to the top of your life cards face-up\.\s+then, place the rest at the bottom of your deck in any order\.?$").captures(s.trim()) {
        let o = parse_obj(&format!("a {}", &c[2]), Ctx::Source)?;
        if o.self_ref.is_some() {
            return needs("look-top-variant");
        }
        let mut f = o.filter.clone();
        if let Some(k) = &o.kind {
            f.insert("kind".into(), json!(k));
        }
        return Ok(Some(vec![json!({"block": "look-top", "count": c[1].parse::<i64>().unwrap(), "filter": Value::Object(f), "to": "life", "face_up": true, "take": 1, "order_rest": true})]));
    }
    Ok(None)
}
