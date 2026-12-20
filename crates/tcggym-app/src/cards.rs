//! Public One Piece card data. One signed card release, checked the same way by the desktop and by the
//! room server, then combined with a rules release. Both sides call [`Cards::combine`], so a game's
//! `pack_hash` and its room Manifest agree. Nothing from a package is executed.
use base64::{Engine, engine::general_purpose::STANDARD};
pub use minisign_verify::PublicKey;
use minisign_verify::Signature;
use semver::Version;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, io::Read};

pub const ID: &str = "onepiece-cards";
/// The trusted target for the onepiece-cards feed. Older signed releases name
/// the feed only. A package cannot choose a different game by changing this field.
pub const PACK_ID: &str = "onepiece-ruleset";
fn legacy_target() -> String {
    PACK_ID.into()
}

pub const MAX_TAR: usize = 32 * 1024 * 1024;
pub const MAX_FEED: usize = 16 * 1024;
pub const MAX_CARD: u64 = 64 * 1024;
pub const MAX_COUNT: usize = 10000;
/// Ready-made decks a card package may carry (`decks/{id}.json`), such as the official starter decks.
pub const MAX_DECKS: usize = 500;
pub const BAD: &str = "Could not verify the card list.";
pub const UPDATE: &str = "Update TCGgym to get the new card list.";
const PACKAGE: &str = "This isn't a valid card package.";
pub type Files = Vec<(String, String)>;

/// `crates/tcggym-app/onepiece-cards.json`: where the public card releases live.
pub fn pin() -> Value {
    serde_json::from_str(include_str!("../onepiece-cards.json")).unwrap()
}

/// The app update key, also used for rules and card releases.
pub fn pinned_key() -> Result<PublicKey, String> {
    let config: Value =
        serde_json::from_str(include_str!("../../../apps/desktop/src-tauri/tauri.conf.json"))
            .map_err(|_| BAD)?;
    decode_key(config["plugins"]["updater"]["pubkey"].as_str().ok_or(BAD)?)
}

/// A Tauri public key: base64 of the Minisign public key file.
pub fn decode_key(encoded: &str) -> Result<PublicKey, String> {
    let bytes = STANDARD.decode(encoded.trim()).map_err(|_| BAD)?;
    PublicKey::decode(std::str::from_utf8(&bytes).map_err(|_| BAD)?).map_err(|_| BAD.into())
}

#[derive(Deserialize)]
struct Envelope {
    payload: String,
    signature: String,
}

/// The signed envelope written by `tauri signer sign`: `{"payload": "...", "signature": "<.sig>"}`.
pub fn authenticate<T: DeserializeOwned>(bytes: &[u8], public: &PublicKey) -> Result<T, String> {
    let signed: Envelope = serde_json::from_slice(bytes).map_err(|_| BAD)?;
    let sig = STANDARD.decode(signed.signature).map_err(|_| BAD)?;
    let sig = Signature::decode(std::str::from_utf8(&sig).map_err(|_| BAD)?).map_err(|_| BAD)?;
    public
        .verify(signed.payload.as_bytes(), &sig, false)
        .map_err(|_| BAD)?;
    serde_json::from_str(&signed.payload).map_err(|_| BAD.into())
}

pub fn stable(raw: &str) -> Result<Version, String> {
    let v = Version::parse(raw).map_err(|_| BAD)?;
    if !v.pre.is_empty() || !v.build.is_empty() {
        return Err(BAD.into());
    }
    Ok(v)
}

/// A stable version (`1.0.0`) or a beta of the next one (`1.0.1-beta.1`). Used for rules and card releases.
/// Semver orders a beta before its stable release, so the official version supersedes it.
pub fn track_version(raw: &str) -> Result<Version, String> {
    let v = Version::parse(raw).map_err(|_| BAD)?;
    let beta = v.pre.as_str().strip_prefix("beta.").is_some_and(|n| {
        !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) && !(n.len() > 1 && n.starts_with('0'))
    });
    if !v.build.is_empty() || !(v.pre.is_empty() || beta) {
        return Err(BAD.into());
    }
    Ok(v)
}

