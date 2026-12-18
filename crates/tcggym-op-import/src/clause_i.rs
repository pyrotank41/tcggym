//! sentence shapes for the engine pieces built last. Each reader answers `Ok(None)`
//! (or `None`) for anything it does not read, so the older readers still see it.

use crate::obj::{parse_obj, Ctx, Side};
use crate::text::re;
use crate::clause::Cx;
use crate::{needs, Fail, R};
use serde_json::{json, Map, Value};

/// "[Once Per Turn] When A or B, X" (or "This effect can be activated when A or when B. X"): one effect with two events and one
/// once-per-turn limit, written as two effects sharing the limit (`once_group`). The two bodies, each with one event.
pub fn split_events(body: &str) -> Option<(String, String)> {
    // "when your opponent activates an Event or [Trigger]"
    if let Some(c) = re!(r"(?i)^(this effect can be activated )?when your opponent activates an event or \[trigger\](\. |, )(.+)$").captures(body) {
        let p = c.get(1).map_or("", |m| m.as_str());
        return Some((format!("{p}when your opponent activates an Event{}{}", &c[2], &c[3]), format!("{p}when your opponent activates a [Trigger]{}{}", &c[2], &c[3])));
    }
    // "when your {X} type Character is removed from the field by your opponent's effect or K.O.'d"
    if let Some(c) = re!(r"(?i)^(this effect can be activated )?when (your .+?) is removed from the field by your opponent's effect or ko'd(\. |, )(.+)$").captures(body) {
        let p = c.get(1).map_or("", |m| m.as_str());
        return Some((
            format!("{p}when {} is removed from the field by your opponent's effect{}{}", &c[2], &c[3], &c[4]),
            format!("{p}when {} is KO'd{}{}", &c[2], &c[3], &c[4]),
        ));
    }
    // "when you take damage or your Character with N base power or more is K.O.'d"
    if let Some(c) = re!(r"(?i)^when you take damage or (your .+?) is ko'd, (.+)$").captures(body) {
        return Some((format!("When you take damage, {}", &c[2]), format!("When {} is KO'd, {}", &c[1], &c[2])));
    }
    // "when your Leader (with a type including "X") attacks or is attacked"
    if let Some(c) = re!(r"(?i)^when (your leader[^,]*?) attacks or is attacked, (.+)$").captures(body) {
        return Some((format!("When {} attacks, {}", &c[1], &c[2]), format!("When {} is attacked, {}", &c[1], &c[2])));
    }
    // "when A, or when B"
    if let Some(c) = re!(r"(?i)^(this effect can be activated )?when ([^.]+?), or when ([^.]+?)(\. |, )(.+)$").captures(body) {
        let p = c.get(1).map_or("", |m| m.as_str());
        return Some((format!("{p}when {}{}{}", &c[2], &c[4], &c[5]), format!("{p}when {}{}{}", &c[3], &c[4], &c[5])));
    }
    None
}

/// The printed-data filter of "your Leader (with a type including "X")" for a `when` (no zone; kind leader).
fn your_leader(what: &str) -> R<Option<Value>> {
    let o = parse_obj(what, Ctx::Board)?;
    if o.self_ref.is_some() || o.side != Side::Mine || o.zones != ["leader"] || o.filter.keys().any(|k| !matches!(k.as_str(), "traits" | "colors" | "names" | "trait_contains" | "attributes")) {
        return Ok(None);
    }
    let mut w = o.filter.clone();
    w.insert("side".into(), json!("self"));
    w.insert("kind".into(), json!("leader"));
    Ok(Some(Value::Object(w)))
}

