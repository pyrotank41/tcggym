//! tcggym-op-import: translate private One Piece card facts into a private coverage pack and report what is missing.
//!
//!   tcggym-op-import translate --private DIR --rules DIR [--repo DIR] [--packs DIR] [--out DIR] [--legal-on YYYY-MM-DD] [--extra-corrections FILE]
//!   tcggym-op-import report    --pack DIR --private-report FILE --public-report FILE [--date D] [--sources TEXT] [--hand-check FILE]
//!   tcggym-op-import compare   --pack DIR --hand DIR     (starter cards against a hand-written pack)

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use tcggym_op_import::{pack, report};

fn arg(args: &[String], name: &str) -> Option<String> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1).cloned())
}

fn default_repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read_cards(private: &Path, args: &[String]) -> Result<Vec<tcggym_op_import::CardFacts>, String> {
    let mut cards = pack::read_cards(private)?;
    if let Some(path) = arg(args, "--extra-corrections") {
        pack::apply_corrections_file(&mut cards, Path::new(&path))?;
    }
    Ok(cards)
}

fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(|s| s.as_str()) {
        Some("translate") => {
            let private = PathBuf::from(arg(&args, "--private").ok_or("--private DIR (holding cards/<SET>.json) is required")?);
            let rules = PathBuf::from(arg(&args, "--rules").ok_or("--rules DIR must point to the separate game folder")?);
            let repo = arg(&args, "--repo").map(PathBuf::from).unwrap_or_else(default_repo);
            let packs = arg(&args, "--packs").map(PathBuf::from).unwrap_or_else(|| private.join("packs"));
            let out = arg(&args, "--out").map(PathBuf::from).unwrap_or_else(|| packs.join("local-coverage"));
            let cards = read_cards(&private, &args)?;
            let legal_on = arg(&args, "--legal-on");
            let built = pack::build(cards, &repo, &out, &packs, &rules, legal_on.as_deref())?;
            let playable = built.iter().filter(|b| b.translated.playable() && b.engine_error.is_none()).count();
            let rejected = built.iter().filter(|b| b.engine_error.is_some()).count();
            println!("translated {} cards: {} playable, {} rejected by the engine loader; wrote {}", built.len(), playable, rejected, out.display());
            // cross-check with the engine's own support list
            let view = pack::engine_view(&out)?;
            let engine_blocked = view.values().filter(|b| **b).count();
            let ours_blocked = built.iter().filter(|b| b.engine_error.is_none() && !b.translated.playable()).count();
            println!("engine support list: {} cards loaded, {} needs-block (translator says {})", view.len(), engine_blocked, ours_blocked);
            Ok(())
        }
        Some("report") => {
            let packdir = PathBuf::from(arg(&args, "--pack").ok_or("--pack DIR required")?);
            let rec: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(packdir.join("COVERAGE.json")).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
            let cards = report::load(&rec);
            let date = arg(&args, "--date").unwrap_or_else(|| "undated".into());
            let sources = arg(&args, "--sources").unwrap_or_default();
            let hand = arg(&args, "--hand-check").map(|f| std::fs::read_to_string(f).unwrap_or_default()).unwrap_or_default();
            if let Some(f) = arg(&args, "--private-report") {
                std::fs::write(f, report::private_report(&cards, &date, &hand, &sources)).map_err(|e| e.to_string())?;
            }
            if let Some(f) = arg(&args, "--public-report") {
                std::fs::write(f, report::public_report(&cards, &date)).map_err(|e| e.to_string())?;
            }
            Ok(())
        }
        Some("explain") => {
            let private = PathBuf::from(arg(&args, "--private").ok_or("--private DIR required")?);
            let id = arg(&args, "--id").ok_or("--id CARD required")?;
            let cards = read_cards(&private, &args)?;
            let c = cards.iter().find(|c| c.card_id == id).ok_or("no such card")?;
            let t = tcggym_op_import::ability::translate(c);
            println!("{}\n{}", c.effect_text, c.trigger_text);
            println!("effects: {}", serde_json::to_string_pretty(&t.effects).unwrap());
            println!("continuous: {}\nflags: {:?}\nneeds: {:?}\nunparsed: {:?}", serde_json::to_string(&t.continuous).unwrap(), t.flags, t.needs, t.unparsed);
            Ok(())
        }
        Some("compare") => {
            let packdir = PathBuf::from(arg(&args, "--pack").ok_or("--pack DIR required")?);
            let hand = PathBuf::from(arg(&args, "--hand").ok_or("--hand DIR required")?);
            print!("{}", compare(&packdir, &hand)?);
            Ok(())
        }
        _ => Err("commands: translate, report, compare (see the top of main.rs)".into()),
    }
}

/// Compare the translated starter cards cards with a hand-written pack: effects, continuous and flags, as sorted JSON.
fn compare(packdir: &Path, hand: &Path) -> Result<String, String> {
    let mut out = String::new();
    let mut same = 0;
    let mut diffs: BTreeMap<String, String> = BTreeMap::new();
    for f in std::fs::read_dir(hand.join("cards/st")).map_err(|e| e.to_string())? {
        let p = f.map_err(|e| e.to_string())?.path();
        let id = p.file_stem().unwrap().to_string_lossy().to_string();
        if id == "DON" {
            continue;
        }
        let a: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&p).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        let set = pack::set_of(&id);
        let q = packdir.join("cards").join(set).join(format!("{id}.json"));
        let Ok(text) = std::fs::read_to_string(&q) else {
            diffs.insert(id, "missing in the translated pack (engine loader rejected it?)".into());
            continue;
        };
        let b: serde_json::Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
        let mut d = vec![];
        for key in ["effects", "continuous", "flags", "stats", "traits", "colors", "attributes", "kind"] {
            if canon(a.get(key)) != canon(b.get(key)) {
                d.push(format!("  {key}:\n    hand:       {}\n    translated: {}", canon(a.get(key)), canon(b.get(key))));
            }
        }
        if d.is_empty() {
            same += 1;
        } else {
            diffs.insert(id, d.join("\n"));
        }
    }
    out.push_str(&format!("## starter cards against the hand-written pack\n\nidentical effects, continuous effects and flags: {same} cards; different: {}\n\n", diffs.len()));
    for (id, d) in diffs {
        out.push_str(&format!("### {id}\n```\n{d}\n```\n"));
    }
    Ok(out)
}

fn canon(v: Option<&serde_json::Value>) -> String {
    fn sort(v: &serde_json::Value) -> serde_json::Value {
        match v {
            serde_json::Value::Object(m) => serde_json::Value::Object(m.iter().map(|(k, x)| (k.clone(), sort(x))).collect()),
            serde_json::Value::Array(a) => serde_json::Value::Array(a.iter().map(sort).collect()),
            x => x.clone(),
        }
    }
    match v {
        None => "(none)".into(),
        Some(x) => sort(x).to_string(),
    }
}

fn main() -> std::process::ExitCode {
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            std::process::ExitCode::FAILURE
        }
    }
}
