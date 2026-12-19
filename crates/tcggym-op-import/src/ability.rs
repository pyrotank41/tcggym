//! Abilities: leading tags, cost, conditions and the effect, assembled into engine effect and continuous entries.

use crate::clause::{parse_clauses, Cx};
use crate::cond::parse_cond;
use crate::obj::{parse_obj, Count, Ctx, Side};
use crate::text::{self, abilities, clean, lead, pattern, re, Lead};
use crate::{needs, unparsed, CardFacts, Fail, Translated, R};
use serde_json::{json, Map, Value};
use std::collections::HashMap;

fn trigger_of(timing: &str) -> &'static str {
    match timing {
        "On Play" | "Main" => "on-play",
        "When Attacking" => "on-attack",
        "On KO" => "on-destroyed",
        "Activate: Main" => "activate",
        "Counter" => "on-response",
        "Trigger" => "on-taken",
        "On Your Opponent's Attack" => "on-opponent-attack",
        "End of Your Turn" => "end-of-turn",
        "End of Your Opponent's Turn" => "end-of-opponent-turn",
        _ => "on-block",
    }
}

fn lead_conditions(l: &Lead) -> Vec<Value> {
    let mut c = vec![];
    if let Some(d) = l.don {
        c.push(json!({"cond": "attached", "op": ">=", "value": d}));
    }
    if let Some(y) = l.turn {
        c.push(json!({"cond": "turn", "whose": if y { "yours" } else { "theirs" }}));
    }
    c
}

/// Find the colon that separates a cost from an effect (outside brackets and quotes; not "Choose one:").
fn split_cost(body: &str) -> Option<(String, String)> {
    let (mut depth, mut quote) = (0i32, false);
    for (i, ch) in body.char_indices() {
        match ch {
            '[' | '{' | '<' => depth += 1,
            ']' | '}' | '>' => depth -= 1,
            '"' => quote = !quote,
            ':' if depth == 0 && !quote => {
                let left = body[..i].trim();
                if re!(r"(?i)(choose|chooses) one$|\bone$").is_match(left) && re!(r"(?i)choose").is_match(left) {
                    return None;
                }
                return Some((left.to_string(), body[i + 1..].trim().to_string()));
            }
            _ => {}
        }
    }
    None
}

/// "Look at N cards from the top of your deck; reveal up to 1 ... and add it to your hand. Then, place the rest ...", with
/// several cards taken, a card played instead, the rest on top, at the top or bottom, or in the trash, and text after the rest
/// (rules 3-1-7, 4-8-1, 11-2-1, 11-3). `None` when the text is not a look at the top of your deck.
fn parse_look(eff: &str, cx: &Cx) -> R<Option<Vec<Value>>> {
    let Some(c) = re!(r"(?is)^(look at|reveal) (up to )?(\d+) cards? from the top of your deck(.*)$").captures(eff.trim()) else { return Ok(None) };
    let revealed = c[1].eq_ignore_ascii_case("reveal");
    let count: i64 = c[3].parse().unwrap();
    let body = c[4].trim().trim_end_matches('.').to_string();
    let mut b = json!({"block": "look-top", "count": count});
    if c.get(2).is_some() {
        // "Look at up to N cards": the player first chooses how many (rule 4-8-1); "reveal up to N" is not a read shape
        if revealed {
            return needs("look-top-variant");
        }
        b["count_up_to"] = json!(true);
    }
    if revealed {
        // "Reveal N cards from the top of your deck and ...": the same shapes, shown to both players (rule 11-2)
        if !re!(r"(?i)^(?:,|and)\s*(?:play|add) up to ").is_match(&body) {
            return Ok(None);
        }
        b["reveal"] = json!(true);
    }
    // The object taken: a filter for the look (its own deck, so the zone is left out).
    let obj = |n: &str, what: &str, play: bool| -> R<(i64, Map<String, Value>)> {
        let k: u32 = n.parse().unwrap_or(0);
        // with its count first (a union "{X} type card or [B]" is read only with the count; without it the two tests would be read
        // together); the phrase on its own when the counted one fails ("[A] or 1 red Event")
        let o = match parse_obj(&format!("up to {n} {what}"), Ctx::Source) {
            Ok(o) => o,
            Err(_) => parse_obj(what, Ctx::Source)?,
        };
        if !matches!(o.count, Count::UpTo(x) | Count::Exact(x) if x == k) && !matches!(o.count, Count::Implicit) {
            return needs("look-top-variant");
        }
        if o.self_ref.is_some() || k == 0 || k > 8 {
            return needs("look-top-variant");
        }
        let mut f = o.filter.clone();
        if re!(r"(?i)^(?:red|green|blue|purple|black|yellow) event or up to \d+ character cards? with a cost of \d+ or more$").is_match(what) {
            if let Some(colors) = f.get_mut("either").and_then(Value::as_array_mut).and_then(|branches| {
                branches.first_mut()?.as_object_mut()?.remove("colors")
            }) {
                f.insert("colors".into(), colors);
            }
        }
        if let Some(kind) = &o.kind {
            f.insert("kind".into(), json!(kind));
        }
        if play {
            let kinds: Vec<String> = match (f.get("kind"), f.get("kinds")) {
                (Some(k), _) => vec![k.as_str().unwrap_or("").to_string()],
                (None, Some(ks)) => ks.as_array().map(|a| a.iter().map(|x| x.as_str().unwrap_or("").to_string()).collect()).unwrap_or_default(),
                (None, None) => {
                    // a played "card" of no named category is a Character or a Stage (rules 3-7-3, 3-8-3)
                    f.insert("kinds".into(), json!(["character", "stage"]));
                    vec![]
                }
            };
            if kinds.iter().any(|k| k == "event" || k == "leader") {
                return needs("play-event-or-leader-by-effect");
            }
        }
        Ok((k as i64, f))
    };
    // `take` 1 with a filter is the block's default (the player may always take none); written only when it says more
    let set_filter = |b: &mut Value, f: Map<String, Value>| {
        if !f.is_empty() {
            b["filter"] = Value::Object(f);
            if b["take"] == 1 && b.get("play").is_none() {
                b.as_object_mut().unwrap().remove("take");
            }
        }
    };
    let rest_text;
    if let Some(t) = re!(r"(?is)^[;,]?\s*(?:then, )?reveal (?:up to (?:a total of )?|a total of up to )(\d+) (.+?)(?:,? and|,) add (?:it|them) to your hand(.*)$").captures(&body) {
        let (k, f) = obj(&t[1], &t[2], false)?;
        b["take"] = json!(k);
        set_filter(&mut b, f);
        rest_text = t[3].to_string();
    } else if let Some(t) = re!(r"(?is)^[;,]?\s*(?:and )?add up to 1 card to the top of your life cards(.*)$").captures(&body) {
        b["to"] = json!("life");
        b["reveal_taken"] = json!(true);
        b["take"] = json!(1);
        b["top"] = json!(true);
        rest_text = t[1].to_string();
    } else if let Some(t) = re!(r"(?is)^[;,]?\s*(?:and )?add up to (\d+) (.+?) to your hand(.*)$").captures(&body) {
        let (k, f) = obj(&t[1], &t[2], false)?;
        b["take"] = json!(k);
        set_filter(&mut b, f);
        rest_text = t[3].to_string();
    } else if let Some(t) = re!(r"(?is)^[;,]?\s*(?:and )?play up to (\d+) (.+?)( rested)?((?:\.|,? and place| then,).*|)$").captures(&body) {
        let (k, f) = obj(&t[1], &t[2], true)?;
        // up to 3 cards played together (they enter once the rest is placed; the rest at the bottom or in the trash only)
        if k > 3 || (k > 1 && b.get("count_up_to").is_some()) {
            return needs("look-top-variant");
        }
        b["take"] = json!(k);
        b["play"] = json!(true);
        if t.get(3).is_some() {
            b["rested"] = json!(true);
        }
        set_filter(&mut b, f);
        rest_text = t[4].to_string();
    } else if let Some(t) = re!(r"(?is)^,?\s*and trash up to (\d+) cards?(.*)$").captures(&body) {
        b["take"] = json!(t[1].parse::<i64>().unwrap());
        b["to"] = json!("trash");
        rest_text = t[2].to_string();
    } else if let Some(t) = re!(r"(?is)^(?:,?\s*and (?:place|return) them|,\s*reorganize them in any order and place them) (?:at|to) the (top or bottom|top) of (?:the|your) deck(?: in any order)?(.*)$").captures(&body) {
        b["take"] = json!(0);
        b["rest"] = json!(if t[1].eq_ignore_ascii_case("top") { "top" } else { "top-or-bottom" });
        return look_tail(b, &t[2], cx).map(Some);
    } else {
        return needs("look-top-variant");
    }
    // where the rest go
    let r = re!(r"(?is)^(?:\.\s*|,\s*)?(?:then,?\s*|and\s+)?").replace(rest_text.trim(), "").to_string();
    let tail;
    if let Some(t) = re!(r"(?is)^place the rest at the bottom of (?:your|the) deck(?: in any order)?(.*)$").captures(&r) {
        // rule 3-1-7: cards placed together are ordered by their owner, also when the text does not say "in any order"
        b["order_rest"] = json!(true);
        tail = t[1].to_string();
    } else if let Some(t) = re!(r"(?is)^trash the rest(.*)$").captures(&r) {
        b["rest"] = json!("trash");
        tail = t[1].to_string();
    } else if let Some(t) = re!(r"(?is)^place the rest at the top or bottom of (?:your|the) deck(?: in any order)?(.*)$").captures(&r) {
        b["rest"] = json!("top-or-bottom");
        tail = t[1].to_string();
    } else {
        return needs("look-top-variant");
    }
    if b["play"] == true && b["take"].as_i64().unwrap_or(1) > 1 && b["rest"] == "top-or-bottom" {
        return needs("look-top-variant");
    }
    look_tail(b, &tail, cx).map(Some)
}

/// The text after the rest is placed ("... and play up to 1 [X] from your hand", ". Then, trash 1 card from your hand").
fn look_tail(b: Value, tail: &str, cx: &Cx) -> R<Vec<Value>> {
    let tail = re!(r"(?is)^(?:\.\s*|,\s*)?(?:then,?\s*|and\s+)?").replace(tail.trim().trim_end_matches('.'), "").trim().to_string();
    let mut out = vec![b];
    if tail.is_empty() {
        return Ok(out);
    }
    let (tc, ta, topt) = parse_effect(&tail, cx)?;
    if topt {
        return needs("optional-first-sentence-only");
    }
    if !tc.is_empty() {
        out.push(json!({"block": "check", "conditions": tc}));
    }
    out.extend(ta);
    Ok(out)
}

/// Join a "choose one:" line with the bullet lines of its options (and a "Then, ..." line right after them) into one
/// ability: `head §option §option §§ tail`.
fn merge_modal(v: Vec<String>) -> Vec<String> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < v.len() {
        if re!(r"(?i)\bchooses? one:$|^apply each of the following effects based on .+:$").is_match(&v[i]) {
            let mut j = i + 1;
            let mut opts = Vec::new();
            while j < v.len() && re!(r"^(?:•|-) ").is_match(&v[j]) {
                opts.push(re!(r"^(?:•|-)\s*").replace(&v[j], "").trim().to_string());
                j += 1;
            }
            if opts.len() >= 2 {
                let mut m = format!("{} §{} §§", v[i], opts.join(" §"));
                if j < v.len() && re!(r"(?i)^then, ").is_match(&v[j]) {
                    m.push(' ');
                    m.push_str(&v[j]);
                    j += 1;
                }
                out.push(m);
                i = j;
                continue;
            }
        }
        out.push(v[i].clone());
        i += 1;
    }
    out
}

/// "Choose one: §A §B §§ Then, ...", "Your opponent chooses one: ...", "Draw 1 card, then choose one: ..." (rule 8-4-4: the
/// choice is made when the effect resolves). Each option is a list of actions; an "if" opening an option is a `check`.
fn parse_modal(s: &str, cx: &Cx) -> R<Option<Vec<Value>>> {
    let Some(c) = re!(r"(?is)^(.*?)\b(your opponent chooses|choose) one: §(.*)$").captures(s) else { return Ok(None) };
    let prefix = re!(r"(?i),?\s*then,?\s*$").replace(c[1].trim(), "").trim().trim_end_matches(',').to_string();
    let opponent = c[2].to_lowercase().starts_with("your opponent");
    let Some((opts, tail)) = c[3].split_once(" §§") else { return unparsed(s) };
    let mut actions = Vec::new();
    if !prefix.is_empty() {
        actions.extend(parse_clauses(&prefix, cx, true)?);
    }
    let tail = re!(r"(?i)^then, ").replace(tail.trim(), "").trim().to_string();
    let mut options = Vec::new();
    for o in opts.split(" §") {
        let (oc, mut oa, oopt) = parse_effect(o.trim(), cx)?;
        if oopt {
            return needs("modal-choice-optional-option");
        }
        if !oc.is_empty() {
            oa.insert(0, json!({"block": "check", "conditions": oc}));
        }
        // an option that is itself a choice of the same player ("at the top or bottom"): its options are options of this choice
        // (the same player chooses both, so every combination is offered either way)
        if let [inner] = oa.as_slice() {
            if inner["block"] == "choose" && inner.get("chooser").is_none() && !opponent {
                for x in inner["options"].as_array().cloned().unwrap_or_default() {
                    options.push(x);
                }
                continue;
            }
        }
        if oa.iter().any(|a| a["block"] == "check" || a["block"] == "choose") && !tail.is_empty() {
            // whether a failed "if" inside an option also stops the text after the list is not settled
            return needs("modal-choice");
        }
        options.push(Value::Array(oa));
    }
    let mut b = json!({"block": "choose", "options": options});
    if opponent {
        b["chooser"] = json!("opponent");
    }
    actions.push(b);
    if !tail.is_empty() {
        let (tc, ta, topt) = parse_effect(&tail, cx)?;
        if topt {
            return needs("optional-first-sentence-only");
        }
        if !tc.is_empty() {
            actions.push(json!({"block": "check", "conditions": tc}));
        }
        actions.extend(ta);
    }
    Ok(Some(actions))
}

/// "Return up to 1 Character with a cost of 1 or less to the owner's hand or place it at the bottom of their deck": two
/// actions on one chosen card, as a choice between the two actions (the same player makes both decisions, and every
/// combination of card and action is offered either way).
fn parse_inline_modal(s: &str, cx: &Cx) -> R<Option<Vec<Value>>> {
    let Some(c) = re!(r"(?i)^((?:ko|return|place) (up to \d+ .+?))(?: to the owner's hand| at the bottom of the owner's deck)?,? or (return it to the owner's hand|place it at the bottom of (?:their|the owner's) deck|ko it)$").captures(s) else {
        return Ok(None);
    };
    let first = c[0][..c[0].len() - c[3].len()].trim().trim_end_matches(',').trim_end_matches(" or").trim().to_string();
    let obj = c[2].trim();
    let second = match c[3].to_lowercase().as_str() {
        "return it to the owner's hand" => format!("Return {obj} to the owner's hand"),
        "ko it" => format!("KO {obj}"),
        _ => format!("Place {obj} at the bottom of the owner's deck"),
    };
    let a = parse_clauses(&first, cx, true)?;
    let b = parse_clauses(&second, cx, true)?;
    Ok(Some(vec![json!({"block": "choose", "options": [a, b]})]))
}

/// The effect part: optional "You may", an "If" prefix, then one or more sentences.
fn parse_effect(eff: &str, cx: &Cx) -> R<(Vec<Value>, Vec<Value>, bool)> {
    if re!(r"(?is)^you may [^.]+\.\s+if you do, ").is_match(eff.trim()) {
        return parse_effect_with(eff, cx, true);
    }
    match parse_effect_with(eff, cx, false) {
        // "You may X. ..." before several sentences: the choice covers X only (a `may` block), not the whole effect
        Err(Fail::Needs(f)) if f == "optional-first-sentence-only" => parse_effect_with(eff, cx, true),
        r => r,
    }
}