/// Events of the last missing features: the trigger fields and the rest of the text.
pub fn event(body: &str) -> R<Option<(Map<String, Value>, String)>> {
    let mut e = Map::new();
    // rule 10-1-5: the opponent's [Trigger] activated
    if let Some(c) = re!(r"(?i)^when your opponent activates a \[trigger\], (.+)$").captures(body) {
        e.insert("trigger".into(), json!("on-trigger-activated"));
        e.insert("when".into(), json!({"side": "opponent"}));
        return Ok(Some((e, c[1].to_string())));
    }
    // rule 4-6-2: you take damage (one event per damage dealt)
    // "When you deal damage to your opponent's Life" (open question 72, provisional reading: attacks and effects alike)
    if let Some(c) = re!(r"(?i)^when you deal damage to your opponent's life, (.+)$").captures(body) {
        e.insert("trigger".into(), json!("on-damage-dealt"));
        return Ok(Some((e, c[1].to_string())));
    }
    if let Some(c) = re!(r"(?i)^when you take damage, (.+)$").captures(body) {
        e.insert("trigger".into(), json!("on-damaged"));
        return Ok(Some((e, c[1].to_string())));
    }
    // rule 7-1-1: your Leader's attack declared / an attack declared on your Leader
    if let Some(c) = re!(r"(?i)^when (your leader[^,]*?) (attacks|is attacked), (.+)$").captures(body) {
        let Some(w) = your_leader(&c[1])? else { return needs("untagged-trigger-timing") };
        e.insert("trigger".into(), json!(if c[2].eq_ignore_ascii_case("attacks") { "on-own-attack" } else { "on-attacked" }));
        e.insert("when".into(), w);
        let rest = to_activate(&mut e, &c[3])?;
        return Ok(Some((e, rest)));
    }
    // "When this Leader attacks your opponent's Leader": its attack declared on that target (rule 7-1-1)
    if let Some(c) = re!(r"(?i)^when this leader attacks your opponent's leader, (.+)$").captures(body) {
        e.insert("trigger".into(), json!("on-attack"));
        e.insert("conditions".into(), json!([{"cond": "attack-target", "filter": {"side": "opponent", "zone": "leader"}}]));
        return Ok(Some((e, c[1].to_string())));
    }
    // rule 4-7: a Character your opponent plays, by its printed base cost / by an effect of a Character (either player's)
    if let Some(c) = re!(r"(?i)^when your opponent plays a character with a base cost of (\d+) or more, (.+)$").captures(body) {
        let n: i64 = c[1].parse().unwrap_or(0);
        e.insert("trigger".into(), json!("on-card-played"));
        e.insert("when".into(), json!({"side": "opponent", "kind": "character", "base_stats": [{"stat": "cost", "op": ">=", "value": n}]}));
        return Ok(Some((e, c[2].to_string())));
    }
    if let Some(c) = re!(r"(?i)^when your opponent plays a character using a character's effect, (.+)$").captures(body) {
        e.insert("trigger".into(), json!("on-card-played"));
        e.insert("when".into(), json!({"side": "opponent", "kind": "character"}));
        e.insert("by_card".into(), json!({"side": "any", "kind": "character"}));
        e.insert("exclude_taken_cause".into(), json!(true));
        return Ok(Some((e, c[1].to_string())));
    }
    // rule 4-11 (a card removed from the field): the opponent's Character returned to the hand by an effect of yours
    if let Some(c) = re!(r"(?i)^when your opponent's character is returned to the owner's hand by your effect, (.+)$").captures(body) {
        e.insert("trigger".into(), json!("on-leave"));
        e.insert("when".into(), json!({"side": "opponent", "kind": "character"}));
        e.insert("by".into(), json!("self"));
        e.insert("to".into(), json!("hand"));
        return Ok(Some((e, c[1].to_string())));
    }
    // this card rested by an effect of the opponent's Character (the card whose effect rested it)
    if let Some(c) = re!(r"(?i)^when this character becomes rested by your opponent's character's effect, (.+)$").captures(body) {
        e.insert("trigger".into(), json!("on-rested"));
        e.insert("by".into(), json!("opponent"));
        e.insert("by_card".into(), json!({"side": "opponent", "kind": "character"}));
        return Ok(Some((e, c[1].to_string())));
    }
    // a card of your hand trashed by an effect (or a cost) of your [X] Leader / of your {X} type card: one event per card
    if let Some(c) = re!(r"(?i)^when a card is trashed from your hand by your (\[[^\]]+\] leader|\{[^}]+\} type card)'s effect, (.+)$").captures(body) {
        let what = c[1].to_string();
        let by_card = if let Some(k) = re!(r"^\[([^\]]+)\] (?i:leader)$").captures(&what) {
            json!({"side": "self", "kind": "leader", "names": {"any": [k[1].to_string()]}})
        } else {
            let t = what.trim_start_matches('{').split('}').next().unwrap_or("").to_string();
            json!({"side": "self", "traits": {"any": [t]}})
        };
        e.insert("trigger".into(), json!("on-discarded"));
        e.insert("by".into(), json!("self"));
        e.insert("by_card".into(), by_card);
        let rest = c[2].to_string();
        // "draw cards equal to the number of cards trashed": one card per event (each trashed card is its own event)
        if re!(r"(?i)^draw cards equal to the number of cards trashed$").is_match(rest.trim_end_matches('.')) {
            return Ok(Some((e, "draw 1 card".to_string())));
        }
        return Ok(Some((e, rest)));
    }
    Ok(None)
}

