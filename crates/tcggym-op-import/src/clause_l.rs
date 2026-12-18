//! sentence shapes for the engine pieces built last. Each reader answers `Ok(None)` /
//! `Err(Fail::NoMatch)` for anything it does not read, so the older readers still see it.

use crate::clause::Cx;
use crate::obj::{parse_obj, Count, Ctx};
use crate::text::re;
use crate::{needs, Fail, R};
use serde_json::{json, Value};

/// Sentences that need the actions before them (tried before the older sentence readers).
pub fn sentence(sent: &str, cx: &Cx, actions: &mut [Value]) -> R<Option<Vec<Value>>> {
    let s = sent.trim().trim_end_matches('.');
    // "Reveal up to N X from your hand": the picked cards are shown to every player until the effect is over (rule 11-2-2)
    if let Some(c) = re!(r"(?i)^reveal up to (\d+) (.+?) from your hand$").captures(s) {
        let o = parse_obj(&format!("up to {} {}", &c[1], &c[2]), Ctx::Source)?;
        let k = match o.count {
            Count::UpTo(k) if (1..=8).contains(&k) => k,
            _ => return needs("reveal-card"),
        };
        if o.self_ref.is_some() || o.total.is_some() || o.distinct {
            return needs("reveal-card");
        }
        return Ok(Some(vec![json!({"block": "reveal", "chooser": "self", "filter": o.source_filter(&["hand"]), "pick": {"min": 0, "max": k}})]));
    }
    // "give all of your opponent's Characters -N power during this turn for every DON!! card given to that Character": "that Character"
    // is the card an earlier effect of this card gave DON!! cards to (remembered by it, see `link_memories`); the number of cards
    // given to it is read when this one resolves (rule 8-1-4-1), -N power for each
    if let Some(c) = re!(r"(?i)^(give all of your opponent's characters [+-]\d+ power during this (?:turn|battle)) for every don!! card given to that character$").captures(s) {
        let mut v = crate::clause::strict(&c[1], cx)?;
        let [b] = v.as_mut_slice() else { return needs("scaled-amount") };
        if b["block"] != "bonus" {
            return needs("scaled-amount");
        }
        b["scale"] = json!({"by": {"number": true}, "every": 1});
        let mut out = vec![json!({"block": "recall-attached"})];
        out.append(&mut v);
        return Ok(Some(out));
    }
    // "Play 1 of the revealed cards and play the other card rested (if it has a cost of N or less)": one revealed card enters
    // normally (the player's choice), the other enters rested when it passes the test (rules 3-7, 3-7-5)
    if let Some(c) = re!(r"(?i)^play 1 of the revealed cards and play the other card rested(?: if it has a cost of (\d+) or less)?$").captures(s) {
        let revealed = actions.last().is_some_and(|a| a["block"] == "reveal" && a["filter"]["zone"] == "hand" && a["pick"]["max"] == 2);
        if !revealed {
            return Ok(None);
        }
        let first = json!({"block": "play", "chooser": "self", "cost": {"free": true}, "filter": {"side": "self", "zone": "hand", "face_up": true}, "pick": {"min": 1, "max": 1}, "group_entries": true});
        let mut f = json!({"side": "self", "zone": "hand", "face_up": true});
        if let Some(n) = c.get(1) {
            f["stats"] = json!([{"stat": "cost", "op": "<=", "value": n.as_str().parse::<i64>().unwrap_or(0)}]);
        }
        let second = json!({"block": "play", "chooser": "self", "cost": {"free": true}, "rested": true, "filter": f, "pick": {"min": 1, "max": 1}, "group_entries": true});
        return Ok(Some(vec![first, second]));
    }
    Ok(None)
}

/// "At the start of the game, X" (rule 5-2-1-5-1), alone or after a leader's deck rule ("Under the rules of this game, ... and at the
/// start of the game, X"): the deck rule and a `start-of-game` effect. An effect that takes cards out of the deck ends with a shuffle
/// (rule 5-2-1-5-2: a deck that was changed is shuffled by its owner). `None` for other text.
pub fn start_of_game(body: &str, l: &crate::text::Lead) -> R<Option<(Option<Value>, Value)>> {
    let Some(c) = re!(r"(?is)^(?:(under the rules of this game, .+?) and )?at the start of the game, (.+)$").captures(body.trim()) else { return Ok(None) };
    if !l.timings.is_empty() || !l.keywords.is_empty() || l.don.is_some() || l.turn.is_some() || l.once {
        return needs("deck-rule-effect");
    }
    let rules = match c.get(1) {
        None => None,
        Some(r) => match crate::clause_i::rules(r.as_str())? {
            Some(v) => Some(v),
            None => return needs("deck-rule-effect"),
        },
    };
    let cx = Cx { timing: None };
    let actions = crate::clause::parse_clauses(c[2].trim().trim_end_matches('.'), &cx, true)?;
    Ok(Some((rules, json!({"trigger": "start-of-game", "actions": actions}))))
}

