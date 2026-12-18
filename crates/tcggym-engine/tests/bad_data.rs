//! Bad or malformed pack data is rejected with an error naming the file and the field.
mod common;
use common::*;
use tcggym_engine::{Game, PackError};

fn err_of(files: Vec<(String, String)>) -> PackError {
    Game::load(&files).expect_err("pack should be rejected")
}

#[test]
fn good_pack_loads() {
    Game::load(&example_files()).unwrap();
}

#[test]
fn missing_files() {
    let files: Vec<_> = example_files().into_iter().filter(|(p, _)| p != "manifest.json").collect();
    assert_eq!(err_of(files).file, "manifest.json");
    let files: Vec<_> = example_files().into_iter().filter(|(p, _)| p != "ruleset/ruleset.json").collect();
    assert_eq!(err_of(files).file, "ruleset/ruleset.json");
}

#[test]
fn malformed_json_names_the_file() {
    let e = err_of(with_file(example_files(), "cards/PEB-001.json", "{ not json"));
    assert_eq!(e.file, "cards/PEB-001.json");
    let e = err_of(with_file(example_files(), "decks/sand.json", ""));
    assert_eq!(e.file, "decks/sand.json");
}

#[test]
fn unknown_field_in_a_card_names_the_field() {
    let e = err_of(patched(&example_files(), "cards/PEB-001.json", "\"name\"", "\"script\": \"rm -rf /\", \"name\""));
    assert_eq!(e.file, "cards/PEB-001.json");
    assert!(e.message.contains("unknown field `script`"), "{e}");
}

#[test]
fn a_future_engine_or_pack_format_requires_an_update() {
    for (from, to) in [
        ("\"format\": 0", "\"format\": 100"),
        ("\"format\": 0", "\"format\": 0, \"min_engine\": \"999.0.0\""),
    ] {
        let err = err_of(patched(&example_files(), "manifest.json", from, to));
        assert!(err.message.contains("Update TCGgym"));
    }
}