/// "you may X to activate this effect. Y": X is the effect's cost (rule 8-3-1); the rest is Y.
fn to_activate(e: &mut Map<String, Value>, rest: &str) -> R<String> {
    match re!(r"(?i)^you may (.+?) to activate this effect\. (.+)$").captures(rest) {
        Some(k) => {
            e.insert("cost".into(), crate::cost::parse_cost(&format!("You may {}", &k[1]))?);
            Ok(k[2].to_string())
        }
        None => Ok(rest.to_string()),
    }
}

/// Single clauses (tried by `clause::strict` after the older readers' first tries).
pub fn extra(s: &str, cx: &Cx) -> R<Vec<Value>> {
    let _ = cx;
    // "trash N card(s) from the top of each of your and your opponent's Life cards" (each player, as many as they have)
    if let Some(c) = re!(r"(?i)^trash (\d+) cards? from the top of each of your and your opponent's life cards$").captures(s) {
        return Ok(vec![json!({"block": "take-life", "count": c[1].parse::<i64>().unwrap_or(1), "to": "trash", "who": "each-player"})]);
    }
    // rule 6-2-4: "up to N of your opponent's rested Character or DON!! cards / DON!! cards / Characters or Stages will not become
    // active in your opponent's next Refresh Phase" (a DON!! card of the cost area or a Stage is set active in the Refresh Phase too)
    if let Some(c) = re!(r"(?i)^up to (\d+) of your opponent's rested (character or don!! cards|don!! cards|characters or stages|cards) will not become active in your opponent's next refresh phase$").captures(s) {
        let n: i64 = c[1].parse().unwrap_or(1);
        let zones = match c[2].to_lowercase().as_str() {
            "character or don!! cards" => json!(["character", "cost-area"]),
            "don!! cards" => json!(["cost-area"]),
            "cards" => json!(["leader", "character", "stage", "cost-area"]),
            _ => json!(["character", "stage"]),
        };
        return Ok(vec![json!({"block": "grant-flag", "flag": "stays-rested", "duration": "owner-next-refresh", "target": "chosen", "filter": {"side": "opponent", "zones": zones, "rested": true}, "chooser": "self", "pick": {"min": 0, "max": n}})]);
    }
    // "Give up to N (total) of your currently given DON!! cards to 1 of your <Characters>": given cards move to that card
    if let Some(c) = re!(r"(?i)^give up to (\d+)(?: total)? of your currently given don!! cards? to (1 of your .+)$").captures(s) {
        let o = parse_obj(&c[2], Ctx::Board)?;
        if o.self_ref.is_some() || o.side != Side::Mine || !matches!(o.count, crate::obj::Count::Exact(1)) || o.zones.iter().any(|z| z != "character" && z != "leader") {
            return needs("don-manipulation");
        }
        return Ok(vec![json!({"block": "move-given", "count": c[1].parse::<i64>().unwrap_or(1), "filter": o.board_filter()})]);
    }
    // The chosen card may be a one-shot, but only units and support cards may be played (qa_op07 p5/r1).
    if let Some(c) = re!(r"(?i)^select (up to 1 .+?) from your (hand|trash) and play it or add it to the top of your life cards face-up$").captures(s) {
        let o = parse_obj(&c[1], Ctx::Source)?;
        if o.self_ref.is_some() || o.max_picks() != 1 {
            return needs("life-face-up-down");
        }
        let zone = c[2].to_lowercase();
        let mut f = o.source_filter(&[zone.as_str()]);
        // "card": any kind may be selected (only the play needs a Character or a Stage)
        if !re!(r"(?i)\b(character|stage|event)s?\b").is_match(&c[1]) {
            if let Some(m) = f.as_object_mut() {
                m.remove("kind");
                m.remove("kinds");
            }
        }
        let place = json!({"block": "move", "target": "that-card", "from": zone, "to": "life", "top": true, "face_up": true});
        let play_or_place = json!({"block": "choose", "options": [[{"block": "play", "source": "that-card"}], [place.clone()]]});
        return Ok(vec![
            json!({"block": "select", "filter": f, "chooser": "self", "pick": {"min": 0, "max": 1}}),
            json!({"block": "if", "conditions": [{"cond": "that-card", "filter": {"kinds": ["character", "stage"]}}], "actions": [play_or_place], "else": [place]}),
        ]);
    }
    // "Place up to 1 X and up to 1 Y at the bottom of the owner's deck (in any order)": two picks, then each owner orders the cards
    // placed in their deck (rules 3-1-7, 3-1-8; open question 44 without "in any order")
    if let Some(c) = re!(r"(?i)^place (up to \d+ .+?) and (up to \d+ .+?) at the bottom of the owner's deck(?: in any order(?: of the owner's choosing)?)?$").captures(s) {
        let one = |o: &str| -> R<Value> {
            let v = crate::clause::strict(&format!("place {o} at the bottom of the owner's deck"), cx)?;
            match v.as_slice() {
                [b] if b["block"] == "move" && b["to"] == "deck" && b["chooser"] == "self" && b["pick"].is_object() && b.get("order").is_none() && b.get("top").is_none() => Ok(b.clone()),
                _ => needs("place-variant"),
            }
        };
        let (mut a, b) = (one(&c[1])?, one(&c[2])?);
        a["order"] = json!(true);
        a["also"] = json!({"filter": b["filter"], "chooser": "self", "pick": b["pick"]});
        return Ok(vec![a]);
    }
    // "the next time you play X from your hand during this turn, the cost will be reduced by N": a rule on you for the turn, used up
    // by that play
    if let Some(c) = re!(r"(?i)^the next time you play (.+?) from your hand during this turn, the cost will be reduced by (\d+)$").captures(s) {
        let what = re!(r"(?i)^an? ").replace(&c[1], "").to_string();
        let o = parse_obj(&format!("up to 1 {what}"), Ctx::Source)?;
        if o.self_ref.is_some() {
            return needs("play-variant");
        }
        let mut f = o.source_filter(&["hand"]);
        f["side"] = json!("self");
        return Ok(vec![json!({"block": "player-rule", "rule": "next-play-cost", "filter": f, "amount": c[2].parse::<i64>().unwrap_or(1)})]);
    }
    // rule 1-2-5: "you win the game"
    if re!(r"(?i)^you win the game$").is_match(s) {
        return Ok(vec![json!({"block": "win"})]);
    }
    // "set the cost of up to N of ... to 0 during this turn": read as rule 4-12 reads "set the power to 0" (minus its cost when the
    // effect resolves; open question 74)
    if let Some(c) = re!(r"(?i)^set the cost of (up to \d+ of .+?) to 0 during this (turn|battle)$").captures(s) {
        let mut v = crate::clause::strict(&format!("give {} -1 cost during this {}", &c[1], &c[2]), cx)?;
        if v.len() != 1 || v[0]["block"] != "bonus" || v[0]["stat"] != "cost" || v[0]["target"] != "chosen" {
            return needs("set-stat-to-value");
        }
        v[0]["amount"] = json!(0);
        v[0]["to_zero"] = json!(true);
        return Ok(v);
    }
    Err(Fail::NoMatch)
}

