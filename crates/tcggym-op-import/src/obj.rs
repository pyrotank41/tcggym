//! Object phrases: "up to 1 of your opponent's rested Characters with a cost of 3 or less" becomes a filter, a chooser and a pick.

use crate::text::re;
use crate::{needs, unparsed, R};
use serde_json::{json, Map, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Count {
    UpTo(u32),
    Exact(u32),
    All,
    /// No quantifier ("your Leader").
    Implicit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Mine,
    Opp,
    Any,
}

/// Where the nouns of the phrase point: units on the field, or cards of a zone the clause names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ctx {
    Board,
    Source,
}

#[derive(Clone, Debug)]
pub struct Obj {
    /// "this Character" and friends.
    pub self_ref: Option<String>,
    pub count: Count,
    pub side: Side,
    /// Field zones (Board context): character, leader, stage.
    pub zones: Vec<String>,
    /// A card kind (Source context).
    pub kind: Option<String>,
    pub filter: Map<String, Value>,
    /// The phrase names only a card name or type (no noun).
    pub bare: bool,
    /// The phrase is "cards" on the field with nothing else: any card of the field (rule 3-1-2), DON!! included.
    pub any_card: bool,
    /// "with different card names": each picked card has a name no earlier pick has.
    pub distinct: bool,
    /// "with a total power of 4000 or less": the picked cards' values add up to at most this (stat name, maximum).
    pub total: Option<(String, i64)>,
    /// The field zones came from the default of a phrase with no kind word ("your [Name] cards"), not from a noun the card names.
    pub implicit_zones: bool,
}

fn set_tag(f: &mut Map<String, Value>, key: &str, how: &str, words: Vec<String>) {
    let e = f.entry(key.to_string()).or_insert_with(|| json!({}));
    let m = e.as_object_mut().unwrap();
    let a = m.entry(how.to_string()).or_insert_with(|| json!([]));
    for w in words {
        a.as_array_mut().unwrap().push(Value::String(w));
    }
}

fn push_stat(f: &mut Map<String, Value>, stat: &str, op: &str, value: i64) {
    let e = f.entry("stats".to_string()).or_insert_with(|| json!([]));
    e.as_array_mut().unwrap().push(json!({"stat": stat, "op": op, "value": value}));
}

fn push_base_stat(f: &mut Map<String, Value>, stat: &str, op: &str, value: i64) {
    let e = f.entry("base_stats".to_string()).or_insert_with(|| json!([]));
    e.as_array_mut().unwrap().push(json!({"stat": stat, "op": op, "value": value}));
}

fn words_of(list: &str, open: char, close: char) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut inside = false;
    for ch in list.chars() {
        if ch == open && !inside {
            inside = true;
            cur.clear();
        } else if ch == close && inside {
            inside = false;
            out.push(cur.clone());
        } else if inside {
            cur.push(ch);
        }
    }
    out
}

/// Parse an object phrase. `s` has no trailing full stop.
pub fn parse_obj(s: &str, ctx: Ctx) -> R<Obj> {
    if let Some(o) = parse_either_name_or_test(s, ctx)? {
        return Ok(o);
    }
    if let Some(o) = parse_name_or(s, ctx)? {
        return Ok(o);
    }
    if let Some(o) = parse_kind_or_type(s, ctx)? {
        return Ok(o);
    }
    if let Some(o) = parse_union(s, ctx)? {
        return Ok(o);
    }
    parse_obj_one(s, ctx)
}

/// "up to 1 [A] or {X} type card other than [B]", "[A] or Event card": a card with the name A, or a card passing the other
/// tests (`either`). Only for cards of a zone (not the field, where a bare name could be in several areas). A modifier after
/// the right side stays with the right side: on the name side it can only repeat or contradict the name.
fn parse_name_or(s: &str, ctx: Ctx) -> R<Option<Obj>> {
    if ctx != Ctx::Source {
        return Ok(None);
    }
    let orig = s.trim().trim_end_matches('.').trim();
    let Some(c) = re!(r"(?i)^((?:up to \d+ |\d+ |an? )?)\[([^\]]+)\] or ([^\[].*)$").captures(orig) else { return Ok(None) };
    let (count, name, rest) = (&c[1], c[2].to_string(), &c[3]);
    if rest.contains(" or ") || re!(r"\[").is_match(&re!(r"(?i)other than \[[^\]]+\]").replace_all(rest, "")) {
        return Ok(None);
    }
    let Ok(mut b) = parse_obj_one(&format!("{count}{rest}"), ctx) else { return Ok(None) };
    if b.self_ref.is_some() || b.bare || b.filter.contains_key("kinds") {
        return Ok(None);
    }
    let mut right = std::mem::take(&mut b.filter);
    if let Some(k) = b.kind.take() {
        right.insert("kind".into(), json!(k));
    }
    if right.is_empty() {
        return Ok(None);
    }
    b.filter.insert("either".into(), json!([{"names": {"any": [name]}}, Value::Object(right)]));
    Ok(Some(b))
}

/// "up to 1 Character card with a cost of 5 or less that is either [A] or has the <X> attribute": every other test of the phrase,
/// and on top one of two (`either`): the name, or the attribute (or type). Only for cards of a zone, like other name unions.
fn parse_either_name_or_test(s: &str, ctx: Ctx) -> R<Option<Obj>> {
    if ctx != Ctx::Source {
        return Ok(None);
    }
    let orig = s.trim().trim_end_matches('.').trim();
    let Some(c) = re!(r"(?i)^(.+?) that is either \[([^\]]+)\] or has the (<[^>]+> attribute|\{[^}]+\} type)$").captures(orig) else { return Ok(None) };
    let mut o = parse_obj_one(&c[1], ctx)?;
    if o.self_ref.is_some() || o.bare || ["names", "attributes", "traits", "either"].iter().any(|k| o.filter.contains_key(*k)) {
        return needs("target-union-name-or-kind");
    }
    let test = parse_obj_one(&format!("cards with the {}", &c[3]), Ctx::Source)?.filter;
    if test.len() != 1 {
        return needs("target-union-name-or-kind");
    }
    o.filter.insert("either".into(), json!([{"names": {"any": [c[2].to_string()]}}, Value::Object(test)]));
    Ok(Some(o))
}