/// Conditions.
pub fn cond(s: &str) -> Option<Value> {
    // "you have any DON!! cards on your field": at least one, in the cost area or given (rule 6-5-5-1)
    if re!(r"(?i)^you have any don!! cards? on your field$").is_match(s.trim()) {
        return Some(json!({"cond": "compare", "left": crate::cond::don_on_field("self"), "op": ">=", "right": {"value": 1}}));
    }
    None
}

/// Continuous sentences: negation of effects (rule 8-2). A negation has no condition (a condition on it would have to be read while
/// negations are worked out, open question 89).
pub fn continuous(s: &str, conds: &[Value]) -> R<Option<Vec<Value>>> {
    // "(If C,) 1 DON!! card placed during your DON!! Phase is given to your Leader": one card of the phase goes to the Leader (rules 6-4-1,
    // 6-5-5-1); its condition is read at turn start (qa_op13 p1/r6).
    if let Some(c) = re!(r"(?i)^(?:if (.+?), )?1 don!! card placed during your don!! phase is given to your leader$").captures(s) {
        let mut all = conds.to_vec();
        if let Some(cond) = c.get(1) {
            all.extend(crate::cond::parse_cond(cond.as_str())?);
        }
        let mut v = json!({"place_given": true});
        if !all.is_empty() {
            v["conditions"] = json!(all);
        }
        return Ok(Some(vec![v]));
    }
    let negation = re!(r"(?i)^your \[on play\] effects are negated$").is_match(s)
        || re!(r#"(?i)^your leader and all of your characters that do not have a type including "[^"]+" have their effects negated$"#).is_match(s);
    if !negation {
        return Ok(None);
    }
    if !conds.is_empty() {
        return needs("negate-effect");
    }
    if re!(r"(?i)^your \[on play\] effects are negated$").is_match(s) {
        return Ok(Some(vec![json!({"negate": {"triggers": ["on-play"]}})]));
    }
    let c = re!(r#"(?i)^your leader and all of your characters that do not have a type including "([^"]+)" have their effects negated$"#).captures(s).unwrap();
    Ok(Some(vec![json!({"filter": {"side": "self", "zones": ["leader", "character"], "no_trait_contains": [c[1].to_string()]}, "negate": "all"})]))
}

/// "That Character" across two effects of one card: where an effect reads the cards given to the card another effect gave DON!! cards to
/// (`recall-attached`), that other effect's `give-resource` is followed by a `remember`. Without such a give the reading is not
/// exact: the effect stays blocked (`select-then-refer`).
pub fn link_memories(t: &mut crate::Translated) {
    let recalls: Vec<usize> = (0..t.effects.len()).filter(|&i| t.effects[i]["actions"].as_array().is_some_and(|a| a.iter().any(|b| b["block"] == "recall-attached"))).collect();
    for &r in &recalls {
        let giver = (0..t.effects.len()).find(|&i| i != r && t.effects[i]["actions"].as_array().is_some_and(|a| a.iter().any(|b| b["block"] == "give-resource" && b["pick"]["max"] == 1 && b["filter"]["side"] == "opponent")));
        match giver {
            Some(i) => {
                if let Some(a) = t.effects[i]["actions"].as_array_mut() {
                    if !a.iter().any(|b| b["block"] == "remember") {
                        let at = a.iter().position(|b| b["block"] == "give-resource").unwrap_or(0);
                        a.insert(at + 1, json!({"block": "remember"}));
                    }
                }
            }
            None => {
                t.effects[r] = json!({"trigger": "on-play", "actions": [{"block": "needs-block:select-then-refer"}]});
                t.needs.push(("select-then-refer".into(), "\"that Character\" has no earlier effect that gave DON!! cards to it".into()));
                t.abilities_ok = t.abilities_ok.saturating_sub(1);
                t.abilities_blocked += 1;
            }
        }
    }
}

/// A whole effect text (tried before the text is split into sentences).
pub fn effect(s: &str, cx: &Cx) -> R<Option<Vec<Value>>> {
    // "Your opponent may return N of their active DON!! cards to their DON!! deck. If they do not, Y": the opponent is asked (rule 8-4-4)
    // and chooses the card; yes only while they have that many active DON!! cards (open information, rule 3-1-4); Y follows a no
    if let Some(c) = re!(r"(?is)^your opponent may return (\d+) of their active don!! cards? to their don!! deck\.\s+if they do not, (.+?)\.?$").captures(s.trim()) {
        let k: i64 = c[1].parse().unwrap_or(1);
        let y = crate::clause::parse_clauses(&c[2], cx, true)?;
        return Ok(Some(vec![json!({"block": "may", "chooser": "opponent",
            "conditions": [{"cond": "count", "filter": {"side": "opponent", "zone": "cost-area", "rested": false}, "op": ">=", "value": k}],
            "actions": [{"block": "return-resources", "from": "field", "count": k, "who": "opponent", "active_only": true}], "else": y})]));
    }
    // "(Earlier sentences.) You may return up to 1 of your opponent's X to the owner's hand. If you do, your opponent plays up to 1 Y from
    // their hand": the player agrees only while a card can be returned; "if you do" is read after the return (the card is no longer
    // on the field and reached the hand); the opponent chooses what to play for free (qa_op13 p7/r1).
    if let Some(c) = re!(r"(?is)^(?:(.*?)\.\s+)?(?:then, )?you may (return up to 1 of your opponent's .+? to the owner's hand)\.\s+if you do, your opponent plays up to 1 (.+?) from their hand\.?$").captures(s.trim()) {
        let mut out = Vec::new();
        if let Some(prefix) = c.get(1) {
            for sent in crate::text::sentences(&format!("{}.", prefix.as_str())) {
                let sent = re!(r"(?i)^then, ").replace(sent.trim().trim_end_matches('.'), "").to_string();
                if !sent.is_empty() {
                    out.extend(crate::clause::parse_clauses(&sent, cx, true)?);
                }
            }
        }
        let mv = crate::clause::parse_clauses(&c[2], cx, true)?;
        let [m] = mv.as_slice() else { return needs("if-you-do") };
        if m["block"] != "move" || m["to"] != "hand" || m["pick"]["max"] != 1 || m["filter"]["side"] != "opponent" {
            return needs("if-you-do");
        }
        let o = parse_obj(&format!("up to 1 {}", &c[3]), Ctx::Source)?;
        if o.self_ref.is_some() || o.kind.as_deref() != Some("character") || !matches!(o.count, Count::UpTo(1)) {
            return needs("opponent-hand-manipulation");
        }
        let mut theirs = o.source_filter(&["hand"]);
        theirs["side"] = json!("opponent");
        out.push(json!({"block": "may", "conditions": [{"cond": "count", "filter": m["filter"].clone(), "op": ">=", "value": 1}], "actions": [
            m.clone(),
            {"block": "check", "conditions": [{"cond": "that-card-in-zone", "zone": "hand"}]},
            {"block": "play", "chooser": "opponent", "cost": {"free": true}, "filter": theirs, "pick": {"min": 0, "max": 1}}
        ]}));
        return Ok(Some(out));
    }
    // "Choose up to 1 A and up to 1 B from your trash. Play 1 card and play the other card rested.": two kept picks, then the play (the
    // player chooses which enters normally, rules 3-7, 3-7-5, 8-4-4)
    if let Some(c) = re!(r"(?is)^choose (up to 1 .+?) and (up to 1 .+?) from your trash\.\s+play 1 card and play the other card rested\.?$").captures(s.trim()) {
        let mut out = Vec::new();
        for what in [&c[1], &c[2]] {
            let o = parse_obj(what, Ctx::Source)?;
            if o.self_ref.is_some() || o.total.is_some() || o.distinct || !matches!(o.count, Count::UpTo(1)) || !matches!(o.kind.as_deref(), Some("character")) {
                return needs("play-variant");
            }
            out.push(json!({"block": "select", "keep": true, "chooser": "self", "filter": o.source_filter(&["trash"]), "pick": {"min": 0, "max": 1}}));
        }
        out.push(json!({"block": "play", "source": "picked", "rested": true, "cost": {"free": true}}));
        return Ok(Some(out));
    }
    // "Select your Leader and 1 Character. Swap the base power of the selected cards with each other during this battle": one Leader
    // and one Character (rules 4-9-2, 4-9-2-1), the values swapped until the battle is over (rule 7-1-5-3)
    if re!(r"(?is)^select your leader and 1 character\.\s+swap the base power of the selected cards with each other during this battle\.?$").is_match(s.trim()) {
        return Ok(Some(vec![json!({"block": "set-base", "stat": "power", "copy": "each-other", "duration": "until-end-of-battle", "target": "chosen", "chooser": "self",
            "filter": {"side": "self", "zones": ["leader", "character"]}, "pick": {"min": 2, "max": 2, "distinct_kinds": true}})]));
    }
    Ok(None)
}

/// Single clauses (tried by `clause::strict`).
pub fn extra(s: &str, cx: &Cx) -> R<Vec<Value>> {
    // "Give up to N DON!! cards from your opponent's cost area to 1 of your opponent's Characters": DON!! cards of either state (the
    // controller chooses how many are active), given to a unit of their owner (rules 6-5-5, 4-4-2)
    if let Some(c) = re!(r"(?i)^give up to (\d+) don!! cards? from your opponent's cost area to 1 of your opponent's (.+)$").captures(s) {
        let o = crate::clause::board_obj(&format!("up to 1 of your opponent's {}", &c[2]), &["character", "leader"], "don-manipulation")?;
        if o.self_ref.is_some() || o.side != crate::obj::Side::Opp {
            return needs("don-manipulation");
        }
        return Ok(vec![json!({"block": "give-resource", "count": c[1].parse::<i64>().unwrap_or(1), "up_to": true, "any_state": true, "filter": o.board_filter(), "chooser": "self", "pick": {"min": 1, "max": 1}})]);
    }
    // "Your opponent's [On Play] effects are negated until the end of your opponent's next turn": a rule on the opponent (rule 8-2-1-1)
    if re!(r"(?i)^your opponent's \[on play\] effects are negated until the end of your opponent's next turn$").is_match(s) {
        return Ok(vec![json!({"block": "player-rule", "rule": "negate-triggers", "triggers": ["on-play"], "who": "opponent", "duration": "end-phase-of-opponent-turn"})]);
    }
    // "up to 1 of your X gains [Rush: Character] and the <Slash> attribute during this turn": keyword flags, with a flag that gives the
    // attribute (the card counts as having it for every filter, rule 2-4)
    if let Some(c) = re!(r"(?i)^(.+?) gains? (\[[^\]]+\]) and the <(strike|slash|ranged|special|wisdom)> attribute during this (turn|battle)$").captures(s) {
        let mut v = crate::clause::strict(&format!("{} gains {} during this {}", &c[1], &c[2], &c[4]), cx)?;
        let [b] = v.as_mut_slice() else { return needs("grant-attribute") };
        if b["block"] != "grant-flag" {
            return needs("grant-attribute");
        }
        b["also"] = json!([format!("attribute-{}", c[3].to_lowercase())]);
        return Ok(v);
    }
    // "..., at the end of this battle" / "at the end of this battle, ...": one clause kept until the battle ends (rule 7-1-5-2)
    if let Some(c) = re!(r"(?i)^(?:at the end of this battle, (.+)|(.+?),? at the end of this battle)$").captures(s) {
        let inner = c.get(1).or(c.get(2)).map(|m| m.as_str().trim()).unwrap_or("");
        if inner.contains('.') || inner.to_lowercase().contains(" and ") || re!(r"(?i)(^then\b|, then\b)").is_match(inner) {
            return needs("delayed-or-long-duration");
        }
        let v = crate::clause::strict(inner, cx)?;
        if v.iter().any(|b| b["block"] == "delayed") {
            return needs("delayed-or-long-duration");
        }
        return Ok(vec![json!({"block": "delayed", "at": "end-of-battle", "actions": v})]);
    }
    // "your opponent rests N of their active DON!! cards at the start of their next Main Phase": kept for that phase (rule 6-5-1)
    if let Some(c) = re!(r"(?i)^your opponent rests (\d+) of their active don!! cards? at the start of their next main phase$").captures(s) {
        let k: i64 = c[1].parse().unwrap_or(1);
        return Ok(vec![json!({"block": "delayed", "at": "start-of-main-phase", "whose": "opponent", "actions": [{"block": "rest-resources", "count": k, "who": "opponent"}]})]);
    }
    // "place any number of X from your trash at the bottom of your deck in any order": a pick of 0 or more, counted (for "for every N cards
    // placed"), placed in the order the owner chooses (rules 4-8-1, 3-1-7, 3-1-8)
    if let Some(c) = re!(r"(?i)^place any number of (.+?) from your trash at the bottom of your deck in any order$").captures(s) {
        let o = parse_obj(&format!("up to 8 {}", &c[1]), Ctx::Source)?;
        if o.self_ref.is_some() || o.total.is_some() || o.distinct || !matches!(o.count, Count::UpTo(8)) {
            return needs("pick-any-number");
        }
        let v = vec![json!({"block": "move", "chooser": "self", "filter": o.source_filter(&["trash"]), "pick": {"min": 0, "max": crate::clause_h::ANY_NUMBER, "count": true}, "to": "deck", "order": true})];
        return Ok(v);
    }
    // "up to 1 rested Character with N or more DON!! cards given will not become active in your opponent's next Refresh Phase": no side
    // is named, but only a card of the opponent is refreshed in their Refresh Phase (a card of yours would not be affected by it)
    if let Some(c) = re!(r"(?i)^up to 1 (rested characters? with .+?) will not become active in your opponent's next refresh phase$").captures(s) {
        return crate::clause::strict(&format!("up to 1 of your opponent's {} will not become active in your opponent's next Refresh Phase", c[1].replacen("Character", "Characters", 1).replacen("character", "Characters", 1)), cx);
    }
    Err(Fail::NoMatch)
}
