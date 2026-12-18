//! Text preparation: cleaning, splitting a card's text into abilities, leading tags, and normalising a clause into a
//! pattern (numbers, types and names replaced) for the failure report. Only the game's generic template vocabulary is here.

macro_rules! re {
    ($p:expr) => {{
        static R: ::std::sync::LazyLock<::regex::Regex> = ::std::sync::LazyLock::new(|| ::regex::Regex::new($p).unwrap());
        &*R
    }};
}
pub(crate) use re;

/// Remove reminder text in round brackets (nesting allowed) and unify punctuation. `K.O.` becomes `KO` so that the dots
/// do not look like sentence ends. Circled digits (a cost of resting DON!! cards) become `{DONREST n}`.
pub fn clean(s: &str) -> String {
    let mut s = s.replace(")[", ")\n[").replace("). [", ")\n[");
    for (from, to) in [('−', '-'), ('–', '-'), ('－', '-'), ('—', '-'), ('＋', '+'), ('’', '\''), ('“', '"'), ('”', '"'), ('＜', '<'), ('＞', '>'), ('\u{a0}', ' ')] {
        s = s.replace(from, &to.to_string());
    }
    for (i, c) in ['①', '②', '③', '④', '⑤', '⑥', '⑦', '⑧', '⑨'].iter().enumerate() {
        s = s.replace(*c, &format!("{{DONREST {}}}", i + 1));
    }
    for (i, c) in ['➀', '➁', '➂', '➃', '➄', '➅', '➆', '➇', '➈'].iter().enumerate() {
        s = s.replace(*c, &format!("{{DONREST {}}}", i + 1));
    }
    let mut out = String::new();
    let mut depth = 0usize;
    // Round brackets inside a [card name] belong to the name, not to reminder text.
    let mut in_name = false;
    for ch in s.chars() {
        match ch {
            '[' if depth == 0 => {
                in_name = true;
                out.push(ch);
            }
            ']' if depth == 0 => {
                in_name = false;
                out.push(ch);
            }
            _ if in_name && depth == 0 => out.push(ch),
            '(' => depth += 1,
            ')' if depth > 0 => depth -= 1,
            _ if depth == 0 => out.push(ch),
            _ => {}
        }
    }
    let out = out.replace("K.O.'d", "KO'd").replace("K.O.", "KO");
    // misprints read as meant: "Charactes", "this Characters gains"
    let out = out.replace("Charactes", "Characters").replace("this Characters gains", "this Character gains");
    // two abilities printed on one line ("... Characters.[On Your Opponent's Attack] ..."): a timing tag right after a full stop
    // starts a new ability
    let out = re!(r"\.(\[(?:On Play|When Attacking|On KO|Activate: Main|Main|Counter|On Your Opponent's Attack|End of Your Turn|End of Your Opponent's Turn|On Block|Once Per Turn|Your Turn|Opponent's Turn)\])").replace_all(&out, ".\n$1").to_string();
    let out = re!(r"[ \t]+").replace_all(&out, " ");
    out.lines().map(|l| l.trim()).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n")
}

const TIMING_TAGS: &[&str] = &[
    "On Play", "When Attacking", "On KO", "Activate: Main", "Main", "Counter", "Trigger", "On Your Opponent's Attack", "End of Your Turn",
    "End of Your Opponent's Turn", "On Block",
];
const KEYWORD_TAGS: &[&str] = &["Blocker", "Rush", "Double Attack", "Banish", "Unblockable", "Rush: Character"];

pub fn is_leading_tag(tag: &str) -> bool {
    TIMING_TAGS.contains(&tag)
        || KEYWORD_TAGS.contains(&tag)
        || tag == "Your Turn"
        || tag == "Opponent's Turn"
        || tag == "Once Per Turn"
        || re!(r"^DON!! x\d+$").is_match(tag)
}

/// Split cleaned text into abilities: one per line, and also where a leading-tag group starts after a sentence end.
pub fn abilities(cleaned: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in cleaned.lines() {
        let line = line.trim();
        if line.is_empty() || line == "-" {
            continue;
        }
        // Split before a tag group that starts after a full stop and is a timing or condition tag.
        let mut cur = String::new();
        let mut rest = line;
        loop {
            let split = re!(r"\.\s+(\[[^\]]+\])").captures_iter(rest).find_map(|c| {
                let tag = c.get(1).unwrap();
                let name = &tag.as_str()[1..tag.as_str().len() - 1];
                // a tag after a full stop only starts a new ability when it is a timing tag (not a keyword mentioned in a sentence)
                if TIMING_TAGS.contains(&name) && name != "Main" || name.starts_with("DON!! x") || name == "Your Turn" || name == "Opponent's Turn" { Some(tag.start()) } else { None }
            });
            match split {
                Some(p) => {
                    cur.push_str(&rest[..p]);
                    out.push(cur.trim().to_string());
                    cur = String::new();
                    rest = &rest[p..];
                }
                None => {
                    cur.push_str(rest);
                    out.push(cur.trim().to_string());
                    break;
                }
            }
        }
    }
    out
}

