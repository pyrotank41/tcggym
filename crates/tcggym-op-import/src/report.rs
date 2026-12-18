//! Coverage numbers and the two reports (private with patterns, public with numbers only), from `COVERAGE.json`.

use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

pub struct Card {
    pub id: String,
    pub set: String,
    pub playable: bool,
    pub ok: u64,
    pub blocked: u64,
    pub features: BTreeSet<String>,
    pub patterns: Vec<(String, String)>,
    pub unparsed: Vec<String>,
    pub assumptions: Vec<String>,
    pub engine_error: Option<String>,
    pub multi_version: bool,
}

pub fn load(rec: &Value) -> Vec<Card> {
    rec.as_object()
        .unwrap()
        .iter()
        .map(|(id, v)| Card {
            id: id.clone(),
            set: v["set"].as_str().unwrap().to_string(),
            playable: v["playable"].as_bool().unwrap(),
            ok: v["abilities_ok"].as_u64().unwrap(),
            blocked: v["abilities_blocked"].as_u64().unwrap(),
            features: v["needs"].as_array().unwrap().iter().map(|n| n["feature"].as_str().unwrap().to_string()).collect(),
            patterns: v["needs"].as_array().unwrap().iter().map(|n| (n["feature"].as_str().unwrap().to_string(), n["pattern"].as_str().unwrap().to_string())).collect(),
            unparsed: v["unparsed"].as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect(),
            assumptions: v["assumptions"].as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect(),
            engine_error: v["engine_error"].as_str().map(|s| s.to_string()),
            multi_version: v["other_versions"].as_u64().unwrap_or(0) > 0,
        })
        .collect()
}