fn parse_effect_with(eff: &str, cx: &Cx, keep_may: bool) -> R<(Vec<Value>, Vec<Value>, bool)> {
    let mut s = eff.trim().to_string();
    let mut optional = false;
    if re!(r"(?i)^you may ").is_match(&s) && !keep_may {
        optional = true;
        s = re!(r"(?i)^you may ").replace(&s, "").to_string();
    }
    if let Some(a) = crate::clause_h::look(&s)? {
        return Ok((vec![], a, optional));
    }
    if let Some(a) = parse_look(&s, cx)? {
        return Ok((vec![], a, optional));
    }
    let mut conds = vec![];
    if re!(r"(?i)^you may place all cards in your hand at the bottom of your deck in any order\. if you do, draw cards equal to the number you placed at the bottom of your deck\.?$").is_match(&s) {
        let has_hand = json!({"cond": "zone-count", "zone": "hand", "op": ">", "value": 0});
        let place = json!({"block": "move", "filter": {"side": "self", "zone": "hand"}, "chooser": "all",
            "to": "deck", "order": true, "private": true, "remember_count": true});
        let draw = json!({"block": "draw", "amount": {"number": true}});
        return Ok((vec![], vec![json!({"block": "may", "conditions": [has_hand], "actions": [place, draw]})], false));
    }
    // a replacement rule for the turn opens with "If ... would be ...": it is the whole clause, not a condition (rule 8-1-3-4)
    if re!(r"(?i)^if any of your characters would be ").is_match(&s) && !s.contains(". ") {
        return Ok((vec![], crate::clause::parse_clauses(&s, cx, true)?, optional));
    }
    // "If your Leader has the {X} type, and this Character was played on this turn, ...": one condition of two parts
    s = re!(r"(?i)^(if [^,]+), and ").replace(&s, "$1 and ").to_string();
    if re!(r"(?i)^if ").is_match(&s) {
        let body = s[3..].to_string();
        let mut found = false;
        let mut first_needs: Option<Fail> = None;
        for (i, _) in body.match_indices(", ") {
            if list_goes_on(&body[i + 2..]) {
                continue;
            }
            match parse_cond(&body[..i]) {
                Ok(c) => {
                    conds = c;
                    s = body[i + 2..].trim().to_string();
                    found = true;
                    break;
                }
                Err(Fail::Needs(f)) => {
                    first_needs.get_or_insert(Fail::Needs(f));
                }
                Err(_) => {}
            }
        }
        if !found {
            if let Some(f) = first_needs {
                return Err(f);
            }
            return match crate::clause::classify(&s) {
                Some(f) => needs(f),
                None => unparsed(&s),
            };
        }
    }
    if !conds.is_empty() {
        if let Some(a) = parse_look(&s, cx)? {
            return Ok((conds, a, optional));
        }
    }
    // a look at the top after earlier sentences: "Up to 1 ... gains +1000 power. Then, look at 3 cards from the top ..."
    if let Some(c) = re!(r"(?is)^(.*?\S)\.\s+(?:then,\s+)?((?:look at|reveal) \d+ cards? from the top of your deck\b.*)$").captures(&s) {
        let (hc, mut ha, hopt) = parse_effect(&c[1], cx)?;
        if hopt || !hc.is_empty() {
            return needs("look-top-variant");
        }
        let Some(la) = parse_look(&c[2], cx)? else { return needs("look-top-variant") };
        ha.extend(la);
        return Ok((conds, ha, optional));
    }
    if let Some(a) = crate::clause_f::effect_extra(&s, cx)? {
        return Ok((conds, a, optional));
    }
    if let Some(a) = crate::clause_l::effect(&s, cx)? {
        return Ok((conds, a, optional));
    }
    if let Some(a) = crate::clause_h::effect(&s, cx)? {
        return Ok((conds, a, optional));
    }
    if let Some(a) = parse_modal(&s, cx)? {
        return Ok((conds, a, optional));
    }
    if let Some(a) = parse_inline_modal(s.trim().trim_end_matches('.'), cx)? {
        return Ok((conds, a, optional));
    }
    // a trailing condition on a single sentence: "Draw 1 card if you have 2 or less cards in your hand"
    if text::sentences(&s).len() < 2 && conds.is_empty() {
        if let Some(c) = re!(r"(?i)^(.+?),? if ((?:you|your|there).+)$").captures(&s) {
            if let Ok(cs) = parse_cond(c[2].trim_end_matches('.')) {
                conds = cs;
                s = c[1].to_string();
            }
        }
    }
    // "Select up to 1 of your ... . Your opponent cannot activate [Blocker] if that ... attacks during this turn."
    if let Some(c) = re!(r"(?i)^select up to (\d+) of (.+?)\.\s+your opponent cannot activate \[Blocker\] if that (?:leader or character|character|leader) attacks during this turn\.?$").captures(&s) {
        let o = parse_obj(&c[2], Ctx::Board)?;
        let mut b = json!({"block": "grant-flag", "flag": "unblockable", "target": "chosen", "filter": o.board_filter()});
        if o.max_picks() != 1 {
            return needs("grant-several-targets");
        }
        b["chooser"] = json!("self");
        b["pick"] = json!({"min": 0, "max": 1});
        return Ok((conds, vec![b], optional));
    }
    // "Select up to 1 of ... . If the selected Character attacks during this turn, your opponent cannot activate [Blocker]."
    if let Some(c) = re!(r"(?i)^select up to (\d+) of (.+?)\.\s+if the selected (?:character|leader or character|card) attacks during this turn, your opponent cannot activate \[Blocker\]\.?$").captures(&s) {
        let o = parse_obj(&c[2], Ctx::Board)?;
        if o.max_picks() != 1 || c[1].parse::<u32>().unwrap() != 1 || o.self_ref.is_some() {
            return needs("grant-several-targets");
        }
        let b = json!({"block": "grant-flag", "flag": "unblockable", "target": "chosen", "filter": o.board_filter(), "chooser": "self", "pick": {"min": 0, "max": 1}});
        return Ok((conds, vec![b], optional));
    }
    // "Select up to 1 of ... . The selected Character <does something>.": the same as "Up to 1 of ... <does something>".
    if let Some(c) = re!(r"(?i)^select (up to \d+ of .+?)\.\s+the selected (?:characters?|cards?|leader or character) (.+?)\.?$").captures(&s) {
        let rest = c[2].trim();
        if !re!(r"\.\s").is_match(rest) {
            let whole = format!("{} {}", &c[1], rest);
            match parse_clauses(&whole, cx, false) {
                Ok(v) => return Ok((conds, v, optional)),
                Err(Fail::Needs(f)) => return needs(&f),
                Err(_) => {}
            }
        }
    }
    // "Select all of your opponent's Characters on their field. Until the end of your opponent's next turn, none of the selected
    // Characters can attack unless your opponent trashes N cards from their hand whenever they attack." (open question 99): a status
    // on the Characters selected now, an attack cost paid by their controller each time they attack
    if let Some(c) = re!(r"(?i)^select all of your opponent's characters(?: on their field)?\.\s+until the end of your opponent's next turn, none of the selected characters can attack unless your opponent trashes (\d+) cards? from their hand whenever they attack\.?$").captures(&s) {
        let n: u32 = c[1].parse().unwrap_or(0);
        if n != 2 {
            return needs("attack-cost");
        }
        let b = json!({"block": "grant-flag", "flag": format!("attack-trash-{n}"), "target": "chosen", "filter": {"side": "opponent", "zone": "character"}, "chooser": "all", "duration": "end-phase-of-opponent-turn"});
        return Ok((conds, vec![b], optional));
    }
    // sentences
    let sentences: Vec<String> = text::sentences(&s).into_iter().map(|x| x.trim().trim_end_matches('.').to_string()).filter(|x| !x.is_empty()).collect();
    let mut actions = vec![];
    let mut skip_next = false;
    for (i, sent) in sentences.iter().enumerate() {
        if std::mem::take(&mut skip_next) {
            continue;
        }
        let sent = re!(r"(?i)^then, ").replace(sent, "").to_string();
        let sent = re!(r"^[•-] ").replace(&sent, "").to_string();
        if i == 0 && sent.is_empty() {
            continue;
        }
        // shapes of the one-off cards
        if let Some(v) = crate::clause_l::sentence(&sent, cx, &mut actions)? {
            actions.extend(v);
            continue;
        }
        // shapes of the final sweep
        if let Some(v) = crate::clause_h::sentence(&sent, cx, &mut actions)? {
            actions.extend(v);
            continue;
        }
        // shapes of the very last missing features
        if let Some(v) = crate::clause_j::sentence(&sent, cx, &mut actions)? {
            actions.extend(v);
            continue;
        }
        // shapes of the last missing features
        if let Some(v) = crate::clause_i::sentence(&sent, cx, &mut actions)? {
            actions.extend(v);
            continue;
        }
        let mut sent = sent;
        // "Reveal 1 card from the top of your deck. If that card ... / If the revealed card ...": the effect remembers the card
        // the effect remembers the latest card a step acted on: only steps that act on no card may come between the reveal and
        // the sentence that refers to it
        let revealed = actions.iter().rposition(|a: &Value| a["block"] == "reveal-top" && a["remember"] == true).is_some_and(|at| {
            actions[at + 1..].iter().all(|a| {
                matches!(a["block"].as_str(), Some("check") | Some("draw") | Some("discard") | Some("add-resources") | Some("mill") | Some("add-to-damage"))
                    || (a["block"] == "move" && a["target"] == "that-card")
                    || (a["block"] == "may" && a["actions"].as_array().is_some_and(|v| v.iter().all(|x| x["block"] == "play" && x["source"] == "that-card")))
                    || (a["block"] == "choose" && a["options"].as_array().is_some_and(|o| o.iter().filter_map(|x| x.as_array()).flatten().all(|x| x["target"] == "that-card")))
            })
        });
        if revealed {
            if let Some(c) = re!(r"(?i)^if the revealed card has the chosen cost, (.+)$").captures(&sent) {
                if !actions.iter().any(|a: &Value| a["block"] == "choose-number") {
                    return needs("reveal-card");
                }
                actions.push(json!({"block": "check", "conditions": [{"cond": "that-card-number", "stat": "cost"}]}));
                sent = c[1].to_string();
            } else if let Some(c) = re!(r"(?i)^if (?:that card|the revealed card)(.+?), (.+)$").captures(&sent) {
                let f = that_card_test(&c[1])?;
                actions.push(json!({"block": "check", "conditions": [{"cond": "that-card", "filter": f}]}));
                sent = c[2].to_string();
            } else if let Some(c) = re!(r"(?i)^place (?:the revealed card|the rest) at the (top|bottom) of your deck$").captures(&sent) {
                // only while it lies in the deck (a card an earlier step played stays in play)
                let mut b = json!({"block": "move", "target": "that-card", "to": "deck", "from": "deck"});
                if c[1].eq_ignore_ascii_case("top") {
                    b["top"] = json!(true);
                }
                actions.push(b);
                continue;
            }
        }
        if re!(r"(?i)^activate the \[trigger\] effect of the revealed card$").is_match(&sent) {
            if !actions.last().is_some_and(|a| a["block"] == "reveal" && a["filter"]["zone"] == "hand" && a["pick"]["max"] == 1) {
                return needs("activate-other-effect");
            }
            actions.push(json!({"block": "invoke", "taken": true}));
            continue;
        }
        // "Then, if that Character has N power or less (a cost of N or less), K.O. it": after a step that chose one Character; the
        // card is read as it is now on the field
        let one_chosen = actions.iter().rev().find(|a: &&Value| a["block"] != "check").is_some_and(|a| a["block"] == "grant-flag" && a["flag"] == "effects-negated" && a["pick"]["max"] == 1);
        if one_chosen {
            if let Some(c) = re!(r"(?i)^if that character has (\d+ power or less|a cost of \d+ or less), k\.?o\.? it$").captures(&sent) {
                let f = that_card_test(&format!(" has {}", &c[1]))?;
                actions.push(json!({"block": "check", "conditions": [{"cond": "that-card", "filter": f}]}));
                actions.push(json!({"block": "remove", "target": "that-card"}));
                continue;
            }
        }
        // "You may X. If you do, Y.": a `may` block (rule 8-4-4: chosen while the effect resolves) holding a check that X can be done in
        // full, X and Y; only as the last text of the effect (a failed check ends the effect). "You may X." alone: `may` around X.
        if let Some(c) = re!(r"(?i)^you may (.+)$").captures(&sent) {
            let next_if = sentences.get(i + 1).and_then(|n| re!(r"(?i)^if you do, (.+)$").captures(n).map(|m| m[1].to_string()));
            if let Some(y) = next_if {
                if i + 2 != sentences.len() {
                    return needs("if-you-do");
                }
                let Some((conds, mut xs)) = may_part(&c[1], cx)? else { return needs("if-you-do") };
                let ys = match re!(r"(?i)^that (?:character|card) gains \[(Blocker|Rush|Double Attack|Banish|Unblockable)\] during this (turn|battle)$").captures(&y) {
                    // the card just played
                    Some(k) if xs.iter().any(|b| b["block"] == "play" && b["source"] == "that-card") => {
                        let mut g = json!({"block": "grant-flag", "flag": crate::clause::flag_name(&k[1]), "target": "that-card"});
                        if k[2].eq_ignore_ascii_case("battle") {
                            g["duration"] = json!("until-end-of-battle");
                        }
                        vec![g]
                    }
                    _ => parse_clauses(&y, cx, true)?,
                };
                if conds.is_empty() {
                    // a played card: "if you do" is read after the play (the card is in play)
                    if !xs.iter().any(|b| b["block"] == "play" && b["source"] == "that-card") {
                        return needs("if-you-do");
                    }
                    xs.push(json!({"block": "check", "conditions": [{"cond": "that-card-in-play"}]}));
                } else {
                    xs.insert(0, json!({"block": "check", "conditions": conds}));
                }
                xs.extend(ys);
                actions.push(json!({"block": "may", "actions": xs}));
                skip_next = true;
                continue;
            }
            if keep_may || (i > 0 && parse_clauses(&sent, cx, false).is_err()) {
                let xs = match may_part(&c[1], cx)? {
                    Some((_, xs)) => xs,
                    None => parse_clauses(&c[1], cx, true)?,
                };
                actions.push(json!({"block": "may", "actions": xs}));
                continue;
            }
        }
        // "Play up to 1 ... . If you do, ...": the rest happens only if a card was played (the pick remembers it as "that card"; a pick
        // of none leaves it empty, so the check fails)
        if let Some(c) = re!(r"(?i)^if you do, (.+)$").captures(&sent) {
            let played = actions.last().is_some_and(|a: &Value| a["block"] == "play" && a["chooser"] == "self" && a["pick"]["max"] == 1 && a["filter"]["side"] == "self");
            if !played {
                return needs("if-you-do");
            }
            actions.push(json!({"block": "check", "conditions": [{"cond": "that-card", "filter": {"side": "self"}}]}));
            sent = c[1].to_string();
        }
        // "If that card is a Character, that Character cannot be K.O.'d during this turn" (after a pick of one Leader or Character)
        if let Some(c) = re!(r"(?i)^if that card is a character, that character cannot be k\.?o\.?'d during this (turn|battle)$").captures(&sent) {
            let one = actions.iter().rev().find(|a: &&Value| a["block"] != "check").is_some_and(|a| a["block"] == "bonus" && a["target"] == "chosen" && a["pick"]["max"] == 1);
            if !one {
                return needs("select-then-refer");
            }
            let mut g = json!({"block": "grant-flag", "flag": "cannot-be-koed-in-battle", "also": ["cannot-be-koed-by-effects"], "target": "that-card"});
            if c[1].eq_ignore_ascii_case("battle") {
                g["duration"] = json!("until-end-of-battle");
            }
            actions.push(json!({"block": "check", "conditions": [{"cond": "that-card", "filter": {"kind": "character"}}]}));
            actions.push(g);
            continue;
        }
        // "Then, if ..., ...": the rest of the effect runs only if the condition holds when it is reached (4-10-1, 4-10-2).
        if i > 0 && re!(r"(?i)^if ").is_match(&sent) {
            let body = sent[3..].to_string();
            let mut found = None;
            let mut first_needs: Option<Fail> = None;
            for (k, _) in body.match_indices(", ") {
                if list_goes_on(&body[k + 2..]) {
                    continue;
                }
                match parse_cond(&body[..k]) {
                    Ok(c) => {
                        found = Some((c, body[k + 2..].trim().to_string()));
                        break;
                    }
                    Err(Fail::Needs(f)) => {
                        first_needs.get_or_insert(Fail::Needs(f));
                    }
                    Err(_) => {}
                }
            }
            match found {
                Some((c, rest)) => {
                    actions.push(json!({"block": "check", "conditions": c}));
                    sent = rest;
                }
                None => {
                    if let Some(f) = first_needs {
                        return Err(f);
                    }
                    return match crate::clause::classify(&sent) {
                        Some(f) => needs(f),
                        None => unparsed(&sent),
                    };
                }
            }
        }
        // "that card ...": the card the latest earlier step chose.
        let refer = |actions: &Vec<Value>| -> bool {
            actions.iter().rev().find(|a| a["block"] != "check").is_some_and(|a| {
                matches!(a["block"].as_str(), Some("bonus") | Some("grant-flag") | Some("rest") | Some("ready"))
                    && a["pick"]["max"] == 1
            })
        };
        if let Some(c) = re!(r"(?i)^that card gains \[(Blocker|Rush|Double Attack|Banish|Unblockable)\] during this (turn|battle)$").captures(&sent) {
            if !refer(&actions) {
                return needs("select-then-refer");
            }
            let mut b = json!({"block": "grant-flag", "flag": crate::clause::flag_name(&c[1]), "target": "that-card"});
            if c[2].eq_ignore_ascii_case("battle") {
                b["duration"] = json!("until-end-of-battle");
            }
            actions.push(b);
            continue;
        }
        // "The Character played with this effect gains [Rush] during this turn": the card a play of one card just played
        if let Some(c) = re!(r"(?i)^the character played with this effect gains \[(Blocker|Rush|Double Attack|Banish|Unblockable)\] during this turn$").captures(&sent) {
            let played = actions.iter().rev().find(|a: &&Value| a["block"] != "check").is_some_and(|a| a["block"] == "play" && a["chooser"] == "self" && a["pick"]["max"] == 1);
            if !played {
                return needs("select-then-refer");
            }
            actions.push(json!({"block": "grant-flag", "flag": crate::clause::flag_name(&c[1]), "target": "that-card"}));
            continue;
        }
        if let Some(c) = re!(r"(?i)^that card gains an additional ([+-]\d+) power(?: during this (battle|turn))?$").captures(&sent) {
            if !refer(&actions) {
                return needs("select-then-refer");
            }
            let mut b = json!({"block": "bonus", "stat": "power", "amount": c[1].parse::<i64>().unwrap(), "target": "that-card"});
            match c.get(2).map(|m| m.as_str().to_lowercase()).as_deref() {
                Some("battle") => b["duration"] = json!("until-end-of-battle"),
                Some(_) => {}
                // open question 51 (provisional): no duration named
                None => match crate::clause::NO_DURATION {
                    Some(d) => b["duration"] = json!(d),
                    None => return needs("duration-unspecified"),
                },
            }
            actions.push(b);
            continue;
        }
        let v = parse_clauses(&sent, cx, true)?;
        if v.iter().any(|b| b["copy"] == "that-card") && !actions.last().is_some_and(|a: &Value| a["block"] == "select") {
            return needs("select-then-refer");
        }
        actions.extend(v);
    }
    if sentences.len() > 1 {
        optional = false;
        // "You may" before several sentences: the choice is not for the whole effect
        if re!(r"(?i)^you may ").is_match(eff.trim()) && !keep_may {
            return needs("optional-first-sentence-only");
        }
    }
    if actions.is_empty() {
        return unparsed(eff);
    }
    Ok((conds, actions, optional))
}