/// Conditions: "either you or your opponent has N Life cards" (either player).
pub fn cond(s: &str) -> Option<Value> {
    // "it is your second turn or later": your turn, and at least your second
    if let Some(c) = re!(r"(?i)^it is your (first|second|third|fourth|fifth) turn or later$").captures(s.trim()) {
        let n = ["first", "second", "third", "fourth", "fifth"].iter().position(|w| c[1].eq_ignore_ascii_case(w))? as i64 + 1;
        return Some(json!({"cond": "own-turn-number", "op": ">=", "value": n}));
    }
    // "your deck has N cards" (exactly)
    if let Some(c) = re!(r"(?i)^your deck has (\d+) cards?$").captures(s.trim()) {
        return Some(json!({"cond": "zone-count", "zone": "deck", "op": "==", "value": c[1].parse::<i64>().ok()?, "who": "self"}));
    }
    let c = re!(r"(?i)^either you or your opponent has (\d+) life cards?$").captures(s.trim())?;
    let n: i64 = c[1].parse().ok()?;
    Some(json!({"cond": "any", "of": [[{"cond": "zone-count", "zone": "life", "op": "==", "value": n, "who": "self"}], [{"cond": "zone-count", "zone": "life", "op": "==", "value": n, "who": "opponent"}]]}))
}