/// Rough effort to add a feature to the engine, from reading the engine code: (size, what it takes).
pub fn effort(feature: &str) -> (&'static str, &'static str) {
    match feature {
        "add-don-from-deck" => ("small", "a block moving DON!! from the DON!! deck into the cost area (active or rested); `move` almost does it but cannot choose the state"),
        "bonus-several-targets" => ("small", "allow a pick of several for `bonus`; the guard exists only so a unit is not picked twice"),
        "duration-unspecified" => ("small", "a translator question, not an engine gap: such sentences need a duration rule decision"),
        "draw-up-to" => ("small", "rule 4-5-4 exception; a draw block with a minimum of 0"),
        "filter-base-stat" => ("small", "filter comparing the printed value instead of the current one (the `when` filter already does)"),
        "play-rested" => ("small", "a `rested` option on the play block"),
        "life-to-hand" => ("medium", "pick and move the top or bottom Life card to hand (the Life zone is hidden and ordered)"),
        "cost-life-to-hand" => ("medium", "the same as a cost, with the top-or-bottom choice"),
        "cost-trash-self" => ("small", "a cost part that trashes the effect's own card"),
        "cost-rest-other-card" => ("small", "a cost part that rests chosen other units"),
        "if-you-do" => ("medium", "results of an earlier step visible to a later one (a step that reports success)"),
        "mid-effect-condition" => ("medium", "conditions on a later step inside one effect"),
        "conditional-first-sentence" => ("medium", "a condition on the first step only"),
        "modal-choice" => ("medium", "a block that asks the player to pick one of several action lists"),
        "replacement-effect" => ("large", "rule 8-1-3-4: effects that change what would happen (precedence, applied once)"),
        "negate-effect" => ("large", "turning other cards' effects off for a duration (rule 8-2)"),
        "set-stat-to-value" => ("large", "base-value effects (rules 4-9, 4-12) and set-to-zero processing"),
        "delayed-or-long-duration" => ("large", "durations beyond this turn or battle (until the opponent's next turn, end of turn timers)"),
        "refresh-lock" => ("medium", "a status that keeps a card from becoming active in the next refresh"),
        "cannot-be-rested" => ("medium", "a status that stops resting by effects"),
        "restriction-effect" => ("medium", "turn-long rules statuses (cannot play, cannot add Life, ...)"),
        "scaled-amount" => ("medium", "amounts that depend on a count (for each, equal to the number of)"),
        "look-top-rest-to-trash" => ("small", "a `look-top` option sending the rest to the trash"),
        "look-top-rest-top-or-bottom" => ("small", "a `look-top` option letting the player choose top or bottom for the rest"),
        "look-top-variant" => ("medium", "other look-at-the-top shapes (reorder only, take several, play)"),
        "filter-stat-vs-count" => ("medium", "a filter comparing a stat with a counted value (Life cards, DON!!)"),
        "reveal-card" => ("medium", "reveal then act on the revealed card (a step result)"),
        "shuffle-deck" => ("small", "a shuffle block"),
        "trash-from-deck-top" => ("small", "a block trashing the top cards of the deck"),
        "life-manipulation" | "hand-to-life" | "life-to-trash" | "look-at-life" => ("medium", "more Life-area blocks (add from hand, trash, look at)"),
        "don-manipulation" => ("medium", "more DON!! blocks (return, move between areas)"),
        "move-self-to-hand" | "move-self-to-deck" | "ko-self" | "trash-self" => ("small", "a self target for the move/remove blocks"),
        "activate-other-effect" => ("medium", "run another effect of the same card from an effect"),
        "attack-active-characters" => ("small", "an attack-target rule status for one unit"),
        "rush-character" => ("small", "a flag meaning haste against Characters only"),
        "cond-have-named-card-area" => ("small", "a rules decision (which areas count for \"you have [Name]\"), then a filter"),
        "cond-leader-multicolored" => ("small", "a filter on the number of colours"),
        "cond-total-life" | "cond-don-count" | "cond-compare-counts" => ("medium", "conditions comparing counts across players or zones"),
        "cond-or" => ("small", "an any-of condition"),
        "cond-on-revealed-card" => ("medium", "conditions on the card an earlier step revealed"),
        "deck-copy-limit-exception" => ("small", "a per-card deck-rule exception (deck building, not play)"),
        "name-alias" => ("medium", "a card counted as another name for filters"),
        "once-per-turn-on-counter-or-trigger" | "trigger-with-cost" => ("medium", "engine guards that keep hidden information safe would need a redesign of the question flow"),
        "life-face-up-down" => ("medium", "face-up/face-down state for cards in the Life zone, changeable by effects (the zone already has `face_up`, no block changes it)"),
        "cost-return-card" | "cost-return-active-don" => ("small", "a cost part returning a chosen own card (or active DON!!) to hand or the DON!! deck"),
        "trigger-on-card-moved" | "trigger-on-opponent-activation" | "trigger-on-damage-to-life" | "trigger-on-battle-or-rest-change" | "untagged-trigger-timing" => ("medium", "new trigger kinds (a card moved by an effect, the opponent activating something, damage dealt, a state change); each needs an event in the engine and a `when` filter"),
        "add-to-life-optional" => ("small", "an \"up to\" count for `add-to-damage` (a minimum of 0)"),
        "opponent-hand-manipulation" => ("small", "blocks where the opponent chooses what to trash or place from their hand (`discard` with `who: opponent` exists for trashing; placing and revealing do not)"),
        "cost-place-from-trash-to-deck" | "cost-place-other" | "cost-place-self-to-deck" => ("medium", "a cost part that moves chosen cards (trash, hand, itself) to the deck bottom in an order"),
        "filter-has-trigger" | "filter-counter-value" => ("small", "filter fields for \"has a [Trigger]\" and the printed Counter value (a card face flag and a stat in the filter)"),
        "cost-reveal-card" => ("medium", "a cost part that reveals a chosen card from hand"),
        "ko-immunity-variant" | "cannot-be-removed-by-effects" => ("medium", "more protection flags (by attribute, by the opponent's effects only, \"removed from the field\" rather than K.O.'d)"),
        "place-variant" | "return-variant" | "play-variant" | "stat-or-keyword-variant" => ("medium", "a mixed group of less common shapes; needs a closer look at the sentences first"),
        "target-any-card-on-field" | "ko-leader-or-stage" | "source-several-kinds" | "target-union-name-or-kind" | "continuous-up-to-target" => ("medium", "target phrases the filters cannot say yet (any card on the field, Stages for K.O./rest, a union of two different filters)"),
        "select-then-refer" => ("medium", "a step that selects a card and later steps that refer to \"the selected card\""),
        "look-top-then-extra" => ("medium", "look-top followed by playing or trashing as part of the same step"),
        "cost-trash-own-card-variant" | "cost-ko-own-character" | "cost-give-power" | "cost-trash-from-deck-or-trash" => ("medium", "other cost parts (trash or K.O. own Characters, give power as a cost, trash from the deck)"),
        "hand-cost-change-self" => ("small", "the `cost` continuous entry needs a way to name \"this card\" in a filter"),
        "opponent-cannot-block-this-turn" => ("medium", "a turn-long \"cannot activate [Blocker]\" status for cards chosen now (the battle-length form exists)"),
        "deck-rule-effect" => ("medium", "rules text that changes deck construction or setup (DON!! deck size, banned cards in deck, play at start)"),
        "modal-choice-inline" => ("medium", "the same as `modal-choice` but inside one sentence"),
        "blocker-restriction-by-stat" => ("medium", "a battle-long restriction on blockers by power or cost: a rules decision first (is the set of Characters fixed when the effect resolves, or read at the block step?)"),
        "activate-event-by-effect" => ("medium", "using an Event's [Main] from the hand or the trash by an effect: a rules decision first (is its cost paid? where does it go?)"),
        "cost-not-your-card" => ("small", "a cost part that may take a card of either player (a Stage or a Character without the word your): a rules decision first"),
        "trigger-activates-counter-effect" => ("medium", "a [Trigger] running a [Counter] text that lasts for the battle: the engine ends the battle before the [Trigger] resolves"),
        _ => ("medium", "not yet studied in detail"),
    }
}

