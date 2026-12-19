//! Activation costs (the text before the colon, rules 8-3-1 to 8-3-1-6): each part becomes an engine cost part. Parts that
//! touch the same area (one part's source is another's source or destination) are not translated, because the engine pays the
//! parts that ask nothing first and the asking parts after them, which is the order of the text only when the parts do not
//! interact (rule 8-3-1-1).

use crate::obj::{parse_obj, Count, Ctx, Side};
use crate::text::re;
use crate::{needs, unparsed, Fail, R};
use serde_json::{json, Map, Value};

/// One parsed part: the key it fills in the engine cost, the areas it takes cards from and puts cards into.
struct Part {
    kind: Kind,
    from: Vec<&'static str>,
    to: Vec<&'static str>,
}

enum Kind {
    /// A field of the cost object.
    Field(&'static str, Value),
    /// `rest` + `amount` (DON!! of the cost area).
    RestDon(i64),
    /// One `choose` entry.
    Choose(Map<String, Value>),
    /// The effect's own card (`tire_self` or `move_self`).
    SelfPart(&'static str, Value),
}

fn zone_names(zones: &[String]) -> Vec<&'static str> {
    zones
        .iter()
        .map(|z| match z.as_str() {
            "character" => "character",
            "leader" => "leader",
            "stage" => "stage",
            "cost-area" => "cost-area",
            _ => "other",
        })
        .collect()
}

/// A choose part on your own field cards: "rest 1 of your {X} type Characters", "your Leader", "1 of your cards".
fn own_board(what: &str, block: &str, extra: &[(&str, Value)], to: Vec<&'static str>) -> R<Part> {
    board_part(what, block, extra, to, false, false)
}

/// `any_side`: the phrase may name a card of either player ("place 1 Character ... at the bottom of the owner's deck").
/// `opp_ok`: the phrase may name the opponent's cards ("rest 1 of your opponent's Characters").
fn board_part(what: &str, block: &str, extra: &[(&str, Value)], to: Vec<&'static str>, any_side: bool, opp_ok: bool) -> R<Part> {
    let mut o = parse_obj(what, Ctx::Board)?;
    if o.self_ref.is_some() {
        return Err(Fail::NoMatch);
    }
    // "rest 1 of your [Name] cards": a card of the field is a Leader, a Character or a Stage (rule 3-1-2); a card added to the Life
    // cards is not read as a Stage
    if !extra.iter().any(|(k, v)| *k == "to" && v == "life") {
        o.reach_stage();
    }
    if o.side != Side::Mine && !(any_side && o.side == Side::Any) && !(opp_ok && o.side == Side::Opp) {
        return needs("cost-not-your-card");
    }
    let count = match o.count {
        Count::Exact(n) => n,
        Count::Implicit => 1,
        _ => return needs("cost-up-to-or-all"),
    };
    if count > 8 {
        return needs("cost-more-than-8");
    }
    let mut m = Map::new();
    m.insert("block".into(), json!(block));
    m.insert("count".into(), json!(count));
    m.insert("filter".into(), o.board_filter());
    for (k, v) in extra {
        m.insert(k.to_string(), v.clone());
    }
    Ok(Part { kind: Kind::Choose(m), from: zone_names(&o.zones), to })
}

/// A choose part on cards of one of your areas that is not the field: "3 cards with a type including "X"" (from the trash).
fn own_source(what: &str, zone: &'static str, block: &str, extra: &[(&str, Value)], to: Vec<&'static str>) -> R<Part> {
    // "a total of 3 Event or {X} type cards": exactly that many cards together (rule 8-3-1)
    let what = re!(r"(?i)^a total of ").replace(what.trim(), "").to_string();
    let what = re!(r"(?i)^(\d+) (cards?)$").replace(what.trim(), "$1 $2").to_string();
    let o = parse_obj(&what, Ctx::Source)?;
    if o.self_ref.is_some() {
        return Err(Fail::NoMatch);
    }
    let count = match o.count {
        Count::Exact(n) => n,
        _ => return needs("cost-up-to-or-all"),
    };
    if count > 20 {
        return needs("cost-more-than-8");
    }
    let mut m = Map::new();
    m.insert("block".into(), json!(block));
    m.insert("count".into(), json!(count));
    m.insert("filter".into(), o.source_filter(&[zone]));
    for (k, v) in extra {
        m.insert(k.to_string(), v.clone());
    }
    Ok(Part { kind: Kind::Choose(m), from: vec![zone], to })
}

fn part(p: &str) -> R<Part> {
    let quiet = |k: &'static str, v: Value, from: Vec<&'static str>, to: Vec<&'static str>| Ok(Part { kind: Kind::Field(k, v), from, to });
    if let Some(c) = re!(r"(?i)^don!! ?-(\d+)$").captures(p) {
        // rule 8-3-1-6: the player selects which DON!! cards of the Leader, Character and cost areas go back (open question 5)
        return quiet("return_chosen", json!({"count": c[1].parse::<i64>().unwrap()}), vec!["cost-area", "don-given"], vec!["don-deck"]);
    }
    if let Some(c) = re!(r"(?i)^rest (\d+) of your don!! cards?$").captures(p) {
        return Ok(Part { kind: Kind::RestDon(c[1].parse().unwrap()), from: vec!["cost-area"], to: vec![] });
    }
    if re!(r"(?i)^rest this (character|leader|stage|card)$").is_match(p) {
        return Ok(Part { kind: Kind::SelfPart("tire_self", json!(true)), from: vec![], to: vec![] });
    }
    if let Some(c) = re!(r"(?i)^trash (\d+) (.+?) from your hand$").captures(p) {
        let count: i64 = c[1].parse().unwrap();
        let what = c[2].trim();
        let mut d = Map::new();
        d.insert("count".into(), json!(count));
        if !re!(r"(?i)^cards?$").is_match(what) {
            let o = parse_obj(what, Ctx::Source)?;
            if o.count != Count::Implicit {
                return Err(Fail::NoMatch);
            }
            let mut f = o.filter.clone();
            if let Some(k) = &o.kind {
                f.insert("kind".into(), json!(k));
            }
            d.insert("filter".into(), Value::Object(f));
        }
        return quiet("discard", Value::Object(d), vec!["hand"], vec!["trash"]);
    }
    if re!(r"(?i)^trash this (character|stage)$").is_match(p) {
        return Ok(Part { kind: Kind::SelfPart("move_self", json!({"to": "trash"})), from: vec![], to: vec!["trash"] });
    }
    if re!(r"(?i)^place this (character|stage) at the bottom of (?:the owner's|your) deck$").is_match(p) {
        return Ok(Part { kind: Kind::SelfPart("move_self", json!({"to": "deck"})), from: vec![], to: vec!["deck"] });
    }
    if re!(r"(?i)^return this (character|stage) to (?:the owner's|your) hand$").is_match(p) {
        return Ok(Part { kind: Kind::SelfPart("move_self", json!({"to": "hand"})), from: vec![], to: vec!["hand"] });
    }
    if re!(r"(?i)^add all of your life cards to your hand$").is_match(p) {
        return quiet("life", json!({"all": true, "nonempty": true, "to": "hand"}), vec!["life"], vec!["hand"]);
    }
    if re!(r"(?i)^trash all of your life cards$").is_match(p) {
        return quiet("life", json!({"all": true, "nonempty": true, "to": "trash"}), vec!["life"], vec!["trash"]);
    }
    // Life cards (rule 3-10-2: the top card unless the text says otherwise)
    // "add 1 card from your Life area to your hand": the top card (rule 3-10-2)
    let p = &re!(r"(?i)^add (\d+) cards? from your life area to your hand$").replace(p, "add $1 card from the top of your Life cards to your hand").to_string();
    if let Some(c) = re!(r"(?i)^add (\d+) cards? from the top( or bottom)? of your life cards to your hand$").captures(p) {
        let count: i64 = c[1].parse().unwrap();
        let either = c.get(2).is_some();
        if either && count != 1 {
            return needs("cost-life-to-hand");
        }
        return quiet("life", json!({"count": count, "from": if either { "top-or-bottom" } else { "top" }, "to": "hand"}), vec!["life"], vec!["hand"]);
    }
    if let Some(c) = re!(r"(?i)^trash (\d+) cards? from the top( or bottom)? of your life cards$").captures(p) {
        let count: i64 = c[1].parse().unwrap();
        let either = c.get(2).is_some();
        if either && count != 1 {
            return needs("cost-trash-own-card-variant");
        }
        return quiet("life", json!({"count": count, "from": if either { "top-or-bottom" } else { "top" }, "to": "trash"}), vec!["life"], vec!["trash"]);
    }
    if re!(r"(?i)^rest your leader or 1 of your stage cards$").is_match(p) {
        // one card, of the Leader area or the Stage area
        let mut m = Map::new();
        m.insert("block".into(), json!("rest"));
        m.insert("count".into(), json!(1));
        m.insert("filter".into(), json!({"side": "self", "zones": ["leader", "stage"]}));
        return Ok(Part { kind: Kind::Choose(m), from: vec!["leader", "stage"], to: vec![] });
    }
    // rule 1-3-2-1: a card already in that state cannot be turned, so the top cards must all be in the other state
    if let Some(c) = re!(r"(?i)^turn (\d+) cards? from the top of your life cards face-(up|down)$").captures(p) {
        let up = c[2].eq_ignore_ascii_case("up");
        return quiet("turn_life", json!({"count": c[1].parse::<i64>().unwrap(), "face_up": up}), vec!["life"], vec![]);
    }
    // "turn 1 card from the top or bottom of your Life cards face-down": the player picks the end, and only an end whose card is in
    // the other state can be picked (rule 1-3-2-1); with neither, the cost cannot be paid
    if let Some(c) = re!(r"(?i)^turn 1 card from the top or bottom of your life cards face-(up|down)$").captures(p) {
        let up = c[1].eq_ignore_ascii_case("up");
        return quiet("turn_life", json!({"count": 1, "face_up": up, "from": "top-or-bottom"}), vec!["life"], vec![]);
    }
    if let Some(c) = re!(r"(?i)^turn (\d+) of your face-up life cards face-down$").captures(p) {
        let mut m = Map::new();
        m.insert("block".into(), json!("turn-face"));
        m.insert("face_up".into(), json!(false));
        m.insert("count".into(), json!(c[1].parse::<i64>().unwrap()));
        m.insert("filter".into(), json!({"side": "self", "zone": "life", "face_up": true}));
        return Ok(Part { kind: Kind::Choose(m), from: vec!["life"], to: vec![] });
    }
    if let Some(c) = re!(r"(?i)^trash (\d+) cards? from the top of your deck$").captures(p) {
        return quiet("mill", json!(c[1].parse::<i64>().unwrap()), vec!["deck"], vec!["trash"]);
    }
    // "return 1 (or more) DON!! cards from your field to your DON!! deck": the player chooses which (8-3-1-6) and, with "or more", how
    // many beyond N (open question 40)
    if let Some(c) = re!(r"(?i)^return (\d+)( or more)? don!! cards? from your field to your don!! deck$").captures(p) {
        let mut v = json!({"count": c[1].parse::<i64>().unwrap()});
        if c.get(2).is_some() {
            v["or_more"] = json!(true);
        }
        return quiet("return_chosen", v, vec!["cost-area", "don-given"], vec!["don-deck"]);
    }
    if let Some(c) = re!(r"(?i)^return (\d+) of your active don!! cards? to your don!! deck$").captures(p) {
        return quiet("return_active_resources", json!(c[1].parse::<i64>().unwrap()), vec!["cost-area"], vec!["don-deck"]);
    }
    if let Some(c) = re!(r"(?i)^give your (?:1 )?active leader (-\d+) power during this turn$").captures(p) {
        let mut m = Map::new();
        m.insert("block".into(), json!("bonus"));
        m.insert("stat".into(), json!("power"));
        m.insert("amount".into(), json!(c[1].parse::<i64>().unwrap()));
        m.insert("count".into(), json!(1));
        m.insert("filter".into(), json!({"side": "self", "zone": "leader", "rested": false}));
        return Ok(Part { kind: Kind::Choose(m), from: vec!["leader"], to: vec![] });
    }
    // cards from the trash to the bottom of the deck: the owner orders two or more (rule 3-1-7)
    if let Some(c) = re!(r"(?i)^(?:place|return) (.+?) from your trash (?:at|to) the bottom of your deck( in any order)?$").captures(p) {
        let o = own_source(&c[1], "trash", "move", &[("to", json!("deck"))], vec!["deck"])?;
        let mut o = o;
        if let Kind::Choose(m) = &mut o.kind {
            if m["count"].as_u64().unwrap_or(1) >= 2 {
                m.insert("order".into(), json!(true));
            }
        }
        return Ok(o);
    }
    // cards from the trash into the deck (the shuffle that follows is the effect's first step, see `shuffle_after_cost`)
    if let Some(c) = re!(r"(?i)^return (.+?) from your trash to your deck$").captures(p) {
        return own_source(&c[1], "trash", "move", &[("to", json!("deck"))], vec!["deck"]);
    }
    if let Some(c) = re!(r"(?i)^place (\d+) cards? from your hand at the bottom of your deck in any order$").captures(p) {
        let count: i64 = c[1].parse().unwrap();
        let m = json!({"block": "move", "to": "deck", "count": count, "order": true, "private": true,
            "filter": {"side": "self", "zone": "hand"}}).as_object().unwrap().clone();
        return Ok(Part { kind: Kind::Choose(m), from: vec!["hand"], to: vec!["deck"] });
    }
    if let Some(c) = re!(r"(?i)^place (\d+) cards? from your hand at the (top|bottom) of your deck$").captures(p) {
        if c[1].parse::<u32>().unwrap() != 1 {
            // several hidden cards placed in an order of the owner's choice: not modelled
            return needs("cost-place-other");
        }
        let mut m = Map::new();
        m.insert("block".into(), json!("move"));
        m.insert("to".into(), json!("deck"));
        if c[2].eq_ignore_ascii_case("top") {
            m.insert("top".into(), json!(true));
        }
        m.insert("count".into(), json!(1));
        m.insert("filter".into(), json!({"side": "self", "zone": "hand"}));
        return Ok(Part { kind: Kind::Choose(m), from: vec!["hand"], to: vec!["deck"] });
    }
    if re!(r"(?i)^give 1 of your opponent's rested don!! cards? to 1 of your opponent's characters$").is_match(p) {
        let m = json!({"block": "give-resource", "count": 1, "each": 1, "rested_only": true,
            "filter": {"side": "opponent", "zone": "character"}}).as_object().unwrap().clone();
        return Ok(Part { kind: Kind::Choose(m), from: vec!["opponent-cost-area"], to: vec!["opponent-don-given"] });
    }
    // "give 1 active DON!! card to 1 of your [X]" / "give 1 of your active DON!! cards to 1 of your Leader or Character cards": an
    // active DON!! card of your cost area given to a chosen unit of yours (rule 6-5-5)
    if let Some(c) = re!(r"(?i)^give (\d+) (?:of your )?active don!! cards? to (\d+ of your .+)$").captures(p) {
        let each: i64 = c[1].parse().unwrap();
        if !(1..=10).contains(&each) {
            return needs("cost-give-don");
        }
        let o = parse_obj(&c[2], Ctx::Board)?;
        if o.self_ref.is_some() || o.side != Side::Mine || !o.zones.iter().all(|z| z == "character" || z == "leader") || o.count != Count::Exact(1) {
            return needs("cost-give-don");
        }
        let mut m = Map::new();
        m.insert("block".into(), json!("give-resource"));
        m.insert("count".into(), json!(1));
        m.insert("each".into(), json!(each));
        m.insert("active_only".into(), json!(true));
        m.insert("filter".into(), o.board_filter());
        return Ok(Part { kind: Kind::Choose(m), from: vec!["cost-area"], to: vec!["don-given"] });
    }
    // "add 1 of your Characters with ... to the top of your Life cards face-up" (rule 3-10-2-1: an open card there)
    if let Some(c) = re!(r"(?i)^add (\d+ of your .+?) to the top of your life cards face-up$").captures(p) {
        return own_board(&c[1], "move", &[("to", json!("life")), ("top", json!(true)), ("face_up", json!(true))], vec!["life"]);
    }
    if let Some(c) = re!(r"(?i)^reveal (.+?) from your hand$").captures(p) {
        return own_source(&c[1], "hand", "reveal", &[], vec![]);
    }
    if let Some(c) = re!(r"(?i)^return (.+?) to (?:the owner's|your) hand$").captures(p) {
        return own_board(&c[1], "move", &[("to", json!("hand"))], vec!["hand"]);
    }
    if let Some(c) = re!(r"(?i)^place (.+?) at the bottom of the owner's deck$").captures(p) {
        // Written without "your": a card of either player (open question 33); each goes to its owner's deck.
        return board_part(&c[1], "move", &[("to", json!("deck"))], vec!["deck"], true, false);
    }
    if let Some(c) = re!(r"(?i)^place (.+?) at the bottom of your deck$").captures(p) {
        return own_board(&c[1], "move", &[("to", json!("deck"))], vec!["deck"]);
    }
    if let Some(c) = re!(r"(?i)^ko (.+)$").captures(p) {
        // a K.O. by a cost is a K.O. by an effect (8-1-1, 10-2-1-3): [On K.O.] effects and K.O. protection apply
        return own_board(&c[1], "remove", &[], vec!["trash"]);
    }
    // "rest 1 of your opponent's Characters" (as the cost of a replacement): the player picks one of the opponent's Characters
    if let Some(c) = re!(r"(?i)^rest (\d+ of your opponent's .+)$").captures(p) {
        return board_part(&c[1], "rest", &[], vec![], false, true);
    }
    if let Some(c) = re!(r"(?i)^rest (.+)$").captures(p) {
        return own_board(&c[1], "rest", &[], vec![]);
    }
    if let Some(c) = re!(r"(?i)^trash (.+)$").captures(p) {
        // trashed from the field: not a K.O. (10-2-1-3)
        return own_board(&c[1], "move", &[("to", json!("trash"))], vec!["trash"]);
    }
    Err(Fail::NoMatch)
}

/// The feature a cost part the grammar does not translate needs (the labels of the coverage report).
fn gap(p: &str) -> R<Part> {
    let f = if re!(r"(?i)^trash this").is_match(p) {
        "cost-trash-own-card-variant"
    } else if re!(r"(?i)^add \d+ cards? from the top( or bottom)? of your life cards").is_match(p) {
        "cost-life-to-hand"
    } else if re!(r"(?i)^place this (character|stage|card)").is_match(p) {
        "cost-place-other"
    } else if re!(r"(?i)^(place|return) .*(from your trash )?(at|to) (the bottom of )?your deck").is_match(p) {
        "cost-place-from-trash-to-deck"
    } else if re!(r"(?i)^reveal ").is_match(p) {
        "cost-reveal-card"
    } else if re!(r"(?i)^trash .*(from the top of your deck|from your trash)").is_match(p) {
        "cost-trash-from-deck-or-trash"
    } else if re!(r"(?i)^return \d+ (or more )?(of your )?(active )?don!!").is_match(p) || re!(r"(?i)^return \d+ total of your").is_match(p) {
        "cost-return-active-don"
    } else if re!(r"(?i)^return ").is_match(p) {
        "cost-return-card"
    } else if re!(r"(?i)^turn .*face-(up|down)").is_match(p) {
        "life-face-up-down"
    } else if re!(r"(?i)^give .* (power|cost)").is_match(p) {
        "cost-give-power"
    } else if re!(r"(?i)^ko ").is_match(p) {
        "cost-ko-own-character"
    } else if re!(r"(?i)^trash ").is_match(p) {
        "cost-trash-own-card-variant"
    } else if re!(r"(?i)^place ").is_match(p) {
        "cost-place-other"
    } else if re!(r"(?i)^rest ").is_match(p) {
        "cost-rest-other-card"
    } else {
        return unparsed(p);
    };
    needs(f)
}

/// The cost part of an ability ("You may rest 1 of your DON!! cards and trash 1 card from your hand").
pub fn parse_cost(s: &str) -> R<Value> {
    if re!(r"(?i)^(?:you may )?place this (?:card|stage|character) and 1 card from your hand at the bottom of your deck in any order$").is_match(s) {
        return Ok(json!({"move_self": {"to": "deck"}, "choose": [{"block": "move", "to": "deck",
            "count": 1, "order": true, "private": true, "filter": {"side": "self", "zone": "hand"}}]}));
    }

    if let Some(v) = crate::clause_j::cost(s) {
        return Ok(v);
    }
    if let Some(v) = crate::clause_i::cost(s) {
        return Ok(v);
    }
    match parse_cost_one(s) {
        Ok(v) => Ok(v),
        // "trash X or Y": a cost of alternatives, each one part
        Err(e) => crate::clause_i::either_cost(s, parse_cost_one).unwrap_or(Err(e)),
    }
}

fn parse_cost_one(s: &str) -> R<Value> {
    let mut s = s.trim().to_string();
    let mut rest_don: i64 = 0;
    // circled-digit cost symbols
    while let Some(c) = re!(r"^\{DONREST (\d)\}\s*").captures(&s.clone()) {
        rest_don += c[1].parse::<i64>().unwrap();
        s = s[c.get(0).unwrap().end()..].to_string();
    }
    let mut parts: Vec<Part> = Vec::new();
    if rest_don > 0 {
        parts.push(Part { kind: Kind::RestDon(rest_don), from: vec!["cost-area"], to: vec![] });
    }
    // "DON!! -1 You may ..." (the DON!! return, then the rest of the cost)
    if let Some(c) = re!(r"(?i)^don!! ?-(\d+)[,:]?\s*").captures(&s.clone()) {
        parts.push(part(&format!("DON!! -{}", &c[1])).expect("a DON!! return"));
        s = s[c.get(0).unwrap().end()..].to_string();
    }
    let s = re!(r"(?i)^you (?:may|can) ").replace(&s, "").to_string();
    // "DON!! -1 and rest this Character": the rest after the DON!! return
    let s = re!(r"(?i)^and ").replace(&s, "").to_string();
    // a whole part whose object holds "and" ("add 1 of your Characters with a cost of 3 or more and 7000 power or more to ...")
    if !s.is_empty() && parts.is_empty() {
        if let Ok(p) = part(&s) {
            if let Kind::Choose(m) = p.kind {
                return Ok(json!({"choose": [Value::Object(m)]}));
            }
        }
    }
    let pieces: Vec<String> = if s.is_empty() {
        vec![]
    } else {
        re!(r"(?i),\s*(?:then,\s*)?(?:and\s+)?|\s+and\s+").split(&s).map(|x| re!(r"(?i)^you may ").replace(x.trim(), "").to_string()).collect()
    };
    // re-join pieces that are not costs by themselves ("rest this Character and 1 of your ...": the verb carries over)
    let mut last_verb = String::new();
    for piece in pieces {
        let mut p = piece.trim().to_string();
        if let Some(v) = re!(r"(?i)^(rest|trash|add|place|return|reveal|give|turn|ko)\b").captures(&p) {
            last_verb = v[1].to_lowercase();
        } else if !last_verb.is_empty() && re!(r"(?i)^(\d+ |this )").is_match(&p) {
            p = format!("{last_verb} {p}");
        }
        match part(&p) {
            Ok(x) => parts.push(x),
            Err(Fail::NoMatch) => {
                gap(&p)?;
            }
            Err(e) => {
                // a part the object grammar understood but the engine lacks keeps its own name; an unknown phrase is
                // reported under the cost feature it belongs to
                if let Fail::Unparsed(_) = e {
                    gap(&p)?;
                }
                return Err(e);
            }
        }
    }
    if parts.is_empty() {
        return unparsed(&s);
    }
    // Parts may not share an area (one taking cards from where another takes or puts them): their order would matter.
    for (i, a) in parts.iter().enumerate() {
        for (j, b) in parts.iter().enumerate() {
            if i != j && a.from.iter().any(|z| b.from.contains(z) || b.to.contains(z)) {
                return needs("cost-combination");
            }
        }
    }
    let has_self = parts.iter().any(|p| matches!(p.kind, Kind::SelfPart(..)));
    let mut m = Map::new();
    let mut choose = Vec::new();
    for p in parts {
        match p.kind {
            Kind::Field(k, v) | Kind::SelfPart(k, v) => {
                if m.insert(k.to_string(), v).is_some() {
                    return needs("cost-combination");
                }
            }
            Kind::RestDon(n) => {
                if m.contains_key("rest") {
                    return needs("cost-combination");
                }
                m.insert("rest".into(), json!("cost-area"));
                m.insert("amount".into(), json!(n));
            }
            Kind::Choose(mut c) => {
                // The card itself is paid for by its own part ("rest this Character and 1 of your Characters"): the
                // other part takes another card (rules 1-3-2: a card cannot be rested or moved twice by one cost).
                if has_self {
                    if let Some(f) = c.get_mut("filter").and_then(|f| f.as_object_mut()) {
                        f.insert("other_than_source".into(), json!(true));
                    }
                }
                choose.push(Value::Object(c));
            }
        }
    }
    if m.contains_key("tire_self") && m.contains_key("move_self") {
        return needs("cost-combination");
    }
    if !choose.is_empty() {
        m.insert("choose".into(), Value::Array(choose));
    }
    Ok(Value::Object(m))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn costs_of_this_card_and_of_chosen_own_cards() {
        assert_eq!(parse_cost("You may trash this Character").unwrap(), json!({"move_self": {"to": "trash"}}));
        assert_eq!(parse_cost("You may place this Character at the bottom of the owner's deck").unwrap(), json!({"move_self": {"to": "deck"}}));
        let v = parse_cost("You may rest this Character and 1 of your {Crew} type Leader or Stage cards").unwrap();
        assert_eq!(v["tire_self"], json!(true));
        assert_eq!(v["choose"][0]["block"], "rest");
        assert_eq!(v["choose"][0]["filter"]["zones"], json!(["leader", "stage"]));
        assert_eq!(v["choose"][0]["filter"]["other_than_source"], json!(true));
        let v = parse_cost("You may place 3 cards from your trash at the bottom of your deck in any order").unwrap();
        assert_eq!(v["choose"][0], json!({"block": "move", "to": "deck", "count": 3, "order": true, "filter": {"side": "self", "zone": "trash"}}));
        let v = parse_cost("You may add 1 card from the top or bottom of your Life cards to your hand").unwrap();
        assert_eq!(v["life"], json!({"count": 1, "from": "top-or-bottom", "to": "hand"}));
        assert_eq!(parse_cost("You may trash 2 cards from the top of your deck").unwrap(), json!({"mill": 2}));
        assert_eq!(parse_cost("You may trash 1 card from the top or bottom of your Life cards").unwrap(), json!({"life": {"count": 1, "from": "top-or-bottom", "to": "trash"}}));
        assert_eq!(parse_cost("You may rest your Leader or 1 of your Stage cards").unwrap()["choose"][0]["filter"]["zones"], json!(["leader", "stage"]));
        assert_eq!(parse_cost("You may return 2 of your active DON!! cards to your DON!! deck").unwrap(), json!({"return_active_resources": 2}));
        let v = parse_cost("You may give your 1 active Leader -5000 power during this turn").unwrap();
        assert_eq!(v["choose"][0]["filter"], json!({"side": "self", "zone": "leader", "rested": false}));
    }

    #[test]
    fn life_cards_turned_face_up_or_down_as_a_cost() {
        // rules 3-10-2, 1-3-2-1
        assert_eq!(parse_cost("You may turn 1 card from the top of your Life cards face-up").unwrap(), json!({"turn_life": {"count": 1, "face_up": true}}));
        assert_eq!(parse_cost("You may turn 2 cards from the top of your Life cards face-down").unwrap(), json!({"turn_life": {"count": 2, "face_up": false}}));
        let v = parse_cost("You may turn 1 of your face-up Life cards face-down").unwrap();
        assert_eq!(v["choose"][0], json!({"block": "turn-face", "face_up": false, "count": 1, "filter": {"side": "self", "zone": "life", "face_up": true}}));
        // both parts take the top Life card: not translated
        assert_eq!(parse_cost("You may add 1 card from the top of your Life cards to your hand and turn 1 card from the top of your Life cards face-up"), Err(Fail::Needs("cost-combination".into())));
    }

    #[test]
    fn parts_that_share_an_area_are_not_translated() {
        // the card added from Life to the hand could be the one trashed from the hand
        assert_eq!(parse_cost("You may add 1 card from the top of your Life cards to your hand and trash 1 card from your hand"), Err(Fail::Needs("cost-combination".into())));
        // the DON!! rested by the symbol could also be "1 of your cards"
        assert_eq!(parse_cost("{DONREST 1} You may rest 1 of your cards"), Err(Fail::Needs("cost-combination".into())));
        // two areas apart: fine
        assert!(parse_cost("You may trash 1 card from your hand and trash this Character").is_ok());
    }
}
