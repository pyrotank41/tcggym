//! Optional local wording for imported cards. Only enrich the desktop's display
//! copy. Pack files, engine actions, and replay hashes stay intact.
use serde::Deserialize;
use std::{collections::HashMap, fs, path::Path};
use tcggym_app::{dto::PackInfo, files};

#[derive(Deserialize)]
struct Printing {
    card_id: String,
    name: String,
    effect_text: String,
    trigger_text: String,
}

fn catalogue(data: &Path, id: &str) -> Option<HashMap<String, Printing>> {
    let dir = data.join("card-text");
    if !crate::hub::valid_id(id) || !fs::symlink_metadata(&dir).ok()?.is_dir() {
        return None;
    }
    let bytes = files::read_capped(&dir.join(format!("{id}.json")), files::MAX_FILE_BYTES).ok()?;
    let rows: Vec<Printing> = serde_json::from_slice(&bytes).ok()?;
    let mut index = HashMap::new();
    for row in rows {
        if index.insert(row.card_id.clone(), row).is_some() {
            return None;
        }
    }
    Some(index)
}

pub fn for_display(data: &Path, mut info: PackInfo) -> PackInfo {
    if !info.bundled && info.game == "onepiece" {
        if let Some(rows) = catalogue(data, &info.pack_id) {
            for card in &mut info.cards {
                if !card.text.starts_with("Coverage import:") {
                    continue;
                }
                if let Some(row) = rows.get(&card.id).filter(|row| row.name == card.name) {
                    card.text = [row.effect_text.trim(), row.trigger_text.trim()]
                        .into_iter()
                        .filter(|line| !line.is_empty() && *line != "-")
                        .collect::<Vec<_>>()
                        .join("\n");
                }
            }
        }
    }
    info
}

#[cfg(test)]
mod tests {
    use super::*;
    use tcggym_app::{dto::PackSource, App};

    /// Exercise the real pack path using a staged, private copy outside the checkout.
    #[test]
    #[ignore = "requires an isolated app data directory with a pack and matching local text"]
    fn private_catalogue_matches_display_without_modifying_rules() {
        let root = std::path::PathBuf::from(std::env::var_os("TCGGYM_TEST_TEXT_DATA").unwrap());
        let name = std::env::var("TCGGYM_TEST_TEXT_PACK").unwrap();
        let mut shell = crate::hub_disk::DesktopApp::new(root.clone());
        let display = shell
            .install(&PackSource::Private { name: name.clone() })
            .unwrap();
        let raw = shell.app.pack_info(&name).unwrap();
        let rows = catalogue(&root, &name).unwrap();
        let mut matched = 0;
        for (card, shown) in raw.cards.iter().zip(display["cards"].as_array().unwrap()) {
            if !card.text.starts_with("Coverage import:") {
                continue;
            }
            let row = rows.get(&card.id).unwrap();
            assert!(card.name == row.name && shown["id"] == card.id);
            let text = shown["text"].as_str().unwrap();
            assert!(!text.starts_with("Coverage import:"));
            if row.effect_text != "-" {
                assert!(text.starts_with(row.effect_text.trim()));
            }
            assert!(text.ends_with(row.trigger_text.trim()));
            matched += 1;
        }
        assert!(matched > 0 && matched == rows.len());
        println!("Verified {matched} display entries");
    }

    #[test]
    fn fills_only_matching_placeholders_in_display_copy() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let mut app = App::new(root);
        let mut info = app.load_pack(&PackSource::Onepiece).unwrap();
        info.game = "onepiece".into();
        info.bundled = false;
        for card in info.cards.iter_mut().take(3) {
            card.text = "Coverage import: test".into();
        }
        assert_eq!(for_display(root, info.clone()), info);
        let dir = root.join("card-text");
        fs::create_dir(&dir).unwrap();
        let file = dir.join(format!("{}.json", info.pack_id));
        let mut rows = info.cards.iter().take(4).map(|c| serde_json::json!({
            "card_id": c.id, "name": c.name, "effect_text": " [Play] Draw. ", "trigger_text": "[Trigger] Ready."
        })).collect::<Vec<_>>();
        rows[1]["name"] = "Another printing".into();
        rows[2]["effect_text"] = "-".into();
        fs::write(&file, serde_json::to_vec(&rows).unwrap()).unwrap();
        let result = for_display(root, info.clone());
        assert_eq!(result.cards[0].text, "[Play] Draw.\n[Trigger] Ready.");
        assert_eq!(result.cards[1], info.cards[1]);
        assert_eq!(result.cards[2].text, "[Trigger] Ready.");
        assert_eq!(result.cards[3], info.cards[3]);
        assert!(info.cards[0].text.starts_with("Coverage import:"));
        assert!(catalogue(root, "../untrusted-pack").is_none());
        rows.push(rows[0].clone());
        fs::write(&file, serde_json::to_vec(&rows).unwrap()).unwrap();
        assert_eq!(for_display(root, info.clone()), info);
        fs::write(&file, b"invalid").unwrap();
        assert_eq!(for_display(root, info.clone()), info);
    }
}