/// The test on the revealed card: `'s type includes "Q"`, ` is a {T} type Character card with a cost of 2 or less`, ` has a cost of
/// 4 or more` (printed data: the card lies in the deck, where no effect changes it).
pub(crate) fn that_card_test(rest: &str) -> R<Value> {
    if let Some(c) = re!(r#"(?i)^'s type includes "([^"]+)"$"#).captures(rest.trim_end()) {
        return Ok(json!({"trait_contains": [&c[1]]}));
    }
    let Some(c) = re!(r"(?i)^ (is|has) (.+)$").captures(rest.trim_end()) else { return needs("reveal-card") };
    let phrase = if c[1].eq_ignore_ascii_case("has") { format!("a card with {}", &c[2]) } else { c[2].to_string() };
    let o = parse_obj(&phrase, Ctx::Source)?;
    if o.self_ref.is_some() || !matches!(o.count, Count::Exact(1) | Count::Implicit) {
        return needs("reveal-card");
    }
    let mut f = o.filter.clone();
    if let Some(k) = &o.kind {
        f.insert("kind".into(), json!(k));
    }
    if f.is_empty() {
        return needs("reveal-card");
    }
    Ok(Value::Object(f))
}

/// The cards a protection holds against: "<Slash> attribute cards / Characters / Leaders or Characters", "Leaders", "Characters
/// without the <Slash> attribute", "your opponent's Characters with 5000 base power or less" (rules 1-3-3, 10-2-1-3).
fn vs_filter(p: &str) -> Option<Value> {
    let kinds = |w: &str| -> Option<Value> {
        match w.to_lowercase().as_str() {
            "cards" => Some(json!({})),
            "characters" => Some(json!({"kind": "character"})),
            "leaders" => Some(json!({"kind": "leader"})),
            "leaders or characters" => Some(json!({"kinds": ["leader", "character"]})),
            _ => None,
        }
    };
    if let Some(c) = re!(r"(?i)^[<＜]([^>＞]+)[>＞] attribute (cards|characters|leaders or characters|leaders)$").captures(p) {
        let mut f = kinds(&c[2])?;
        f["attributes"] = json!({"any": [c[1].trim().to_lowercase()]});
        return Some(f);
    }
    if let Some(c) = re!(r"(?i)^(characters|leaders|leaders or characters) without the [<＜]([^>＞]+)[>＞] attribute$").captures(p) {
        let mut f = kinds(&c[1])?;
        f["attributes"] = json!({"not": [c[2].trim().to_lowercase()]});
        return Some(f);
    }
    if let Some(c) = re!(r"(?i)^(characters|leaders|leaders or characters)$").captures(p) {
        return kinds(&c[1]);
    }
    if let Some(c) = re!(r"(?i)^your opponent's characters with (\d+) base power or less$").captures(p) {
        return Some(json!({"side": "opponent", "kind": "character", "base_stats": [{"stat": "power", "op": "<=", "value": c[1].parse::<i64>().ok()?}]}));
    }
    None
}

/// A continuous sentence: "this Character gains +1000 power", "gains [Blocker]", "cannot attack", "your {T} type Characters get +1000 power".
fn continuous_clause(s: &str, conds: &[Value]) -> R<Vec<Value>> {
    let s = s.trim().trim_end_matches('.').trim();
    let mk = |extra: Value| {
        let mut m = extra.as_object().unwrap().clone();
        if !conds.is_empty() {
            m.insert("conditions".into(), json!(conds));
        }
        Value::Object(m)
    };
    // ---- a sentence of its own condition, and two parts joined by "and"
    // "If you have a Character with a cost of 8 or more, this Leader gains +1000 power" (a later sentence with its own condition)
    if re!(r"(?i)^if ").is_match(s) {
        for (i, _) in s.match_indices(", ").filter(|(i, _)| !list_goes_on(&s[i + 2..])) {
            if let Ok(c) = parse_cond(&s[3..i]) {
                let mut all = conds.to_vec();
                all.extend(c);
                let mut effects = continuous_clause(&s[i + 2..], &all)?;
                if re!(r"(?i)^if (?:you only have|the only characters on your field are) characters? (?:with a cost|without a counter)\b").is_match(s) {
                    for effect in &mut effects {
                        effect["after_continuous"] = json!(true);
                    }
                }
                return Ok(effects);
            }
        }
    }
    // ---- negation by a continuous effect
    if let Some(v) = crate::clause_l::continuous(s, conds)? {
        return Ok(v);
    }
    // ---- base values set by a continuous effect, and other shapes
    if let Some(v) = crate::clause_i::continuous(s, conds)? {
        return Ok(v);
    }
    if let Some(v) = crate::clause_h::continuous(s, conds)? {
        return Ok(v);
    }
    // "this Character gains +1000 power, and all of your {X} type Characters gain +2 cost", "This Character gains +12 cost, and if
    // it is your opponent's turn, this Character gains +3000 power": two continuous effects
    if let Some((a, b)) = s.split_once(", and ") {
        if let (Ok(mut x), Ok(y)) = (continuous_clause(a, conds), continuous_clause(b, conds)) {
            x.extend(y);
            return Ok(x);
        }
    }
    // "gains [Double Attack] and +2000 power", "gain [Rush] and +1000 power", "gains +2000 power and +5 cost" (any subject)
    if let Some(c) = re!(r"(?i)^(.+?) (gains?|gets?) (\[[^\]]+\]|[+-]\d+ (?:power|cost)) and (\[[^\]]+\]|[+-]\d+ (?:power|cost))$").captures(s) {
        if let (Ok(mut x), Ok(y)) = (continuous_clause(&format!("{} {} {}", &c[1], &c[2], &c[3]), conds), continuous_clause(&format!("{} {} {}", &c[1], &c[2], &c[4]), conds)) {
            x.extend(y);
            return Ok(x);
        }
    }
    // "this Character cannot be removed from the field by your opponent's effects and gains +2000 power"
    if let Some(c) = re!(r"(?i)^(this (?:character|leader)) (cannot be .+?) and (gains? .+)$").captures(s) {
        if let (Ok(mut x), Ok(y)) = (continuous_clause(&format!("{} {}", &c[1], &c[2]), conds), continuous_clause(&format!("{} {}", &c[1], &c[3]), conds)) {
            x.extend(y);
            return Ok(x);
        }
    }
    // "your [A] and all your Characters with ... gain +2000 power": a single bonus for the combined subjects
    if let Some(c) = re!(r"(?i)^((?:all of )?your .+?) and ((?:all (?:of )?your|this) .+?) (gains?) (.+)$").captures(s) {
        let b = re!(r"(?i)^all your\b").replace(&c[2], "all of your").to_string();
        if let (Ok(mut x), Ok(y)) = (continuous_clause(&format!("{} {} {}", &c[1], &c[3], &c[4]), conds), continuous_clause(&format!("{} {} {}", b, &c[3], &c[4]), conds)) {
            if let ([left], [right]) = (x.as_slice(), y.as_slice()) {
                if let (Some(left_filter), Some(right_filter)) = (left.get("filter"), right.get("filter")) {
                    if (left["amount"].is_i64() && right["amount"] == left["amount"] && left["stat"] == right["stat"])
                        && left_filter["side"] == right_filter["side"]
                        && [left_filter, right_filter].iter().all(|filter| ["either", "only_source", "other_than_source"].iter().all(|key| filter.get(key).is_none()))
                    {
                        let mut combined = left.clone();
                        combined["filter"] = json!({"side": left_filter["side"], "either": [left_filter, right_filter]});
                        return Ok(vec![combined]);
                    }
                }
            }
            x.extend(y);
            return Ok(x);
        }
    }
    if let Some(c) = re!(r"(?i)^this (character|leader) (?:gains?|gets?) \[(Blocker|Rush|Double Attack|Banish|Unblockable)\] and ([+-]\d+) (power|cost)$").captures(s) {
        let flag = flag_of(&c[2]);
        return Ok(vec![mk(json!({"flag": flag})), mk(json!({"stat": c[4].to_lowercase(), "amount": c[3].parse::<i64>().unwrap()}))]);
    }
    // "+1000 power for every 2 cards in your trash", also "+1000 power and +1 cost for every ..."
    if let Some(c) = re!(r"(?i)^this (character|leader) (?:gains?|gets?) ([+-]\d+) (power|cost)(?: and ([+-]\d+) (power|cost))? for (?:every|each) (.+)$").captures(s) {
        let Some(scale) = crate::cond::scale_of(&c[6]) else { return needs("scaled-amount") };
        let mut out = vec![mk(json!({"stat": c[3].to_lowercase(), "amount": c[2].parse::<i64>().unwrap(), "scale": scale}))];
        if let (Some(a), Some(st)) = (c.get(4), c.get(5)) {
            out.push(mk(json!({"stat": st.as_str().to_lowercase(), "amount": a.as_str().parse::<i64>().unwrap(), "scale": scale})));
        }
        return Ok(out);
    }
    // a protection against some cards only: "cannot be K.O.'d in battle by ..." / "cannot be K.O.'d by effects of ..."
    if let Some(c) = re!(r"(?i)^this character cannot be k\.?o\.?'d (in battle by|by effects of) (.+?)(?: and gains ([+-]\d+) power)?$").captures(s) {
        let Some(vs) = vs_filter(c[2].trim()) else { return needs("ko-immunity-variant") };
        let flag = if c[1].to_lowercase().starts_with("in battle") { "cannot-be-koed-in-battle" } else { "cannot-be-koed-by-effects" };
        let mut out = vec![mk(json!({"flag": flag, "vs": vs}))];
        if let Some(a) = c.get(3) {
            out.push(mk(json!({"stat": "power", "amount": a.as_str().parse::<i64>().unwrap()})));
        }
        return Ok(out);
    }
    if let Some(c) = re!(r"(?i)^this (character|leader|card) (?:gains?|gets?) ([+-]\d+) (power|cost)$").captures(s) {
        return Ok(vec![mk(json!({"stat": c[3].to_lowercase(), "amount": c[2].parse::<i64>().unwrap()}))]);
    }
    if let Some(c) = re!(r"(?i)^this (character|leader) (?:gains?|gets?) \[(Blocker|Rush|Double Attack|Banish|Unblockable)\]$").captures(s) {
        return Ok(vec![mk(json!({"flag": flag_of(&c[2])}))]);
    }
    // rule 10-1-6-1: "this Character gains [Rush: Character]" (under the sentence's condition, if any)
    if re!(r"(?i)^this character (?:gains?|gets?) \[Rush: Character\]$").is_match(s) {
        return Ok(vec![mk(json!({"flag": "rush-character"}))]);
    }
    // two keywords, or one keyword under a trailing condition ("... gains [Double Attack] if you have 5 or more cards in your hand")
    if let Some(c) = re!(r"(?i)^this (?:character|leader) (?:gains?|gets?) \[(Blocker|Rush|Double Attack|Banish|Unblockable)\] and \[(Blocker|Rush|Double Attack|Banish|Unblockable)\]$").captures(s) {
        return Ok(vec![mk(json!({"flag": flag_of(&c[1])})), mk(json!({"flag": flag_of(&c[2])}))]);
    }
    if let Some(c) = re!(r"(?i)^this (?:character|leader) (?:gains?|gets?) \[(Blocker|Rush|Double Attack|Banish|Unblockable)\] if (.+)$").captures(s) {
        let extra = parse_cond(&c[2])?;
        let mut all: Vec<Value> = conds.to_vec();
        all.extend(extra);
        return Ok(vec![json!({"conditions": all, "flag": flag_of(&c[1])})]);
    }
    if let Some(c) = re!(r"(?i)^this card in your hand has a \+(\d+) counter$").captures(s) {
        return Ok(vec![mk(json!({"in_hand": true, "stat": "counter", "amount": c[1].parse::<i64>().unwrap()}))]);
    }
    // a keyword for other cards of yours ("All of your ... Characters gain [Blocker]", "Your [Name] gains [Blocker]")
    if let Some(c) = re!(r"(?i)^((?:all of )?your .+?) (?:gains?|gets?) \[(Blocker|Rush|Double Attack|Banish|Unblockable)\]$").captures(s) {
        let o = parse_obj(&c[1], Ctx::Board)?;
        if o.self_ref.is_some() || !matches!(o.count, Count::All | Count::Implicit) || o.zones.iter().any(|z| z == "stage") || o.side != Side::Mine {
            return needs("stat-or-keyword-variant");
        }
        return Ok(vec![mk(json!({"filter": o.board_filter(), "flag": flag_of(&c[2])}))]);
    }
    // "cannot attack unless X": cannot attack while X does not hold
    if let Some(c) = re!(r"(?i)^this (?:character|leader) cannot attack unless (.+)$").captures(s) {
        let cs = parse_cond(&c[1])?;
        let [one] = cs.as_slice() else { return needs("restriction-effect") };
        let Some(not) = negate_cond(one) else { return needs("restriction-effect") };
        let mut all: Vec<Value> = conds.to_vec();
        all.push(not);
        return Ok(vec![json!({"conditions": all, "flag": "cannot-attack"})]);
    }
    if re!(r"(?i)^this (character|leader) cannot attack$").is_match(s) {
        return Ok(vec![mk(json!({"flag": "cannot-attack"}))]);
    }
    if re!(r"(?i)^this (character|leader) cannot be KO'd by effects$").is_match(s) {
        return Ok(vec![mk(json!({"flag": "cannot-be-koed-by-effects"}))]);
    }
    if re!(r"(?i)^this character cannot be ko'd or rested by your opponent's effects$").is_match(s) {
        return Ok(vec![
            mk(json!({"flag": "cannot-be-koed-by-opponent-effects"})),
            mk(json!({"flag": "cannot-be-rested-by-opponent-effects"})),
        ]);
    }
    // protections (rules 10-2-1-3, 1-3-3, 4-11), with an added keyword or power
    let prot = r"(ko'd by effects|ko'd by your opponent's effects|ko'd in battle|removed from the field by your opponent's effects|rested|rested by your opponent's effects)";
    if let Some(c) = regex::Regex::new(&format!(r"(?i)^this (?:character|leader) (?:gains ([+-]\d+) power and )?cannot be {prot}(?: and gains \[(Blocker|Rush|Double Attack|Banish|Unblockable)\])?$")).unwrap().captures(s) {
        let Some(flag) = crate::clause::protection_flag(&c[2]) else { return needs("ko-immunity-variant") };
        let mut out = vec![mk(json!({"flag": flag}))];
        if let Some(k) = c.get(3) {
            out.push(mk(json!({"flag": flag_of(k.as_str())})));
        }
        if let Some(a) = c.get(1) {
            out.push(mk(json!({"stat": "power", "amount": a.as_str().parse::<i64>().unwrap()})));
        }
        return Ok(out);
    }
    if let Some(c) = regex::Regex::new(&format!(r"(?i)^((?:all of )?your .+?) cannot be {prot}$")).unwrap().captures(s) {
        let Some(flag) = crate::clause::protection_flag(&c[2]) else { return needs("ko-immunity-variant") };
        let o = parse_obj(&c[1], Ctx::Board)?;
        if o.self_ref.is_some() || !matches!(o.count, Count::All | Count::Implicit) || o.zones.iter().any(|z| z == "stage") || o.side != Side::Mine {
            return needs("ko-immunity-variant");
        }
        return Ok(vec![mk(json!({"filter": o.board_filter(), "flag": flag}))]);
    }
    // "{T} type Characters other than your [X] cannot be K.O.'d in battle": the written "your" is read for the whole phrase, so the
    // Characters are the player's own (open question 82)
    if let Some(c) = re!(r"(?i)^(\{[^}]+\} type characters) other than your \[([^\]]+)\] cannot be ko'd in battle$").captures(s) {
        let o = parse_obj(&format!("your {}", &c[1]), Ctx::Board)?;
        let mut f = o.board_filter();
        f["names"] = json!({"not": [c[2].to_string()]});
        return Ok(vec![mk(json!({"filter": f, "flag": "cannot-be-koed-in-battle"}))]);
    }
    if re!(r"(?i)^this (character|leader) cannot be KO'd in battle$").is_match(s) {
        return Ok(vec![mk(json!({"flag": "cannot-be-koed-in-battle"}))]);
    }
    // rules 3-7-5, 1-3-1: "Your Character cards are played rested" (a rule on the cards you play, while this card is on the field)
    if re!(r"(?i)^your character cards are played rested$").is_match(s) {
        return Ok(vec![mk(json!({"play_rested": {"kind": "character"}}))]);
    }
    // rule 1-3-1: the text takes precedence over 7-1-1-2 (only rested Characters may be attacked)
    if re!(r"(?i)^this (character|leader) can also attack (?:your opponent's )?active characters$").is_match(s) {
        return Ok(vec![mk(json!({"flag": "can-attack-active"}))]);
    }
    if re!(r"(?i)can also attack (?:your opponent's )?active characters$").is_match(s) {
        return needs("attack-active-characters");
    }
    // rule 10-1-6-1
    if re!(r"(?i)^this character can attack characters on the turn in which it is played$").is_match(s) {
        return Ok(vec![mk(json!({"flag": "rush-character"}))]);
    }
    if let Some(c) = re!(r"(?i)^(your .+?) can attack characters on the turn in which they are played$").captures(s) {
        let o = parse_obj(&c[1], Ctx::Board)?;
        if o.self_ref.is_some() || !matches!(o.count, Count::All | Count::Implicit) || o.zones != ["character"] {
            return needs("rush-character");
        }
        return Ok(vec![mk(json!({"filter": o.board_filter(), "flag": "rush-character"}))]);
    }
    if let Some(c) = re!(r"(?i)^give this card in your hand ([+-]\d+) cost$").captures(s) {
        // Rule 2-8-2: the text says where it works (the hand); it changes this card's own cost there.
        return Ok(vec![mk(json!({"in_hand": true, "cost": c[1].parse::<i64>().unwrap()}))]);
    }
    if let Some(c) = re!(r"(?i)^give this (character|leader) ([+-]\d+) (power|cost)$").captures(s) {
        return Ok(vec![mk(json!({"stat": c[3].to_lowercase(), "amount": c[2].parse::<i64>().unwrap()}))]);
    }
    if let Some(c) = re!(r"(?i)^(?:give )?(.+?)(?: (?:gains?|gets?))? ([+-]\d+) (power|cost)$").captures(s) {
        let o = parse_obj(&c[1], Ctx::Board)?;
        if o.self_ref.is_none() && matches!(o.count, Count::All | Count::Implicit) && o.zones.iter().all(|z| z != "stage") {
            if o.zones.len() == 1 && o.zones[0] == "leader" && o.side == Side::Mine && o.filter.is_empty() || true {
                return Ok(vec![mk(json!({"filter": o.board_filter(), "stat": c[3].to_lowercase(), "amount": c[2].parse::<i64>().unwrap()}))]);
            }
        }
        return needs("continuous-up-to-target");
    }
    match crate::clause::classify(s) {
        Some(f) => needs(f),
        None => unparsed(s),
    }
}

