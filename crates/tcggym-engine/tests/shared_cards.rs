//! Loading games together, and adding decks to a loaded game, must give what a full load gives.
mod common;

use std::path::Path;
use std::sync::Arc;
use tcggym_engine::{Game, Loader};

type Files = Vec<(String, String)>;

fn pebble() -> Files {
    let mut files = common::example_files();
    for id in ["open", "strict"] {
        files.push((format!("formats/{id}.json"), format!(r#"{{"id": "{id}", "version": "1"}}"#)));
    }
    files
}
fn edit(files: &mut Files, path: &str, change: impl FnOnce(&mut serde_json::Value)) {
    let text = &mut files.iter_mut().find(|(p, _)| p == path).unwrap().1;
    let mut json = serde_json::from_str(text).unwrap();
    change(&mut json);
    *text = json.to_string();
}
/// Everything a game holds, the pack hash included.
fn whole(game: &Game) -> String {
    format!("{game:?}")
}

#[test]
fn games_loaded_together_share_cards_and_equal_a_lone_load() {
    let base = pebble();
    let mut format = base.clone();
    edit(&mut format, "ruleset/ruleset.json", |r| r["deck_rules"]["default_format"] = "strict".into());
    let mut card = base.clone();
    edit(&mut card, "cards/PEB-002.json", |c| c["name"] = "Renamed".into());
    let mut rules = base.clone();
    edit(&mut rules, "ruleset/ruleset.json", |r| r["deck_rules"]["max_copies"] = 9.into());

    let mut loader = Loader::default();
    let games = [&base, &format, &card, &rules].map(|files| {
        let game = loader.load(files).unwrap();
        assert_eq!(whole(&game), whole(&Game::load(files).unwrap()));
        game
    });
    let [base, format, card, rules] = &games;
    assert!(Arc::ptr_eq(&base.cards, &format.cards) && Arc::ptr_eq(&base.card_index, &format.card_index), "a format has no cards of its own");
    for (i, c) in card.cards.iter().enumerate() {
        assert_eq!(Arc::ptr_eq(c, &base.cards[i]), c.id != "PEB-002", "only the changed card is new");
    }
    assert!(rules.cards.iter().zip(base.cards.iter()).all(|(a, b)| !Arc::ptr_eq(a, b)), "cards are read under their own rules");
}

#[test]
fn a_loader_still_rejects_what_a_lone_load_rejects() {
    let mut loader = Loader::default();
    loader.load(&pebble()).unwrap();
    let mut bad = pebble();
    edit(&mut bad, "cards/PEB-002.json", |c| c["surprise"] = 1.into());
    let mut deck = pebble();
    edit(&mut deck, "decks/grey.json", |d| d["cards"][0]["id"] = "missing".into());
    for files in [bad, deck] {
        assert_eq!(loader.load(&files).unwrap_err().to_string(), Game::load(&files).unwrap_err().to_string());
    }
}

#[test]
fn added_decks_equal_a_full_load() {
    let gin = common::read_files(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packs/gin-rummy"));
    for (files, source) in [(pebble(), "decks/grey.json"), (gin, "decks/standard.json")] {
        let game = Game::load(&files).unwrap();
        let recipe = |id: &str| {
            let mut deck = files.clone();
            edit(&mut deck, source, |d| d["id"] = id.into());
            (format!("decks/{id}.json"), deck.into_iter().find(|(p, _)| p == source).unwrap().1)
        };
        // One sorts before the installed decks and one after.
        let added = vec![recipe("zz-second"), recipe("a-first")];
        let more = game.with_decks(&added).unwrap();
        let full = |added: &Files| Game::load(&[files.clone(), added.clone()].concat());
        assert_eq!(whole(&more), whole(&full(&added).unwrap()));
        assert_ne!(more.pack_hash, game.pack_hash);
        assert_eq!(whole(&more.with_decks(&[]).unwrap()), whole(&more));

        let mut wrong = recipe("wrong");
        wrong.1 = wrong.1.replacen("\"count\":1", "\"count\":0", 1);
        for bad in [vec![wrong], vec![recipe("twice"), recipe("twice")], vec![files.iter().find(|(p, _)| p == source).unwrap().clone()]] {
            assert_eq!(game.with_decks(&bad).unwrap_err().to_string(), full(&bad).unwrap_err().to_string());
        }
        assert!(game.with_decks(&[("cards/extra.json".into(), "{}".into())]).is_err(), "decks only");
    }
}
