//! Replacement effects (rule 8-1-3-4): "If <this Character / your ... Character> would be K.O.'d (in battle, by an effect, by your
//! opponent's effect) / removed from the field (by your opponent's effect), you may <action> instead." The replacing action is
//! written as an action when it can itself be replaced without undoing the original replacement (CR 8-1-3-4-6/7).

use crate::cond::parse_cond;
use crate::cost::parse_cost;
use crate::obj::{parse_obj, Count, Ctx, Side};
use crate::text::re;
use crate::{needs, unparsed, Fail, R};
use serde_json::{json, Map, Value};

/// Provisional reading (open question 66, owner to confirm): a replacement written without "you may" is applied whenever it can be
/// carried out; the player cannot decline. Set to `false` to ask the player (as for "you may") instead.
pub const REQUIRED_WITHOUT_MAY: bool = true;

/// What the event phrase names: the trigger and `by` of the (first) event, a test of the card whose effect causes it, and the second
/// event of a two-event phrase ("would be K.O.'d or would be removed from the field by your opponent's effect").
struct Ev {
    trigger: &'static str,
    by: Option<&'static str>,
    by_card: Option<Value>,
    or: Option<(&'static str, Option<&'static str>)>,
}

fn simple(trigger: &'static str, by: Option<&'static str>) -> Ev {
    Ev { trigger, by, by_card: None, or: None }
}

/// The trigger and `by` of the event phrase ("be K.O.'d by your opponent's effect").
fn event(ev: &str) -> R<Ev> {
    let ev = ev.to_lowercase();
    // rule 8-1-3-4, open question 66: two events in one replacement, one effect (one question, one limit)
    if re!(r"^be k\.?o\.?'d or would be removed from the field by your opponent's effects?$").is_match(&ev) || re!(r"^be removed from the field by your opponent's effects? or k\.?o\.?'d$").is_match(&ev) {
        return Ok(Ev { trigger: "instead-of-ko", by: None, by_card: None, or: Some(("instead-of-leave", Some("opponent"))) });
    }
    // rule 8-1-3-4: being rested by an effect of one of the opponent's Characters
    if ev == "be rested by your opponent's character's effect" || ev == "be rested by your opponent's character's effects" {
        return Ok(Ev { trigger: "instead-of-rest", by: Some("opponent"), by_card: Some(json!({"side": "opponent", "kind": "character"})), or: None });
    }
    let ko = re!(r"^be k\.?o\.?'d").is_match(&ev);
    let rest = re!(r"^be k\.?o\.?'d|^be removed from the field|^leave the field").replace(&ev, "").to_string();
    let trigger = if ko {
        if rest == " in battle" {
            return Ok(simple("instead-of-ko-in-battle", None));
        }
        "instead-of-ko"
    } else if ev.starts_with("leave the field") {
        // "would leave the field": as "removed from the field" (costs and rule processing are not replaced, open question 56)
        "instead-of-leave"
    } else {
        "instead-of-leave"
    };
    let by = match rest.as_str() {
        "" => None,
        " by an effect" if ko => Some("effect"),
        " by your opponent's effect" | " by your opponent's effects" => Some("opponent"),
        // Rule 10-2-1-1: an opponent's card can remove yours by winning a battle as well as by an effect (question 62).
        " by your opponent" if !ko => return Ok(Ev {
            trigger, by: Some("opponent"), by_card: None, or: Some(("instead-of-ko-in-battle", None)),
        }),
        _ => return Err(Fail::NoMatch),
    };
    Ok(simple(trigger, by))
}

/// The card(s) the replacement watches: `None` for the effect's own card, else a `when` filter.
fn subject(s: &str) -> R<Option<Value>> {
    let s = s.trim();
    if re!(r"(?i)^this character$").is_match(s) {
        return Ok(None);
    }
    // "your [X]", "your Character [X]", "one of your {X} type Characters", "a green Character other than [X]" (after "you have")
    let s = re!(r"(?i)^one of ").replace(s, "").to_string();
    let s = re!(r"(?i)^your character (\[[^\]]+\])$").replace(&s, "your $1 Character").to_string();
    let s = re!(r"(?i)^(your (?:\[[^\]]+\]))$").replace(&s, "$1 Character").to_string();
    let o = parse_obj(&s, Ctx::Board)?;
    if o.self_ref.is_some() || o.any_card || o.zones != ["character"] {
        return Err(Fail::NoMatch);
    }
    if !matches!(o.count, Count::Implicit | Count::Exact(1)) {
        return Err(Fail::NoMatch);
    }
    if !matches!(o.side, Side::Mine) {
        return needs("replacement-for-opponent-card");
    }
    let mut f: Map<String, Value> = o.filter.clone();
    f.insert("kind".into(), json!("character"));
    Ok(Some(Value::Object(f)))
}