/// Costs read before the older readers: "return N total of your currently given DON!! cards to your cost area rested".
pub fn cost(s: &str) -> Option<Value> {
    let body = re!(r"(?i)^you (?:may|can) ").replace(s.trim(), "").to_string();
    if let Some(c) = re!(r"(?i)^return (\d+) total of your currently given don!! cards to your cost area rested$").captures(&body) {
        return Some(json!({"detach_chosen": c[1].parse::<i64>().unwrap_or(1)}));
    }
    // "trash this Character with a cost of N or more": this card, tested as it is now
    if let Some(c) = re!(r"(?i)^trash this character with a cost of (\d+) or more$").captures(&body) {
        return Some(json!({"move_self": {"to": "trash", "test": {"stats": [{"stat": "cost", "op": ">=", "value": c[1].parse::<i64>().unwrap_or(0)}]}}}));
    }
    None
}

/// Is a cost written in a card file one part (what an alternative of `either` must be)?
fn one_part(v: &Value) -> bool {
    let Some(m) = v.as_object() else { return false };
    let keys: Vec<&str> = m.keys().map(|k| k.as_str()).filter(|k| *k != "amount").collect();
    match keys.as_slice() {
        ["choose"] => m["choose"].as_array().is_some_and(|c| c.len() == 1 && c[0]["order"] != true),
        [_] => true,
        _ => false,
    }
}

/// "You may trash X or Y" / "trash X or rest Y": a cost of alternatives (rule 8-3-1: the player pays one, and can choose only one
/// that can be paid), each alternative read as a cost of one part. `None` when no split reads.
pub fn either_cost(s: &str, one: fn(&str) -> R<Value>) -> Option<R<Value>> {
    let body = re!(r"(?i)^you (?:may|can) ").replace(s.trim(), "").to_string();
    let verb = re!(r"(?i)^(trash|rest|return|place|add|reveal|give|turn|ko)\b").captures(&body)?.get(1)?.as_str().to_string();
    for (i, _) in body.match_indices(" or ") {
        let (left, right) = (&body[..i], &body[i + 4..]);
        let right = if re!(r"(?i)^(trash|rest|return|place|add|reveal|give|turn|ko)\b").is_match(right) {
            right.to_string()
        } else if re!(r"^\d+ ").is_match(right) {
            format!("{verb} {right}")
        } else {
            continue;
        };
        if let (Ok(a), Ok(b)) = (alternative(left, one), alternative(&right, one)) {
            if one_part(&a) && one_part(&b) {
                return Some(Ok(json!({"either": [a, b]})));
            }
        }
    }
    None
}

/// One alternative of a cost: "trash N [Name] from your hand or field" (a card of that name chosen from your hand or your field,
/// moved to the trash), or any cost of one part.
fn alternative(x: &str, one: fn(&str) -> R<Value>) -> R<Value> {
    if let Some(c) = re!(r"(?i)^trash (\d+) \[([^\]]+)\] from your hand or field$").captures(x.trim()) {
        let n: i64 = c[1].parse().unwrap_or(1);
        return Ok(json!({"choose": [{"block": "move", "count": n, "to": "trash", "filter": {"side": "self", "zones": ["hand", "character", "stage"], "names": {"any": [c[2].to_string()]}}}]}));
    }
    one(x)
}

/// Continuous sentences: limits on what units may attack (rule 1-3-1: the card's text).
pub fn continuous(s: &str, conds: &[Value]) -> R<Option<Vec<Value>>> {
    let with = |mut v: Value| {
        if !conds.is_empty() {
            v["conditions"] = json!(conds);
        }
        v
    };
    // "your opponent cannot attack any card other than the Character [X]": the opponent's Leader and Characters may attack only
    // a Character of yours with that name
    if let Some(c) = re!(r#"(?i)^your opponent cannot attack any card other than the character \[([^\]]+)\]$"#).captures(s) {
        return Ok(Some(vec![with(json!({"filter": {"side": "opponent", "zones": ["character", "leader"]}, "attack_only": {"side": "self", "zone": "character", "names": {"any": [c[1].to_string()]}}}))]));
    }
    // "This Character cannot attack a Leader on the turn in which it is played"
    if re!(r"(?i)^this character cannot attack a leader on the turn in which it is played$").is_match(s) {
        let mut all = conds.to_vec();
        all.push(json!({"cond": "played-this-turn"}));
        return Ok(Some(vec![json!({"conditions": all, "attack_not": {"side": "opponent", "zone": "leader"}})]));
    }
    Ok(None)
}