fn hex64(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// The signed description of one card release.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Release {
    pub count: usize,
    pub id: String,
    #[serde(default = "legacy_target")]
    pub pack_id: String,
    pub min_engine: String,
    pub min_rules: String,
    pub notes: String,
    pub sha256: String,
    pub url: String,
    pub version: String,
}

/// Check the signature and fields of a card release feed. `engine` is the running TCGgym version.
pub fn verify(feed: &[u8], public: &PublicKey, engine: &str) -> Result<Release, String> {
    if feed.len() > MAX_FEED {
        return Err(BAD.into());
    }
    let item: Release = authenticate(feed, public)?;
    track_version(&item.version)?;
    track_version(&item.min_rules)?;
    if item.id != ID
        || item.pack_id != PACK_ID
        || !(1..=MAX_COUNT).contains(&item.count)
        || !hex64(&item.sha256)
        || !item.url.starts_with("https://")
        || item.notes.chars().count() > 160
        || item.notes.chars().any(char::is_control)
    {
        return Err(BAD.into());
    }
    if stable(&item.min_engine)? > stable(engine)? {
        return Err(UPDATE.into());
    }
    Ok(item)
}

/// `manifest.json` inside a card package.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub count: usize,
    pub id: String,
    #[serde(default = "legacy_target")]
    pub pack_id: String,
    pub min_engine: String,
    pub min_rules: String,
    pub version: String,
}

/// Card data ready to combine with rules.
#[derive(Clone, Debug)]
pub struct Cards {
    pub manifest: Manifest,
    /// The `pack_version` suffix: `cards.1.0.0`, or `community.<first 12 hex of the tar SHA-256>`.
    pub label: String,
    /// SHA-256 of the package tar.
    pub sha256: String,
    /// Card ID to its exact JSON text, including `DON`.
    pub cards: BTreeMap<String, String>,
    /// Deck ID to its exact JSON text: ready-made decks (card numbers and counts only), added to the game's decks.
    pub decks: BTreeMap<String, String>,
}

fn card_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// A card package's contents: the manifest, card ID to JSON text and deck ID to JSON text.
pub type Package = (Manifest, BTreeMap<String, String>, BTreeMap<String, String>);