/// An effect text with no condition or "you may" of its own, as blocks (for the readers of other modules).
pub fn effect_blocks(s: &str, cx: &Cx) -> R<Vec<Value>> {
    let (c, a, opt) = parse_effect(s, cx)?;
    if !c.is_empty() || opt {
        return needs("mid-effect-condition");
    }
    Ok(a)
}

/// A continuous sentence under conditions (for the readers of other modules).
pub fn continuous_text(s: &str, conds: &[Value]) -> R<Vec<Value>> {
    continuous_clause(s, conds)
}

/// The opposite of a count or comparison condition (`None` for other kinds).
fn negate_cond(c: &Value) -> Option<Value> {
    let op = match c["op"].as_str()? {
        ">=" => "<",
        "<" => ">=",
        "<=" => ">",
        ">" => "<=",
        "==" => "!=",
        "!=" => "==",
        _ => return None,
    };
    if !matches!(c["cond"].as_str(), Some("count") | Some("compare") | Some("zone-count")) {
        return None;
    }
    let mut n = c.clone();
    n["op"] = json!(op);
    Some(n)
}

fn flag_of(w: &str) -> &'static str {
    match w.to_lowercase().as_str() {
        "rush: character" => "rush-character",
        "blocker" => "blocker",
        "rush" => "rush",
        "double attack" => "double-attack",
        "banish" => "banish",
        _ => "unblockable",
    }
}

enum Done {
    Effect(Value),
    /// One sentence that is several effects (one per event it names).
    Effects(Vec<Value>),
    Continuous(Vec<Value>),
    Flags(Vec<String>),
    /// Changes to the rules of the game (a leader's deck rules and deck-out rule).
    Rules(Value),
    /// A leader's deck rules (if any) and an effect processed at the start of the game (rule 5-2-1-5-1).
    RulesAndEffect(Option<Value>, Value),
    AlsoName(String),
    AlsoNames(Vec<String>),
    AnyCopies,
}

