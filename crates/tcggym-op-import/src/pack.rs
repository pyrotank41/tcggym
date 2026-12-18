//! Building the pack folder from the private card facts, and checking every card with the engine's own loader.

use crate::ability::translate;
use crate::{CardFacts, Translated};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use tcggym_engine::{support_report, Game, SupportStatus};

pub const MARKER: &str = ".tcggym-private-pack";

pub struct Built {
    pub card: CardFacts,
    pub translated: Translated,
    pub json: Value,
    /// The engine's error for this card on its own (a translator bug), if any.
    pub engine_error: Option<String>,
}

fn kind_of(t: &str) -> &'static str {
    match t.to_uppercase().as_str() {
        "LEADER" => "leader",
        "EVENT" => "event",
        "STAGE" => "stage",
        _ => "character",
    }
}

pub fn card_json(c: &CardFacts, t: &Translated) -> Value {
    let mut stats = Map::new();
    for (k, v) in [("cost", c.cost), ("power", c.power), ("counter", c.counter), ("life", c.life)] {
        if let Some(v) = v {
            stats.insert(k.into(), json!(v));
        }
    }
    let mut m = Map::new();
    m.insert("id".into(), json!(c.card_id));
    if let Some(block) = &c.block {
        m.insert("block".into(), json!(block));
    }
    m.insert("name".into(), json!(c.name));
    m.insert("kind".into(), json!(kind_of(&c.card_type)));
    m.insert("stats".into(), Value::Object(stats));
    m.insert("colors".into(), json!(c.colors.iter().map(|x| x.to_lowercase()).collect::<Vec<_>>()));
    m.insert("traits".into(), json!(c.traits));
    if let Some(a) = &c.attribute {
        let mut attributes: Vec<_> = a.split('/').map(str::trim).filter(|attribute| !attribute.is_empty()).map(str::to_lowercase).collect();
        attributes.sort();
        attributes.dedup();
        m.insert("attributes".into(), json!(attributes));
    }
    if !t.flags.is_empty() {
        m.insert("flags".into(), json!(t.flags));
    }
    if !t.also_names.is_empty() {
        m.insert("also_names".into(), json!(t.also_names));
    }
    if t.any_copies {
        m.insert("any_copies".into(), json!(true));
    }
    if let Some(r) = &t.rules {
        m.insert("rules".into(), r.clone());
    }
    if c.mirror_uses_turn_order {
        m.entry("rules").or_insert_with(|| json!({}))["mirror_uses_turn_order"] = json!(true);
    }
    if !t.effects.is_empty() {
        m.insert("effects".into(), json!(t.effects));
    }
    if !t.continuous.is_empty() {
        m.insert("continuous".into(), json!(t.continuous));
    }
    let text = if t.playable() {
        format!("Coverage import: {} abilities expressed.", t.abilities_ok)
    } else {
        format!("Coverage import: {} abilities expressed, {} blocked.", t.abilities_ok, t.abilities_blocked)
    };
    m.insert("text".into(), json!(text));
    m.insert("verified".into(), Value::Null);
    Value::Object(m)
}

pub fn read_cards(private: &Path) -> Result<Vec<CardFacts>, String> {
    let dir = private.join("cards");
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))?.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json")).collect();
    files.sort();
    let mut out = vec![];
    for f in files {
        let text = std::fs::read_to_string(&f).map_err(|e| format!("{}: {e}", f.display()))?;
        let mut v: Vec<CardFacts> = serde_json::from_str(&text).map_err(|e| format!("{}: {e}", f.display()))?;
        out.append(&mut v);
    }
    let corr = private.join("corrections.json");
    if corr.exists() {
        apply_corrections_file(&mut out, &corr)?;
    }
    Ok(out)
}

pub fn apply_corrections_file(cards: &mut [CardFacts], path: &Path) -> Result<(), String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    apply_corrections(cards, &text).map_err(|e| format!("{}: {e}", path.display()))
}