/// Read and validate a card package tar (manifest, notice, flat `cards/{ID}.json`, optional flat
/// `decks/{id}.json`). No signature check. A deck only names card numbers and counts; the rules check it
/// when the cards are combined with them.
pub fn read_package(tar: &[u8], engine: &str) -> Result<Package, String> {
    if tar.len() > MAX_TAR {
        return Err(PACKAGE.into());
    }
    let mut manifest = None;
    let mut notice = false;
    let mut previews = false;
    let mut cards = BTreeMap::new();
    let mut decks = BTreeMap::new();
    for entry in tar::Archive::new(tar).entries().map_err(|_| PACKAGE)? {
        let entry = entry.map_err(|_| PACKAGE)?;
        let kind = entry.header().entry_type();
        if kind.is_dir() || kind.is_pax_global_extensions() {
            continue;
        }
        if !kind.is_file() || cards.len() > MAX_COUNT + 1 || decks.len() > MAX_DECKS {
            return Err(PACKAGE.into());
        }
        let path = entry.path().map_err(|_| PACKAGE)?;
        let path = path.to_str().ok_or(PACKAGE)?.to_owned();
        let size = entry.size();
        let mut body = String::new();
        entry
            .take(MAX_CARD + 1)
            .read_to_string(&mut body)
            .map_err(|_| PACKAGE)?;
        if size > MAX_CARD || body.len() as u64 != size {
            return Err(PACKAGE.into());
        }
        match path.as_str() {
            "manifest.json" if manifest.is_none() => {
                manifest = Some(serde_json::from_str::<Manifest>(&body).map_err(|_| PACKAGE)?)
            }
            "NOTICE.md" if !notice => notice = true,
            _ if path.starts_with("decks/") => {
                let id = path
                    .strip_prefix("decks/")
                    .and_then(|p| p.strip_suffix(".json"))
                    .filter(|id| card_id(id))
                    .ok_or(PACKAGE)?;
                let deck: Value = serde_json::from_str(&body).map_err(|_| PACKAGE)?;
                let listed = deck["cards"].as_array().is_some_and(|list| {
                    !list.is_empty()
                        && list.iter().all(|e| {
                            e["id"].as_str().is_some_and(card_id) && e["count"].as_u64().is_some_and(|n| (1..=60).contains(&n))
                        })
                });
                if deck["id"] != id || !deck["name"].is_string() || !listed || decks.insert(id.to_owned(), body).is_some() {
                    return Err(PACKAGE.into());
                }
            }
            _ => {
                let id = path
                    .strip_prefix("cards/")
                    .and_then(|p| p.strip_suffix(".json"))
                    .filter(|id| card_id(id))
                    .ok_or(PACKAGE)?;
                let row: Value = serde_json::from_str(&body).map_err(|_| PACKAGE)?;
                previews |= row.get("status").is_some();
                if row["id"] != id
                    || !row["block"].is_string()
                    || row.get("status").is_some_and(|s| s != "preview")
                    || cards.insert(id.to_owned(), body).is_some()
                {
                    return Err(PACKAGE.into());
                }
            }
        }
    }
    let manifest = manifest.ok_or(PACKAGE)?;
    let version = track_version(&manifest.version).map_err(|_| PACKAGE)?;
    track_version(&manifest.min_rules).map_err(|_| PACKAGE)?;
    if manifest.id != ID
        || manifest.pack_id != PACK_ID
        || !(1..=MAX_COUNT).contains(&manifest.count)
        || cards.len() != manifest.count + 1
        || !cards.contains_key("DON")
    {
        return Err(PACKAGE.into());
    }
    // Stable releases carry released cards only. Preview cards come with a beta.
    if version.pre.is_empty() && previews {
        return Err(PACKAGE.into());
    }
    if stable(&manifest.min_engine).map_err(|_| PACKAGE)? > stable(engine)? {
        return Err(UPDATE.into());
    }
    Ok((manifest, cards, decks))
}

fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

/// An official card release: the tar must match its signed description exactly.
pub fn unpack(release: &Release, tar: &[u8], engine: &str) -> Result<Cards, String> {
    let sha256 = digest(tar);
    if tar.len() > MAX_TAR || sha256 != release.sha256 {
        return Err(BAD.into());
    }
    let (manifest, cards, decks) = read_package(tar, engine).map_err(|e| if e == UPDATE { e } else { BAD.into() })?;
    if manifest.id != release.id
        || manifest.pack_id != release.pack_id
        || manifest.version != release.version
        || manifest.count != release.count
        || manifest.min_engine != release.min_engine
        || manifest.min_rules != release.min_rules
    {
        return Err(BAD.into());
    }
    Ok(Cards {
        label: format!("cards.{}", manifest.version),
        manifest,
        sha256,
        cards,
        decks,
    })
}

/// A community card source: checked for shape only, never signed, never mixed with official releases.
pub fn community(tar: &[u8], engine: &str) -> Result<Cards, String> {
    let (manifest, cards, decks) = read_package(tar, engine)?;
    let sha256 = digest(tar);
    Ok(Cards {
        label: format!("community.{}", &sha256[..12]),
        manifest,
        sha256,
        cards,
        decks,
    })
}

impl Cards {
    pub fn version(&self) -> Result<Version, String> {
        track_version(&self.manifest.version)
    }

    pub fn is_community(&self) -> bool {
        self.label.starts_with("community.")
    }