/// Translate one ability. `copies` holds the effects already built, by timing tag, for "Activate this card's [X] effect".
fn ability(ab: &str, l: &Lead, copies: &HashMap<&'static str, Value>, failed: &HashMap<&'static str, Fail>, counter_body: Option<&str>) -> R<Done> {
    if let Some(b) = &l.bad {
        return unparsed(b);
    }
    let conds0 = lead_conditions(l);
    if l.body.is_empty() {
        if !l.timings.is_empty() || l.keywords.is_empty() {
            return unparsed(ab);
        }
        let names: Vec<&str> = l.keywords.iter().map(|k| flag_of(k)).collect();
        if conds0.is_empty() {
            return Ok(Done::Flags(names.iter().map(|x| x.to_string()).collect()));
        }
        return Ok(Done::Continuous(names.iter().map(|f| json!({"conditions": conds0, "flag": f})).collect()));
    }
    let body = l.body.trim_end_matches('.').trim();
    // rules 5-1-2-3, 5-1-2-4: a deck-construction text of the card itself
    if re!(r"(?i)^under the rules of this game, you may have any number of this card in your deck$").is_match(body) {
        if !l.timings.is_empty() || !l.keywords.is_empty() || l.don.is_some() || l.turn.is_some() || l.once {
            return needs("deck-copy-limit-exception");
        }
        return Ok(Done::AnyCopies);
    }
    // "At the start of the game, X" (also after a deck rule: "Under the rules of this game, ... and at the start of the game, X")
    if let Some((r, e)) = crate::clause_l::start_of_game(body, l)? {
        return Ok(Done::RulesAndEffect(r, e));
    }
    // "Under the rules of this game, ..." deck and deck-out rules of a leader (rules 5-1-2, 1-2-1-1-2, 1-3-1)
    if let Some(r) = crate::clause_i::rules(body)? {
        if !l.timings.is_empty() || !l.keywords.is_empty() || l.don.is_some() || l.turn.is_some() || l.once {
            return needs("deck-rule-effect");
        }
        return Ok(Done::Rules(r));
    }
    // "This card in your hand cannot be played by effects": a printed keyword
    if re!(r"(?i)^this card in your hand cannot be played by effects$").is_match(body) {
        if !l.timings.is_empty() || !l.keywords.is_empty() || l.don.is_some() || l.turn.is_some() || l.once {
            return needs("restriction-effect");
        }
        return Ok(Done::Flags(vec!["cannot-be-played-by-effects".to_string()]));
    }
    if re!(r"(?i)^under the rules of this game, you may have any number").is_match(body) {
        return needs("deck-copy-limit-exception");
    }
    if let Some(c) = re!(r"(?i)^also treat this card's name as \[([^\]]+)\] according to the rules$").captures(body) {
        // Rules 2-1-3, 8-1-3-3-3: the card has the extra name in every area, deck construction included.
        if !l.timings.is_empty() || !l.keywords.is_empty() || l.don.is_some() || l.turn.is_some() {
            return needs("name-alias");
        }
        return Ok(Done::AlsoName(c[1].to_string()));
    }
    if re!(r"(?i)^also treat this card's name as").is_match(body) {
        return needs("name-alias");
    }
    // "Under the rules of this game, also treat this card's name as [A] and [B]": two extra names (rules 2-1-3, 8-1-3-3-3)
    if let Some(c) = re!(r"(?i)^under the rules of this game, also treat this card's name as \[([^\]]+)\] and \[([^\]]+)\]$").captures(body) {
        if !l.timings.is_empty() || !l.keywords.is_empty() || l.don.is_some() || l.turn.is_some() {
            return needs("name-alias");
        }
        return Ok(Done::AlsoNames(vec![c[1].to_string(), c[2].to_string()]));
    }
    if !l.keywords.is_empty() {
        return unparsed(ab);
    }
    let Some(&timing) = l.timings.first() else {
        // "At the end of a battle in which this Character battles your opponent's Character (with a cost of N or less), X": the end of
        // the battle (rule 7-1-5), with the Character it battled as "that card"
        if let Some(v) = crate::clause_h::battle_end(body, &conds0, l.once)? {
            return Ok(Done::Effect(v));
        }
        // "If this Character battles your opponent's Character, ..." (rule 7-1-5-2 lists "if this ... battles" with the end of the
        // battle; open question 71, provisional reading), also "When this Character battles <A> attribute Characters, ..."
        let attr_battle = re!(r"(?i)^(?:if|when) this (?:character|leader) battles (<[^>]+> attribute characters?), (.+)$").captures(body);
        if let Some(c) = attr_battle {
            let o = parse_obj(&format!("your opponent's {}", &c[1]), Ctx::Board)?;
            if o.zones != ["character"] || o.side != Side::Opp || !matches!(o.count, Count::Implicit | Count::All) {
                return Err(Fail::NoMatch);
            }
            let mut when = o.board_filter();
            when["kind"] = json!("character");
            if let Some(m) = when.as_object_mut() {
                m.remove("zone");
                m.remove("zones");
            }
            let (cnds, actions, _opt) = parse_effect(&c[2], &Cx::default())?;
            if !cnds.is_empty() {
                return needs("mid-effect-condition");
            }
            let mut e = Map::new();
            e.insert("trigger".into(), json!("on-battle-end"));
            if !conds0.is_empty() {
                e.insert("conditions".into(), json!(conds0));
            }
            if l.once {
                e.insert("once_per_turn".into(), json!("card"));
            }
            e.insert("when".into(), when);
            e.insert("actions".into(), json!(actions));
            return Ok(Done::Effect(Value::Object(e)));
        }
        if let Some(c) = re!(r"(?i)^(?:if|when) this (?:character|leader) battles your opponent's (character|leader)(?: card)?, (.+)$").captures(body) {
            let (cn, actions) = {
                let (cnds, acts, _opt) = parse_effect(&c[2], &Cx::default())?;
                if !cnds.is_empty() {
                    return needs("mid-effect-condition");
                }
                (c[1].to_lowercase(), acts)
            };
            let mut e = Map::new();
            e.insert("trigger".into(), json!("on-battle-end"));
            if !conds0.is_empty() {
                e.insert("conditions".into(), json!(conds0));
            }
            if l.once {
                e.insert("once_per_turn".into(), json!("card"));
            }
            e.insert("when".into(), json!({"side": "opponent", "kind": cn}));
            e.insert("actions".into(), json!(actions));
            return Ok(Done::Effect(Value::Object(e)));
        }
        // Rule 8-1-3-4: "(If <condition> and) this Character would be removed from the field / K.O.'d (in battle), you may trash 1
        // card from your hand instead" (a replacement effect of the card itself)
        if let Some(c) = re!(r"(?i)^if (?:(.+?) and )?this character would be (removed from the field|k\.?o\.?'d in battle|k\.?o\.?'d), you may trash 1 card from your hand instead$").captures(body) {
            let mut conds = conds0.clone();
            if let Some(cn) = c.get(1) {
                conds.extend(parse_cond(cn.as_str())?);
            }
            let what = c[2].to_lowercase();
            let trigger = if what.starts_with("removed") {
                "instead-of-leave"
            } else if what.ends_with("in battle") {
                "instead-of-ko-in-battle"
            } else {
                "instead-of-ko"
            };
            let mut e = Map::new();
            e.insert("trigger".into(), json!(trigger));
            if !conds.is_empty() {
                e.insert("conditions".into(), json!(conds));
            }
            if l.once {
                e.insert("once_per_turn".into(), json!("card"));
            }
            e.insert("actions".into(), json!([{"block": "discard", "count": 1}]));
            return Ok(Done::Effect(Value::Object(e)));
        }
        // Rule 8-1-3-4: any other replacement sentence ("If your {X} type Character would be removed from the field by your
        // opponent's effect, you may rest 1 of your cards instead")
        match crate::replace::replacement(body, &conds0, l.once) {
            Ok(e) => return Ok(Done::Effect(e)),
            Err(Fail::NoMatch) => {}
            Err(e) => return Err(e),
        }
        // "[Once Per Turn] When A or B, X": two events sharing one once-per-turn limit (`once_group`)
        if l.once {
            if let Some((a, b)) = crate::clause_i::split_events(body) {
                let mut out = Vec::new();
                for ev in [a, b] {
                    let l2 = Lead { don: l.don, turn: l.turn, once: l.once, timings: vec![], keywords: l.keywords.clone(), body: ev, bad: l.bad.clone() };
                    match ability(ab, &l2, copies, failed, counter_body)? {
                        Done::Effect(mut e) if e["once_per_turn"] == "card" => {
                            e["once_group"] = json!("events");
                            out.push(e);
                        }
                        _ => return needs("untagged-trigger-timing"),
                    }
                }
                return Ok(Done::Effects(out));
            }
        }
        // "When your opponent activates [Blocker] or an Event, X": two events, one effect each (with no once-per-turn limit to share)
        if let Some(c) = re!(r"(?i)^when your opponent activates (?:\[blocker\] or an event|an event or \[blocker\]), (.+)$").captures(body) {
            if l.once {
                return needs("trigger-on-opponent-activation");
            }
            let mut out = Vec::new();
            for ev in ["[Blocker]", "an Event"] {
                let l2 = Lead { don: l.don, turn: l.turn, once: l.once, timings: vec![], keywords: l.keywords.clone(), body: format!("When your opponent activates {ev}, {}", &c[1]), bad: l.bad.clone() };
                match ability(ab, &l2, copies, failed, counter_body)? {
                    Done::Effect(e) => out.push(e),
                    _ => return needs("trigger-on-opponent-activation"),
                }
            }
            return Ok(Done::Effects(out));
        }
        // "When this Leader attacks or is attacked, X": two events (its attack declared, rule 7-1-1; an attack declared on it), one
        // effect each (no once-per-turn limit to share)
        if let Some(c) = re!(r"(?i)^when this (?:leader|character) attacks or is attacked, (.+)$").captures(body) {
            if l.once {
                return needs("untagged-trigger-timing");
            }
            let (extra, actions, optional) = parse_effect(&c[1], &Cx::default())?;
            let mut out = Vec::new();
            let defending = if re!(r"(?i)^when this leader\b").is_match(body) && re!(r"(?i)\bevent or stage cards?\b").is_match(&c[1]) {
                "on-attacked-after-redirect"
            } else {
                "on-attacked"
            };
            for trigger in ["on-attack", defending] {
                let mut e = Map::new();
                e.insert("trigger".into(), json!(trigger));
                let mut conds = conds0.clone();
                conds.extend(extra.clone());
                if !conds.is_empty() {
                    e.insert("conditions".into(), json!(conds));
                }
                if optional {
                    e.insert("optional".into(), json!(true));
                }
                e.insert("actions".into(), json!(actions));
                out.push(Value::Object(e));
            }
            return Ok(Done::Effects(out));
        }
        // "This effect can be activated when X. Y" / "... at the start of your turn. Y": the event trigger of Y, which the player may
        // decline ("can", open question 63); "Draw 1 card when your opponent activates an Event": the event first
        let (body, can) = match re!(r"(?i)^this effect can be activated (when .+?|at the start of your turn)\. (.+)$").captures(body) {
            Some(c) => (format!("{}, {}", c[1].to_string(), &c[2]), true),
            None => match re!(r"(?i)^(.+?) (when (?:you|your opponent) activates? an event)$").captures(body) {
                Some(c) => (format!("{}, {}", &c[2], &c[1]), false),
                None => (body.to_string(), false),
            },
        };
        let body = body.as_str();
        // "You may trash 2 cards from your hand: When your opponent's Character is K.O.'d, set this Leader as active": a cost before
        // the event (paid when the effect resolves, rule 8-3-1)
        let (body, pre_cost) = match split_cost(body) {
            Some((c, rest)) if re!(r"(?i)^when ").is_match(&rest) && re!(r"(?i)^you may ").is_match(&c) => (rest, Some(c)),
            _ => (body.to_string(), None),
        };
        let body = body.as_str();
        if let Some((mut fields, rest)) = event_trigger(body)? {
            if can {
                fields.insert("optional".into(), json!(true));
            }
            if let Some(c) = &pre_cost {
                fields.insert("cost".into(), crate::cost::parse_cost(c)?);
            }
            let (fields, rest) = (fields, rest);
            let mut e = fields;
            // "that Character gains [X] during this turn": the card the event is about ("that card")
            if let Some(flag) = rest.strip_prefix("§that-card-grant:") {
                if !conds0.is_empty() {
                    e.insert("conditions".into(), json!(conds0));
                }
                if l.once {
                    e.insert("once_per_turn".into(), json!("card"));
                }
                e.insert("actions".into(), json!([{"block": "grant-flag", "flag": flag, "target": "that-card"}]));
                return Ok(Done::Effect(Value::Object(e)));
            }
            // "When ..., you may X. If you do, Y": X is an optional cost of Y (see `if_you_do_as_cost`)
            let rest = match if_you_do_as_cost(&rest).and_then(|b| split_cost(&b)) {
                Some((c, y)) => {
                    e.insert("cost".into(), crate::cost::parse_cost(&c)?);
                    y
                }
                None => rest,
            };
            // "... and haven't drawn a card using this Leader's effect during this turn" after a draw: the effect draws whenever it is
            // used, so this is its once-per-turn limit (used only when the effect is carried out, rule 10-2-13-5)
            let (rest, drawn_once) = match re!(r"(?i)^(you may draw \d+ cards? if .+?) and haven't drawn a card using this (?:leader|character)'s effect during this turn$").captures(&rest) {
                Some(k) => (k[1].to_string(), true),
                None => (rest, false),
            };
            let (extra, mut actions, optional) = parse_effect(&rest, &Cx::default())?;
            if drawn_once && actions.iter().any(|b| b["block"] != "draw") {
                return needs("mid-effect-condition");
            }
            let mut conds = conds0.clone();
            // conditions the event itself carries (the attack's target) come first
            if let Some(Value::Array(pre)) = e.remove("conditions") {
                conds.splice(0..0, pre);
            }
            if (can || e.contains_key("cost")) && !extra.is_empty() {
                actions.insert(0, json!({"block": "check", "conditions": extra}));
            } else {
                conds.extend(extra);
            }
            if !conds.is_empty() {
                e.insert("conditions".into(), json!(conds));
            }
            if l.once || drawn_once {
                e.insert("once_per_turn".into(), json!("card"));
            }
            if optional {
                e.insert("optional".into(), json!(true));
            }
            e.insert("actions".into(), json!(actions));
            return Ok(Done::Effect(Value::Object(e)));
        }
        // "Apply each of the following effects based on ...: • If ..., X • ...": one continuous effect per part
        if let Some(v) = crate::clause_h::apply_each(body, &conds0)? {
            return Ok(Done::Continuous(v));
        }
        // continuous
        let mut conds = conds0.clone();
        let mut s = body.to_string();
        // "During the turn in which <something happens>, give this card in your hand -N cost": the same as an "If" condition on
        // the turn's record
        if let Some(c) = re!(r"(?i)^during the turn in which (.+?), (give this card in your hand [+-]\d+ cost)$").captures(body) {
            conds.extend(parse_cond(&c[1])?);
            s = c[2].to_string();
        }
        if re!(r"(?i)^if ").is_match(&s) {
            let tail = s[3..].to_string();
            let mut found = false;
            let mut fneeds = None;
            for (i, _) in tail.match_indices(", ").filter(|(i, _)| !list_goes_on(&tail[i + 2..])) {
                // "If A, B and C, ...": a list of conditions goes on while the next part is one too
                let next = &tail[i + 2..];
                if next.find(", ").is_some_and(|k| parse_cond(&next[..k]).is_ok()) {
                    continue;
                }
                match parse_cond(&tail[..i].replace(", ", " and ")) {
                    Ok(c) => {
                        conds.extend(c);
                        s = tail[i + 2..].to_string();
                        found = true;
                        break;
                    }
                    Err(Fail::Needs(f)) => {
                        fneeds.get_or_insert(f);
                    }
                    Err(_) => {}
                }
            }
            if !found {
                return match fneeds {
                    Some(f) => needs(&f),
                    None => unparsed(body),
                };
            }
        }
        let mut out = vec![];
        for sent in text::sentences(&s).into_iter().filter(|x| !x.trim().is_empty()) {
            out.extend(continuous_clause(sent, &conds)?);
        }
        if re!(r"(?i)^if (?:you only have|the only characters on your field are) characters? (?:with a cost|without a counter)\b").is_match(body) {
            for effect in &mut out {
                effect["after_continuous"] = json!(true);
            }
        }
        return Ok(Done::Continuous(out));
    };
    // ---- triggered or activated
    let cx = Cx { timing: Some(timing) };
    let trigger = trigger_of(timing);
    let mut conds = conds0;
    // "Activate this card's [X] effect"
    if let Some(c) = re!(r"(?i)^activate this card's \[([^\]]+)\] effect$").captures(body) {
        if timing != "Trigger" {
            return needs("activate-other-effect");
        }
        let want = c[1].to_string();
        if want == "Counter" {
            // Rules 10-2-4-1-1, 10-2-4-1-2: a [Trigger] may activate the [Counter] effect when it says so. The [Counter] text is
            // read again as a [Trigger] (a Counter's "up to 1 of your Leader or Character cards" is the attacked card only
            // inside the Counter Step, open question 3; here the player chooses).
            let Some(body) = counter_body else { return unparsed(body_text(l)) };
            let text = format!("[Trigger] {body}");
            let l2 = lead(&text);
            let done = ability(&text, &l2, copies, failed, None)?;
            // A [Trigger] taken in a battle resolves in its damage step, while the battle lasts (rules 7-1-4-1-1-2, 8-6-2-1; the
            // ruleset's `battle_end_steps`), so a battle-long effect lasts to the end of that battle (open question 36). A Counter
            // text aimed at the attacked or attacking card is still not read as a [Trigger] (open question 3).
            if let Done::Effect(e) = &done {
                let t = e.to_string();
                if t.contains("attacked-unit") || t.contains("attacking-unit") {
                    return needs("trigger-activates-counter-effect");
                }
            }
            return Ok(done);
        }
        let key = text::is_leading_tag(&want).then(|| ["Main", "On Play", "On KO", "When Attacking"].iter().find(|k| **k == want).copied()).flatten();
        let Some(key) = key else { return needs("activate-other-effect") };
        if let Some(f) = failed.get(key) {
            return Err(f.clone());
        }
        let Some(src) = copies.get(key) else { return unparsed(body) };
        let mut e = src.as_object().unwrap().clone();
        if e.contains_key("once_per_turn") {
            return needs("once-per-turn-on-counter-or-trigger");
        }
        e.insert("trigger".into(), json!("on-taken"));
        e.insert("invoked_timing".into(), json!(trigger_of(key)));
        e.remove("window");
        return Ok(Done::Effect(Value::Object(e)));
    }
    // The timing is already named by a leading tag. This sentence specifies an activation condition (8-4-1-1).
    let activation_condition = re!(r"(?i)^this effect can be activated when (.+?)\. (.+)$").captures(body);
    let may_activate = activation_condition.is_some();
    let body = if let Some(c) = activation_condition {
        conds.extend(parse_cond(&c[1])?);
        c[2].to_string()
    } else {
        body.to_string()
    };
    let mut body = body;
    if re!(r"(?i)^if ").is_match(&body) && split_cost(&body).is_some() {
        let tail = body[3..].to_string();
        let mut found = false;
        let mut first_needs = None;
        for (i, _) in tail.match_indices(", ").filter(|(i, _)| !list_goes_on(&tail[i + 2..])) {
            match parse_cond(&tail[..i]) {
                Ok(c) => {
                    conds.extend(c);
                    body = tail[i + 2..].trim().to_string();
                    found = true;
                    break;
                }
                Err(Fail::Needs(f)) => {
                    first_needs.get_or_insert(f);
                }
                Err(_) => {}
            }
        }
        if !found {
            if let Some(f) = first_needs {
                return needs(&f);
            }
        }
    }
    // "You may X. If you do, Y" opening the effect: X is an optional activation cost of Y (rules 8-3-1-4, 8-3-1-3: Y happens only if
    // X is done in full, and a player who cannot do X cannot choose it)
    if split_cost(&body).is_none() {
        if let Some(b) = if_you_do_as_cost(&body) {
            body = b;
        }
    }
    // "You may return 20 cards from your trash to your deck and shuffle it: ...": the shuffle ends the cost (rule 3-1-7 a shuffle
    // leaves no order); it is done as the first step of the effect, after the cost is paid
    let mut shuffle_first = false;
    // "You may play 1 [X] from your hand: <effect>": the play is the first step of the effect (a `may` that goes on only if the card
    // entered the field), so a player without such a card sees the same question and nothing more happens (rule 8-3-1-4)
    let mut play_cost: Option<Value> = None;
    let (cost, eff) = match split_cost(&body) {
        Some((c, e)) if crate::clause_j::play_cost(&c, &cx)?.is_some() => {
            play_cost = crate::clause_j::play_cost(&c, &cx)?;
            (None, e)
        }
        Some((c, e)) => {
            let c = match re!(r"(?i)^(.+ to your deck) and shuffle it$").captures(&c) {
                Some(k) => {
                    shuffle_first = true;
                    k[1].to_string()
                }
                None => c,
            };
            (Some(crate::cost::parse_cost(&c)?), e)
        }
        None => (None, body.clone()),
    };
    let (extra_conds, mut actions, optional) = parse_effect(&eff, &cx)?;
    if shuffle_first {
        actions.insert(0, json!({"block": "shuffle"}));
    }
    if let Some(p) = play_cost {
        if !extra_conds.is_empty() {
            return needs("cost-play");
        }
        let mut xs = vec![p, json!({"block": "check", "conditions": [{"cond": "that-card-in-play"}]})];
        xs.extend(actions);
        actions = vec![json!({"block": "may", "actions": xs})];
    }
    if (cost.is_some() || may_activate) && !extra_conds.is_empty() {
        actions.insert(0, json!({"block": "check", "conditions": extra_conds}));
    } else {
        conds.extend(extra_conds);
    }
    let mut e = Map::new();
    e.insert("trigger".into(), json!(trigger));
    if trigger == "on-response" {
        e.insert("window".into(), json!("counter"));
    }
    if !conds.is_empty() {
        e.insert("conditions".into(), json!(conds));
    }
    if let Some(c) = cost {
        // A cost that reveals cards of the hand: they stay face up while the effect resolves (11-2-2 turns them face down
        // after the cost); that differs only if the effect then lets the opponent choose among them.
        let reveals = c["choose"].as_array().is_some_and(|v| v.iter().any(|p| p["block"] == "reveal"));
        if reveals && actions.iter().any(|a| a["chooser"] == "opponent" || a["who"] == "opponent") {
            return needs("cost-reveal-card");
        }
        // [Trigger] with a cost (rules 10-1-5, 8-3-1-4): paid as part of saying yes to the taken-card question.
        e.insert("cost".into(), c);
    }
    if l.once {
        if trigger == "on-response" || trigger == "on-taken" {
            return needs("once-per-turn-on-counter-or-trigger");
        }
        e.insert("once_per_turn".into(), json!("card"));
    }
    if (optional || may_activate) && cost_none(&e) {
        if trigger == "activate" {
            return needs("activate-optional");
        }
        if trigger != "on-taken" {
            e.insert("optional".into(), json!(true));
        }
    }
    e.insert("actions".into(), json!(actions));
    // "the trashed card" / "the revealed card": the card the cost picked
    crate::clause_j::take_cost_card(&mut e)?;
    Ok(Done::Effect(Value::Object(e)))
}