/// Two alternative object phrases, with a repeated count, a bare name, or the same noun with different tests.
/// A trailing stat test or exclusion is placed outside the alternatives (question 30).
fn parse_union(s: &str, ctx: Ctx) -> R<Option<Obj>> {
    let orig = s.trim().trim_end_matches('.').trim();
    for (i, _) in orig.match_indices(" or ") {
        let (l, r) = (&orig[..i], orig[i + 4..].trim());
        if l.matches('[').count() != l.matches(']').count() || l.matches('{').count() != l.matches('}').count() {
            continue;
        }
        // Trailing stat tests and exclusions qualify the full union (question 30).
        let suffix = re!(r"(?i)(?:,? with (?:an? (?:base )?cost (?:of|equal to) |(?:\d+ )?(?:base )?power\b|\d+ (?:base )?power\b)| other than (?:\[|this (?:card|character|leader)\b))").find(r);
        // When a count starts a complete second phrase, a local modifier belongs to it.
        // A comma before the modifier can explicitly qualify the whole choice.
        let repeated = re!(r"(?i)^up to \d+ ").is_match(r);
        let suffix = suffix.filter(|m| !repeated || m.as_str().starts_with(','));
        let (right, shared) = suffix.map_or((r, ""), |m| (r[..m.start()].trim(), r[m.start()..].trim_start_matches(',').trim()));
        let named = re!(r"^\[[^\]]+\]$").is_match(right);
        let counted = re!(r"(?i)^up to \d+ ").is_match(right);
        let repeated_noun = re!(r"(?i)^(?:your )?(?:characters?(?: cards?)?|cards?)\b").is_match(right);
        let mixed = ctx == Ctx::Source && ((l.contains('>') && re!(r"(?i)^(?:an? )?(?:red|green|blue|purple|black|yellow)\b").is_match(right))
            || (right.contains('>') && re!(r"(?i)\b(?:red|green|blue|purple|black|yellow)\b").is_match(l)));
        if right.contains(", ") || (!named && !counted && !repeated_noun && !mixed) {
            continue;
        }
        let Ok(a) = parse_obj_one(l, ctx) else { continue };
        if a.self_ref.is_some() || a.any_card || !(matches!(a.count, Count::UpTo(_)) || mixed && matches!(a.count, Count::Exact(1))) {
            continue;
        }
        let Ok(mut b) = parse_obj_one(right, ctx) else { continue };
        if b.self_ref.is_some() || b.any_card {
            continue;
        }
        let local_word_tests = mixed && ((a.filter.contains_key("attributes") && b.filter.contains_key("colors"))
            || (b.filter.contains_key("attributes") && a.filter.contains_key("colors")));
        if !named && !counted && !local_word_tests && (a.kind != b.kind || a.zones != b.zones || a.filter.is_empty() || b.filter.is_empty()) {
            continue;
        }
        if counted && b.count != a.count {
            continue;
        }
        let shared_filter = if shared.is_empty() {
            Map::new()
        } else {
            parse_obj_one(&format!("cards {shared}"), Ctx::Source)?.filter
        };
        if b.side == Side::Any {
            b.side = a.side;
        }
        if b.side != a.side {
            continue;
        }
        let alt = |x: &Obj| -> Value {
            let mut f = x.filter.clone();
            match ctx {
                Ctx::Board => {
                    if x.zones.len() == 1 {
                        f.insert("zone".into(), json!(x.zones[0]));
                    } else {
                        f.insert("zones".into(), json!(x.zones));
                    }
                }
                Ctx::Source => {
                    if let Some(k) = &x.kind {
                        f.insert("kind".into(), json!(k));
                    }
                }
            }
            Value::Object(f)
        };
        let mut zones = a.zones.clone();
        for z in &b.zones {
            if !zones.contains(z) {
                zones.push(z.clone());
            }
        }
        let mut filter = shared_filter;
        if named && ctx == Ctx::Source && a.kind.as_deref() == Some("character") && a.filter.contains_key("traits") {
            if let Some(colors) = a.filter.get("colors") {
                filter.insert("colors".into(), colors.clone());
            }
        }
        filter.insert("either".into(), json!([alt(&a), alt(&b)]));
        return Ok(Some(Obj { self_ref: None, count: a.count, side: a.side, zones, kind: None, filter, bare: false, any_card: false, distinct: false, total: None, implicit_zones: false }));
    }
    Ok(None)
}

/// "3 Event or {X} type cards": a card of the kind, or a card with the type (`either`, each alternative with its own test). Only for
/// cards of a zone, with the count first and nothing after the type words.
fn parse_kind_or_type(s: &str, ctx: Ctx) -> R<Option<Obj>> {
    if ctx != Ctx::Source {
        return Ok(None);
    }
    let orig = s.trim().trim_end_matches('.').trim();
    let Some(c) = re!(r"(?i)^((?:up to \d+ |\d+ |an? )?)(character|event|stage)s?(?: cards?)? or (\{[^}]+\} type) (cards?)$").captures(orig) else { return Ok(None) };
    let (count, kind, ty, noun) = (&c[1], c[2].to_lowercase(), &c[3], &c[4]);
    let Ok(mut b) = parse_obj_one(&format!("{count}{ty} {noun}"), ctx) else { return Ok(None) };
    if b.self_ref.is_some() || b.kind.is_some() || b.filter.keys().any(|k| k != "traits") {
        return Ok(None);
    }
    let right = std::mem::take(&mut b.filter);
    b.filter.insert("either".into(), json!([{"kind": kind}, Value::Object(right)]));
    Ok(Some(b))
}