    /// The rules files without their own cards and decks, plus these cards and ready-made decks. `pack_version`
    /// becomes `{rules}+{label}`. `None` when the rules are older than `min_rules`. Preview cards are only
    /// included when the rules carry a format with `"allow_preview": true` (beta rules); a deck that names a
    /// card left out is left out too.
    pub fn combine(&self, rules: &Files) -> Result<Option<Files>, String> {
        let mut files: Files = rules
            .iter()
            .filter(|(p, _)| !p.starts_with("cards/") && !p.starts_with("decks/"))
            .cloned()
            .collect();
        let manifest = &mut files
            .iter_mut()
            .find(|(path, _)| path == "manifest.json")
            .ok_or(BAD)?
            .1;
        let mut json: Value = serde_json::from_str(manifest).map_err(|_| BAD)?;
        if self.manifest.id != ID || self.manifest.pack_id != PACK_ID
            || json["pack_id"] != self.manifest.pack_id || json["game"] != "onepiece"
        {
            return Err(BAD.into());
        }
        let v = json["pack_version"].as_str().ok_or(BAD)?;
        if track_version(v)? < track_version(&self.manifest.min_rules)? {
            return Ok(None);
        }
        json["pack_version"] = format!("{v}+{}", self.label).into();
        *manifest = json.to_string();
        // Preview cards (officially revealed, not yet released) come only with beta rules, which carry the Preview format.
        let previews = rules.iter().any(|(p, body)| {
            p.starts_with("formats/")
                && serde_json::from_str::<Value>(body).is_ok_and(|f| f["allow_preview"] == true)
        });
        files.extend(
            self.cards
                .iter()
                .filter(|(_, body)| {
                    previews
                        || serde_json::from_str::<Value>(body).map_or(true, |c| c["status"] != "preview")
                })
                .map(|(id, body)| (format!("cards/{id}.json"), body.clone())),
        );
        let included: std::collections::BTreeSet<String> = files
            .iter()
            .filter_map(|(p, _)| p.strip_prefix("cards/")?.strip_suffix(".json").map(str::to_owned))
            .collect();
        files.extend(
            self.decks
                .iter()
                .filter(|(_, body)| {
                    serde_json::from_str::<Value>(body).is_ok_and(|d| {
                        d["cards"].as_array().is_some_and(|list| {
                            list.iter().all(|e| e["id"].as_str().is_some_and(|id| included.contains(id)))
                        })
                    })
                })
                .map(|(id, body)| (format!("decks/{id}.json"), body.clone())),
        );
        files.sort_unstable();
        Ok(Some(files))
    }
}

/// Load a combined game and refuse cards the engine cannot play yet.
pub fn playable(files: &Files) -> Result<tcggym_engine::Game, String> {
    let game = tcggym_engine::Game::load(files).map_err(|_| BAD)?;
    if game.cards.iter().any(|card| !card.needs.is_empty()) {
        return Err(BAD.into());
    }
    Ok(game)
}

/// Read every `<V>/{signed.json, cards.tar}` under `root`, verified with `public`, oldest first. Invalid
/// entries come back as errors so the caller decides (the desktop skips them, the server refuses to start).
pub fn read_releases(
    root: &std::path::Path,
    public: &PublicKey,
    engine: &str,
) -> Result<Vec<Cards>, Vec<(std::path::PathBuf, String)>> {
    let mut good = Vec::new();
    let mut bad = Vec::new();
    let unreadable = |path: &std::path::Path| vec![(path.to_owned(), "Can't read this folder.".to_owned())];
    for entry in std::fs::read_dir(root).map_err(|_| unreadable(root))? {
        let entry = entry.map_err(|_| unreadable(root))?;
        let path = entry.path();
        if entry.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        match read_release(&path, public, engine) {
            Ok(cards) => good.push(cards),
            Err(e) => bad.push((path, e)),
        }
    }
    good.sort_by_key(|c| c.version().ok());
    if bad.is_empty() { Ok(good) } else { Err(bad) }
}

/// The valid releases only, oldest first.
pub fn valid_releases(root: &std::path::Path, public: &PublicKey, engine: &str) -> Vec<Cards> {
    let mut good: Vec<Cards> = std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
        .filter_map(|e| read_release(&e.path(), public, engine).ok())
        .collect();
    good.sort_by_key(|c| c.version().ok());
    good
}

