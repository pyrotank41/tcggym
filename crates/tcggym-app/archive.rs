// Shared by the build and the native updater. Nothing from an archive is executed.
use sha2::{Digest, Sha256};
use std::io::Read;

pub const MAX_ARCHIVE: usize = 16 * 1024 * 1024;
pub type Files = Vec<(String, String)>;

// Hash the sorted JSON files after normalizing the test-card paths. This also
// authenticates old copies retained across desktop upgrades and debug fixtures.
pub fn check_contents(files: &Files, expected: &serde_json::Value) -> Result<(), String> {
    let digest = Sha256::digest(serde_json::to_vec(files).map_err(|e| e.to_string())?);
    if expected != &format!("{digest:x}") {
        return Err(format!("Unexpected game contents (SHA-256 {digest:x})."));
    }
    Ok(())
}

pub fn unpack(bytes: &[u8], sha: &str) -> Result<Files, String> {
    if bytes.len() > MAX_ARCHIVE || format!("{:x}", Sha256::digest(bytes)) != sha {
        return Err("The game download did not match its SHA-256.".into());
    }
    let mut files = std::collections::BTreeMap::new();
    let bad = "Invalid game archive.";
    for entry in tar::Archive::new(bytes).entries().map_err(|_| bad)? {
        let entry = entry.map_err(|_| bad)?;
        let kind = entry.header().entry_type();
        if kind.is_dir() || kind.is_pax_global_extensions() {
            continue;
        }
        if !kind.is_file() || entry.size() > 5 * 1024 * 1024 || files.len() >= 4096 {
            return Err(bad.into());
        }
        let path = entry.path().map_err(|_| bad)?;
        let path = path.to_str().ok_or(bad)?;
        if path == "LICENSE" {
            continue;
        }
        let name = path.strip_prefix("test-cards/").unwrap_or(path);
        if !(name == "manifest.json"
            || ["ruleset/", "formats/", "cards/", "decks/"]
                .iter()
                .any(|prefix| name.starts_with(prefix)))
            || !name.ends_with(".json")
            || name.split('/').any(|s| s.is_empty() || s.starts_with('.'))
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_./".contains(&b))
        {
            return Err(bad.into());
        }
        let mut body = String::new();
        let name = name.to_owned();
        entry
            .take(5 * 1024 * 1024 + 1)
            .read_to_string(&mut body)
            .map_err(|_| bad)?;
        if files.insert(name, body).is_some() {
            return Err(bad.into());
        }
    }
    Ok(files.into_iter().collect())
}

pub fn validate(files: &Files, id: &str, version: &str) -> Result<(), String> {
    let game = tcggym_engine::Game::load(files).map_err(|e| e.to_string())?;
    let manifest: serde_json::Value = serde_json::from_str(
        &files
            .iter()
            .find(|(p, _)| p == "manifest.json")
            .ok_or("Missing manifest.")?
            .1,
    )
    .map_err(|e| e.to_string())?;
    if game.manifest.pack_id != id
        || game.manifest.pack_version != version
        || game.manifest.game != "onepiece"
        || !manifest["min_engine"].is_string()
        || game.decks.is_empty()
        || !game.formats.iter().any(|f| f.effective_on.is_some())
    {
        return Err("This game does not match the release.".into());
    }
    Ok(())
}