/// "Under the rules of this game, ..." (a leader's deck rules and deck-out rule, rules 5-1-2, 1-2-1-1-2, 1-3-1): the card's `rules`
/// object. `None` for anything else.
pub fn rules(body: &str) -> R<Option<Value>> {
    let b = body.trim().trim_end_matches('.').trim();
    if re!(r"(?i)^when your deck is reduced to 0, you win the game instead of losing, according to the rules$").is_match(b) {
        return Ok(Some(json!({"deck_out": "win"})));
    }
    if re!(r"(?i)^under the rules of this game, you do not lose when your deck has 0 cards\. you lose at the end of the turn in which your deck becomes 0 cards$").is_match(b) {
        return Ok(Some(json!({"deck_out": "end-of-turn"})));
    }
    // "Your face-up Life cards are placed at the bottom of your deck instead of being added to your hand, according to the rules"
    // (qa_st-13 p1/r5–r7): destination replacement applies beyond damage.
    if re!(r"(?i)^your face-up life cards are placed at the bottom of your deck instead of being added to your hand, according to the rules$").is_match(b) {
        return Ok(Some(json!({"face_up_life": "deck-bottom-on-hand-move"})));
    }
    if let Some(c) = re!(r"(?i)^under the rules of this game, your don!! deck consists of (\d+) cards$").captures(b) {
        return Ok(Some(json!({"kind_counts": {"don": c[1].parse::<u32>().unwrap_or(10)}})));
    }
    let Some(c) = re!(r"(?i)^under the rules of this game, (.+)$").captures(b) else { return Ok(None) };
    let mut rest = c[1].to_string();
    let mut out = serde_json::Map::new();
    if let Some(k) = re!(r"(?i)^(.+) and when your deck is reduced to 0, you win the game instead of losing$").captures(&rest) {
        out.insert("deck_out".into(), json!("win"));
        rest = k[1].to_string();
    }
    if let Some(k) = re!(r"(?i)^you cannot include (cards|events|characters|stages) with a cost of (\d+) or more in your deck$").captures(&rest) {
        let mut f = json!({"stats": [{"stat": "cost", "op": ">=", "value": k[2].parse::<i64>().unwrap_or(0)}]});
        match k[1].to_lowercase().as_str() {
            "events" => f["kind"] = json!("event"),
            "characters" => f["kind"] = json!("character"),
            "stages" => f["kind"] = json!("stage"),
            _ => {}
        }
        out.insert("deck_not".into(), json!([f]));
        return Ok(Some(Value::Object(out)));
    }
    if let Some(k) = re!(r"(?i)^you can only include \{([^}]+)\} type cards in your deck$").captures(&rest) {
        out.insert("deck_only".into(), json!({"traits": {"any": [k[1].to_string()]}}));
        return Ok(Some(Value::Object(out)));
    }
    // other "under the rules of this game" texts (extra names, copy limits) are read elsewhere
    if out.is_empty() && !re!(r"(?i)\bin your deck\b|at the start of the game|deck is reduced").is_match(&rest) {
        return Ok(None);
    }
    needs("deck-rule-effect")
}

/// One sentence of an effect, given the blocks of the sentences before it (`Ok(None)`: not read here).
pub fn sentence(sent: &str, cx: &Cx, actions: &mut [Value]) -> R<Option<Vec<Value>>> {
    let s = sent.trim().trim_end_matches('.');
    // "Trash 1 card from the top of your deck. If the trashed card is / has ..., X": the trashed card is remembered and tested by
    // its printed data (it lies in the trash, an open area)
    if let Some(c) = re!(r"(?i)^if the trashed card((?: is| has|'s type includes) [^,]+), (.+)$").captures(s) {
        let Some(last) = actions.last_mut().filter(|a| a["block"] == "mill" && a["count"] == 1 && a.get("who").is_none() && a.get("up_to").is_none()) else {
            return Ok(None);
        };
        let test = crate::ability::that_card_test(&c[1])?;
        let then = crate::clause::parse_clauses(&c[2], cx, true)?;
        last["remember"] = json!(true);
        return Ok(Some(vec![json!({"block": "if", "conditions": [{"cond": "that-card", "filter": test}], "actions": then})]));
    }
    Ok(None)
}