/// The word tests of an object phrase that can be alternatives: a type ("{X} type"), an attribute ("<Y> attribute") and
/// "a type including \"Z\"" (with the words that may lead into it).
const TYPE_TEST: &str = r"\{[^}]+\}(?:,? (?:or )?\{[^}]+\})* types?";
const ATTR_TEST: &str = r"<[^>]+>(?: or <[^>]+>)* attributes?";
const INC_TEST: &str = r#"(?:an? )?types? including "[^"]+"|with "[^"]+" in (?:its|their) types?"#;

fn word_test_pairs() -> &'static [regex::Regex] {
    static R: std::sync::LazyLock<Vec<regex::Regex>> = std::sync::LazyLock::new(|| {
        let tests = [TYPE_TEST, ATTR_TEST, INC_TEST];
        let mut v = Vec::new();
        for (i, a) in tests.iter().enumerate() {
            for (j, b) in tests.iter().enumerate() {
                if i != j {
                    v.push(regex::Regex::new(&format!(r"(?i)(?:\bthe |\bwith the )?({a}) or (?:the |an? )?({b})")).unwrap());
                }
            }
        }
        v
    });
    &R
}

/// "up to 1 {X} type or <Y> attribute Character card ...", "Your Leader with the {X} type or a type including \"Y\"": the card
/// passes one of two different word tests (`either`, each alternative its own test) and every other modifier of the phrase on top.
/// Reading both tests at once would be an "and" (the card would need the type and the attribute). Two tests of one kind after each
/// other ("{X} type or {Y} type") are one test and are read as before.
fn parse_word_tests_or(orig: &str, ctx: Ctx) -> R<Option<Obj>> {
    for rx in word_test_pairs() {
        let Some(c) = rx.captures(orig) else { continue };
        let whole = c.get(0).unwrap().range();
        // each side tested alone, as a phrase of its own ("a type including" and "in its types" need a "with" in front)
        let alone = |t: &str| -> R<Map<String, Value>> {
            let lead = if re!(r#"(?i)^(?:an? )?types? including"#).is_match(t) { "with " } else { "" };
            Ok(parse_obj_one(&format!("cards {lead}{t}"), Ctx::Source)?.filter)
        };
        let (a, b) = (alone(&c[1])?, alone(&c[2])?);
        if a.is_empty() || b.is_empty() || a.keys().any(|k| b.contains_key(k)) {
            return needs("union-with-shared-modifier");
        }
        let mut rest = orig.to_string();
        rest.replace_range(whole, " ");
        let mut o = parse_obj_one(rest.trim(), ctx)?;
        // a second union, a phrase that is only "cards" of the field, or another test of the same kind in the rest: not one filter
        // (a further word test could belong to one alternative only, so it is not read either)
        let more_words = ["traits", "trait_contains", "attributes", "colors", "flags"].iter().any(|k| o.filter.contains_key(*k)) || o.filter.get("names").is_some_and(|n| n.get("any").is_some());
        if o.any_card || o.self_ref.is_some() || o.filter.contains_key("either") || more_words || a.keys().chain(b.keys()).any(|k| o.filter.contains_key(k)) {
            return needs("union-with-shared-modifier");
        }
        o.filter.insert("either".into(), json!([Value::Object(a), Value::Object(b)]));
        return Ok(Some(o));
    }
    Ok(None)
}

/// One object phrase (no union).
fn parse_obj_one(s: &str, ctx: Ctx) -> R<Obj> {
    let orig = s.trim().trim_end_matches('.').trim();
    // "Event or {X} type cards" anywhere else: the kind and the type are alternatives, never both tests together
    if re!(r"(?i)\b(?:characters?|events?|stages?|leaders?)(?: cards?)? or \{[^}]+\} type\b").is_match(orig) {
        return needs("union-with-shared-modifier");
    }
    // "{X} type or <Y> attribute", "{X} type or a type including \"Y\"": two different word tests joined by "or" are alternatives
    // (`either`), never both tests at once (rule 8-2: the card has only to pass one of them)
    if let Some(o) = parse_word_tests_or(orig, ctx)? {
        return Ok(o);
    }
    // "{X} type Character card or Character card with ...": two noun phrases with their own tests, where a later modifier may
    // belong to one or both. Reading the tests together would be wrong (an "and"), so it is a named gap.
    if re!(r"(?i)\b(?:characters?|cards?)(?: cards?)? or (?:an? )?(?:characters?|cards?)\b").is_match(orig) {
        return needs("union-with-shared-modifier");
    }
    // "a Character with a cost of 0 or with a cost of 8 or more": one noun with two alternative stat tests (`either`); reading
    // both tests at once would be an "and"
    if let Some(c) = re!(r"(?i)^(.+?) with (.+?) or with (.+)$").captures(orig) {
        let a = parse_obj_one(&format!("{} with {}", &c[1], &c[2]), ctx)?;
        let b = parse_obj_one(&format!("{} with {}", &c[1], &c[3]), ctx)?;
        let tests = ["stats", "base_stats"];
        let strip = |o: &Obj| -> Map<String, Value> { o.filter.iter().filter(|(k, _)| !tests.contains(&k.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect() };
        let only = |o: &Obj| -> Map<String, Value> { o.filter.iter().filter(|(k, _)| tests.contains(&k.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect() };
        if strip(&a) != strip(&b) || a.zones != b.zones || a.kind != b.kind || a.side != b.side || a.count != b.count || a.self_ref.is_some() || only(&a).is_empty() || only(&b).is_empty() {
            return needs("union-with-shared-modifier");
        }
        let mut o = a.clone();
        o.filter = strip(&a);
        o.filter.insert("either".into(), json!([Value::Object(only(&a)), Value::Object(only(&b))]));
        return Ok(o);
    }
    // "that Character", "the selected card", "the revealed card": a card an earlier step chose, never a new target
    if re!(r"(?i)^(that|those|the (selected|revealed|chosen|played|returned|trashed))\b").is_match(orig) {
        return needs("select-then-refer");
    }
    // "1 of your other Characters": every Character of yours but the card itself (the word "other" is never dropped)
    let t = re!(r"(?i)\byour other (characters?)\b").replace_all(orig, "your $1 other than this Character").to_string();
    let mut o = Obj { self_ref: None, count: Count::Implicit, side: Side::Any, zones: vec![], kind: None, filter: Map::new(), bare: false, any_card: false, distinct: false, total: None, implicit_zones: false };
    if let Some(c) = re!(r"(?i)^this (character|leader|stage|card)(?: card)?$").captures(&t) {
        o.self_ref = Some(c[1].to_lowercase());
        o.side = Side::Mine;
        return Ok(o);
    }
    // quantifier
    // "up to a total of 3 of your Leader and Character cards": up to 3 different cards of those areas (rule 8-4-4-1)
    let t0 = re!(r"(?i)^up to a total of (\d+) of ").replace(&t, "up to $1 of ").to_string();
    let mut t = t0;
    if let Some(c) = re!(r"(?i)^(up to (\d+)|all of|all|any number of|(\d+)|an?|the)\s+(of\s+)?").captures(&t) {
        let q = c[1].to_lowercase();
        o.count = if q.starts_with("up to") {
            Count::UpTo(c[2].parse().unwrap())
        } else if q.starts_with("all") {
            Count::All
        } else if q.starts_with("any number") {
            return needs("pick-any-number");
        } else if q == "a" || q == "an" || q == "the" {
            Count::Exact(1)
        } else {
            Count::Exact(c[3].parse().unwrap())
        };
        t = t[c.get(0).unwrap().end()..].to_string();
    }
    // whose ("your opponent's 0 cost Characters": a cost test, not a count)
    let mut cost_eq: Option<i64> = None;
    if let Some(c) = re!(r"(?i)^(your opponent's|your) (\d+) cost ").captures(&t.clone()) {
        cost_eq = Some(c[2].parse().unwrap());
        t = format!("{} {}", &c[1], &t[c.get(0).unwrap().end()..]);
    }
    if let Some(c) = re!(r"(?i)^(your opponent's|your) (\d+) ").captures(&t) {
        // "your 1 active Leader"
        o.side = if c[1].to_lowercase().contains("opponent") { Side::Opp } else { Side::Mine };
        o.count = Count::Exact(c[2].parse().unwrap());
        t = t[c.get(0).unwrap().end()..].to_string();
    } else if let Some(c) = re!(r"(?i)^(your opponent's|the opponent's|your|their)\s+").captures(&t) {
        o.side = if c[1].to_lowercase().contains("opponent") { Side::Opp } else { Side::Mine };
        t = t[c.get(0).unwrap().end()..].to_string();
    }
    // modifiers, removed as they are read
    let mut rest = t.clone();
    macro_rules! eat {
        ($re:expr, |$c:ident| $body:block) => {
            while let Some($c) = $re.captures(&rest.clone()) {
                let r = $c.get(0).unwrap().range();
                $body
                rest.replace_range(r, " ");
            }
        };
    }
    // stats ("base" compares the printed value, rule 4-9-2)
    let mut fail: Option<String> = None;
    let push = |f: &mut Map<String, Value>, base: bool, stat: &str, op: &str, value: i64| {
        if base { push_base_stat(f, stat, op, value) } else { push_stat(f, stat, op, value) }
    };
    if let Some(v) = cost_eq {
        push_stat(&mut o.filter, "cost", "==", v);
    }
    // ranges ("with a cost of 3 to 5", "with 2000 to 5000 power"): both ends included
    eat!(re!(r"(?i)\b(?:with|and) an? (base )?(cost|power) of (\d+) to (\d+)\b"), |c| {
        push(&mut o.filter, c.get(1).is_some(), &c[2].to_lowercase(), ">=", c[3].parse().unwrap());
        push(&mut o.filter, c.get(1).is_some(), &c[2].to_lowercase(), "<=", c[4].parse().unwrap());
    });
    eat!(re!(r"(?i)\bwith (\d+) to (\d+) (base )?power\b"), |c| {
        push(&mut o.filter, c.get(3).is_some(), "power", ">=", c[1].parse().unwrap());
        push(&mut o.filter, c.get(3).is_some(), "power", "<=", c[2].parse().unwrap());
    });
    // "with a cost 5 or less" (the "of" left out in print)
    eat!(re!(r"(?i)\b(?:with|and) an? (base )?(cost|power) (\d+) or (less|more)\b"), |c| {
        push(&mut o.filter, c.get(1).is_some(), &c[2].to_lowercase(), if c[4].eq_ignore_ascii_case("less") { "<=" } else { ">=" }, c[3].parse().unwrap());
    });
    // "without a [When Attacking] effect" / "without an [On Play] effect": the card has no effect with that timing
    eat!(re!(r"(?i)\b(?:and )?without an? \[(When Attacking|On Play|On KO|Activate: Main|On Block|Trigger)\] effect\b"), |c| {
        let tr = match c[1].to_lowercase().as_str() {
            "when attacking" => "on-attack",
            "on play" => "on-play",
            "on ko" => "on-destroyed",
            "activate: main" => "activate",
            "on block" => "on-block",
            _ => "on-taken",
        };
        let e = o.filter.entry("lacks_trigger".to_string()).or_insert_with(|| json!([]));
        e.as_array_mut().unwrap().push(json!(tr));
    });
    // "without [Blocker]": the card does not have the keyword
    eat!(re!(r"(?i)\b(?:and )?without \[(Blocker|Rush|Double Attack|Banish)\]"), |c| {
        set_tag(&mut o.filter, "flags", "not", vec![c[1].to_lowercase().replace(' ', "-")]);
    });
    // "with both the {A} and {B} types": every one of them
    eat!(re!(r"(?i)\bwith both the (\{[^}]+\}) and (\{[^}]+\}) types\b"), |c| {
        set_tag(&mut o.filter, "traits", "all", vec![words_of(&c[1], '{', '}')[0].clone(), words_of(&c[2], '{', '}')[0].clone()]);
    });
    // a stat compared with a count ("with a cost equal to or less than the number of your opponent's Life cards")
    eat!(re!(r"(?i)\b(?:and )?(?:with )?an? (base )?(cost|power) equal to or (less|more) than (the number of your opponent's life cards|the number of your life cards|your number of life cards|your opponent's number of life cards|the total of your and your opponent's life cards|the number of don!! cards on your field|the number of don!! cards on your opponent's field)"), |c| {
        if c.get(1).is_some() {
            fail = Some("filter-base-stat-vs-count".into());
        }
        let amount = match c[4].to_lowercase().as_str() {
            "the number of your opponent's life cards" | "your opponent's number of life cards" => json!({"cards": {"side": "opponent", "zone": "life"}}),
            "the number of your life cards" | "your number of life cards" => json!({"cards": {"side": "self", "zone": "life"}}),
            "the total of your and your opponent's life cards" => json!({"sum": [{"cards": {"side": "self", "zone": "life"}}, {"cards": {"side": "opponent", "zone": "life"}}]}),
            "the number of don!! cards on your field" => crate::cond::don_on_field("self"),
            _ => crate::cond::don_on_field("opponent"),
        };
        let e = o.filter.entry("stats".to_string()).or_insert_with(|| json!([]));
        e.as_array_mut().unwrap().push(json!({"stat": c[2].to_lowercase(), "op": if c[3].eq_ignore_ascii_case("less") { "<=" } else { ">=" }, "amount": amount}));
    });
    // rule 2-8-5: a card without card text
    eat!(re!(r"(?i)\b(?:and|with) no base effect\b"), |c| {
        let _ = &c;
        o.filter.insert("no_text".into(), json!(true));
    });
    eat!(re!(r"(?i)\b(?:with|and) an? (base )?(cost|power) of (\d+) or (less|more)\b"), |c| {
        push(&mut o.filter, c.get(1).is_some(), &c[2].to_lowercase(), if c[4].eq_ignore_ascii_case("less") { "<=" } else { ">=" }, c[3].parse().unwrap());
    });
    eat!(re!(r"(?i)\b(?:with|and) an? (base )?(cost|power) of (\d+)\b"), |c| {
        push(&mut o.filter, c.get(1).is_some(), &c[2].to_lowercase(), "==", c[3].parse().unwrap());
    });
    eat!(re!(r"(?i)\b(?:with|and) (\d+) (base )?power or (less|more)\b"), |c| {
        push(&mut o.filter, c.get(2).is_some(), "power", if c[3].eq_ignore_ascii_case("less") { "<=" } else { ">=" }, c[1].parse().unwrap());
    });
    eat!(re!(r"(?i)\bwith (\d+) or (less|more) (base )?power\b"), |c| {
        push(&mut o.filter, c.get(3).is_some(), "power", if c[2].eq_ignore_ascii_case("less") { "<=" } else { ">=" }, c[1].parse().unwrap());
    });
    eat!(re!(r"(?i)\b(?:with|and) (\d+) (base )?power\b"), |c| {
        push(&mut o.filter, c.get(2).is_some(), "power", "==", c[1].parse().unwrap());
    });
    eat!(re!(r"(?i)\b(and )?(with )?an? (base )?(cost|power) equal to or (less|more) than [^,]*"), |c| {
        let _ = &c;
        fail = Some("filter-stat-vs-count".into());
    });
    eat!(re!(r"(?i)(?:\b(?:and|with|that has|has)\s+)?(?:an?\s+)?\[(Blocker|Rush|Double Attack|Banish)\]"), |c| {
        set_tag(&mut o.filter, "flags", "any", vec![c[1].to_lowercase().replace(' ', "-")]);
    });
    // "with a total power of 4000 or less": the picks together (the values when each is picked)
    eat!(re!(r"(?i)\b(?:with|and) a total (power|cost) of (\d+) or less\b"), |c| {
        o.total = Some((c[1].to_lowercase(), c[2].parse().unwrap()));
    });
    // "with different card names" (a pick of several, each of a name no earlier pick has)
    eat!(re!(r"(?i)\b(?:with|and) different card names\b"), |c| {
        let _ = &c;
        o.distinct = true;
    });
    // "your monocolored Leader": a card of one colour (rules 2-3-4 to 2-3-6)
    eat!(re!(r"(?i)\bmonocolou?red\b"), |c| {
        let _ = &c;
        o.filter.insert("multicolored".into(), json!(false));
    });
    // "with a DON!! card given": at least one card given (rule 6-5-5); a number of given cards is not a filter test yet
    eat!(re!(r"(?i)\b(?:and )?with (?:a|1 or more) don!! cards? given\b"), |c| {
        let _ = &c;
        o.filter.insert("attached".into(), json!(true));
    });
    // "with 2 or more DON!! cards given", "that has 2 or more DON!! cards given": a number of given cards (rule 6-5-5)
    eat!(re!(r"(?i)\b(?:and )?(?:with|that has|that have) (\d+) or more don!! cards? given\b"), |c| {
        let k: i64 = c[1].parse().unwrap();
        if k >= 1 {
            o.filter.insert("attached_count".into(), json!({"op": ">=", "value": k}));
        } else {
            fail = Some("filter-given-don-count".into());
        }
    });
    eat!(re!(r"(?i)\bon your field\b"), |c| {
        let _ = &c;
        o.side = Side::Mine;
    });
    // "with a [Trigger]": the card's text has a [Trigger] (rule 2-11-2), an `on-taken` effect in our cards
    eat!(re!(r"(?i)(?:\b(?:and|with)\s+)?(?:an?\s+)?\[Trigger\]"), |c| {
        let _ = &c;
        let e = o.filter.entry("has_trigger".to_string()).or_insert_with(|| json!([]));
        if !e.as_array().unwrap().iter().any(|x| x == "on-taken") {
            e.as_array_mut().unwrap().push(json!("on-taken"));
        }
    });
    eat!(re!(r"(?i)(?:\b(?:and|with)\s+)?(?:an?\s+)?\[(Trigger|Counter|Unblockable)\]"), |c| {
        fail = Some(match c[1].to_lowercase().as_str() {
            "trigger" => "filter-has-trigger",
            "counter" => "filter-counter-value",
            _ => "filter-has-unblockable",
        }
        .into());
    });
    eat!(re!(r"(?i)\bwithout an? counter\b"), |c| {
        let _ = c;
        push_stat(&mut o.filter, "counter", "==", 0);
    });
    eat!(re!(r"(?i)\bwith an? counter( of (\d+)( or (less|more))?)?"), |c| {
        let _ = &c;
        fail = Some("filter-counter-value".into());
    });
    eat!(re!(r"(?i)\bwith the same [a-z ]+ as [^,]*"), |c| {
        let _ = &c;
        fail = Some("filter-same-as-other".into());
    });
    // other than ...
    eat!(re!(r"(?i)\bother than (this (?:character|card|leader))"), |c| {
        let _ = &c;
        o.filter.insert("other_than_source".into(), json!(true));
    });
    eat!(re!(r"(?i)\bother than ((?:\[[^\]]+\])(?: or \[[^\]]+\])*)"), |c| {
        set_tag(&mut o.filter, "names", "not", words_of(&c[1], '[', ']'));
    });
    // types
    eat!(re!(r"(?i)((?:\{[^}]+\})(?:,? (?:or )?\{[^}]+\})*) types?\b"), |c| {
        set_tag(&mut o.filter, "traits", "any", words_of(&c[1], '{', '}'));
    });
    eat!(re!(r#"(?i)\bwith an? types? including "([^"]+)""#), |c| {
        let e = o.filter.entry("trait_contains".to_string()).or_insert_with(|| json!([]));
        e.as_array_mut().unwrap().push(Value::String(c[1].to_string()));
    });
    eat!(re!(r#"(?i)\bwith "([^"]+)" in (?:its|their) types?\b"#), |c| {
        let e = o.filter.entry("trait_contains".to_string()).or_insert_with(|| json!([]));
        e.as_array_mut().unwrap().push(Value::String(c[1].to_string()));
    });
    eat!(re!(r#"(?i)\btypes? including "([^"]+)""#), |c| {
        let e = o.filter.entry("trait_contains".to_string()).or_insert_with(|| json!([]));
        e.as_array_mut().unwrap().push(Value::String(c[1].to_string()));
    });
    // attributes and colours
    eat!(re!(r"(?i)\bwith the ((?:<[^>]+>)(?: or <[^>]+>)*) attribute"), |c| {
        set_tag(&mut o.filter, "attributes", "any", words_of(&c[1], '<', '>').into_iter().map(|x| x.to_lowercase()).collect());
    });
    eat!(re!(r"(?i)((?:<[^>]+>)(?: or <[^>]+>)*) attribute"), |c| {
        set_tag(&mut o.filter, "attributes", "any", words_of(&c[1], '<', '>').into_iter().map(|x| x.to_lowercase()).collect());
    });
    eat!(re!(r"(?i)\b(red|green|blue|purple|black|yellow)\b( or (red|green|blue|purple|black|yellow)\b)?"), |c| {
        let mut w = vec![c[1].to_lowercase()];
        if let Some(x) = c.get(3) {
            w.push(x.as_str().to_lowercase());
        }
        set_tag(&mut o.filter, "colors", "any", w);
    });
    // state
    eat!(re!(r"(?i)\brested\b"), |c| {
        let _ = &c;
        o.filter.insert("rested".into(), json!(true));
    });
    eat!(re!(r"(?i)\bactive\b"), |c| {
        let _ = &c;
        o.filter.insert("rested".into(), json!(false));
    });
    // names (what is left in square brackets)
    let names_text = rest.clone();
    // "Characters or [A]" is a union of a kind and a name; "[A] or [B] Character" is a name test on one kind.
    let has_or_name = re!(r"(?i)\b(characters?|leaders?|stages?|events?|cards?)\s+or \[").is_match(&names_text);
    // "[A] or red Event", "[A] or {X} type card": a name or a card with other tests, never both tests at once
    if re!(r"\]\s+or\s+[^\[\s]").is_match(orig) {
        return needs("target-union-name-or-kind");
    }
    let mut names: Vec<String> = Vec::new();
    eat!(re!(r"\[([^\]]+)\]"), |c| {
        names.push(c[1].to_string());
    });
    if !names.is_empty() {
        set_tag(&mut o.filter, "names", "any", names);
    }
    if let Some(f) = fail {
        return needs(&f);
    }
    // nouns
    let nouns = re!(r"(?i)\b(characters?|leaders?|stages?|events?|cards?)\b");
    let mut kinds: Vec<String> = Vec::new();
    let mut generic = false;
    for c in nouns.captures_iter(&rest) {
        let w = c[1].to_lowercase();
        let w = w.trim_end_matches('s').to_string();
        match w.as_str() {
            "card" => generic = true,
            k => {
                if !kinds.contains(&k.to_string()) {
                    kinds.push(k.to_string())
                }
            }
        }
    }
    let leftover = nouns.replace_all(&rest, " ");
    let leftover = re!(r"(?i)\b(or|and|of|that|is|are|a|an|the|with|other|both)\b|[,.]").replace_all(&leftover, " ");
    if !leftover.trim().is_empty() {
        return unparsed(orig);
    }
    if kinds.is_empty() && !generic && o.filter.is_empty() {
        return unparsed(orig);
    }
    if has_or_name && !kinds.is_empty() {
        return needs("target-union-name-or-kind");
    }
    o.bare = kinds.is_empty() && !generic;
    match ctx {
        Ctx::Board => {
            let typed = ["names", "traits", "colors", "attributes", "trait_contains"].iter().any(|k| o.filter.contains_key(*k));
            if generic && kinds.is_empty() && !typed {
                // "your opponent's cards": every card of the field (rule 3-1-2: Leader, Character, Stage and cost areas)
                o.any_card = true;
                o.zones = vec!["character".into(), "leader".into(), "stage".into(), "cost-area".into()];
                return Ok(o);
            }
            for k in &kinds {
                match k.as_str() {
                    "character" | "leader" | "stage" => o.zones.push(k.clone()),
                    _ => return needs("target-event-on-field"),
                }
            }
            if kinds.is_empty() {
                // "your [Name] cards", "your {X} type cards": the field zones default to Leader and Character; a reader that can act on
                // a Stage too adds it with `reach_stage` (a card of the field is a Leader, a Character or a Stage, rule 3-1-2)
                o.zones = vec!["character".into(), "leader".into()];
                o.implicit_zones = true;
            }
            let order = ["character", "leader", "stage", "cost-area"];
            o.zones.sort_by_key(|z| order.iter().position(|x| x == z).unwrap_or(9));
        }
        Ctx::Source => {
            if kinds.len() > 1 {
                // "Event or Stage card": a card of any of the kinds (the other words apply to each)
                if !re!(r"(?i)^(?:[a-z{}\[\]<> ]*?)(characters?|events?|stages?|leaders?) or (characters?|events?|stages?|leaders?)\b").is_match(&rest) {
                    return needs("source-several-kinds");
                }
                o.filter.insert("kinds".into(), json!(kinds));
            } else {
                o.kind = kinds.pop();
            }
        }
    }
    Ok(o)
}

/// A filter that holds a test no Stage can pass: a power test (a Stage has none, rule 3-8-1) or a given DON!! card (rule 6-5-5-1).
fn stage_cannot_pass(f: &Map<String, Value>, total: Option<&(String, i64)>) -> bool {
    let power = |k: &str| f.get(k).and_then(|v| v.as_array()).is_some_and(|a| a.iter().any(|c| c["stat"] == "power"));
    power("stats") || power("base_stats") || total.is_some_and(|t| t.0 == "power") || ["attached", "attached_count", "attached_vs"].iter().any(|k| f.contains_key(*k))
        || f.get("either").and_then(|v| v.as_array()).is_some_and(|a| a.iter().all(|x| x.as_object().is_some_and(|m| stage_cannot_pass(m, None))))
}

impl Obj {
    /// The Stage area joins a phrase that named no kind ("your [Name] cards"): a card of the field is a Leader, a Character or a Stage
    /// (rule 3-1-2). Called by readers whose action can act on a Stage. A test a Stage can never pass (power, a given DON!! card) leaves
    /// it out (rules 3-8-1, 6-5-5-1: a Stage has no power, and DON!! cards are given to Leaders and Characters only).
    pub fn reach_stage(&mut self) {
        if self.implicit_zones && !self.zones.iter().any(|z| z == "stage") && !stage_cannot_pass(&self.filter, self.total.as_ref()) {
            self.zones.push("stage".into());
        }
    }

    pub fn side_name(&self) -> &'static str {
        match self.side {
            Side::Mine => "self",
            Side::Opp => "opponent",
            Side::Any => "any",
        }
    }

    /// The engine filter for a Board object.
    pub fn board_filter(&self) -> Value {
        let mut f = self.filter.clone();
        f.insert("side".into(), json!(self.side_name()));
        if self.zones.len() == 1 {
            f.insert("zone".into(), json!(self.zones[0]));
        } else {
            f.insert("zones".into(), json!(self.zones));
        }
        Value::Object(f)
    }

    /// The engine filter for a Source object lying in the given zones.
    pub fn source_filter(&self, zones: &[&str]) -> Value {
        let mut f = self.filter.clone();
        f.insert("side".into(), json!("self"));
        if zones.len() == 1 {
            f.insert("zone".into(), json!(zones[0]));
        } else {
            f.insert("zones".into(), json!(zones));
        }
        if let Some(k) = &self.kind {
            f.insert("kind".into(), json!(k));
        }
        Value::Object(f)
    }

    /// `chooser` and `pick` for the count.
    pub fn chooser_pick(&self) -> R<Vec<(&'static str, Value)>> {
        Ok(match self.count {
            Count::UpTo(n) | Count::Exact(n) if n > 8 => return needs("pick-more-than-8"),
            Count::UpTo(n) if self.total.is_some() => {
                let (stat, max) = self.total.clone().unwrap();
                let mut pick = json!({"min": 0, "max": n, "total": {"stat": stat, "max": max}});
                if self.distinct {
                    pick["distinct_names"] = json!(true);
                }
                vec![("chooser", json!("self")), ("pick", pick)]
            }
            // qa_op17 p10/r2: a total-cost ceiling alone does not require any picks.
            Count::Implicit if self.total.is_some() && !self.distinct => {
                let (stat, max) = self.total.clone().unwrap();
                vec![("chooser", json!("self")), ("pick", json!({"min": 0, "max": 60, "total": {"stat": stat, "max": max}}))]
            }
            Count::Exact(_) | Count::All | Count::Implicit if self.total.is_some() => return needs("pick-total"),
            Count::UpTo(n) if self.distinct => vec![("chooser", json!("self")), ("pick", json!({"min": 0, "max": n, "distinct_names": true}))],
            Count::Exact(n) if self.distinct => vec![("chooser", json!("self")), ("pick", json!({"min": n, "max": n, "distinct_names": true}))],
            Count::UpTo(n) => vec![("chooser", json!("self")), ("pick", json!({"min": 0, "max": n}))],
            Count::Exact(n) => vec![("chooser", json!("self")), ("pick", json!({"min": n, "max": n}))],
            Count::All => vec![("chooser", json!("all"))],
            Count::Implicit => vec![("chooser", json!("self"))],
        })
    }

    pub fn max_picks(&self) -> u32 {
        match self.count {
            Count::UpTo(n) | Count::Exact(n) => n,
            _ => 1,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_noun_with_two_alternative_stat_tests_is_a_union() {
        let o = parse_obj("a Character with a cost of 0 or with a cost of 8 or more", Ctx::Board).unwrap();
        assert_eq!(o.filter["either"], json!([{"stats": [{"stat": "cost", "op": "==", "value": 0}]}, {"stats": [{"stat": "cost", "op": ">=", "value": 8}]}]));
        assert!(o.filter.get("stats").is_none());
    }

    #[test]
    fn up_to_one_opposing_character_with_a_cost() {
        let o = parse_obj("up to 1 of your opponent's rested Characters with a cost of 4 or less", Ctx::Board).unwrap();
        assert_eq!(o.count, Count::UpTo(1));
        assert_eq!(o.side, Side::Opp);
        let f = o.board_filter();
        assert_eq!(f["zone"], "character");
        assert_eq!(f["rested"], true);
        assert_eq!(f["stats"][0], json!({"stat": "cost", "op": "<=", "value": 4}));
    }

    #[test]
    fn types_names_and_nouns() {
        let o = parse_obj("up to 1 of your {Zork} or {Quux} type Leader or Character cards", Ctx::Board).unwrap();
        assert_eq!(o.zones, vec!["character", "leader"]);
        assert_eq!(o.filter["traits"]["any"], json!(["Zork", "Quux"]));
        let o = parse_obj("up to 1 [Foo Bar] other than [Baz]", Ctx::Source).unwrap();
        assert_eq!(o.filter["names"]["any"], json!(["Foo Bar"]));
        assert_eq!(o.filter["names"]["not"], json!(["Baz"]));
    }

    #[test]
    fn what_the_engine_lacks_is_named() {
        let o = parse_obj("up to 1 of your opponent's Characters with a base cost of 3 or less", Ctx::Board).unwrap();
        assert_eq!(o.filter["base_stats"][0], json!({"stat": "cost", "op": "<=", "value": 3}));
        let o = parse_obj("up to 1 of your Characters or [Alpha]", Ctx::Board).unwrap();
        assert_eq!(o.filter["either"], json!([{"zone": "character"}, {"names": {"any": ["Alpha"]}, "zones": ["character", "leader"]}]));
        assert_eq!(o.zones, vec!["character", "leader"]);
        // Question 30: both noun phrases use the same cost cap.
        let o = parse_obj("up to 1 {Zork} type Character card or Character card with a type including \"Q\" with a cost of 2 or less", Ctx::Source).unwrap();
        assert_eq!(o.filter["stats"], json!([{"stat": "cost", "op": "<=", "value": 2}]));
        assert_eq!(o.filter["either"][1], json!({"kind": "character", "trait_contains": ["Q"]}));
        let o = parse_obj("up to 1 of your {Zork} type Characters or [Alpha] with a cost of 2 or less", Ctx::Board).unwrap();
        assert_eq!(o.filter["stats"][0]["value"], 2);
        assert!(matches!(parse_obj("up to 1 of your wobbly Characters", Ctx::Board), Err(crate::Fail::Unparsed(_))));
    }

    #[test]
    fn a_name_or_a_card_with_other_tests_is_not_one_filter() {
        // on the field: not read
        assert_eq!(parse_obj("up to 1 [Alpha] or red Character", Ctx::Board).err(), Some(crate::Fail::Needs("target-union-name-or-kind".into())));
        // from a zone: a union of the name and the other tests
        let o = parse_obj("up to 1 [Alpha] or {Beta} type card other than [Gamma]", Ctx::Source).unwrap();
        assert_eq!(o.count, Count::UpTo(1));
        assert_eq!(o.filter["either"], json!([{"names": {"any": ["Alpha"]}}, {"traits": {"any": ["Beta"]}, "names": {"not": ["Gamma"]}}]));
        let o = parse_obj("[Alpha] or red Event", Ctx::Source).unwrap();
        assert_eq!(o.filter["either"][1], json!({"colors": {"any": ["red"]}, "kind": "event"}));
        assert!(o.kind.is_none());
        assert!(parse_obj("[Alpha] or [Beta]", Ctx::Source).is_ok());
    }

    #[test]
    fn qa_eb02_p4_r5_color_and_cost_qualify_either_play_alternative() {
        let obj = parse_obj("up to 1 of your yellow {Workshop} type Character cards or [Alpha] with a cost of 5 or less", Ctx::Source).unwrap();
        assert_eq!(obj.filter["colors"], json!({"any": ["yellow"]}));
        assert_eq!(obj.filter["stats"], json!([{"stat": "cost", "op": "<=", "value": 5}]));
        assert_eq!(obj.filter["either"][1]["names"]["any"], json!(["Alpha"]));
    }

    #[test]
    fn this_card_is_a_self_reference() {
        assert_eq!(parse_obj("this Character", Ctx::Board).unwrap().self_ref.as_deref(), Some("character"));
    }
}