/// The replacing action: (cost, actions after it).
fn action(a: &str) -> R<(Option<Value>, Vec<Value>)> {
    let a = a.trim();
    if re!(r"(?i)^rest 1 of your opponent's characters?$").is_match(a) {
        return Ok((None, vec![json!({"block": "rest", "filter": {"side": "opponent", "zone": "character", "rested": false},
            "pick": {"min": 1, "max": 1}})]));
    }
    // "add it to the top of your Life cards face-down": the card that stays goes to the top of its owner's Life area instead, face
    // down (always possible)
    if re!(r"(?i)^add it to the top of your life cards face-down$").is_match(a) {
        return Ok((None, vec![json!({"block": "move", "target": "that-card", "to": "life", "top": true})]));
    }
    // "rest your Leader or 1 [X]" / "rest 1 of your [X] or your [Y] Leader": one card of a union
    if let Some(c) = re!(r"(?i)^rest your leader or 1 \[([^\]]+)\]$").captures(a) {
        let part = json!({"block": "rest", "count": 1, "filter": {"side": "self", "either": [{"zone": "leader"}, {"zones": ["character", "stage"], "names": {"any": [&c[1]]}}]}});
        return Ok((Some(json!({"choose": [part]})), vec![]));
    }
    if let Some(c) = re!(r"(?i)^rest 1 of your \[([^\]]+)\] or your \[([^\]]+)\] leader$").captures(a) {
        let part = json!({"block": "rest", "count": 1, "filter": {"side": "self", "either": [{"zones": ["character", "stage"], "names": {"any": [&c[1]]}}, {"zone": "leader", "names": {"any": [&c[2]]}}]}});
        return Ok((Some(json!({"choose": [part]})), vec![]));
    }
    // "give that Character -N power during this turn (instead of that Character being K.O.'d)": a bonus to the card that stays,
    // always possible
    if let Some(c) = re!(r"(?i)^give that character (-\d+) power during this turn$").captures(a) {
        return Ok((None, vec![json!({"block": "bonus", "stat": "power", "amount": c[1].parse::<i64>().unwrap(), "target": "that-card"})]));
    }
    // "give this Character / your Leader -N power during this turn": a cost part (the card must be there to take it)
    if let Some(c) = re!(r"(?i)^give (this character|your leader) (-\d+) power during this turn$").captures(a) {
        let filter = if c[1].to_lowercase().starts_with("this") { json!({"side": "self", "zone": "character", "only_source": true}) } else { json!({"side": "self", "zone": "leader"}) };
        let part = json!({"block": "bonus", "stat": "power", "amount": c[2].parse::<i64>().unwrap(), "count": 1, "filter": filter});
        return Ok((Some(json!({"choose": [part]})), vec![]));
    }
    // "K.O. this Character": a K.O. by the owner's effect (10-2-1-3), so its [On K.O.] effects activate
    if re!(r"(?i)^ko this character$").is_match(a) {
        let part = json!({"block": "remove", "count": 1, "filter": {"side": "self", "zone": "character", "only_source": true}});
        return Ok((Some(json!({"choose": [part]})), vec![]));
    }
    // "trash this Character and draw N card(s)"
    if let Some(c) = re!(r"(?i)^(.+?) and draw (\d+) cards?$").captures(a) {
        let cost = parse_cost(&c[1])?;
        return Ok((Some(cost), vec![json!({"block": "draw", "count": c[2].parse::<i64>().unwrap()})]));
    }
    let a = re!(r"(?i)^rest (\d+) of your active don!! cards?$").replace(a, "rest $1 of your DON!! cards").to_string();
    // "rest up to 1 of your Characters ... instead": the replacing action must be carried out (rule 8-1-3-4-5), so one card is
    // rested; with none to rest the replacement cannot be used (open question 83)
    let a = re!(r"(?i)^rest up to 1 of your ").replace(&a, "rest 1 of your ").to_string();
    if re!(r"(?i)\bup to\b").is_match(&a) {
        return needs("cost-up-to-or-all");
    }
    Ok((Some(parse_cost(&a)?), vec![]))
}