fn natural(a: &str, b: &str) -> std::cmp::Ordering {
    let key = |s: &str| {
        let (p, n) = s.split_at(s.find(|c: char| c.is_ascii_digit()).unwrap_or(s.len()));
        (p.to_string(), n.parse::<u32>().unwrap_or(0))
    };
    key(a).cmp(&key(b))
}

pub struct Numbers {
    pub total: usize,
    pub playable: usize,
    pub partly: usize,
    pub blocked: usize,
    pub translator_only: usize,
    pub per_set: BTreeMap<String, [usize; 4]>,
}

pub fn numbers(cards: &[Card]) -> Numbers {
    let mut n = Numbers { total: cards.len(), playable: 0, partly: 0, blocked: 0, translator_only: 0, per_set: BTreeMap::new() };
    for c in cards {
        let e = n.per_set.entry(c.set.clone()).or_insert([0; 4]);
        e[3] += 1;
        if c.playable {
            n.playable += 1;
            e[0] += 1;
        } else if c.ok > 0 {
            n.partly += 1;
            e[1] += 1;
        } else {
            n.blocked += 1;
            e[2] += 1;
        }
        if !c.playable && c.features.is_empty() {
            n.translator_only += 1;
        }
    }
    n
}

pub struct Ranked {
    pub feature: String,
    pub total: usize,
    pub alone: usize,
    pub step_unlocks: usize,
    pub cumulative: usize,
}

/// Cards blocked only by engine features (none unparsed) and the greedy build order.
pub fn rank(cards: &[Card]) -> (Vec<Ranked>, usize) {
    let pool: Vec<&Card> = cards.iter().filter(|c| !c.playable && c.unparsed.is_empty() && c.engine_error.is_none() && !c.features.is_empty()).collect();
    let base = cards.iter().filter(|c| c.playable).count();
    let mut feats: BTreeSet<&str> = BTreeSet::new();
    for c in &pool {
        feats.extend(c.features.iter().map(|s| s.as_str()));
    }
    let total = |f: &str| pool.iter().filter(|c| c.features.contains(f)).count();
    let alone = |f: &str| pool.iter().filter(|c| c.features.len() == 1 && c.features.contains(f)).count();
    let mut chosen: BTreeSet<&str> = BTreeSet::new();
    let mut unlocked = 0usize;
    let mut out = vec![];
    while chosen.len() < feats.len() {
        let mut best: Option<(&str, usize, usize)> = None;
        for f in feats.iter().filter(|f| !chosen.contains(**f)) {
            let gain = pool.iter().filter(|c| c.features.contains(*f) && c.features.iter().all(|x| chosen.contains(x.as_str()) || x == f)).count();
            let remaining = pool.iter().filter(|c| c.features.contains(*f) && !c.features.iter().all(|x| chosen.contains(x.as_str()))).count();
            let key = (gain, remaining);
            if best.is_none_or(|(_, g, r)| key > (g, r)) {
                best = Some((f, gain, remaining));
            }
        }
        let (f, gain, _) = best.unwrap();
        chosen.insert(f);
        unlocked += gain;
        out.push(Ranked { feature: f.to_string(), total: total(f), alone: alone(f), step_unlocks: gain, cumulative: base + unlocked });
    }
    (out, base)
}