/// The sentences of a text: split after a full stop followed by a space, never inside brackets or quotes (a card name such as
/// "[Dr. Hogback]" holds a full stop).
pub fn sentences(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut depth, mut quote, mut start) = (0i32, false, 0usize);
    let b = s.as_bytes();
    for (i, ch) in s.char_indices() {
        match ch {
            '[' | '{' | '<' => depth += 1,
            ']' | '}' | '>' => depth -= 1,
            '"' => quote = !quote,
            '.' if depth <= 0 && !quote && b.get(i + 1).is_some_and(|c| c.is_ascii_whitespace()) => {
                out.push(&s[start..i]);
                start = i + 1;
                while start < s.len() && b[start].is_ascii_whitespace() {
                    start += 1;
                }
            }
            _ => {}
        }
    }
    out.push(&s[start..]);
    out.retain(|x| !x.trim().is_empty());
    out
}

/// Replace what varies in a clause (numbers, types, names, quoted words) by placeholders.
pub fn pattern(clause: &str) -> String {
    let s = re!(r"\{[^}]*\}").replace_all(clause, "{T}");
    let s = re!(r#""[^"]*""#).replace_all(&s, "\"Q\"");
    let s = re!(r"\[([^\]]*)\]").replace_all(&s, |c: &regex::Captures| if is_leading_tag(&c[1]) { c[0].to_string() } else { "[N]".to_string() });
    let s = re!(r"<[^>]*>").replace_all(&s, "<A>");
    let s = re!(r"\d+").replace_all(&s, "N");
    re!(r"\s+").replace_all(&s, " ").trim().to_string()
}

pub struct Lead {
    pub don: Option<i64>,
    pub turn: Option<bool>,
    pub once: bool,
    pub timings: Vec<&'static str>,
    pub keywords: Vec<&'static str>,
    pub body: String,
    pub bad: Option<String>,
}

/// Read the leading tags of an ability.
pub fn lead(ab: &str) -> Lead {
    let mut l = Lead { don: None, turn: None, once: false, timings: vec![], keywords: vec![], body: String::new(), bad: None };
    let mut rest = ab.trim();
    while let Some(c) = re!(r"^\[([^\]]+)\]\s*(?:/\s*)?").captures(rest) {
        let tag = c[1].to_string();
        if !is_leading_tag(&tag) {
            break;
        }
        rest = &rest[c.get(0).unwrap().end()..];
        if let Some(n) = re!(r"^DON!! x(\d+)$").captures(&tag) {
            l.don = Some(n[1].parse().unwrap());
        } else if tag == "Your Turn" {
            l.turn = Some(true);
        } else if tag == "Opponent's Turn" {
            l.turn = Some(false);
        } else if tag == "Once Per Turn" {
            l.once = true;
        } else if let Some(k) = KEYWORD_TAGS.iter().find(|k| **k == tag) {
            l.keywords.push(k);
        } else if let Some(t) = TIMING_TAGS.iter().find(|k| **k == tag) {
            l.timings.push(t);
        }
    }
    l.body = rest.trim().to_string();
    l
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleaning_drops_reminders_and_protects_ko() {
        assert_eq!(clean("[Rush] (Reminder (nested) words.)\n[On Play] KO up to 1 thing."), "[Rush]\n[On Play] KO up to 1 thing.");
        assert_eq!(clean("[Blocker] (x)[When Attacking] Do it."), "[Blocker]\n[When Attacking] Do it.");
        assert!(clean("➀ You may rest this Character:").contains("{DONREST 1}"));
        // a name may hold round brackets
        assert_eq!(clean("other than [Mr.X(Alias)] (reminder)."), "other than [Mr.X(Alias)] .");
    }

    #[test]
    fn abilities_split_at_new_timing_tags() {
        let v = abilities("[On Play] Draw 1 card. [DON!! x2] [When Attacking] Draw 2 cards.");
        assert_eq!(v.len(), 2);
        assert!(v[1].starts_with("[DON!! x2]"));
        // a keyword inside a sentence does not split
        assert_eq!(abilities("[On Play] Foo. Then, this thing gains [Rush].").len(), 1);
    }

    #[test]
    fn leading_tags() {
        let l = lead("[DON!! x1] [Your Turn] [Once Per Turn] [When Attacking] Do a thing");
        assert_eq!((l.don, l.turn, l.once, l.timings.clone()), (Some(1), Some(true), true, vec!["When Attacking"]));
        assert_eq!(l.body, "Do a thing");
    }

    #[test]
    fn patterns_replace_variable_words() {
        assert_eq!(pattern("Draw 2 cards from {Zed} and [Alpha] with \"x y\""), "Draw N cards from {T} and [N] with \"Q\"");
    }
}