/// An event trigger written "When <event>, <effect>": the effect's trigger fields and the effect text. `None` when the sentence is not
/// one of the events the engine knows.
fn event_trigger(body: &str) -> R<Option<(Map<String, Value>, String)>> {
    let mut e = Map::new();
    // rules 8-1-3-1, 3-3: DON!! cards of your field returned to your DON!! deck (by an effect or a cost: no rule returns them)
    if let Some(c) = re!(r"(?i)^when (?:a|(\d+) or more) don!! cards? on (?:your|the) field (?:is|are) returned to your don!! deck( by your effect)?, (.+)$").captures(body) {
        e.insert("trigger".into(), json!("on-resources-returned"));
        if let Some(n) = c.get(1) {
            e.insert("min_count".into(), json!(n.as_str().parse::<u32>().unwrap()));
        }
        if c.get(2).is_some() {
            e.insert("by".into(), json!("self"));
        }
        return Ok(Some((e, c[3].to_string())));
    }
    // rules 10-2-1, 10-2-17: "When this Character is K.O.'d" is an [On K.O.]; "by your opponent's effect" / "by an effect" names the cause
    if let Some(c) = re!(r"(?i)^when this character is ko'd(?: by (your opponent's|an) effect)?, (.+)$").captures(body) {
        e.insert("trigger".into(), json!("on-destroyed"));
        match c.get(1).map(|m| m.as_str().to_lowercase()) {
            Some(w) if w == "an" => {
                e.insert("by".into(), json!("effect"));
            }
            Some(_) => {
                e.insert("by".into(), json!("opponent"));
            }
            None => {}
        }
        return Ok(Some((e, c[2].to_string())));
    }
    // another card K.O.'d: the `when` filter tests its printed data (the card is in the trash by then)
    if let Some(c) = re!(r"(?i)^when (a character|your opponent's character|(?:one of )?your .+?) (?:is|are) ko'd, (.+)$").captures(body) {
        let o = parse_obj(&c[1].replace("one of your", "1 of your"), Ctx::Board)?;
        if o.self_ref.is_some() || o.zones != ["character"] {
            return needs("untagged-trigger-timing");
        }
        let mut w = o.filter.clone();
        if w.contains_key("stats") || w.contains_key("rested") || w.contains_key("attached") || w.contains_key("either") {
            // a current value of a card that has left the field: not a printed test
            return needs("untagged-trigger-timing");
        }
        w.insert("side".into(), json!(match o.side {
            Side::Mine => "self",
            Side::Opp => "opponent",
            Side::Any => "any",
        }));
        w.insert("kind".into(), json!("character"));
        e.insert("trigger".into(), json!("on-ko"));
        e.insert("when".into(), Value::Object(w));
        return Ok(Some((e, c[2].to_string())));
    }
    // rules 7-1-4-1-1, 8-6-2: the attack dealt damage (the effect waits until the damage processing is over)
    if let Some(c) = re!(r"(?i)^when this (?:character|leader)'s attack deals damage to your opponent's life, (.+)$").captures(body) {
        e.insert("trigger".into(), json!("on-hit"));
        return Ok(Some((e, c[1].to_string())));
    }
    // the card becomes rested (attacking, blocking, an effect or a cost)
    if let Some(c) = re!(r"(?i)^when this (?:character|leader) becomes rested, (.+)$").captures(body) {
        e.insert("trigger".into(), json!("on-rested"));
        return Ok(Some((e, c[1].to_string())));
    }
    // rule 10-1-4: the opponent's [Blocker] is activated when it blocks
    if let Some(c) = re!(r"(?i)^when your opponent activates (?:a |an )?\[blocker\], (.+)$").captures(body) {
        e.insert("trigger".into(), json!("on-block"));
        e.insert("when".into(), json!({"side": "opponent"}));
        return Ok(Some((e, c[1].to_string())));
    }
    // another Character of yours removed from the field (K.O.'d or moved away, rule 4-11) by an effect: a leave event with a filter on
    // the card (its printed data) and the cause (open question 61)
    if let Some(c) = re!(r"(?i)^when your (.+?) is removed from the field by (your opponent's|an) effect, (.+)$").captures(body) {
        let o = parse_obj(&format!("1 of your {}", &c[1]), Ctx::Board)?;
        if o.self_ref.is_some() || o.zones != ["character"] || o.filter.keys().any(|k| !matches!(k.as_str(), "traits" | "colors" | "names" | "trait_contains" | "attributes")) {
            return needs("trigger-on-card-moved");
        }
        let mut w = o.filter.clone();
        w.insert("side".into(), json!("self"));
        w.insert("kind".into(), json!("character"));
        e.insert("trigger".into(), json!("on-leave"));
        e.insert("when".into(), Value::Object(w));
        e.insert("by".into(), json!(if c[2].to_lowercase().starts_with("your") { "opponent" } else { "effect" }));
        return Ok(Some((e, c[3].to_string())));
    }
    // a card of your hand trashed by an effect (or a cost, which is part of an effect)
    if let Some(c) = re!(r"(?i)^when a card is trashed from your hand by an effect, (.+)$").captures(body) {
        e.insert("trigger".into(), json!("on-discarded"));
        e.insert("by".into(), json!("effect"));
        return Ok(Some((e, c[1].to_string())));
    }
    // rule 10-1-5: a [Trigger] of either player activated
    if let Some(c) = re!(r"(?i)^when a \[trigger\] activates, (.+)$").captures(body) {
        e.insert("trigger".into(), json!("on-trigger-activated"));
        return Ok(Some((e, c[1].to_string())));
    }
    // a Character card of yours played from your trash (rule 4-7); "that Character" is the played card
    if let Some(c) = re!(r"(?i)^when an? (.*?)characters?(?: card)? is played from your trash, (.+)$").captures(body) {
        let what = c[1].trim();
        let mut w = Map::new();
        w.insert("side".into(), json!("self"));
        w.insert("kind".into(), json!("character"));
        if !what.is_empty() {
            let o = parse_obj(&format!("a {what} Character card"), Ctx::Source)?;
            if o.self_ref.is_some() || o.filter.keys().any(|k| !matches!(k.as_str(), "traits" | "colors" | "names" | "trait_contains")) {
                return needs("untagged-trigger-timing");
            }
            w.extend(o.filter.clone());
        }
        e.insert("trigger".into(), json!("on-card-played"));
        e.insert("when".into(), Value::Object(w));
        e.insert("from".into(), json!("trash"));
        let rest = c[2].to_string();
        if let Some(k) = re!(r"(?i)^that character gains \[(Blocker|Rush|Double Attack|Banish|Unblockable)\] during this turn\.?$").captures(&rest) {
            return Ok(Some((e, format!("§that-card-grant:{}", crate::clause::flag_name(&k[1])))));
        }
        return Ok(Some((e, rest)));
    }
    // rule 4-7: a Character card played (from the hand or by an effect) by you or your opponent
    if let Some(c) = re!(r"(?i)^when (you|your opponent) plays? a character, (.+)$").captures(body) {
        e.insert("trigger".into(), json!("on-card-played"));
        e.insert("when".into(), json!({"side": if c[1].eq_ignore_ascii_case("you") { "self" } else { "opponent" }, "kind": "character"}));
        return Ok(Some((e, c[2].to_string())));
    }
    // the opponent attacking (rule 7-1-1: the attack is declared), the start of your turn (6-2), a Character removed
    // from the field (4-11), this Character rested by the opponent's effect
    if let Some(c) = re!(r"(?i)^when your opponent attacks, (.+)$").captures(body) {
        e.insert("trigger".into(), json!("on-opponent-attack"));
        return Ok(Some((e, c[1].to_string())));
    }
    if let Some(c) = re!(r"(?i)^when your opponent's character attacks, (.+)$").captures(body) {
        e.insert("trigger".into(), json!("on-opponent-attack"));
        let mut w = json!({"side": "opponent", "kind": "character"});
        let mut rest = c[1].to_string();
        // "If that Character has the <A> attribute, ...": the attacker is the card the event is about
        if let Some(k) = re!(r"(?i)^if that character has the <([^>]+)> attribute, (.+)$").captures(&c[1]) {
            w["attributes"] = json!({"any": [k[1].to_lowercase()]});
            rest = k[2].to_string();
        }
        e.insert("when".into(), w);
        return Ok(Some((e, rest)));
    }
    if let Some(c) = re!(r"(?i)^at the start of your turn, (.+)$").captures(body) {
        e.insert("trigger".into(), json!("start-of-turn"));
        return Ok(Some((e, c[1].to_string())));
    }
    if let Some(c) = re!(r"(?i)^when a character is removed from the field by your effect, (.+)$").captures(body) {
        e.insert("trigger".into(), json!("on-leave"));
        e.insert("when".into(), json!({"side": "any", "kind": "character"}));
        e.insert("by".into(), json!("self"));
        return Ok(Some((e, c[1].to_string())));
    }
    if let Some(c) = re!(r"(?i)^when your (.+?) (?:card )?is removed from the field, (.+)$").captures(body) {
        let o = parse_obj(&format!("1 of your {}", &c[1]), Ctx::Board)?;
        if o.self_ref.is_some() || o.zones != ["character"] || o.filter.keys().any(|k| !matches!(k.as_str(), "traits" | "colors" | "names" | "trait_contains" | "attributes")) {
            return needs("trigger-on-card-moved");
        }
        let mut w = o.filter.clone();
        w.insert("side".into(), json!("self"));
        w.insert("kind".into(), json!("character"));
        e.insert("trigger".into(), json!("on-leave"));
        e.insert("when".into(), Value::Object(w));
        return Ok(Some((e, c[2].to_string())));
    }
    // "If a Character is rested by your effect, ...": any Character (either player's) that becomes rested by an effect of yours
    if let Some(c) = re!(r"(?i)^(?:if|when) a character is rested by your effect, (.+)$").captures(body) {
        e.insert("trigger".into(), json!("on-rested"));
        e.insert("when".into(), json!({"side": "any", "kind": "character"}));
        e.insert("by".into(), json!("self"));
        return Ok(Some((e, c[1].to_string())));
    }
    if let Some(c) = re!(r"(?i)^when this character is rested by your opponent's effect, (.+)$").captures(body) {
        e.insert("trigger".into(), json!("on-rested"));
        e.insert("by".into(), json!("opponent"));
        return Ok(Some((e, c[1].to_string())));
    }
    // events of the very last missing features
    if let Some((f, rest)) = crate::clause_j::event(body)? {
        e.extend(f);
        return Ok(Some((e, rest)));
    }
    // events of the last missing features
    if let Some((f, rest)) = crate::clause_i::event(body)? {
        e.extend(f);
        return Ok(Some((e, rest)));
    }
    // events of the final sweep
    if let Some((f, rest)) = crate::clause_h::event(body)? {
        e.extend(f);
        return Ok(Some((e, rest)));
    }
    // rule 8-5-2, 8-5-4: activating an Event card (its use from the hand)
    if let Some(c) = re!(r"(?i)^when (you|your opponent) activates? an event, (.+)$").captures(body) {
        e.insert("trigger".into(), json!("on-card-activated"));
        e.insert("when".into(), json!({"side": if c[1].eq_ignore_ascii_case("you") { "self" } else { "opponent" }, "kind": "event"}));
        return Ok(Some((e, c[2].to_string())));
    }
    Ok(None)
}

/// A comma inside a list of names or types ("[A], [B] or [C]", "{X}, {Y} or {Z}"): never the end of a condition.
fn list_goes_on(rest: &str) -> bool {
    rest.starts_with('[') || rest.starts_with('{')
}

/// "You may X. If you do, Y" where X reads as an activation cost: the text "You may X: Y" (`None` otherwise).
fn if_you_do_as_cost(body: &str) -> Option<String> {
    let c = re!(r"(?is)^you may ([^.]+?)\.\s+if you do, (.+)$").captures(body.trim())?;
    if c[2].contains(':') || crate::cost::parse_cost(&c[1]).is_err() {
        return None;
    }
    Some(format!("You may {}: {}", &c[1], &c[2]))
}

/// "You may X" in the middle of an effect: the conditions under which X can be done in full (for a following "If you do") and its
/// blocks. `None` when X is not one of the shapes read here.
fn may_part(x: &str, cx: &Cx) -> R<Option<(Vec<Value>, Vec<Value>)>> {
    let x = x.trim().trim_end_matches('.');
    if let Some(v) = crate::clause_h::may_part(x)? {
        return Ok(Some(v));
    }
    if let Some(c) = re!(r"(?i)^rest (\d+) of your don!! cards?$").captures(x) {
        let k: i64 = c[1].parse().unwrap();
        return Ok(Some((
            vec![json!({"cond": "count", "filter": {"side": "self", "zone": "cost-area", "rested": false}, "op": ">=", "value": k})],
            vec![json!({"block": "rest-resources", "count": k, "who": "self"})],
        )));
    }
    if re!(r"(?i)^add 1 card from the top or bottom of your life cards to your hand$").is_match(x) {
        return Ok(Some((
            vec![json!({"cond": "zone-count", "zone": "life", "op": ">=", "value": 1})],
            vec![json!({"block": "choose", "options": [[{"block": "take-life", "count": 1, "to": "hand"}], [{"block": "take-life", "count": 1, "from": "bottom", "to": "hand"}]]})],
        )));
    }
    if let Some(c) = re!(r"(?i)^add (\d+) cards? from the top of your life cards to your hand$").captures(x) {
        let k: i64 = c[1].parse().unwrap();
        return Ok(Some((vec![json!({"cond": "zone-count", "zone": "life", "op": ">=", "value": k})], vec![json!({"block": "take-life", "count": k, "to": "hand"})])));
    }
    if let Some(c) = re!(r"(?i)^trash (\d+) cards? from the top of your deck$").captures(x) {
        let k: i64 = c[1].parse().unwrap();
        return Ok(Some((vec![json!({"cond": "zone-count", "zone": "deck", "op": ">=", "value": k})], vec![json!({"block": "mill", "count": k})])));
    }
    if let Some(c) = re!(r"(?i)^trash (\d+) cards? from your hand$").captures(x) {
        let k: i64 = c[1].parse().unwrap();
        return Ok(Some((vec![json!({"cond": "zone-count", "zone": "hand", "op": ">=", "value": k})], vec![json!({"block": "discard", "count": k})])));
    }
    if let Some(c) = re!(r"(?i)^return (\d+) don!! cards? from your field to your don!! deck$").captures(x) {
        let k: i64 = c[1].parse().unwrap();
        return Ok(Some((
            vec![json!({"cond": "compare", "left": crate::cond::don_on_field("self"), "op": ">=", "right": {"value": k}})],
            vec![json!({"block": "return-resources", "from": "field", "count": k})],
        )));
    }
    // "you may play that card (rested)": the card an earlier step revealed; whether it was played is checked after (see the caller)
    if let Some(c) = re!(r"(?i)^play that card( rested)?$").captures(x) {
        let mut b = json!({"block": "play", "source": "that-card"});
        if c.get(1).is_some() {
            b["rested"] = json!(true);
        }
        return Ok(Some((vec![], vec![b])));
    }
    // the effect's own Leader or Character set active: done only if it was rested (rule 1-3-2-1: no change is not doing it)
    if re!(r"(?i)^set this (?:leader|character) as active$").is_match(x) {
        return Ok(Some((vec![json!({"cond": "rested"})], vec![json!({"block": "ready", "target": "self"})])));
    }
    let _ = cx;
    Ok(None)
}

fn cost_none(e: &Map<String, Value>) -> bool {
    !e.contains_key("cost")
}

fn body_text(l: &Lead) -> &str {
    &l.body
}

/// A placeholder effect for an ability that could not be expressed. A [Trigger] ability keeps its trigger, so filters on
/// "a card with a [Trigger]" (rule 2-11-2) still see it.
fn stub(features: &[String], timing: Option<&str>) -> Value {
    let actions: Vec<Value> = features.iter().map(|f| json!({"block": format!("needs-block:{f}")})).collect();
    let trigger = if timing == Some("Trigger") { "on-taken" } else { "on-play" };
    json!({"trigger": trigger, "actions": actions})
}