pub fn read_release(dir: &std::path::Path, public: &PublicKey, engine: &str) -> Result<Cards, String> {
    let read = |name: &str, max: usize| -> Result<Vec<u8>, String> {
        let path = dir.join(name);
        let meta = std::fs::symlink_metadata(&path).map_err(|_| BAD)?;
        if !std::fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir()) {
            return Err(BAD.into());
        }
        if !meta.is_file() || meta.len() > max as u64 {
            return Err(BAD.into());
        }
        std::fs::read(path).map_err(|_| BAD.into())
    };
    let release = verify(&read("signed.json", MAX_FEED)?, public, engine)?;
    if dir.file_name().and_then(|n| n.to_str()) != Some(release.version.as_str()) {
        return Err(BAD.into());
    }
    unpack(&release, &read("cards.tar", MAX_TAR)?, engine)
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) fn package(version: &str, extra: &[(&str, &str)]) -> Vec<u8> {
        let mut entries: Vec<(String, String)> = vec![
            ("cards/DON.json".into(), r#"{"block":"X","id":"DON","kind":"don"}"#.into()),
            ("cards/TC-001.json".into(), r#"{"block":"1","id":"TC-001","kind":"leader"}"#.into()),
            ("NOTICE.md".into(), "Notice".into()),
        ];
        entries.extend(extra.iter().map(|(a, b)| (a.to_string(), b.to_string())));
        let count = entries.iter().filter(|(p, _)| p.starts_with("cards/")).count() - 1;
        entries.push((
            "manifest.json".into(),
            format!(r#"{{"count":{count},"id":"onepiece-cards","min_engine":"0.2.0","min_rules":"0.1.1","version":"{version}"}}"#),
        ));
        entries.sort();
        let mut tar = tar::Builder::new(Vec::new());
        for (name, body) in entries {
            let mut header = tar::Header::new_gnu();
            header.set_size(body.len() as u64);
            header.set_mode(0o644);
            tar.append_data(&mut header, name, body.as_bytes()).unwrap();
        }
        tar.into_inner().unwrap()
    }

    #[test]
    fn packages_are_checked_for_shape_and_track() {
        let (manifest, cards, decks) = read_package(&package("1.0.0", &[]), "0.2.0").unwrap();
        assert_eq!((manifest.count, cards.len(), decks.len()), (1, 2, 0));
        assert_eq!(read_package(&package("1.0.0", &[]), "0.1.9").unwrap_err(), UPDATE);
        let preview = [("cards/TC-P01.json", r#"{"block":"1","id":"TC-P01","status":"preview"}"#)];
        assert!(read_package(&package("1.0.0", &preview), "0.2.0").is_err());
        assert!(read_package(&package("1.0.1-beta.1", &preview), "0.2.0").is_ok());
        for bad in [
            [("cards/TC-002.json", r#"{"block":"1","id":"TC-003"}"#)],
            [("cards/TC-002.json", r#"{"id":"TC-002"}"#)],
            [("cards/TC 002.json", r#"{"block":"1","id":"TC 002"}"#)],
            [("cards/sub/TC-002.json", r#"{"block":"1","id":"TC-002"}"#)],
            [("cards/TC-002.json", r#"{"block":"1","id":"TC-002","status":"banned"}"#)],
            [("other.txt", "x")],
        ] {
            assert!(read_package(&package("1.0.1-beta.1", &bad), "0.2.0").is_err(), "{bad:?}");
        }
        let big = format!(r#"{{"block":"1","id":"TC-002","text":"{}"}}"#, "x".repeat(70000));
        assert!(read_package(&package("1.0.0", &[("cards/TC-002.json", &big)]), "0.2.0").is_err());
        let community = community(&package("2.0.0", &[]), "0.2.0").unwrap();
        assert!(community.is_community() && community.label.len() == "community.".len() + 12);
    }

    const DECK: &str = r#"{"cards":[{"count":1,"id":"TC-001"}],"id":"st-01","name":"Test starter [TS-01]"}"#;

    #[test]
    fn packages_may_carry_ready_made_decks_of_card_numbers_and_counts() {
        let (_, _, decks) = read_package(&package("1.1.0", &[("decks/st-01.json", DECK)]), "0.2.0").unwrap();
        assert_eq!(decks.keys().collect::<Vec<_>>(), ["st-01"]);
        for bad in [
            ("decks/st-02.json", DECK),
            ("decks/st 01.json", DECK),
            ("decks/sub/st-01.json", DECK),
            ("decks/st-01.json", r#"{"cards":[],"id":"st-01","name":"Empty"}"#),
            ("decks/st-01.json", r#"{"cards":[{"count":0,"id":"TC-001"}],"id":"st-01","name":"Zero"}"#),
            ("decks/st-01.json", r#"{"cards":[{"count":1,"id":"TC 001"}],"id":"st-01","name":"Bad id"}"#),
            ("decks/st-01.json", r#"{"cards":[{"count":1,"id":"TC-001"}],"id":"st-01"}"#),
            ("decks/st-01.json", "not json"),
        ] {
            assert!(read_package(&package("1.1.0", &[bad]), "0.2.0").is_err(), "{bad:?}");
        }
    }

    #[test]
    fn releases_are_bound_to_their_game_even_with_matching_versions() {
        let mut cards = community(&package("1.1.0", &[]), "0.2.0").unwrap();
        assert_eq!(cards.manifest.pack_id, PACK_ID);
        for (game, id) in [("onepiece", "other"), ("other", PACK_ID)] {
            let manifest = serde_json::json!({"game":game, "pack_id":id, "pack_version":"0.1.1"});
            assert!(cards.combine(&vec![("manifest.json".into(), manifest.to_string())]).is_err());
        }
        cards.manifest.pack_id = "other".into();
        let manifest = serde_json::json!({"game":"onepiece", "pack_id":"other", "pack_version":"0.1.1"});
        assert!(cards.combine(&vec![("manifest.json".into(), manifest.to_string())]).is_err());
    }

    #[test]
    fn combined_games_get_the_package_decks_and_lose_the_rules_test_decks() {
        let preview_deck = r#"{"cards":[{"count":1,"id":"TC-P01"}],"id":"st-99","name":"Preview starter"}"#;
        let tar = package(
            "1.1.0-beta.1",
            &[
                ("decks/st-01.json", DECK),
                ("decks/st-99.json", preview_deck),
                ("cards/TC-P01.json", r#"{"block":"1","id":"TC-P01","status":"preview"}"#),
            ],
        );
        let cards = community(&tar, "0.2.0").unwrap();
        let rules: Files = vec![
            ("manifest.json".into(), r#"{"game":"onepiece","pack_id":"onepiece-ruleset","pack_version":"0.1.1"}"#.into()),
            ("decks/test-red.json".into(), "{}".into()),
        ];
        let paths = |files: Files| files.into_iter().map(|(p, _)| p).filter(|p| p.starts_with("decks/")).collect::<Vec<_>>();
        // Stable rules leave the preview card out, so the deck that names it is left out too.
        assert_eq!(paths(cards.combine(&rules).unwrap().unwrap()), ["decks/st-01.json"]);
        let mut beta = rules.clone();
        beta.push(("formats/preview-2026-01-01.json".into(), r#"{"allow_preview":true}"#.into()));
        assert_eq!(paths(cards.combine(&beta).unwrap().unwrap()), ["decks/st-01.json", "decks/st-99.json"]);
    }

    /// The formats a ready-made deck is allowed in: the dated, non-beta formats where the engine accepts it
    /// (the same check as the deck picker's greyed rows and a game's start).
    pub(crate) fn deck_formats(combined: &Files, deck: &str) -> Result<Vec<String>, String> {
        let body = combined.iter().find(|(p, _)| *p == format!("decks/{deck}.json")).ok_or("missing deck")?.1.clone();
        let mut legal = Vec::new();
        for (path, text) in combined.iter().filter(|(p, _)| p.starts_with("formats/")) {
            let format: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
            if format["effective_on"].is_null() || format["beta"] == true || format["allow_preview"] == true {
                continue;
            }
            let id = path.trim_start_matches("formats/").trim_end_matches(".json").to_owned();
            let mut one: Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
            one["format"] = id.clone().into();
            let files: Files = combined
                .iter()
                .filter(|(p, _)| !p.starts_with("decks/"))
                .cloned()
                .chain([(format!("decks/{deck}.json"), one.to_string())])
                .collect();
            if tcggym_engine::Game::load(&files).is_ok() {
                legal.push(id);
            }
        }
        Ok(legal)
    }

    /// Check the ready-made decks of a card data working copy against a rules working copy:
    /// `TCGGYM_RULES_DIR` (tcggym-onepiece) and `TCGGYM_CARDS_DIR` (tcggym-onepiece-cards). With
    /// `TCGGYM_CARD_PACKAGE` (a tar from release.py) the cards and decks come from that package instead. The combined
    /// game must load with every deck, and each deck's allowed formats must equal `deck-formats.json`
    /// in the card data folder, so a rotation or ban that changes them is noticed before a release.
    #[test]
    #[ignore = "requires the rules and card data working copies"]
    fn ready_made_decks_with_the_real_rules() {
        use std::path::Path;
        let rules_dir = std::env::var("TCGGYM_RULES_DIR").unwrap();
        let cards_dir = std::env::var("TCGGYM_CARDS_DIR").unwrap();
        let rules: Files = crate::files::read_pack_files(Path::new(&rules_dir))
            .unwrap()
            .into_iter()
            .filter(|(p, _)| !p.starts_with("beta/") && !p.starts_with("dist/"))
            .map(|(p, c)| (p.strip_prefix("test-cards/").map(str::to_owned).unwrap_or(p), c))
            .collect();
        let read = |sub: &str| -> BTreeMap<String, String> {
            let root = Path::new(&cards_dir).join(sub);
            if !root.exists() {
                return BTreeMap::new();
            }
            crate::files::read_pack_files(&root)
                .unwrap()
                .into_iter()
                .map(|(p, c)| (p.rsplit('/').next().unwrap().trim_end_matches(".json").to_owned(), c))
                .collect()
        };
        // The working copy's manifest has no count yet: release.py adds it.
        let (all, decks) = (read("cards"), read("decks"));
        let mut manifest: Value = serde_json::from_str(&std::fs::read_to_string(Path::new(&cards_dir).join("manifest.json")).unwrap()).unwrap();
        manifest["count"] = (all.len() - 1).into();
        let manifest: Manifest = serde_json::from_value(manifest).unwrap();
        let cards = match std::env::var_os("TCGGYM_CARD_PACKAGE") {
            Some(tar) => community(&std::fs::read(tar).unwrap(), "99.0.0").unwrap(),
            None => Cards { label: format!("cards.{}", manifest.version), manifest, sha256: String::new(), cards: all, decks },
        };
        let combined = cards.combine(&rules).unwrap().expect("these rules are too old for the card data");
        let game = tcggym_engine::Game::load(&combined).unwrap_or_else(|e| panic!("the combined game must load with every ready-made deck: {e}"));
        assert!(playable(&combined).is_ok(), "every card must be playable");
        assert_eq!(game.decks.len(), cards.decks.len(), "every ready-made deck reaches the game");
        let expected: BTreeMap<String, Vec<String>> = std::fs::read_to_string(Path::new(&cards_dir).join("deck-formats.json"))
            .map(|t| serde_json::from_str(&t).unwrap())
            .unwrap_or_default();
        let mut wrong = Vec::new();
        for id in cards.decks.keys() {
            let legal = deck_formats(&combined, id).unwrap();
            println!("{id}: {}", if legal.is_empty() { "no format".into() } else { legal.join(", ") });
            if expected.get(id) != Some(&legal) {
                wrong.push(format!("{id}: deck-formats.json says {:?}, the rules say {legal:?}", expected.get(id)));
            }
        }
        assert!(wrong.is_empty(), "update deck-formats.json:\n{}", wrong.join("\n"));
    }
}