/// Read a replacement sentence (`body` without its leading tags). `Err(NoMatch)` when it is not one.
pub fn replacement(body: &str, conds0: &[Value], once: bool) -> R<Value> {
    // "... instead. If there is a [X] Character, this effect is negated": the effect applies only while no such Character is on the
    // field (rule 8-2-1-1: a negated replacement is not applied)
    let mut conds0 = conds0.to_vec();
    let body = match re!(r"(?i)^(.+ instead)\. if there is a \[([^\]]+)\] character, this effect is negated$").captures(body) {
        Some(c) => {
            conds0.push(json!({"cond": "count", "filter": {"side": "any", "zone": "character", "names": {"any": [&c[2]]}}, "op": "==", "value": 0}));
            c[1].to_string()
        }
        None => body.to_string(),
    };
    let body = body.as_str();
    // "If you would take damage, you may trash this Character instead": the whole damage (rule 8-1-3-4-4) is replaced
    if let Some(c) = re!(r"(?i)^if (?:(.+?) and )?you would take damage, (you may )?(.+?) instead$").captures(body) {
        let (cost, actions) = action(&c[3])?;
        let mut conds = conds0.to_vec();
        if let Some(cn) = c.get(1) {
            conds.extend(parse_cond(cn.as_str())?);
        }
        let mut e = Map::new();
        e.insert("trigger".into(), json!("instead-of-damage"));
        finish(&mut e, conds, once, cost, actions, c.get(2).is_some());
        return Ok(Value::Object(e));
    }
    // "Once per turn, this Character cannot be K.O.'d by your opponent's effects": the protection is used up by the first K.O. it
    // prevents (open question 70, provisional reading), a replacement with nothing instead that is not asked
    if re!(r"(?i)^once per turn, this character cannot be k\.?o\.?'d by your opponent's effects?$").is_match(body) {
        let mut e = Map::new();
        e.insert("trigger".into(), json!("instead-of-ko"));
        e.insert("by".into(), json!("opponent"));
        e.insert("once_per_turn".into(), json!("card"));
        e.insert("required".into(), json!(true));
        if !conds0.is_empty() {
            e.insert("conditions".into(), json!(conds0));
        }
        e.insert("actions".into(), json!([]));
        return Ok(Value::Object(e));
    }
    let two = r"be k\.?o\.?'d or would be removed from the field by your opponent's effects?|be removed from the field by your opponent's effects? or k\.?o\.?'d|be rested by your opponent's character's effects?";
    let c = regex::Regex::new(&format!(r"(?i)^if (?:(.+?) and )?(this character|(?:one of )?your .+?) would ({two}|be k\.?o\.?'d(?: in battle| by an effect| by your opponent's effects?)?|be removed from the field(?: by your opponent's effects?| by your opponent)?|leave the field), (you may )?(.+?) instead(?: of that character being k\.?o\.?'d)?$"))
        .unwrap()
        .captures(body)
        .or_else(|| re!(r"(?i)^if ()you have (a .+?) that would (be k\.?o\.?'d(?: by your opponent's effects?)?|be removed from the field(?: by your opponent's effects?)?), (you may )?(.+?) instead$").captures(body));
    let Some(c) = c else {
        if re!(r"(?i)\bwould\b.*\binstead\b").is_match(body) {
            return unparsed(body);
        }
        return Err(Fail::NoMatch);
    };
    let ev = event(&c[3])?;
    // "If you have a green Character ... that would ...": one of your Characters
    let subj = if c[2].to_lowercase().starts_with("a ") { format!("your {}", &c[2][2..]) } else { c[2].to_string() };
    let when = subject(&subj)?;
    let (cost, actions) = action(&c[5])?;
    let mut conds = conds0.to_vec();
    if let Some(cn) = c.get(1).filter(|m| !m.as_str().is_empty()) {
        conds.extend(parse_cond(cn.as_str())?);
    }
    let mut e = Map::new();
    e.insert("trigger".into(), json!(ev.trigger));
    if let Some(w) = when {
        e.insert("when".into(), w);
    }
    if let Some(b) = ev.by {
        e.insert("by".into(), json!(b));
    }
    if let Some(bc) = ev.by_card {
        e.insert("by_card".into(), bc);
    }
    if let Some((t, b)) = ev.or {
        let mut o = Map::new();
        o.insert("trigger".into(), json!(t));
        if let Some(b) = b {
            o.insert("by".into(), json!(b));
        }
        e.insert("or".into(), Value::Object(o));
    }
    finish(&mut e, conds, once, cost, actions, c.get(4).is_some());
    Ok(Value::Object(e))
}

/// The fields every replacement effect ends with: conditions, the once-per-turn limit, the replacing action, and whether the player
/// is asked ("you may") or not (open question 66).
fn finish(e: &mut Map<String, Value>, conds: Vec<Value>, once: bool, cost: Option<Value>, actions: Vec<Value>, may: bool) {
    if !conds.is_empty() {
        e.insert("conditions".into(), json!(conds));
    }
    if once {
        e.insert("once_per_turn".into(), json!("card"));
    }
    if let Some(cost) = cost {
        e.insert("cost".into(), cost);
    }
    if !may && REQUIRED_WITHOUT_MAY {
        e.insert("required".into(), json!(true));
    }
    e.insert("actions".into(), json!(actions));
}