/// Translate a card's whole text.
pub fn translate(card: &CardFacts) -> Translated {
    let mut t = Translated::default();
    let mut copies: HashMap<&'static str, Value> = HashMap::new();
    let mut failed: HashMap<&'static str, Fail> = HashMap::new();
    let mut all: Vec<String> = merge_modal(abilities(&clean(&card.effect_text)));
    all.extend(merge_modal(abilities(&clean(&card.trigger_text))));
    // the text of the card's [Counter] ability, for "[Trigger] Activate this card's [Counter] effect"
    let counter_body: Option<String> = all.iter().find_map(|ab| {
        let l = lead(ab);
        (l.timings == vec!["Counter"] && l.keywords.is_empty() && l.don.is_none() && l.turn.is_none() && !l.once && l.bad.is_none()).then(|| l.body.clone())
    });
    for ab in all {
        let l0 = lead(&ab);
        let variants: Vec<Lead> = if l0.timings.len() > 1 {
            l0.timings.iter().map(|tm| Lead { don: l0.don, turn: l0.turn, once: l0.once, timings: vec![tm], keywords: l0.keywords.clone(), body: l0.body.clone(), bad: l0.bad.clone() }).collect()
        } else {
            vec![l0]
        };
        for l in variants {
            let timing = l.timings.first().copied();
            match ability(&ab, &l, &copies, &failed, counter_body.as_deref()) {
                Ok(Done::Effect(mut e)) => {
                    strip_assumptions(&mut e, &mut t);
                    if let Some(tm) = timing {
                        copies.entry(tm).or_insert_with(|| e.clone());
                    }
                    note_assumptions(&e, &mut t);
                    t.effects.push(e);
                    t.abilities_ok += 1;
                }
                Ok(Done::Effects(v)) => {
                    for mut e in v {
                        strip_assumptions(&mut e, &mut t);
                        note_assumptions(&e, &mut t);
                        t.effects.push(e);
                    }
                    t.abilities_ok += 1;
                }
                Ok(Done::Continuous(c)) => {
                    t.continuous.extend(c);
                    t.abilities_ok += 1;
                }
                Ok(Done::AnyCopies) => {
                    t.any_copies = true;
                    t.abilities_ok += 1;
                }
                Ok(Done::RulesAndEffect(r, mut e)) => {
                    if let Some(r) = r {
                        let mut m = t.rules.take().and_then(|v| v.as_object().cloned()).unwrap_or_default();
                        for (k, v) in r.as_object().cloned().unwrap_or_default() {
                            m.insert(k, v);
                        }
                        t.rules = Some(Value::Object(m));
                    }
                    strip_assumptions(&mut e, &mut t);
                    note_assumptions(&e, &mut t);
                    t.effects.push(e);
                    t.abilities_ok += 1;
                }
                Ok(Done::Rules(r)) => {
                    let mut m = t.rules.take().and_then(|v| v.as_object().cloned()).unwrap_or_default();
                    for (k, v) in r.as_object().cloned().unwrap_or_default() {
                        m.insert(k, v);
                    }
                    t.rules = Some(Value::Object(m));
                    t.abilities_ok += 1;
                }
                Ok(Done::AlsoName(n)) => {
                    if !t.also_names.contains(&n) {
                        t.also_names.push(n);
                    }
                    t.abilities_ok += 1;
                }
                Ok(Done::AlsoNames(v)) => {
                    for n in v {
                        if !t.also_names.contains(&n) {
                            t.also_names.push(n);
                        }
                    }
                    t.abilities_ok += 1;
                }
                Ok(Done::Flags(f)) => {
                    for x in f {
                        if !t.flags.contains(&x) {
                            t.flags.push(x);
                        }
                    }
                    t.abilities_ok += 1;
                }
                Err(Fail::Needs(f)) => {
                    if let Some(tm) = timing {
                        failed.entry(tm).or_insert(Fail::Needs(f.clone()));
                    }
                    t.needs.push((f.clone(), pattern(&ab)));
                    t.effects.push(stub(&[f], timing));
                    t.abilities_blocked += 1;
                }
                Err(Fail::Unparsed(p)) => {
                    if let Some(tm) = timing {
                        failed.entry(tm).or_insert(Fail::Unparsed(p.clone()));
                    }
                    t.unparsed.push(p);
                    t.effects.push(stub(&["unparsed".to_string()], timing));
                    t.abilities_blocked += 1;
                }
                Err(Fail::NoMatch) => {
                    t.unparsed.push(pattern(&ab));
                    t.effects.push(stub(&["unparsed".to_string()], timing));
                    t.abilities_blocked += 1;
                }
            }
        }
    }
    crate::clause_l::link_memories(&mut t);
    if card.resources_returned_either_side {
        for effect in t.effects.iter_mut().filter(|effect| effect["trigger"] == "on-resources-returned") {
            effect["when"] = json!({"side": "any", "kind": "don"});
        }
    }
    if let Some(alternative) = &card.attack_alternative {
        for effect in t.continuous.iter_mut().filter(|effect| effect.get("attack_only").is_some()) {
            effect["attack_alternative"] = json!(alternative);
        }
    }
    if card.random_opposing_hand_discard {
        for effect in &mut t.effects {
            randomize_opposing_discards(effect);
        }
    }
    if card.private_look_take || card.allow_free_effect_plays {
        for action in t.effects.iter_mut().filter_map(|effect| effect["actions"].as_array_mut()).flatten() {
            if card.private_look_take && action["block"] == "look-top" && action["play"] != true && action["face_up"] != true && action["reveal"] != true {
                action.as_object_mut().expect("a look-top block is an object").remove("reveal_taken");
                action["private_take"] = json!(true);
            }
            if card.allow_free_effect_plays && action["block"] == "player-rule" && action["rule"] == "no-play" {
                action["allow_free_effects"] = json!(true);
            }
        }
    }
    t
}

fn randomize_opposing_discards(value: &mut Value) {
    if value["block"] == "blind-hand" && value["discard"] == true && value["self_owns"] != true {
        *value = json!({"block": "discard", "count": value["count"], "who": "opponent", "mode": "random"});
        return;
    }
    match value {
        Value::Object(object) => object.values_mut().for_each(randomize_opposing_discards),
        Value::Array(items) => items.iter_mut().for_each(randomize_opposing_discards),
        _ => {}
    }
}

/// Move `_assume` markers out of the blocks into the card's assumption list.
fn strip_assumptions(v: &mut Value, t: &mut Translated) {
    match v {
        Value::Object(m) => {
            if let Some(Value::String(a)) = m.remove("_assume") {
                t.assumptions.insert(a);
            }
            for x in m.values_mut() {
                strip_assumptions(x, t);
            }
        }
        Value::Array(a) => a.iter_mut().for_each(|x| strip_assumptions(x, t)),
        _ => {}
    }
}