pub fn private_report(cards: &[Card], date: &str, hand_check: &str, sources: &str) -> String {
    let n = numbers(cards);
    let mut s = String::new();
    let _ = writeln!(s, "# One Piece coverage run, {date} (private)\n");
    let _ = writeln!(s, "Private: this file holds normalised card wording patterns. It is never committed. The public numbers-only summary is `docs/COVERAGE_OP.md` in the tcggym repository.\n");
    let _ = writeln!(s, "## Where the card text came from\n\n{sources}\n");
    let _ = writeln!(s, "## Totals\n");
    let _ = writeln!(s, "- cards: {}\n- fully playable now (every ability expressed, vanilla cards included): {} ({:.1}%)\n- partly (some abilities expressed, some blocked): {}\n- blocked (no ability expressed): {}", n.total, n.playable, 100.0 * n.playable as f64 / n.total as f64, n.partly, n.blocked);
    let engine_blocked = cards.iter().filter(|c| !c.playable && c.unparsed.is_empty() && c.engine_error.is_none()).count();
    let unparsed_cards = cards.iter().filter(|c| !c.unparsed.is_empty()).count();
    let _ = writeln!(s, "- blocked only by engine features (no unparsed sentence): {engine_blocked}\n- with at least one sentence the grammar did not recognise: {unparsed_cards}");
    let errs: Vec<&Card> = cards.iter().filter(|c| c.engine_error.is_some()).collect();
    let _ = writeln!(s, "- cards the engine loader rejected (translator bugs): {}\n", errs.len());
    for c in errs.iter().take(20) {
        let _ = writeln!(s, "  - {}: {}", c.id, c.engine_error.as_deref().unwrap());
    }
    let _ = writeln!(s, "\n## Per set\n\n| set | cards | playable | partly | blocked |\n|---|---|---|---|---|");
    let mut sets: Vec<&String> = n.per_set.keys().collect();
    sets.sort_by(|a, b| natural(a, b));
    for k in sets {
        let e = n.per_set[k];
        let _ = writeln!(s, "| {k} | {} | {} | {} | {} |", e[3], e[0], e[1], e[2]);
    }
    let (ranked, base) = rank(cards);
    let _ = writeln!(s, "\n## Missing engine features, ranked\n");
    let _ = writeln!(s, "\"alone\" = cards that this feature alone makes playable. \"greedy\" = the build-next order: after features 1..k, how many cards are fully playable (starting from {base} now). Cards with an unrecognised sentence are left out of this order (see the failures section); cards with several unrelated gaps count when all of theirs are built.\n");
    let _ = writeln!(s, "| # | feature | cards needing it | alone unlocks | unlocks at this step | playable after | effort | what it takes |\n|---|---|---|---|---|---|---|---|");
    for (i, r) in ranked.iter().enumerate() {
        let (size, note) = effort(&r.feature);
        let _ = writeln!(s, "| {} | `{}` | {} | {} | {} | {} | {} | {} |", i + 1, r.feature, r.total, r.alone, r.step_unlocks, r.cumulative, size, note);
    }
    let _ = writeln!(s, "\n### Same features ranked by cards needing them\n");
    let mut by_total: Vec<&Ranked> = ranked.iter().collect();
    by_total.sort_by(|a, b| b.total.cmp(&a.total).then(a.feature.cmp(&b.feature)));
    for r in by_total.iter().take(40) {
        let _ = writeln!(s, "- `{}`: {} cards ({} alone)", r.feature, r.total, r.alone);
    }
    // failures
    let mut pat: BTreeMap<&str, (usize, BTreeSet<&str>)> = BTreeMap::new();
    for c in cards {
        for u in &c.unparsed {
            let e = pat.entry(u.as_str()).or_default();
            e.0 += 1;
            e.1.insert(c.id.as_str());
        }
    }
    let mut v: Vec<(&&str, &(usize, BTreeSet<&str>))> = pat.iter().collect();
    v.sort_by(|a, b| b.1 .0.cmp(&a.1 .0).then(a.0.cmp(b.0)));
    let _ = writeln!(s, "\n## Sentences the grammar did not recognise\n\n{} cards, {} distinct patterns (an ability is one sentence group; numbers, types, names and quoted words are shown as N, {{T}}, [N], \"Q\"). First 120 by count:\n", unparsed_cards, v.len());
    for (p, (cnt, ids)) in v.iter().take(120) {
        let eg = ids.iter().next().unwrap();
        let _ = writeln!(s, "- {cnt}x `{p}` (e.g. {eg})");
    }
    // needs patterns by feature
    let mut by_f: BTreeMap<&str, BTreeMap<&str, usize>> = BTreeMap::new();
    for c in cards {
        for (f, p) in &c.patterns {
            *by_f.entry(f.as_str()).or_default().entry(p.as_str()).or_default() += 1;
        }
    }
    let _ = writeln!(s, "\n## Example patterns behind each feature (top 3 each)\n");
    for r in &ranked {
        let m = &by_f[r.feature.as_str()];
        let mut e: Vec<(&&str, &usize)> = m.iter().collect();
        e.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
        let _ = writeln!(s, "- `{}`", r.feature);
        for (p, c) in e.iter().take(3) {
            let _ = writeln!(s, "  - {c}x `{p}`");
        }
    }
    // assumptions
    let mut asm: BTreeMap<&str, usize> = BTreeMap::new();
    for c in cards {
        if c.playable {
            for a in &c.assumptions {
                *asm.entry(a.as_str()).or_default() += 1;
            }
        }
    }
    let _ = writeln!(s, "\n## Readings the engine may not implement as intended (unverified)\n");
    for (a, c) in &asm {
        let _ = writeln!(s, "- `{a}`: used by {c} playable cards");
    }
    let multi = cards.iter().filter(|c| c.multi_version).count();
    let _ = writeln!(s, "\n## Printed versions\n\n{multi} cards have more than one printed text version; the translator took the version chosen by the export rule (highest product id) and did not check the others.\n");
    let _ = writeln!(s, "{hand_check}");
    s
}