#[derive(serde::Deserialize)]
#[serde(untagged)]
enum CardCorrection {
    Text(Vec<(String, String)>),
    Structured(CorrectionFields),
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct CorrectionFields {
    #[serde(default)]
    effect_text: Vec<(String, String)>,
    #[serde(default)]
    set: Map<String, Value>,
}

/// Apply private source errata before translation without changing card IDs or source provenance.
pub fn apply_corrections(cards: &mut [CardFacts], json: &str) -> Result<(), String> {
    let v: Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
    let obj = v.as_object().ok_or("the corrections file must be an object")?;
    for (id, entry) in obj {
        if id.starts_with('_') {
            continue;
        }
        let correction: CardCorrection = serde_json::from_value(entry.clone())
            .map_err(|e| format!("{id}: invalid correction: {e}"))?;
        let (pairs, fields) = match &correction {
            CardCorrection::Text(pairs) => (pairs, None),
            CardCorrection::Structured(entry) => (&entry.effect_text, Some(&entry.set)),
        };
        let mut hit = false;
        for card in cards.iter_mut().filter(|c| &c.card_id == id) {
            hit = true;
            let mut corrected = card.clone();
            for (old, new) in pairs {
                if old.is_empty() {
                    return Err(format!("{id}: an empty old text"));
                }
                let n = corrected.effect_text.matches(old).count();
                if n != 1 {
                    return Err(format!("{id}: the text to replace was found {n} times (must be exactly once): {old:?}"));
                }
                corrected.effect_text = corrected.effect_text.replacen(old, new, 1);
            }
            if let Some(fields) = fields.filter(|fields| !fields.is_empty()) {
                let mut facts = serde_json::to_value(&corrected).map_err(|e| format!("{id}: {e}"))?;
                for (field, value) in fields {
                    match field.as_str() {
                        "name" | "card_type" | "colors" | "traits" | "cost" | "life" | "power" | "counter" | "attribute" | "trigger_text" | "mirror_uses_turn_order" | "private_look_take" | "allow_free_effect_plays" | "random_opposing_hand_discard" | "resources_returned_either_side" | "attack_alternative" => {
                            facts[field] = value.clone();
                        }
                        _ => return Err(format!("{id}: cannot set {field:?}")),
                    }
                }
                corrected = serde_json::from_value(facts).map_err(|e| format!("{id}: invalid card fields: {e}"))?;
            }
            *card = corrected;
        }
        if !hit {
            return Err(format!("{id}: a correction for a card that is not in the card data"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod corrections_tests {
    use super::*;

    fn card(id: &str, text: &str) -> CardFacts {
        serde_json::from_value(json!({"card_id": id, "name": "Test", "card_type": "CHARACTER", "effect_text": text})).unwrap()
    }

    #[test]
    fn replaces_one_exact_piece() {
        let mut cards = vec![card("T-1", "Give your attribute Characters +1000 power."), card("T-2", "same text attribute")];
        apply_corrections(&mut cards, r#"{"_note":"x","T-1":[["your attribute Characters","your <Bar> attribute Characters"]]}"#).unwrap();
        assert_eq!(cards[0].effect_text, "Give your <Bar> attribute Characters +1000 power.");
        assert_eq!(cards[1].effect_text, "same text attribute");
    }

    #[test]
    fn corrects_typed_facts_before_writing_the_pack() {
        let mut cards = vec![card("T-1", "Old sentence.")];
        apply_corrections(&mut cards, r#"{"T-1":{"effect_text":[["Old","New"]],"set":{"traits":["Glassmakers"],"power":1000}}}"#).unwrap();
        let built = card_json(&cards[0], &translate(&cards[0]));
        assert_eq!(built["traits"], json!(["Glassmakers"]));
        assert_eq!(built["stats"]["power"], 1000);
        assert_eq!(cards[0].effect_text, "New sentence.");
        assert!(apply_corrections(&mut cards, r#"{"T-1":{"set":{"traits":"Glassmakers"}}}"#).is_err());
        assert!(apply_corrections(&mut cards, r#"{"T-1":{"set":{"card_id":"T-2"}}}"#).is_err());
    }

    #[test]
    fn qa_eb05_p3_r5_dual_attributes_are_separate_filter_tags() {
        let mut facts = card("T-1", "");
        facts.attribute = Some("Power / Luminous".into());
        assert_eq!(card_json(&facts, &translate(&facts))["attributes"], json!(["luminous", "power"]));
    }

    #[test]
    fn a_published_private_look_override_does_not_change_other_cards() {
        let text = "[On Play] Look at 3 cards from the top of your deck and add up to 1 card to the top of your Life cards. Then, place the rest at the bottom of your deck in any order.";
        let mut cards = [card("T-1", text), card("T-2", text)];
        apply_corrections(&mut cards, r#"{"T-1":{"set":{"private_look_take":true}}}"#).unwrap();
        let first = &translate(&cards[0]).effects[0]["actions"][0];
        assert_eq!(first["private_take"], true);
        assert!(first.get("reveal_taken").is_none());
        let second = &translate(&cards[1]).effects[0]["actions"][0];
        assert_eq!(second["reveal_taken"], true);
        assert!(second.get("private_take").is_none());
    }

    #[test]
    fn a_random_discard_ruling_only_changes_the_intended_card() {
        let mut cards = [card("T-1", "[On Play] Trash 1 card from your opponent's hand."),
            card("T-2", "[On Play] Trash 1 card from your opponent's hand.")];
        apply_corrections(&mut cards, r#"{"T-1":{"set":{"random_opposing_hand_discard":true}}}"#).unwrap();
        assert_eq!(translate(&cards[0]).effects[0]["actions"][0], json!({"block": "discard", "count": 1, "who": "opponent", "mode": "random"}));
        assert_eq!(translate(&cards[1]).effects[0]["actions"][0], json!({"block": "blind-hand", "count": 1, "discard": true}));
    }

    #[test]
    fn a_published_play_override_only_changes_the_intended_card() {
        let text = "[On Play] You cannot play cards from your hand during this turn.";
        let mut cards = [card("T-1", text), card("T-2", text)];
        apply_corrections(&mut cards, r#"{"T-1":{"set":{"allow_free_effect_plays":true}}}"#).unwrap();
        assert_eq!(translate(&cards[0]).effects[0]["actions"][0]["allow_free_effects"], true);
        assert!(translate(&cards[1]).effects[0]["actions"][0].get("allow_free_effects").is_none());
    }

    #[test]
    fn qa_op02_p10_r3_either_side_override_does_not_change_other_cards() {
        let text = "When a DON!! card on the field is returned to your DON!! deck, draw 2 cards.";
        let mut cards = [card("T-1", text), card("T-2", text)];
        apply_corrections(&mut cards, r#"{"T-1":{"set":{"resources_returned_either_side":true}}}"#).unwrap();
        let first = &translate(&cards[0]).effects[0];
        let second = &translate(&cards[1]).effects[0];
        assert_eq!(first["trigger"], "on-resources-returned");
        assert_eq!(first["when"], json!({"side": "any", "kind": "don"}));
        assert_eq!(second["trigger"], first["trigger"]);
        assert!(second.get("when").is_none());
    }

    #[test]
    fn qa_op17_p3_r4_attack_pair_is_added_only_by_explicit_data() {
        let text = "If this Character is rested, your opponent cannot attack any card other than the Character [Workshop Guard].";
        let mut cards = [card("T-1", text), card("T-2", text)];
        apply_corrections(&mut cards, r#"{"T-1":{"set":{"attack_alternative":["workshop-pair",1]}}}"#).unwrap();
        assert_eq!(translate(&cards[0]).continuous[0]["attack_alternative"], json!(["workshop-pair", 1]));
        assert!(translate(&cards[1]).continuous[0].get("attack_alternative").is_none());
    }

    #[test]
    fn fails_when_old_text_is_missing_or_repeated_or_card_unknown() {
        let mut cards = vec![card("T-1", "a b a")];
        assert!(apply_corrections(&mut cards, r#"{"T-1":[["zzz","y"]]}"#).unwrap_err().contains("0 times"));
        assert!(apply_corrections(&mut cards, r#"{"T-1":[["a","y"]]}"#).unwrap_err().contains("2 times"));
        assert!(apply_corrections(&mut cards, r#"{"T-9":[["a","y"]]}"#).unwrap_err().contains("not in the card data"));
        assert!(apply_corrections(&mut cards, r#"{"T-1":[["a"]]}"#).is_err());
    }
}

fn read(p: &Path) -> Result<String, String> {
    std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()))
}

fn copy_dir(from: &Path, to: &Path) -> Result<(), String> {
    std::fs::create_dir_all(to).map_err(|e| e.to_string())?;
    for e in std::fs::read_dir(from).map_err(|e| e.to_string())? {
        let e = e.map_err(|e| e.to_string())?;
        let (src, dst) = (e.path(), to.join(e.file_name()));
        if src.is_dir() {
            copy_dir(&src, &dst)?;
        } else {
            std::fs::copy(&src, &dst).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

pub fn set_of(id: &str) -> &str {
    id.split('-').next().unwrap_or(id)
}

// Older exports carry only the card number. Keep the publisher's changing
// assignments in the game repository, including exceptions for all printings.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Blocks {
    sets: BTreeMap<String, String>,
    promos: Vec<(u32, u32, String)>,
    overrides: BTreeMap<String, String>,
}

impl Blocks {
    fn resolve(&self, id: &str, printed: Option<&str>) -> Option<String> {
        if let Some(updated) = self.overrides.get(id) {
            return Some(updated.clone());
        }
        if let Some(block) = printed.filter(|b| !b.is_empty() && *b != "-") {
            return Some(block.to_owned());
        }
        if let Some(suffix) = id.strip_prefix("P-") {
            let n = suffix.parse::<u32>().ok()?;
            return self.promos.iter().find(|(lo, hi, _)| (*lo..=*hi).contains(&n)).map(|r| r.2.clone());
        }
        self.sets.get(set_of(id)).cloned()
    }
}

#[test]
fn block_assignments_preserve_updated_numbers_and_leave_unknown_promos_unassigned() {
    let blocks: Blocks = serde_json::from_str(include_str!("../../../tests/fixtures/onepiece/ruleset/blocks.json")).unwrap();
    // Keep the actual card numbers in the game data. Cover every override
    // and both ends of each promo range, including non-monotonic assignments.
    for (id, block) in &blocks.overrides {
        assert_eq!(blocks.resolve(id, Some("old")).as_ref(), Some(block));
    }
    for (lo, hi, block) in &blocks.promos {
        for n in [lo, hi] {
            let id = format!("P-{n:03}");
            if !blocks.overrides.contains_key(&id) {
                assert_eq!(blocks.resolve(&id, None).as_ref(), Some(block));
            }
        }
    }
    for (set, block) in [("OP01", "1"), ("ST10", "2"), ("OP16", "5")] {
        assert_eq!(blocks.resolve(&format!("{set}-TEST"), None).as_deref(), Some(block));
    }
    assert_eq!(blocks.resolve("P-99999", None), None);
    assert_eq!(blocks.resolve("TEST-001", Some("4")).as_deref(), Some("4"));
}

fn don_card() -> Value {
    json!({"id": "DON", "block": "X", "name": "DON!!", "kind": "don", "stats": {}, "colors": [], "traits": [], "text": "A resource card.", "verified": null})
}

/// Use a complete snapshot, never extrapolate an earlier date from today's bans.
fn standard_format(root: &Path, legal_on: Option<&str>) -> Result<String, String> {
    let today = time::OffsetDateTime::now_utc().date().to_string();
    let mut snapshots = Vec::new();
    for entry in std::fs::read_dir(root.join("formats")).map_err(|e| e.to_string())? {
        let path = entry.map_err(|e| e.to_string())?.path();
        if let Some(date) = path.file_name().and_then(|s| s.to_str())
            .and_then(|s| s.strip_prefix("standard-")).and_then(|s| s.strip_suffix(".json")) {
            if legal_on.map_or(date <= today.as_str(), |day| day == date) {
                snapshots.push(format!("standard-{date}"));
            }
        }
    }
    snapshots.into_iter().max().ok_or_else(|| "No matching dated Standard format in the game.".into())
}

/// Translate every card, check each with the engine alone, write the pack folder, and return the results.
pub fn build(cards: Vec<CardFacts>, repo: &Path, out: &Path, packs_root: &Path, rules: &Path, legal_on: Option<&str>) -> Result<Vec<Built>, String> {
    check_out(out, packs_root, repo)?;
    check_out(out, packs_root, rules)?;
    let ruleset = rules.join("ruleset");
    let standard = standard_format(rules, legal_on)?;
    let blocks: Blocks = serde_json::from_str(&read(&ruleset.join("blocks.json"))?)
        .map_err(|e| format!("Invalid block assignments in ruleset/blocks.json: {e}"))?;
    let base: Vec<(String, String)> = {
        let mut v = vec![("ruleset/ruleset.json".to_string(), read(&ruleset.join("ruleset.json"))?),
                         ("formats/cr-1.2.1.json".to_string(), read(&rules.join("formats/cr-1.2.1.json"))?)];
        let mut man: Value = serde_json::from_str(&read(&rules.join("manifest.json"))?).map_err(|e| e.to_string())?;
        man["pack_id"] = json!("local-coverage");
        man["title"] = json!("One Piece (private coverage pack)");
        man["rules_source"] = json!(format!("{} Private coverage pack, built by tcggym-op-import for local use.", man["rules_source"].as_str().unwrap_or("")));
        v.push(("manifest.json".to_string(), serde_json::to_string_pretty(&man).unwrap()));
        v
    };
    let don = serde_json::to_string_pretty(&don_card()).unwrap();
    let mut built = Vec::new();
    for mut c in cards {
        c.block = blocks.resolve(&c.card_id, c.block.as_deref());
        let t = translate(&c);
        let j = card_json(&c, &t);
        let mut files = base.clone();
        files.push(("cards/st/DON.json".into(), don.clone()));
        files.push((format!("cards/x/{}.json", c.card_id), serde_json::to_string(&j).unwrap()));
        // a block or condition name the engine does not know makes the engine mark the card `needs-block` by itself: when the
        // translator thinks the card is playable, that is a translator bug, reported like a loader error
        let engine_error = match Game::load(&files) {
            Err(e) => Some(e.to_string()),
            Ok(g) => match g.cards.iter().find(|d| d.id == c.card_id) {
                Some(d) if t.playable() && !d.needs.is_empty() => Some(format!("the engine does not know: {}", d.needs.join(", "))),
                _ => None,
            },
        };
        built.push(Built { card: c, translated: t, json: j, engine_error });
    }
    if out.exists() {
        std::fs::remove_dir_all(out).map_err(|e| e.to_string())?;
    }
    std::fs::create_dir_all(out.join("cards")).map_err(|e| e.to_string())?;
    std::fs::write(out.join(MARKER), "written by tcggym-op-import; this folder may be replaced by it\n").map_err(|e| e.to_string())?;
    copy_dir(&ruleset, &out.join("ruleset"))?;
    copy_dir(&rules.join("formats"), &out.join("formats"))?;
    for (p, c) in &base {
        if p == "manifest.json" {
            std::fs::write(out.join(p), c).map_err(|e| e.to_string())?;
        } else if p == "ruleset/ruleset.json" {
            let mut body: Value = serde_json::from_str(c).map_err(|e| e.to_string())?;
            body["deck_rules"]["default_format"] = json!(standard);
            std::fs::write(out.join(p), serde_json::to_string_pretty(&body).unwrap()).map_err(|e| e.to_string())?;
        }
    }
    std::fs::create_dir_all(out.join("cards/st")).map_err(|e| e.to_string())?;
    std::fs::write(out.join("cards/st/DON.json"), &don).map_err(|e| e.to_string())?;
    for b in &built {
        if b.engine_error.is_some() {
            continue;
        }
        let d = out.join("cards").join(set_of(&b.card.card_id));
        std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
        std::fs::write(d.join(format!("{}.json", b.card.card_id)), serde_json::to_string_pretty(&b.json).unwrap() + "\n").map_err(|e| e.to_string())?;
    }
    // the coverage record
    let mut rec = BTreeMap::new();
    for b in &built {
        let t = &b.translated;
        rec.insert(
            b.card.card_id.clone(),
            json!({
                "set": set_of(&b.card.card_id),
                "kind": kind_of(&b.card.card_type),
                "playable": t.playable() && b.engine_error.is_none(),
                "abilities_ok": t.abilities_ok,
                "abilities_blocked": t.abilities_blocked,
                "needs": t.needs.iter().map(|(f, p)| json!({"feature": f, "pattern": p})).collect::<Vec<_>>(),
                "unparsed": t.unparsed,
                "assumptions": t.assumptions,
                "engine_error": b.engine_error,
                "version_pick": b.card.version_pick,
                "other_versions": b.card.other_versions,
                "text_version_sha256": b.card.text_version_sha256,
            }),
        );
    }
    std::fs::write(out.join("COVERAGE.json"), serde_json::to_string_pretty(&rec).unwrap() + "\n").map_err(|e| e.to_string())?;
    Ok(built)
}

/// Load the whole written pack and return (cards loaded, cards the engine itself marks needs-block, by id).
pub fn engine_view(out: &Path) -> Result<BTreeMap<String, bool>, String> {
    let mut files = vec![];
    fn walk(dir: &Path, root: &Path, files: &mut Vec<(String, String)>) -> Result<(), String> {
        for e in std::fs::read_dir(dir).map_err(|e| e.to_string())? {
            let p = e.map_err(|e| e.to_string())?.path();
            if p.is_dir() {
                walk(&p, root, files)?;
            } else if p.extension().is_some_and(|x| x == "json") && p.file_name().is_some_and(|n| n != "COVERAGE.json") {
                let rel = p.strip_prefix(root).unwrap().components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>().join("/");
                files.push((rel, std::fs::read_to_string(&p).map_err(|e| e.to_string())?));
            }
        }
        Ok(())
    }
    walk(out, out, &mut files)?;
    let game = Game::load(&files).map_err(|e| e.to_string())?;
    Ok(support_report(&game).into_iter().map(|e| (e.id, e.status == SupportStatus::NeedsBlock)).collect())
}

/// The output must lie inside a folder named like the private packs folder, and never in or around the repository.
pub fn check_out(out: &Path, packs_root: &Path, repo: &Path) -> Result<(), String> {
    let out = absolute(out);
    let root = absolute(packs_root);
    let repo = absolute(repo);
    if !out.starts_with(&root) || out == root {
        return Err(format!("refusing --out {}: it is not inside the private packs folder {}", out.display(), root.display()));
    }
    if out.starts_with(&repo) || repo.starts_with(&out) {
        return Err(format!("refusing --out {}: it is in or around the repository", out.display()));
    }
    if out.exists() && std::fs::read_dir(&out).map(|mut d| d.next().is_some()).unwrap_or(false) && !out.join(MARKER).exists() {
        return Err(format!("refusing --out {}: the folder is not empty and was not written by this tool", out.display()));
    }
    Ok(())
}

fn absolute(p: &Path) -> PathBuf {
    std::fs::canonicalize(p).unwrap_or_else(|_| {
        let parent = p.parent().map(absolute).unwrap_or_default();
        parent.join(p.file_name().unwrap_or_default())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_must_be_inside_the_packs_folder() {
        let tmp = std::env::temp_dir().join("tcggym-op-import-test");
        let _ = std::fs::create_dir_all(&tmp);
        assert!(check_out(&tmp.join("x"), &tmp, Path::new("/nonexistent-repo")).is_ok());
        assert!(check_out(&tmp, &tmp, Path::new("/nonexistent-repo")).is_err());
        assert!(check_out(Path::new("/somewhere/else"), &tmp, Path::new("/nonexistent-repo")).is_err());
    }
}