fn note_assumptions(e: &Value, t: &mut Translated) {
    let s = e.to_string();
    if s.contains("\"stat\":\"cost\"") && s.contains("\"block\":\"bonus\"") {
        t.assumptions.insert("cost-change-by-bonus-block".into());
    }
    // giving DON!! gives as many as possible (open question 4); setting or resting them with "up to" asks how many (rule 4-8-1)
    if s.contains("\"block\":\"give-resource\"") && !s.contains("\"count\":1,") {
        t.assumptions.insert("up-to-don-count-as-many-as-possible".into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(effect: &str, trigger: &str, kind: &str) -> CardFacts {
        serde_json::from_value(json!({"card_id": "X-001", "name": "Synthetic", "card_type": kind, "cost": null, "life": null, "power": null, "counter": null,
            "effect_text": effect, "trigger_text": trigger, "attribute": null})).unwrap()
    }

    #[test]
    fn keywords_with_and_without_conditions() {
        let t = translate(&card("[Blocker] (Reminder.)\n[DON!! x2] [Rush]", "", "CHARACTER"));
        assert_eq!(t.flags, vec!["blocker"]);
        assert_eq!(t.continuous, vec![json!({"conditions": [{"cond": "attached", "op": ">=", "value": 2}], "flag": "rush"})]);
        assert!(t.playable());
    }

    #[test]
    fn on_play_with_cost_and_condition() {
        let t = translate(&card("[On Play] You may trash 1 card from your hand: If your Leader has the {Zork} type, KO up to 1 of your opponent's Characters with a cost of 3 or less.", "", "CHARACTER"));
        assert!(t.playable(), "{:?}", t);
        let e = &t.effects[0];
        assert_eq!(e["trigger"], "on-play");
        assert_eq!(e["cost"], json!({"discard": {"count": 1}}));
        // the "if" after the colon is read once the cost is paid: a check block first
        assert!(e.get("conditions").is_none());
        assert_eq!(e["actions"][0]["block"], "check");
        assert_eq!(e["actions"][0]["conditions"][0]["filter"]["traits"]["any"], json!(["Zork"]));
        assert_eq!(e["actions"][1]["block"], "remove");
    }

    #[test]
    fn activate_once_per_turn_and_trigger_copy() {
        let t = translate(&card("[Main] Draw 2 cards.", "[Trigger] activate this card's [Main] effect.", "EVENT"));
        assert!(t.playable(), "{:?}", t);
        assert_eq!(t.effects.len(), 2);
        assert_eq!(t.effects[1]["trigger"], "on-taken");
        assert_eq!(t.effects[1]["actions"], t.effects[0]["actions"]);
        let t = translate(&card("[Activate: Main] [Once Per Turn] Draw 1 card.", "", "LEADER"));
        assert_eq!(t.effects[0]["once_per_turn"], "card");
    }

    #[test]
    fn qa_rules_p3_r6_counter_event_chooses_a_friendly_target() {
        let t = translate(&card("[Counter] Up to 1 of your {Crew} type Leader or Character cards gains +2000 power during this battle.", "", "EVENT"));
        assert!(t.playable(), "{:?}", t);
        assert_eq!(t.effects[0]["actions"][0]["target"], "chosen");
        assert_eq!(t.effects[0]["actions"][0]["pick"], json!({"min": 0, "max": 1}));
        assert_eq!(t.effects[0]["window"], "counter");
    }

    #[test]
    fn qa_op14_eb04_p6_r2_counter_followup_needs_the_initial_gain() {
        let t = translate(&card("[Counter] DON!! −1: If your Leader has the {Clockworks} type, up to 1 of your Leader or Character cards gains +1000 power during this battle. Then, that card gains an additional +3000 power during this turn.", "", "EVENT"));
        assert!(t.playable(), "{:?}", t);
        let actions = t.effects[0]["actions"].as_array().unwrap();
        assert_eq!(actions[0]["block"], "check");
        assert_eq!(actions[1]["target"], "chosen");
        assert_eq!(actions[2]["target"], "that-card");
    }

    #[test]
    fn qa_op11_p4_r3_an_optional_activation_can_resolve_without_its_conditional_result() {
        let t = translate(&card("This effect can be activated at the start of your turn. If you have 6 or more DON!! cards on your field, draw 2 cards.", "", "LEADER"));
        assert!(t.playable(), "{:?}", t);
        let effect = &t.effects[0];
        assert_eq!(effect["optional"], true);
        assert!(effect.get("conditions").is_none());
        assert_eq!(effect["actions"][0]["block"], "check");
        assert_eq!(effect["actions"][1]["block"], "draw");
    }

    #[test]
    fn choose_one_lists_become_a_choose_block() {
        let t = translate(&card("[On Play] Choose one:\n• Draw 1 card.\n• Draw 2 cards.\nThen, draw 1 card.", "", "CHARACTER"));
        assert!(t.playable(), "{:?}", t);
        let a = &t.effects[0]["actions"];
        assert_eq!(a[0]["block"], "choose");
        assert_eq!(a[0]["options"][1][0], json!({"block": "draw", "count": 2}));
        assert_eq!(a[1], json!({"block": "draw", "count": 1}));
        let t = translate(&card("[Counter] Your opponent chooses one:\n- Draw 1 card.\n- Draw 2 cards.", "", "EVENT"));
        assert_eq!(t.effects[0]["actions"][0]["chooser"], "opponent");
        // an "if" inside an option followed by text after the list: not settled
        let t = translate(&card("[On Play] Choose one:\n• If you have 2 or less Life cards, draw 1 card.\n• Draw 2 cards.\nThen, draw 1 card.", "", "CHARACTER"));
        assert_eq!(t.needs[0].0, "modal-choice");
        let t = translate(&card("[On Play] Return up to 1 Character with a cost of 1 or less to the owner's hand or place it at the bottom of their deck.", "", "CHARACTER"));
        assert!(t.playable(), "{:?}", t);
        assert_eq!(t.effects[0]["actions"][0]["options"][1][0]["to"], "deck");
    }

    #[test]
    fn a_trigger_may_activate_the_counter_effect_read_again_as_a_trigger() {
        let t = translate(&card("[Counter] Give up to 1 of your opponent's Leader or Character cards -4000 power during this turn.", "[Trigger] activate this card's [Counter] effect.", "EVENT"));
        assert!(t.playable(), "{:?}", t);
        assert_eq!(t.effects[1]["trigger"], "on-taken");
        assert_eq!(t.effects[1]["actions"], t.effects[0]["actions"]);
        // rule 8-6-2-1: the [Trigger] resolves in the damage step, so a battle-long effect has a battle to last for (question 36)
        let t = translate(&card("[Counter] Up to 1 of your {Crew} type Leader or Character cards gains +2000 power during this battle.", "[Trigger] activate this card's [Counter] effect.", "EVENT"));
        assert!(t.playable(), "{:?}", t);
        assert_eq!(t.effects[1]["actions"][0]["duration"], "until-end-of-battle");
    }

    #[test]
    fn event_triggers_written_as_when_sentences() {
        // rules 8-1-3-1, 10-2-17, 8-5-4
        let t = translate(&card("[Your Turn] [Once Per Turn] When 2 or more DON!! cards on your field are returned to your DON!! deck, draw 1 card.", "", "CHARACTER"));
        assert!(t.playable(), "{:?}", t);
        let e = &t.effects[0];
        assert_eq!((e["trigger"].as_str(), e["min_count"].as_u64(), e["once_per_turn"].as_str()), (Some("on-resources-returned"), Some(2), Some("card")));
        assert_eq!(e["conditions"][0]["whose"], "yours");
        let t = translate(&card("[Opponent's Turn] [Once Per Turn] When a DON!! card on your field is returned to your DON!! deck by your effect, draw 1 card.", "", "CHARACTER"));
        assert_eq!(t.effects[0]["by"], "self");
        let t = translate(&card("When this Character is K.O.'d by your opponent's effect, draw 1 card.", "", "CHARACTER"));
        assert_eq!((t.effects[0]["trigger"].as_str(), t.effects[0]["by"].as_str()), (Some("on-destroyed"), Some("opponent")));
        let t = translate(&card("[Opponent's Turn] When this Character is K.O.'d by an effect, draw 1 card.", "", "CHARACTER"));
        assert_eq!(t.effects[0]["by"], "effect");
        let t = translate(&card("[Once Per Turn] When one of your {Crew} type Characters is K.O.'d, draw 1 card.", "", "CHARACTER"));
        assert_eq!(t.effects[0]["trigger"], "on-ko");
        assert_eq!(t.effects[0]["when"], json!({"side": "self", "kind": "character", "traits": {"any": ["Crew"]}}));
        // a current value of a card that has left the field is not a printed test
        let t = translate(&card("When your Character with a cost of 3 or less is K.O.'d, draw 1 card.", "", "CHARACTER"));
        assert!(!t.playable());
        let t = translate(&card("[Once Per Turn] When your opponent activates a [Blocker], draw 1 card.", "", "CHARACTER"));
        assert_eq!((t.effects[0]["trigger"].as_str(), t.effects[0]["when"]["side"].as_str()), (Some("on-block"), Some("opponent")));
        let t = translate(&card("[Your Turn] When your opponent activates an Event, draw 1 card.", "", "CHARACTER"));
        assert_eq!(t.effects[0]["when"], json!({"side": "opponent", "kind": "event"}));
    }

    #[test]
    fn protections_as_continuous_effects_and_for_a_while() {
        // rules 10-2-1-3, 1-3-3, 4-11
        let t = translate(&card("[Opponent's Turn] If you have 2 or less Life cards, this Character cannot be K.O.'d by your opponent's effects and gains [Blocker].", "", "CHARACTER"));
        assert!(t.playable(), "{:?}", t);
        assert_eq!(t.continuous[0]["flag"], "cannot-be-koed-by-opponent-effects");
        assert_eq!(t.continuous[1]["flag"], "blocker");
        let t = translate(&card("If you have 9 or more cards in your trash, this Character cannot be removed from the field by your opponent's effects.", "", "CHARACTER"));
        assert_eq!(t.continuous[0]["flag"], "cannot-be-removed-by-opponent-effects");
        let t = translate(&card("Your {Crew} type Characters with a cost of 3 or less other than [Able] cannot be K.O.'d by your opponent's effects.", "", "CHARACTER"));
        assert_eq!(t.continuous[0]["filter"]["side"], "self");
        let t = translate(&card("[On Play] Up to 1 of your opponent's Characters with a cost of 4 or less cannot be rested until the end of your opponent's next End Phase.", "", "CHARACTER"));
        assert_eq!((t.effects[0]["actions"][0]["flag"].as_str(), t.effects[0]["actions"][0]["duration"].as_str()), (Some("cannot-be-rested"), Some("end-phase-of-opponent-turn")));
        let t = translate(&card("[When Attacking] None of your Characters can be K.O.'d by effects until the start of your next turn.", "", "CHARACTER"));
        assert_eq!(t.effects[0]["actions"][0]["chooser"], "all");
        assert_eq!(t.effects[0]["actions"][0]["flag"], "cannot-be-koed-by-effects");
    }

    #[test]
    fn keywords_for_other_cards_under_conditions_and_a_deck_limit_exception() {
        let t = translate(&card("[Your Turn] This Character gains [Double Attack] if you have 6 or more cards in your hand.", "", "CHARACTER"));
        assert!(t.playable(), "{:?}", t);
        assert_eq!(t.continuous[0]["conditions"].as_array().unwrap().len(), 2);
        let t = translate(&card("All of your red Characters with a cost of 4 or more other than this Character gain [Rush].", "", "CHARACTER"));
        assert_eq!(t.continuous[0]["filter"]["other_than_source"], true);
        assert_eq!(t.continuous[0]["flag"], "rush");
        let t = translate(&card("Your [Able] gains [Blocker].", "", "CHARACTER"));
        assert_eq!(t.continuous[0]["filter"]["names"]["any"][0], "Able");
        // rules 5-1-2-3, 5-1-2-4
        let t = translate(&card("under the rules of this game, you may have any number of this card in your deck.", "", "CHARACTER"));
        assert!(t.playable() && t.any_copies, "{:?}", t);
        let t = translate(&card("[Counter] Up to 1 of your Leader or Character cards gains +3000 power during this turn, and draw 2 cards.", "", "EVENT"));
        assert_eq!(t.effects[0]["actions"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn missing_engine_features_make_needs_blocks() {
        let t = translate(&card("[On Play] Swap the base power of 2 of your opponent's Characters with each other during this turn.", "", "CHARACTER"));
        assert!(!t.playable());
        assert_eq!(t.effects[0]["actions"][0]["block"].as_str().unwrap().starts_with("needs-block:"), true);
        let t = translate(&card("[On Play] Wobble the frobnicator.", "", "CHARACTER"));
        assert_eq!(t.unparsed.len(), 1);
    }

    #[test]
    fn continuous_power_with_don_and_turn() {
        let t = translate(&card("[DON!! x1] [Your Turn] This Character gains +1000 power.", "", "CHARACTER"));
        assert!(t.playable(), "{:?}", t);
        assert_eq!(t.continuous[0]["stat"], "power");
        assert_eq!(t.continuous[0]["conditions"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn a_character_played_by_either_player() {
        let t = translate(&card("[Opponent's Turn] When you play a Character, draw 2 cards.", "", "CHARACTER"));
        assert!(t.playable(), "{:?}", t);
        assert_eq!((t.effects[0]["trigger"].as_str(), t.effects[0]["when"].clone()), (Some("on-card-played"), json!({"side": "self", "kind": "character"})));
    }

    #[test]
    fn protections_against_some_cards() {
        // rules 1-3-3, 10-2-1-3
        let t = translate(&card("[DON!! x1] This Character cannot be K.O.'d in battle by <Slash> attribute Leaders or Characters.", "", "CHARACTER"));
        assert!(t.playable(), "{:?}", t);
        assert_eq!(t.continuous[0]["vs"], json!({"kinds": ["leader", "character"], "attributes": {"any": ["slash"]}}));
        let t = translate(&card("This Character cannot be K.O.'d by effects of Characters without the <Special> attribute.", "", "CHARACTER"));
        assert_eq!((t.continuous[0]["flag"].as_str(), t.continuous[0]["vs"]["attributes"].clone()), (Some("cannot-be-koed-by-effects"), json!({"not": ["special"]})));
        let t = translate(&card("If you have 2 or less Life cards, this Character cannot be K.O.'d in battle by Leaders.", "", "CHARACTER"));
        assert_eq!(t.continuous[0]["vs"], json!({"kind": "leader"}));
    }

    #[test]
    fn a_replacement_effect_of_the_card_itself() {
        // rule 8-1-3-4, 10-2-13
        let t = translate(&card("[Once Per Turn] If your Leader's type includes \"Crew\" and this Character would be removed from the field, you may trash 1 card from your hand instead.", "", "CHARACTER"));
        assert!(t.playable(), "{:?}", t);
        assert_eq!(t.effects[0]["trigger"], "instead-of-leave");
        assert_eq!(t.effects[0]["once_per_turn"], "card");
        assert_eq!(t.effects[0]["actions"], json!([{"block": "discard", "count": 1}]));
        assert_eq!(t.effects[0]["conditions"].as_array().map(|a| a.len()), Some(1));
    }

    #[test]
    fn battle_trigger_and_cost_shapes() {
        let t = translate(&card("[DON!! x2] [Once Per Turn] [Your Turn] If this Character battles your opponent's Character, set this card as active.", "", "CHARACTER"));
        assert!(t.playable(), "{:?}", t);
        assert_eq!(t.effects[0]["trigger"], "on-battle-end");
        assert_eq!(t.effects[0]["when"]["kind"], "character");
        let t = translate(&card("[Activate: Main] {DONREST 1} You may rest this Character: Draw 2 cards.", "", "CHARACTER"));
        assert_eq!(t.effects[0]["cost"], json!({"rest": "cost-area", "amount": 1, "tire_self": true}));
        let t = translate(&card("[Activate: Main] DON!! -2 You may trash this Character: Draw 1 card.", "", "CHARACTER"));
        assert!(t.playable(), "{:?}", t);
        assert_eq!(t.effects[0]["cost"], json!({"return_chosen": {"count": 2}, "move_self": {"to": "trash"}}));
        let t = translate(&card("[Trigger] You may trash 2 cards from your hand: Play this card.", "", "CHARACTER"));
        assert!(t.playable(), "{:?}", t);
        assert_eq!(t.effects[0]["trigger"], "on-taken");
        assert_eq!(t.effects[0]["cost"], json!({"discard": {"count": 2}}));
        let t = translate(&card("[On Play] Draw 1 card, then add up to 1 DON!! card from your DON!! deck and set it as active.", "", "CHARACTER"));
        assert!(t.playable(), "{:?}", t);
        assert_eq!(t.effects[0]["actions"][1], json!({"block": "add-resources", "count": 1, "up_to": true}));
        let t = translate(&card("[On Play] Add up to 1 DON!! card from your DON!! deck and set it as active at the end of this turn.", "", "CHARACTER"));
        assert!(t.playable(), "{t:?}");
        assert_eq!(t.effects[0]["actions"][0]["actions"][0]["block"], "add-resources");
    }

    #[test]
    fn a_revealed_top_card_tested_and_placed() {
        let t = translate(&card("[On Play] Reveal 1 card from the top of your deck. If that card's type includes \"Crew\", draw 2 cards.", "", "CHARACTER"));
        assert!(t.playable(), "{:?}", t);
        assert_eq!(t.effects[0]["actions"][1], json!({"block": "check", "conditions": [{"cond": "that-card", "filter": {"trait_contains": ["Crew"]}}]}));
        let t = translate(&card("[On Play] Reveal 1 card from the top of your deck. If the revealed card has a cost of 2 or less, draw 1 card. Then, place the revealed card at the bottom of your deck.", "", "CHARACTER"));
        assert_eq!(t.effects[0]["actions"][3], json!({"block": "move", "target": "that-card", "to": "deck", "from": "deck"}));
        // a step that picks a card comes between: the revealed card is placed before it (the order changes nothing)
        let t = translate(&card("[On Play] Reveal 1 card from the top of your deck. If the revealed card has a cost of 2 or less, return up to 1 of your Characters to the owner's hand. Then, place the revealed card at the bottom of your deck.", "", "CHARACTER"));
        assert!(t.playable());
        assert_eq!(t.effects[0]["actions"][2]["target"], "that-card");
    }

    #[test]
    fn rush_character_and_attacking_active_characters() {
        let t = translate(&card("[Rush: Character] (Reminder.)", "", "CHARACTER"));
        assert_eq!(t.flags, vec!["rush-character"]);
        let t = translate(&card("If your Leader is [Able], this Character can attack Characters on the turn in which it is played.", "", "CHARACTER"));
        assert_eq!(t.continuous[0]["flag"], "rush-character");
        let t = translate(&card("[DON!! x3] This Character can also attack your opponent's active Characters.", "", "CHARACTER"));
        assert_eq!(t.continuous[0], json!({"conditions": [{"cond": "attached", "op": ">=", "value": 3}], "flag": "can-attack-active"}));
        let t = translate(&card("[On Play] Up to 1 of your {Crew} type Leader or Character cards can also attack active Characters during this turn.", "", "CHARACTER"));
        assert_eq!((t.effects[0]["actions"][0]["flag"].clone(), t.effects[0]["actions"][0]["pick"].clone()), (json!("can-attack-active"), json!({"min": 0, "max": 1})));
        let t = translate(&card("[Activate: Main] Up to 1 of your {Crew} type Characters gains [Rush: Character] during this turn.", "", "STAGE"));
        assert_eq!(t.effects[0]["actions"][0]["flag"], "rush-character");
    }

    #[test]
    fn look_at_the_top_shapes() {
        let look = |text: &str| -> Vec<Value> {
            let t = translate(&card(text, "", "CHARACTER"));
            assert!(t.playable(), "{text}: {:?}", t);
            t.effects[0]["actions"].as_array().unwrap().clone()
        };
        let a = look("[On Play] If your Leader has the {Crew} type, look at 5 cards from the top of your deck; reveal up to 2 {Crew} type cards and add them to your hand. Then, trash the rest.");
        assert_eq!(a[0], json!({"block": "look-top", "count": 5, "take": 2, "filter": {"traits": {"any": ["Crew"]}}, "rest": "trash"}));
        let a = look("[On Play] Look at 4 cards from the top of your deck; play up to 1 {Crew} type Character card with a cost of 2 or less rested. Then, place the rest at the bottom of your deck in any order.");
        assert_eq!((a[0]["play"].clone(), a[0]["rested"].clone(), a[0]["order_rest"].clone()), (json!(true), json!(true), json!(true)));
        let a = look("[On Play] Look at 4 cards from the top of your deck and place them at the top or bottom of the deck in any order.");
        assert_eq!(a[0], json!({"block": "look-top", "count": 4, "take": 0, "rest": "top-or-bottom"}));
        let a = look("[On Play] Look at 3 cards from the top of your deck and add up to 1 card to your hand. Then, place the rest at the top or bottom of the deck in any order.");
        assert_eq!(a[0], json!({"block": "look-top", "count": 3, "take": 1, "rest": "top-or-bottom"}));
        let a = look("[On Play] Look at 5 cards from the top of your deck; reveal up to 1 [Able] or {Crew} type card and add it to your hand. Then, place the rest at the bottom of your deck in any order and play up to 1 [Able] from your hand.");
        assert_eq!(a.len(), 2);
        assert_eq!(a[1]["block"], "play");
        let a = look("[On Play] Look at 5 cards from the top of your deck; reveal up to 1 {Crew} type card or [Able] and add it to your hand. Then, place the rest at the bottom of your deck in any order.");
        assert_eq!(a[0]["filter"], json!({"either": [{"traits": {"any": ["Crew"]}}, {"names": {"any": ["Able"]}}]}), "a union, never both tests at once");
        let t = translate(&card("[Counter] Up to 1 of your {Crew} type Leader or Character cards gains +2000 power during this battle. Then, look at 2 cards from the top of your deck and place them at the top or bottom of the deck in any order.", "", "EVENT"));
        assert!(t.playable(), "{:?}", t);
        assert_eq!(t.effects[0]["actions"][1]["rest"], "top-or-bottom");
        let a = look("[On Play] Reveal 1 card from the top of your deck and play up to 1 Character card with a cost of 2 rested. Then, place the rest at the top or bottom of your deck.");
        assert_eq!((a[0]["reveal"].clone(), a[0]["rest"].clone(), a[0]["rested"].clone()), (json!(true), json!("top-or-bottom"), json!(true)));
        let t = translate(&card("[On Play] Look at 5 cards from the top of your deck; reveal up to 1 {Crew} type card and add it to your hand.", "", "CHARACTER"));
        assert_eq!(t.needs[0].0, "look-top-variant", "with no word on the rest, nothing is guessed");
    }

    #[test]
    fn two_timings_make_two_effects_and_a_failed_main_fails_the_trigger_copy() {
        let t = translate(&card("[Main]/[Counter] Draw 1 card.", "", "EVENT"));
        assert_eq!(t.effects.iter().map(|e| e["trigger"].as_str().unwrap()).collect::<Vec<_>>(), vec!["on-play", "on-response"]);
        let t = translate(&card("[Main] Wobble the frobnicator.", "[Trigger] activate this card's [Main] effect.", "EVENT"));
        assert_eq!(t.unparsed.len(), 2);
    }

    #[test]
    fn an_if_condition_gates_the_whole_effect() {
        let t = translate(&card("[On Play] If you have 3 or less Life cards, draw 2 cards. Then, trash 1 card from your hand.", "", "CHARACTER"));
        assert!(t.playable(), "{:?}", t);
        assert_eq!(t.effects[0]["actions"].as_array().unwrap().len(), 2);
        // a later "if" is a check block in the middle of the actions (rules 4-10-1, 4-10-2)
        let t = translate(&card("[On Play] Draw 1 card. Then, if you have 2 or less Life cards, draw 1 card.", "", "CHARACTER"));
        assert!(t.playable(), "{:?}", t);
        let a = t.effects[0]["actions"].as_array().unwrap();
        assert_eq!(a.iter().map(|x| x["block"].as_str().unwrap()).collect::<Vec<_>>(), vec!["draw", "check", "draw"]);
        assert_eq!(a[1]["conditions"][0], json!({"cond": "zone-count", "zone": "life", "op": "<=", "value": 2, "who": "self"}));
    }

    #[test]
    fn look_at_the_top_cards() {
        let t = translate(&card("[On Play] Look at 5 cards from the top of your deck; reveal up to 1 {Zork} type card other than [Alpha] and add it to your hand. Then, place the rest at the bottom of your deck in any order.", "", "CHARACTER"));
        assert!(t.playable(), "{:?}", t);
        assert_eq!(t.effects[0]["actions"][0]["block"], "look-top");
        assert_eq!(t.effects[0]["actions"][0]["filter"]["traits"]["any"], json!(["Zork"]));
    }

    #[test]
    fn scaled_amounts_become_a_scale() {
        let t = translate(&card("This Character gains +1000 power for every 2 Events in your trash.", "", "CHARACTER"));
        assert!(t.playable(), "{:?}", t);
        assert_eq!(t.continuous[0]["scale"], json!({"by": {"cards": {"side": "self", "zone": "trash", "kind": "event"}}, "every": 2}));
        let t = translate(&card("[Main] Your Leader gains +2000 power for each of your Characters during this turn.", "", "EVENT"));
        assert!(t.playable(), "{:?}", t);
        assert_eq!(t.effects[0]["actions"][0]["scale"]["by"], json!({"cards": {"side": "self", "zone": "character"}}));
    }

    #[test]
    fn hand_cost_names_and_dons_on_the_field() {
        let t = translate(&card("If you have 2 or less Life cards, give this card in your hand -2 cost.", "", "CHARACTER"));
        assert!(t.playable(), "{:?}", t);
        assert_eq!(t.continuous[0]["in_hand"], true);
        let t = translate(&card("Also treat this card's name as [Alpha] according to the rules.", "", "CHARACTER"));
        assert_eq!(t.also_names, vec!["Alpha".to_string()]);
        let t = translate(&card("[On Play] If the number of DON!! cards on your field is equal to or less than the number on your opponent's field, draw 2 cards.", "", "CHARACTER"));
        assert!(t.playable(), "{:?}", t);
        assert_eq!(t.effects[0]["conditions"][0]["cond"], "compare");
        let t = translate(&card("[On Play] If you don't have [Alpha], draw 1 card.", "", "CHARACTER"));
        assert_eq!(t.effects[0]["conditions"][0]["filter"]["zones"], json!(["character", "leader", "stage"]));
        assert_eq!(t.effects[0]["conditions"][0]["value"], 0);
    }

    #[test]
    fn a_failed_trigger_keeps_its_trigger_so_trigger_filters_see_it() {
        let t = translate(&card("", "[Trigger] Wobble the frobnicator.", "CHARACTER"));
        assert_eq!(t.effects[0]["trigger"], "on-taken");
    }

    #[test]
    fn a_selection_followed_by_the_selected_card_is_one_chosen_target() {
        let t = translate(&card("[On Block] Select up to 1 of your opponent's Characters with a cost of 4 or less. The selected Character cannot attack during this turn.", "", "CHARACTER"));
        assert!(t.playable(), "{:?}", t);
        let a = &t.effects[0]["actions"][0];
        assert_eq!((a["block"].as_str(), a["flag"].as_str(), a["target"].as_str()), (Some("grant-flag"), Some("cannot-attack"), Some("chosen")));
        let t = translate(&card("[On Play] Select up to 1 of your {Zork} type Characters. If the selected Character attacks during this turn, your opponent cannot activate [Blocker].", "", "CHARACTER"));
        assert_eq!(t.effects[0]["actions"][0]["flag"], "unblockable");
    }
}