pub fn public_report(cards: &[Card], date: &str) -> String {
    let n = numbers(cards);
    let (ranked, base) = rank(cards);
    let mut s = String::new();
    let _ = writeln!(s, "# One Piece coverage ({date}): numbers only\n");
    let _ = writeln!(s, "What the engine can express today, measured by `tcggym-op-import` over the owner's private card data. This page holds numbers and feature names only: no card text, no card names, no card numbers. The detailed (private) report is kept outside the repository.\n");
    let _ = writeln!(s, "Definitions: *playable* = every ability is expressed exactly as engine blocks (cards without effect text count); *partly* = some abilities are expressed and some are blocked (the card cannot be played yet); *blocked* = none expressed. A sentence the engine cannot express exactly becomes a block named `needs-block:<feature>`; nothing is approximated. \"Playable\" means the engine loader accepts the card and every block is one the engine implements; it does not mean the translation was checked in play. Only the 34 cards of the two starter lists were compared with the hand-written pack (all 34 identical). Run it with `tcggym-op-import translate --private DIR` then `report` (see the top of `crates/tcggym-op-import/src/main.rs`).\n");
    let _ = writeln!(s, "- cards measured: {}\n- fully playable now: {} ({:.1}%), vanilla cards included\n- partly expressed: {}\n- blocked: {}\n", n.total, n.playable, 100.0 * n.playable as f64 / n.total as f64, n.partly, n.blocked);
    let unparsed_cards = cards.iter().filter(|c| !c.unparsed.is_empty()).count();
    let _ = writeln!(s, "- cards with at least one sentence the grammar does not recognise yet: {unparsed_cards}\n");
    let _ = writeln!(s, "## Per set\n\n| set | cards | playable | partly | blocked |\n|---|---|---|---|---|");
    let mut sets: Vec<&String> = n.per_set.keys().collect();
    sets.sort_by(|a, b| natural(a, b));
    for k in sets {
        let e = n.per_set[k];
        let _ = writeln!(s, "| {k} | {} | {} | {} | {} |", e[3], e[0], e[1], e[2]);
    }
    let _ = writeln!(s, "\n## Build-next order (greedy)\n\nStarting from {base} playable cards. Cards with an unrecognised sentence are not in this order.\n\n| # | feature | cards needing it | alone | playable after | effort |\n|---|---|---|---|---|---|");
    for (i, r) in ranked.iter().enumerate().take(40) {
        let _ = writeln!(s, "| {} | `{}` | {} | {} | {} | {} |", i + 1, r.feature, r.total, r.alone, r.cumulative, effort(&r.feature).0);
    }
    s
}
