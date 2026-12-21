//! Only a signed release description may choose a download. Retain its signature
//! and the exact archive so an offline start can authenticate them again.
#[path = "../../../../crates/tcggym-app/archive.rs"]
mod archive;

use crate::{AppState, Res, with_shell};
use archive::{Files, MAX_ARCHIVE};
#[cfg(test)]
use base64::{Engine, engine::general_purpose::STANDARD};
use minisign_verify::PublicKey;
use semver::Version;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{fs, path::Path};
use tcggym_app::files::read_capped;

pub const ID: &str = tcggym_app::cards::PACK_ID;
/// Only use this signed release feed for the pack it distributes.
pub fn has_feed(pack: &str) -> bool {
    pack == ID
}

const BAD: &str = "Could not verify the game update.";
const UPDATE: &str = "Update TCGgym to get the new game rules.";
const MAX_FEED: usize = 16 * 1024;
const UNAVAILABLE: &str = "This room needs a game version that is unavailable.";

pub(crate) fn pin() -> Value {
    serde_json::from_str(include_str!("../../../../crates/tcggym-app/onepiece.json")).unwrap()
}

#[cfg(test)]
thread_local! {
    /// Tests sign with a throwaway key; production always uses the pinned app update key.
    pub(crate) static TEST_KEY: std::cell::RefCell<Option<PublicKey>> = const { std::cell::RefCell::new(None) };
}

pub(crate) fn key() -> Res<PublicKey> {
    #[cfg(test)]
    if let Some(k) = TEST_KEY.with(|k| k.borrow().clone()) {
        return Ok(k);
    }
    tcggym_app::cards::pinned_key().map_err(|_| BAD.into())
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Release {
    id: String,
    version: String,
    min_engine: String,
    url: String,
    sha256: String,
    notes: String,
}

pub(crate) fn stable(raw: &str) -> Res<Version> {
    tcggym_app::cards::stable(raw).map_err(|_| BAD.into())
}

/// A rules version: stable (`0.1.2`) or a beta of the next one (`0.1.2-beta.1`).
/// Semver orders a beta before its stable release, so the official version supersedes it.
pub(crate) fn rules_version(raw: &str) -> Res<Version> {
    tcggym_app::cards::track_version(raw).map_err(|_| BAD.into())
}

/// The installed game version string (`0.1.2-beta.1+cards.4`) names a beta of the rules.
pub fn is_beta(pack_version: &str) -> bool {
    Version::parse(pack_version).is_ok_and(|v| !v.pre.is_empty())
}

const CHANNEL: &str = "rules-channel.json";

/// "Preview cards (beta)": off unless the player turned it on. Stored beside the releases so the first
/// catalog of a session already follows it.
pub fn beta_enabled(data: &Path) -> bool {
    read_capped(&data.join(CHANNEL), 64)
        .ok()
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        .is_some_and(|v| v["beta"] == true)
}

pub fn set_beta(data: &Path, on: bool) -> Res<()> {
    let path = data.join(CHANNEL);
    if !on {
        return match fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        };
    }
    fs::create_dir_all(data).map_err(|e| e.to_string())?;
    let mut temp = tempfile::NamedTempFile::new_in(data).map_err(|e| e.to_string())?;
    std::io::Write::write_all(&mut temp, br#"{"beta":true}"#).map_err(|e| e.to_string())?;
    temp.persist(path).map_err(|e| e.error.to_string())?;
    Ok(())
}

/// Every installed version stays available for saves, replays and rooms. New games follow the
/// channel: stable versions only, or (beta on) the highest version of either track.
pub fn allowed(version: &Version, beta: bool) -> bool {
    beta || version.pre.is_empty()
}

pub(crate) fn authenticate<T: serde::de::DeserializeOwned>(bytes: &[u8], public: &PublicKey) -> Res<T> {
    tcggym_app::cards::authenticate(bytes, public).map_err(|_| BAD.into())
}

fn verify(bytes: &[u8], public: &PublicKey) -> Res<Release> {
    let release: Release = authenticate(bytes, public)?;
    rules_version(&release.version)?;
    if release.id != ID
        || release.notes.trim().is_empty()
        || release.notes.chars().count() > 160
        || release.notes.chars().any(char::is_control)
        || !release.url.starts_with("https://")
        || release.sha256.len() != 64
        || !release.sha256.bytes().all(|c| c.is_ascii_hexdigit())
    {
        return Err(BAD.into());
    }
    if stable(&release.min_engine)? > stable(env!("CARGO_PKG_VERSION"))? {
        return Err(UPDATE.into());
    }
    Ok(release)
}

fn checked(release: &Release, bytes: &[u8]) -> Res<Files> {
    let files = archive::unpack(bytes, &release.sha256)?;
    archive::validate(&files, ID, &release.version).map_err(|e| {
        if e.contains("Update TCGgym") {
            UPDATE.to_string()
        } else {
            e
        }
    })?;
    Ok(files)
}

fn install(data: &Path, feed: &[u8], bytes: &[u8], public: &PublicKey) -> Res<Files> {
    let release = verify(feed, public)?;
    let files = checked(&release, bytes)?;
    let root = data.join("game-releases");
    let io = |e: std::io::Error| e.to_string();
    fs::create_dir_all(&root).map_err(io)?;
    if !fs::symlink_metadata(&root).map_err(io)?.is_dir() {
        return Err(BAD.into());
    }
    let temp = tempfile::tempdir_in(&root).map_err(io)?;
    fs::write(temp.path().join("signed.json"), feed).map_err(io)?;
    fs::write(temp.path().join("game.tar"), bytes).map_err(io)?;
    // Never replace a version that a saved game might need.
    fs::rename(temp.path(), root.join(&release.version)).map_err(io)?;
    Ok(files)
}

fn read_release(path: &Path, public: &PublicKey) -> Res<Release> {
    if !fs::symlink_metadata(path).is_ok_and(|m| m.is_dir()) {
        return Err(BAD.into());
    }
    let release = verify(
        &read_capped(&path.join("signed.json"), MAX_FEED as u64)?,
        public,
    )?;
    if path.file_name().and_then(|v| v.to_str()) != Some(&release.version) {
        return Err(BAD.into());
    }
    Ok(release)
}

fn read_version(path: &Path, public: &PublicKey) -> Res<(Version, Files)> {
    let release = read_release(path, public)?;
    let tar = read_capped(&path.join("game.tar"), MAX_ARCHIVE as u64)?;
    Ok((rules_version(&release.version)?, checked(&release, &tar)?))
}

fn installed(data: &Path, public: &PublicKey) -> Vec<(Version, Files)> {
    let mut versions: Vec<_> = fs::read_dir(data.join("game-releases"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| read_version(&e.path(), public).ok())
        .collect();
    versions.sort_by(|a, b| a.0.cmp(&b.0));
    versions
}

// App upgrades may replace the embedded release. Keep a copy identified by
// its build-time contents digest, independent of any network release.
#[cfg(test)]
fn keep_bundled(root: &Path, version: &str, files: &Files) -> std::io::Result<()> {
    fs::create_dir_all(root)?;
    if !fs::symlink_metadata(root)?.is_dir() {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    let path = root.join(format!("{version}.json"));
    if !path.exists() {
        let mut temp = tempfile::NamedTempFile::new_in(root)?;
        serde_json::to_writer(&mut temp, files)?;
        temp.persist_noclobber(path)?;
    }
    Ok(())
}

fn previous_bundle(path: &Path, version: &str, digest: &Value) -> Res<(Version, Files)> {
    let bytes = read_capped(path, (MAX_ARCHIVE * 2) as u64)?;
    let files = serde_json::from_slice(&bytes).map_err(|_| BAD)?;
    archive::check_contents(&files, digest)?;
    archive::validate(&files, ID, version)?;
    Ok((stable(version)?, files))
}

// A previous desktop cached its original game as normalized JSON. Authenticate
// that copy by its pinned digest, including the last bundled version itself.
fn disk_rules(data: &Path) -> Vec<(Version, Files)> {
    let mut releases = key().map(|public| installed(data, &public)).unwrap_or_default();
    let config = pin();
    for (version, digest) in config["bundled_sha256"].as_object().unwrap() {
        if !releases.iter().any(|(v, _)| v.to_string() == *version) {
            let path = data.join("bundled-games").join(format!("{version}.json"));
            if let Ok(old) = previous_bundle(&path, version, digest) {
                releases.push(old);
            }
        }
    }
    releases.sort_by(|a, b| a.0.cmp(&b.0));
    releases
}

pub fn all_rules(data: &Path) -> Vec<(Version, Files)> {
    let rules = disk_rules(data);
    #[cfg(test)]
    let rules = {
        let mut rules = rules;
        // Old desktop tests simulate upgrading a build with a bundled pack.
        let v = stable(pin()["version"].as_str().unwrap()).unwrap();
        if !removed(data) && !data.join("game-releases").join(v.to_string()).exists() {
            if !rules.iter().any(|(version, _)| *version == v) {
                rules.push((v, crate::hub::public_files(&tcggym_app::dto::PackSource::Onepiece).unwrap()));
                rules.sort_by(|a,b| a.0.cmp(&b.0));
            }
        }
        rules
    };
    rules
}

// Keep versioned files for historical saves. A tombstone also prevents a
// partial first download from looking installed after a restart.
const REMOVED: &str = "onepiece-ruleset.removed";
static CHANGES: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
pub(crate) fn removed(data: &Path) -> bool {
    data.join(REMOVED).try_exists().unwrap_or(true)
}

fn status(data: &Path) -> &'static str {
    if removed(data) { return "absent"; }
    if disk_rules(data).iter().any(|(v, _)| allowed(v, beta_enabled(data))) {
        return "installed";
    }
    if ["game-releases", "bundled-games", crate::card_data::ROOT].iter()
        .any(|d| data.join(d).read_dir().is_ok_and(|mut entries| entries.next().is_some())) {
        return "restore";
    }
    "absent"
}

#[tauri::command]
pub async fn game_install_status(s: tauri::State<'_, AppState>) -> Res<&'static str> {
    let data = with_shell(&s, |shell| Ok(shell.data.clone()))?;
    Ok(status(&data))
}

fn mark_removed(data: &Path) -> Res<()> {
    fs::create_dir_all(data).map_err(|e| e.to_string())?;
    if !removed(data) {
        fs::File::create_new(data.join(REMOVED)).map_err(|e| e.to_string())?;
    }
    Ok(())
}

async fn prepare(data: &Path, web: &impl Get) -> Res<()> {
    let public = key()?;
    let signed = include_bytes!("../../../../crates/tcggym-app/bundled-rules-feed.json");
    let release = verify(signed, &public)?;
    let config = pin();
    if release.version != config["version"] || release.sha256 != config["sha256"] || release.url != config["url"] {
        return Err(BAD.into());
    }
    if !disk_rules(data).iter().any(|(v, _)| v.to_string() == release.version) {
        let tar = web.get(&release.url, MAX_ARCHIVE).await
            .map_err(|_| "Couldn’t download the game. Check your connection and try again.")?;
        checked(&release, &tar)?;
        // Keep a damaged copy out of the active path without discarding it.
        let root = data.join("game-releases");
        let path = root.join(&release.version);
        if path.exists() && fs::symlink_metadata(&root).is_ok_and(|m| m.is_dir()) {
            let backup = tempfile::Builder::new().prefix("damaged-").tempdir_in(&root).map_err(|e| e.to_string())?;
            fs::rename(&path, backup.path().join("original")).map_err(|e| e.to_string())?;
            let _ = backup.keep();
        }
        install(data, signed, &tar, &public)?;
    }
    // Never publish a fresh game containing only the example cards.
    if !has_playable_cards(data, &public)? {
        crate::card_data::fetch_channel(data, None, beta_enabled(data), web).await
            .map_err(|_| "Couldn’t install the card list. Check your connection and try again.")?;
        if !has_playable_cards(data, &public)? {
            return Err("No compatible card list is available. Check for a TCGgym update.".into());
        }
    }
    Ok(())
}

fn has_playable_cards(data: &Path, public: &PublicKey) -> Res<bool> {
    let beta = beta_enabled(data);
    let Some((_, rules)) = disk_rules(data).into_iter().rev().find(|(v, _)| allowed(v, beta)) else {
        return Ok(false);
    };
    for cards in crate::card_data::installed(data, public) {
        if cards.version().is_ok_and(|v| allowed(&v, beta)) {
            if let Some(files) = cards.combine(&rules)? {
                tcggym_app::cards::playable(&files)?;
                return Ok(true);
            }
        }
    }
    Ok(false)
}

#[tauri::command]
pub async fn install_game(s: tauri::State<'_, AppState>) -> Res<()> {
    let _change = CHANGES.lock().await;
    let data = with_shell(&s, |shell| Ok(shell.data.clone()))?;
    add_to_library(&data, &Web).await
}

async fn add_to_library(data: &Path, web: &impl Get) -> Res<()> {
    if status(data) == "installed" { return Ok(()); }
    mark_removed(data)?;
    prepare(data, web).await?;
    fs::remove_file(data.join(REMOVED)).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn remove_game(s: tauri::State<'_, AppState>, rooms: tauri::State<'_, crate::online::Rooms>) -> Res<()> {
    let _change = CHANGES.lock().await;
    if rooms.in_room().await { return Err("Leave your online session before removing a game.".into()); }
    with_shell(&s, remove_from_library)
}

fn remove_from_library(shell: &mut crate::DesktopApp) -> Res<()> {
    if shell.hub.has_live_game() || shell.app.has_live_game() {
        return Err("Finish your game before removing it.".into());
    }
    mark_removed(&shell.data)?;
    shell.app.unload_pack(ID);
    shell.hub.unload_pack(ID);
    shell.pending_release = false;
    shell.card_images = None;
    Ok(())
}

/// Where feeds and archives come from: the web, or a fixed set of answers in tests.
pub(crate) trait Get {
    async fn get(&self, url: &str, max: usize) -> Res<Vec<u8>>;
}

pub(crate) struct Web;
impl Get for Web {
    async fn get(&self, url: &str, max: usize) -> Res<Vec<u8>> {
        download(url, max).await
    }
}

async fn download(url: &str, max: usize) -> Res<Vec<u8>> {
    if !url.starts_with("https://") {
        return Err(UNAVAILABLE.into());
    }
    let mut response = crate::art::build_client()?
        .get(url)
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|_| UNAVAILABLE)?;
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| UNAVAILABLE)? {
        if bytes.len() + chunk.len() > max {
            return Err(BAD.into());
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

/// Pick the newest release a feed offers. The stable feed may only name stable versions and the beta
/// feed only betas: a signed description cannot move a player onto the other track.
fn newer(data: &Path, public: &PublicKey, offers: Vec<(Vec<u8>, bool)>) -> Res<Option<(Vec<u8>, Release)>> {
    let baseline = stable(pin()["version"].as_str().ok_or(BAD)?)?;
    let have = installed(data, public);
    let mut best: Option<(Version, Vec<u8>, Release)> = None;
    for (signed, beta) in offers {
        let release = verify(&signed, public)?;
        let version = rules_version(&release.version)?;
        if version.pre.is_empty() == beta {
            return Err(BAD.into());
        }
        if version <= baseline || have.iter().any(|(v, _)| *v == version) {
            continue;
        }
        // A beta older than the newest installed stable release would only go backwards.
        if have.iter().any(|(v, _)| v.pre.is_empty() && *v >= version) {
            continue;
        }
        if best.as_ref().is_none_or(|(b, _, _)| version > *b) {
            best = Some((version, signed, release));
        }
    }
    Ok(best.map(|(_, signed, release)| (signed, release)))
}

// An explicit room join may request an older version. Never accept a URL from a room.
pub async fn fetch(data: &Path, requested: Option<&str>) -> Res<Option<String>> {
    fetch_channel(data, requested, beta_enabled(data), &Web).await
}

pub(crate) async fn fetch_channel(data: &Path, requested: Option<&str>, beta: bool, web: &impl Get) -> Res<Option<String>> {
    let config = pin();
    let feed = config["feed"].as_str().ok_or(BAD)?;
    if !feed.starts_with("https://") {
        return Err(UNAVAILABLE.into());
    }
    let public = key()?;
    let (signed, release) = if let Some(v) = requested {
        // A room may name a beta version even for a player on stable: it is kept for that room only.
        let url = format!(
            "{}/releases/download/v{}/onepiece.json",
            config["repo"].as_str().ok_or(BAD)?,
            rules_version(v)?
        );
        let signed = web.get(&url, MAX_FEED).await?;
        let release = verify(&signed, &public)?;
        if v != release.version {
            return Err(BAD.into());
        }
        (signed, release)
    } else {
        let mut offers = vec![(web.get(feed, MAX_FEED).await?, false)];
        if beta {
            let beta_feed = config["beta_feed"].as_str().ok_or(UNAVAILABLE)?;
            if !beta_feed.starts_with("https://") {
                return Err(UNAVAILABLE.into());
            }
            // An unreachable beta feed leaves the stable result usable.
            if let Ok(bytes) = web.get(beta_feed, MAX_FEED).await {
                offers.push((bytes, true));
            }
        }
        match newer(data, &public, offers)? {
            Some(found) => found,
            None => return Ok(None),
        }
    };
    let bytes = web.get(&release.url, MAX_ARCHIVE).await?;
    install(data, &signed, &bytes, &public)?;
    let track = if is_beta(&release.version) { " (Preview cards beta)" } else { "" };
    Ok(Some(format!(
        "New game rules {}{track} · {}",
        release.version, release.notes
    )))
}

/// Room and replay messages name a beta version as such.
pub fn describe(pack_version: &str) -> String {
    if is_beta(pack_version) {
        format!("{pack_version} (Preview cards beta)")
    } else {
        pack_version.to_owned()
    }
}

/// Background or manual check: rules, then the public card list (both install now and apply when idle), then
/// whether newer card pictures exist for a signed-in player.
#[tauri::command]
pub async fn check_game_updates(
    s: tauri::State<'_, AppState>,
    accounts: tauri::State<'_, crate::accounts::Accounts>,
    structured: Option<bool>,
) -> Res<Value> {
    let data = with_shell(&s, |shell| Ok(shell.data.clone()))?;
    let _change = CHANGES.lock().await;
    if status(&data) != "installed" { return Ok(Value::Null); }
    let rules = check_rules(&s).await;
    let cards = crate::card_data::check(&s).await;
    let pictures = crate::card_pictures::check(&data, &accounts).await;
    // Only the verified picture manifest can offer a download. Release notes are display text.
    let pictures = match pictures {
        Ok(Some((installed, version))) if structured == Some(true) => {
            let notice = check_summary([rules, cards, Ok(None)]).ok().flatten();
            return Ok(serde_json::json!({
                "notice": notice,
                "pictures": { "packId": ID, "installed": installed, "version": version },
            }));
        }
        Ok(Some((_, version))) => Ok(Some(format!("Card pictures {version} available in Game settings"))),
        Ok(None) => Ok(None),
        Err(message) if message.starts_with("Update TCGgym") => Ok(Some(message)),
        Err(e) => Err(e),
    };
    Ok(serde_json::json!(check_summary([rules, cards, pictures])?))
}

// One unreachable feed must neither hide another feed's release nor imply that everything is current.
fn check_summary(results: [Res<Option<String>>; 3]) -> Res<Option<String>> {
    let failed = results.iter().any(Result::is_err);
    let mut notes: Vec<_> = results.into_iter().flatten().flatten().collect();
    if notes.is_empty() && failed {
        return Err("Could not check for updates. Try again later.".into());
    }
    // Keep installed updates first, even if another feed needs a newer app.
    notes.sort_by_key(|note| !note.starts_with("New "));
    Ok((!notes.is_empty()).then(|| notes.join(" · ")))
}

// Only the tag comes from the verified asset URL. Never open a redirect,
// release description, user-entered URL or an asset in a different repository.
fn release_page(config: &Value, asset: &str) -> Option<String> {
    let repo = config["repo"].as_str()?;
    let (tag, file) = asset.strip_prefix(&format!("{repo}/releases/download/"))?.split_once('/')?;
    if file.is_empty() || file.contains('/') || !release_tag(tag) { return None; }
    Some(format!("{repo}/releases/tag/{tag}"))
}

fn release_tag(tag: &str) -> bool {
    !tag.is_empty() && tag.len() <= 100 && tag.starts_with(|c: char| c.is_ascii_alphanumeric())
        && tag.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
}

pub fn pinned_release_page(url: &str) -> bool {
    [pin(), tcggym_app::cards::pin()].iter().any(|config| {
        config["repo"].as_str().and_then(|repo| url.strip_prefix(&format!("{repo}/releases/tag/")))
            .is_some_and(release_tag)
    })
}

fn installed_pages(data: &Path, version: &str, public: &PublicKey) -> Value {
    use tcggym_app::cards;
    let (rules, cards_version) = version.split_once('+').unwrap_or((version, ""));
    let rules_page = rules_version(rules).ok().and_then(|_| {
        read_release(&data.join("game-releases").join(rules), public).ok()
            .or_else(|| verify(include_bytes!("../../../../crates/tcggym-app/bundled-rules-feed.json"), public).ok())
            .filter(|r| r.version == rules)
            .and_then(|r| release_page(&pin(), &r.url))
    });
    let cards_page = cards_version.strip_prefix("cards.").and_then(|v| {
        cards::track_version(v).ok()?;
        let feed = read_capped(&data.join(crate::card_data::ROOT).join(v).join("signed.json"), cards::MAX_FEED as u64).ok()?;
        let item = cards::verify(&feed, public, env!("CARGO_PKG_VERSION")).ok()?;
        if item.version != v { return None; }
        release_page(&cards::pin(), &item.url)
    });
    serde_json::json!({"rules": rules_page, "cards": cards_page})
}

#[tauri::command]
pub fn release_pages(s: tauri::State<'_, AppState>, pack: String, version: String) -> Res<Value> {
    if !has_feed(&pack) { return Ok(Value::Null); }
    let data = with_shell(&s, |shell| Ok(shell.data.clone()))?;
    Ok(installed_pages(&data, &version, &key()?))
}

#[test]
fn notes_use_the_signed_asset_tag_and_pinned_repository_only() {
    let config = pin();
    let repo = config["repo"].as_str().unwrap();
    let data = tempfile::tempdir().unwrap();
    let pages = installed_pages(data.path(), "0.1.1+community.1", &key().unwrap());
    assert_eq!(pages["rules"], format!("{repo}/releases/tag/v0.1.1"));
    assert!(pages["cards"].is_null());
    assert!(installed_pages(data.path(), "9.9.9", &key().unwrap())["rules"].is_null());
    let target = format!("{repo}/releases/tag/v0.1.2-beta.1");
    assert!(pinned_release_page(&target));
    assert_eq!(release_page(&config, &format!("{repo}/releases/download/v0.1.2-beta.1/game.tar")), Some(target));
    for tag in ["..", "%2f", "v1?x", "other/x", "v1#x", ""] {
        assert!(!pinned_release_page(&format!("{repo}/releases/tag/{tag}")));
        assert!(release_page(&config, &format!("{repo}/releases/download/{tag}/game.tar")).is_none());
    }
    assert!(release_page(&config, "https://example.org/releases/download/v1/game.tar").is_none());

    let (public, dir) = crate::card_data::tests::installed_sample(data.path(), "1.1.0");
    let cards = installed_pages(data.path(), "0.1.1+cards.1.1.0", &public);
    assert_eq!(cards["cards"], format!("{}/releases/tag/v1.1.0", crate::card_data::tests::repo()));
    fs::write(dir.join("signed.json"), b"unsigned").unwrap();
    assert!(installed_pages(data.path(), "0.1.1+cards.1.1.0", &public)["cards"].is_null());
    TEST_KEY.with(|k| *k.borrow_mut() = None);
}

// Read only signed metadata. Opening settings must never install a beta or change channels.
fn beta_release(data: &Path, public: &PublicKey, feed: Option<&[u8]>) -> Option<Release> {
    let baseline = stable(pin()["version"].as_str()?).ok()?;
    let cached = fs::read_dir(data.join("game-releases")).into_iter().flatten().flatten()
        .filter_map(|entry| read_release(&entry.path(), public).ok());
    let current = feed.and_then(|bytes| verify(bytes, public).ok()).filter(|r| is_beta(&r.version));
    // A stable release supersedes older betas, including ones retained for replays.
    let (version, notes) = cached.chain(current)
        .filter_map(|r| Some((rules_version(&r.version).ok()?, r)))
        .max_by(|a, b| a.0.cmp(&b.0))?;
    (version > baseline && !version.pre.is_empty()).then_some(notes)
}

#[tauri::command]
pub async fn beta_description(s: tauri::State<'_, AppState>, pack: String, online: bool) -> Res<Option<Value>> {
    if !has_feed(&pack) {
        return Ok(None);
    }
    let data = with_shell(&s, |shell| Ok(shell.data.clone()))?;
    let config = pin();
    let feed = match config["beta_feed"].as_str() {
        Some(url) if online => Web.get(url, MAX_FEED).await.ok(),
        _ => None,
    };
    Ok(beta_release(&data, &key()?, feed.as_deref()).map(|r| serde_json::json!({
        "notes": r.notes, "url": release_page(&config, &r.url)
    })))
}

/// Read or change "Preview cards (beta)". A change never touches an open match or room: it applies at the next
/// game. Turning it off returns new games to the latest stable rules; beta versions stay for old saves and replays.
#[tauri::command]
pub async fn rules_channel(
    s: tauri::State<'_, AppState>,
    rooms: tauri::State<'_, crate::online::Rooms>,
    beta: Option<bool>,
) -> Res<Value> {
    let in_room = rooms.in_room().await;
    with_shell(&s, |shell| apply_channel(shell, beta, in_room))
}

pub(crate) fn apply_channel(shell: &mut crate::DesktopApp, beta: Option<bool>, in_room: bool) -> Res<Value> {
    if let Some(on) = beta {
        if on != beta_enabled(&shell.data) {
            set_beta(&shell.data, on)?;
            if in_room || shell.hub.has_live_game() || shell.app.has_live_game() {
                shell.pending_release = true;
            } else {
                shell.install(&tcggym_app::dto::PackSource::Onepiece)?;
            }
        }
    }
    let version = shell.app.pack_info(ID).map(|p| p.pack_version).ok();
    Ok(serde_json::json!({
        "beta": beta_enabled(&shell.data),
        "waiting": shell.pending_release,
        "version": version,
    }))
}

/// Pre-filled report for a preview card that plays wrong: no account or server, just the public issue form.
pub fn report_url(card: &str, version: &str) -> Res<String> {
    let repo = pin()["repo"].as_str().ok_or(BAD)?.to_owned();
    let card_ok = !card.is_empty() && card.len() <= 32 && card.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    let version_ok = Version::parse(version).is_ok() && version.len() <= 64;
    if !repo.starts_with("https://github.com/") || !card_ok || !version_ok {
        return Err("Could not prepare the report.".into());
    }
    let title = format!("Preview card {card} plays wrong");
    let body = format!(
        "Card: {card}\nGame version: {version}\n\nWhat happened:\n\nWhat the card should do:\n"
    );
    let enc = |t: &str| t.bytes().map(|b| match b {
        b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => (b as char).to_string(),
        _ => format!("%{b:02X}"),
    }).collect::<String>();
    Ok(format!("{repo}/issues/new?title={}&body={}&labels=preview-card", enc(&title), enc(&body)))
}

#[tauri::command]
pub fn report_preview_card(card: String, version: String) -> Res<()> {
    let url = report_url(&card, &version)?;
    #[cfg(target_os = "macos")]
    let mut command = std::process::Command::new("open");
    #[cfg(target_os = "windows")]
    let mut command = std::process::Command::new("explorer");
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let mut command = std::process::Command::new("xdg-open");
    command.arg(url).spawn().map(|_| ()).map_err(|_| "Could not open the browser.".into())
}

async fn check_rules(s: &AppState) -> Res<Option<String>> {
    let data = with_shell(s, |shell| Ok(shell.data.clone()))?;
    match fetch(&data, None).await {
        Err(e) if e == UPDATE => Ok(Some(e)),
        Err(e) => Err(e),
        Ok(Some(notice)) => {
            with_shell(s, |shell| {
                shell.pending_release = true;
                Ok(())
            })?;
            Ok(Some(notice))
        }
        Ok(None) => Ok(None),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use blake2::{Blake2b512, Digest};
    use ring::signature::{Ed25519KeyPair, KeyPair};
    use serde_json::json;
    use tcggym_app::dto::{PackSource, ReplaySource};

    #[test]
    fn feed_failures_do_not_mask_installed_updates_or_report_current() {
        assert_eq!(check_summary([Ok(None), Ok(None), Ok(None)]).unwrap(), None);
        assert!(check_summary([Ok(None), Err("offline".into()), Ok(None)]).is_err());
        let cards = "New card list 1.1.0";
        let result = check_summary([Ok(Some(UPDATE.into())), Ok(Some(cards.into())), Err("offline".into())]);
        assert_eq!(result.unwrap(), Some(format!("{cards} · {UPDATE}")));
    }

    fn signed(minimum: &str) -> (PublicKey, Vec<u8>, Vec<u8>) {
        let mut tar = tar::Builder::new(Vec::new());
        for &(name, body) in tcggym_app::ONEPIECE_FILES {
            let mut text = body.to_string();
            if name == "manifest.json" {
                let mut m: Value = serde_json::from_str(body).unwrap();
                m["pack_version"] = "0.2.0".into();
                m["min_engine"] = minimum.into();
                text = m.to_string();
            }
            let mut header = tar::Header::new_gnu();
            header.set_size(text.len() as u64);
            tar.append_data(&mut header, name, text.as_bytes()).unwrap();
        }
        let bytes = tar.into_inner().unwrap();
        let payload = serde_json::to_string(&Release {
            id: ID.into(),
            version: "0.2.0".into(),
            min_engine: minimum.into(),
            url: "https://example.invalid/game.tar".into(),
            notes: "Updated bans".into(),
            sha256: format!("{:x}", sha2::Sha256::digest(&bytes)),
        })
        .unwrap();
        let (public,feed) = sign_payload(payload);
        (public,feed,bytes)
    }

    pub(crate) fn sign_payload(payload: String) -> (PublicKey,Vec<u8>) {
        // An ephemeral test key, with the same prehashed Minisign envelope as Tauri.
        let mut seed = [0; 32];
        getrandom::fill(&mut seed).unwrap();
        let pair = Ed25519KeyPair::from_seed_unchecked(&seed).unwrap();
        let public = PublicKey::from_base64(
            &STANDARD.encode([&b"Ed12345678"[..], pair.public_key().as_ref()].concat()),
        )
        .unwrap();
        let file = pair.sign(&Blake2b512::digest(payload.as_bytes()));
        let first = STANDARD.encode([&b"ED12345678"[..], file.as_ref()].concat());
        let comment = "version:0.2.0";
        let global = STANDARD.encode(
            pair.sign(&[file.as_ref(), comment.as_bytes()].concat())
                .as_ref(),
        );
        let signature = STANDARD.encode(format!(
            "untrusted comment: test\n{first}\ntrusted comment: {comment}\n{global}\n"
        ));
        (
            public,
            json!({"payload":payload,"signature":signature})
                .to_string()
                .into_bytes(),
        )
    }

    /// A beta archive: the included game plus a Preview format and a made-up preview card (TC-P01, a copy of TC-R01).
    pub(crate) fn beta_files(version: &str) -> Vec<(String, String)> {
        let mut files: Vec<(String, String)> = tcggym_app::ONEPIECE_FILES.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
        let mut extra = Vec::new();
        for (name, text) in &mut files {
            if name == "manifest.json" {
                let mut m: Value = serde_json::from_str(text).unwrap();
                m["pack_version"] = version.into();
                m["min_engine"] = "0.2.0".into();
                *text = m.to_string();
            } else if name.ends_with("/TC-R01.json") {
                let mut c: Value = serde_json::from_str(text).unwrap();
                c["id"] = "TC-P01".into();
                c["name"] = "Preview Dockhand".into();
                c["status"] = "preview".into();
                extra.push((name.replace("TC-R01", "TC-P01"), c.to_string()));
            } else if name == "formats/standard-2026-11-27.json" {
                let mut f: Value = serde_json::from_str(text).unwrap();
                f["id"] = "preview-2026-11-27".into();
                f["name"] = "Preview".into();
                f["allow_preview"] = true.into();
                extra.push(("formats/preview-2026-11-27.json".into(), f.to_string()));
            }
        }
        files.extend(extra);
        files
    }

    pub(crate) fn tar_of(files: &[(String, String)]) -> Vec<u8> {
        let mut tar = tar::Builder::new(Vec::new());
        for (name, text) in files {
            let mut header = tar::Header::new_gnu();
            header.set_size(text.len() as u64);
            tar.append_data(&mut header, name, text.as_bytes()).unwrap();
        }
        tar.into_inner().unwrap()
    }

    /// One throwaway key for several releases (the Tauri prehashed Minisign envelope).
    pub(crate) struct TestSigner(Ed25519KeyPair);
    impl TestSigner {
        pub(crate) fn new() -> Self {
            let mut seed = [0; 32];
            getrandom::fill(&mut seed).unwrap();
            Self(Ed25519KeyPair::from_seed_unchecked(&seed).unwrap())
        }
        pub(crate) fn public(&self) -> PublicKey {
            PublicKey::from_base64(&STANDARD.encode([&b"Ed12345678"[..], self.0.public_key().as_ref()].concat())).unwrap()
        }
        pub(crate) fn sign(&self, payload: &str) -> Vec<u8> {
            let file = self.0.sign(&Blake2b512::digest(payload.as_bytes()));
            let first = STANDARD.encode([&b"ED12345678"[..], file.as_ref()].concat());
            let comment = "version:test";
            let global = STANDARD.encode(self.0.sign(&[file.as_ref(), comment.as_bytes()].concat()).as_ref());
            let signature = STANDARD.encode(format!("untrusted comment: test\n{first}\ntrusted comment: {comment}\n{global}\n"));
            json!({"payload": payload, "signature": signature}).to_string().into_bytes()
        }
        pub(crate) fn rules_release(&self, version: &str, tar: &[u8]) -> Vec<u8> {
            self.release(version, tar)
        }
        fn release(&self, version: &str, tar: &[u8]) -> Vec<u8> {
            self.sign(&serde_json::to_string(&Release {
                id: ID.into(),
                version: version.into(),
                min_engine: "0.2.0".into(),
                url: "https://example.invalid/game.tar".into(),
                notes: "Preview cards".into(),
                sha256: format!("{:x}", sha2::Sha256::digest(tar)),
            }).unwrap())
        }
    }

    #[test]
    fn beta_description_uses_verified_notes_without_installing_or_enabling_rules() {
        let data = tempfile::tempdir().unwrap();
        let signer = TestSigner::new();
        let public = signer.public();
        let notes = |feed: Option<&[u8]>| beta_release(data.path(), &public, feed).map(|r| r.notes);
        let beta = signer.release("0.1.2-beta.1", b"rules");
        assert_eq!(notes(Some(&beta)).as_deref(), Some("Preview cards"));
        assert!(!beta_enabled(data.path()) && !data.path().join("game-releases").exists());
        assert_eq!(notes(Some(&signer.release("0.1.2", b"rules"))), None);
        let altered = String::from_utf8(beta.clone()).unwrap().replace("Preview cards", "Other notes");
        assert_eq!(notes(Some(altered.as_bytes())), None);
        let cache = data.path().join("game-releases/0.1.2-beta.1");
        fs::create_dir_all(&cache).unwrap();
        fs::write(cache.join("signed.json"), beta).unwrap();
        assert_eq!(notes(None).as_deref(), Some("Preview cards"));
        let stable = data.path().join("game-releases/0.1.2");
        fs::create_dir_all(&stable).unwrap();
        fs::write(stable.join("signed.json"), signer.release("0.1.2", b"rules")).unwrap();
        assert_eq!(notes(None), None);
    }

    #[test]
    fn beta_versions_and_feeds_are_checked() {
        for good in ["0.1.2", "0.1.2-beta.1", "0.1.2-beta.12"] {
            rules_version(good).unwrap();
        }
        for bad in ["0.1.2-rc.1", "0.1.2-beta", "0.1.2-beta.01", "0.1.2-beta.x", "0.1.2+cards.1", "0.1.2-beta.1+x"] {
            assert!(rules_version(bad).is_err(), "{bad}");
        }
        assert!(stable("0.1.2-beta.1").is_err());
        assert!(rules_version("0.1.2-beta.3").unwrap() < rules_version("0.1.2").unwrap());
        assert!(is_beta("0.1.2-beta.1+cards.4") && !is_beta("0.1.2+cards.4"));
        let d = tempfile::tempdir().unwrap();
        let signer = TestSigner::new();
        let public = signer.public();
        let tar = tar_of(&beta_files("0.1.2-beta.1"));
        let beta = signer.release("0.1.2-beta.1", &tar);
        let stable_feed = signer.release("0.1.2", &tar_of(&beta_files("0.1.2")));
        // Each feed carries only its own track.
        assert_eq!(newer(d.path(), &public, vec![(beta.clone(), false)]).err().unwrap(), BAD);
        assert_eq!(newer(d.path(), &public, vec![(stable_feed.clone(), true)]).err().unwrap(), BAD);
        let (_, found) = newer(d.path(), &public, vec![(beta.clone(), true)]).unwrap().unwrap();
        assert_eq!(found.version, "0.1.2-beta.1");
        // The official release supersedes its beta when both are offered.
        let (_, found) = newer(d.path(), &public, vec![(stable_feed, false), (beta.clone(), true)]).unwrap().unwrap();
        assert_eq!(found.version, "0.1.2");
        // Same signature checks as stable: another key, an altered payload or archive are refused.
        assert_eq!(newer(d.path(), &TestSigner::new().public(), vec![(beta.clone(), true)]).err().unwrap(), BAD);
        let altered = String::from_utf8(beta.clone()).unwrap().replace("Preview cards", "Other notes");
        assert_eq!(install(d.path(), altered.as_bytes(), &tar, &public).unwrap_err(), BAD);
        let mut bad_tar = tar.clone();
        bad_tar[0] ^= 1;
        assert!(install(d.path(), &beta, &bad_tar, &public).unwrap_err().contains("SHA-256"));
        install(d.path(), &beta, &tar, &public).unwrap();
        assert_eq!(installed(d.path(), &public)[0].0.to_string(), "0.1.2-beta.1");
        assert!(newer(d.path(), &public, vec![(beta, true)]).unwrap().is_none());
        // An engine too old for the beta is refused before anything is stored.
        let old = signer.sign(&serde_json::to_string(&Release {
            id: ID.into(), version: "0.1.3-beta.1".into(), min_engine: "900.0.0".into(),
            url: "https://example.invalid/game.tar".into(), notes: "Preview cards".into(), sha256: "0".repeat(64),
        }).unwrap());
        assert_eq!(newer(d.path(), &public, vec![(old, true)]).err().unwrap(), UPDATE);
    }

    fn preview_deck(files: &[(String, String)]) -> Value {
        let red: Value = serde_json::from_str(&files.iter().find(|(p, _)| p.ends_with("decks/test-red.json")).unwrap().1).unwrap();
        let cards: Vec<Value> = red["cards"].as_array().unwrap().iter()
            .map(|e| json!([if e["id"] == "TC-R01" { "TC-P01" } else { e["id"].as_str().unwrap() }, e["count"]]))
            .collect();
        json!({"id": "local-preview", "name": "Preview test", "cards": cards})
    }

    #[test]
    fn preview_channel_switches_between_games_and_keeps_beta_records() {
        let d = tempfile::tempdir().unwrap();
        let signer = TestSigner::new();
        TEST_KEY.with(|k| *k.borrow_mut() = Some(signer.public()));
        let beta_version = "0.1.2-beta.1";
        let files = beta_files(beta_version);
        let tar = tar_of(&files);
        install(d.path(), &signer.release(beta_version, &tar), &tar, &signer.public()).unwrap();
        let baseline = pin()["version"].as_str().unwrap().to_owned();
        let mut app = crate::DesktopApp::new(d.path().to_owned());
        app.install(&PackSource::Onepiece).unwrap();
        // Off by default: the downloaded beta waits; new games use stable rules.
        assert!(!beta_enabled(d.path()));
        assert_eq!(app.app.pack_info(ID).unwrap().pack_version, baseline);
        let on = apply_channel(&mut app, Some(true), false).unwrap();
        assert_eq!((on["beta"].clone(), on["version"].clone(), on["waiting"].clone()), (json!(true), json!(beta_version), json!(false)));
        let info = app.app.pack_info(ID).unwrap();
        let p01 = info.cards.iter().find(|c| c.id == "TC-P01").unwrap();
        assert!(p01.preview);
        assert!(info.formats.iter().any(|f| f.id == "preview-2026-11-27" && f.allow_preview));
        let standard = info.formats.iter().find(|f| f.id == "standard-2026-11-27").unwrap();
        assert!(standard.block_errors["TC-P01"].contains("preview card"));
        let request = |name: &str, format: &str| serde_json::from_value(json!({
            "pack_id": ID, "human_seat": 0, "decks": ["local-preview", "test-green"],
            "hub": {"match_id": name, "mode": "program", "level": "regular", "custom_decks": [preview_deck(&files)], "format": format}
        })).unwrap();
        for official in ["standard-2026-11-27", "extra-2026-11-27"] {
            let error = app.hub.start(request("refused", official), || 9).unwrap_err();
            assert!(error.contains("TC-P01 is a preview card") && error.contains("Use the Preview format"), "{error}");
        }
        let live = app.hub.start(request("beta-save", "preview-2026-11-27"), || 10).unwrap();
        assert_eq!(live["hub"]["rules_version"], beta_version);
        assert_eq!(live["hub"]["format"], "preview-2026-11-27");
        let id = live["game_id"].as_u64().unwrap() as u32;
        let saved = app.save(id).unwrap();
        let ended = app.hub.start(request("beta-replay", "preview-2026-11-27"), || 11).unwrap();
        let ended_id = ended["game_id"].as_u64().unwrap() as u32;
        let over = app.hub.concede(ended_id).unwrap();
        app.finished(over).unwrap();
        app.export(ended_id, None).unwrap();
        // Never mid-game: turning it off waits for the open match.
        let off = apply_channel(&mut app, Some(false), false).unwrap();
        assert_eq!((off["beta"].clone(), off["waiting"].clone(), off["version"].clone()), (json!(false), json!(true), json!(beta_version)));
        assert_eq!(app.hub.snapshot(id).unwrap()["hub"]["rules_version"], beta_version);
        app.hub.close(id);
        app.hub.close(ended_id);
        app.activate_pending().unwrap();
        assert_eq!(app.app.pack_info(ID).unwrap().pack_version, baseline);
        assert!(app.app.pack_info(ID).unwrap().cards.iter().all(|c| c.id != "TC-P01"));
        // A room is the same as a match: the change waits.
        apply_channel(&mut app, Some(true), true).unwrap();
        assert_eq!(app.app.pack_info(ID).unwrap().pack_version, baseline);
        apply_channel(&mut app, Some(false), false).unwrap();
        drop(app);
        // Back on stable, after a restart: the beta save and replay still open with their recorded rules.
        let mut app = crate::DesktopApp::new(d.path().to_owned());
        app.install(&PackSource::Onepiece).unwrap();
        assert_eq!(app.app.pack_info(ID).unwrap().pack_version, baseline);
        let resumed = app.load(&saved.id).unwrap();
        assert_eq!(resumed["hub"]["rules_version"], beta_version);
        assert_eq!(resumed["hub"]["format"], "preview-2026-11-27");
        assert_eq!(resumed["observation"]["pack_hash"], live["observation"]["pack_hash"]);
        let listing = app.archives().into_iter().find(|a| a.id.contains("beta-replay")).unwrap();
        let replay = app.open(&ReplaySource::Saved { id: listing.id.clone() }).unwrap();
        app.hub.frame(&app.app, replay.replay_id, 0, 0).unwrap();
        let recorded = app.hub.recorded_info(ID, Some(beta_version), None).unwrap();
        assert_eq!(recorded["pack_version"], beta_version);
        drop(app);
        // Without the beta package the match names what it needs instead of using other rules.
        fs::remove_dir_all(d.path().join("game-releases").join(beta_version)).unwrap();
        let mut app = crate::DesktopApp::new(d.path().to_owned());
        app.install(&PackSource::Onepiece).unwrap();
        let error = app.load(&saved.id).unwrap_err();
        assert!(error.contains(beta_version) && error.contains("Preview cards (beta)"), "{error}");
        let error = app.open(&ReplaySource::Saved { id: listing.id }).unwrap_err();
        assert!(error.contains(beta_version), "{error}");
        TEST_KEY.with(|k| *k.borrow_mut() = None);
    }

    #[test]
    fn preview_report_link_is_prefilled_and_bounded() {
        let url = report_url("TC-P01", "0.1.2-beta.1+cards.4").unwrap();
        assert!(url.starts_with("https://github.com/pyrotank41/tcggym-onepiece/issues/new?title=Preview%20card%20TC-P01"));
        assert!(url.contains("Game%20version%3A%200.1.2-beta.1%2Bcards.4"));
        for (card, version) in [("TC P01", "0.1.2"), ("TC-P01", "next"), ("", "0.1.2"), ("TC-P01&x=1", "0.1.2")] {
            assert!(report_url(card, version).is_err());
        }
    }

    struct Offline;
    impl Get for Offline {
        async fn get(&self, _: &str, _: usize) -> Res<Vec<u8>> {
            Err("Offline".into())
        }
    }

    #[tokio::test]
    async fn directory_install_is_opt_in_and_old_copies_are_verified() {
        let d = tempfile::tempdir().unwrap();
        let data = d.path();
        assert_eq!(status(data), "absent");
        assert!(disk_rules(data).is_empty());
        mark_removed(data).unwrap();
        assert!(prepare(data, &Offline).await.is_err());
        assert_eq!(status(data), "absent");
        fs::remove_file(data.join(REMOVED)).unwrap();
        let files = crate::hub::public_files(&PackSource::Onepiece).unwrap();
        let folder = data.join("bundled-games");
        let pin = pin();
        let version = pin["version"].as_str().unwrap();
        keep_bundled(&folder, version, &files).unwrap();
        assert_eq!(status(data), "installed");
        assert_eq!(disk_rules(data)[0].1, files);
        fs::write(folder.join(format!("{version}.json")), "[]").unwrap();
        assert_eq!(status(data), "restore");
        assert!(disk_rules(data).is_empty());
    }

    #[tokio::test]
    #[ignore = "downloads the published game and cards into a disposable profile"]
    async fn directory_public_download_and_offline_reinstall() {
        let d = tempfile::tempdir().unwrap();
        let data = d.path();
        let save = data.join("saved-deck");
        fs::write(&save, "untouched").unwrap();
        struct RulesOnly;
        impl Get for RulesOnly {
            async fn get(&self, url: &str, max: usize) -> Res<Vec<u8>> {
                if url == pin()["url"].as_str().unwrap() { Web.get(url, max).await }
                else { Err("Interrupted before card list".into()) }
            }
        }
        assert!(add_to_library(data, &RulesOnly).await.is_err());
        assert_eq!(status(data), "absent");
        assert_eq!(disk_rules(data).len(), 1);
        add_to_library(data, &Web).await.unwrap();
        assert_eq!(status(data), "installed");
        let mut app = crate::hub_disk::DesktopApp::new(data.to_owned());
        let info = app.install(&PackSource::Onepiece).unwrap();
        assert!(info["cards"].as_array().unwrap().len() > 3000);
        println!("Verified {} with {} cards", info["pack_version"], info["cards"].as_array().unwrap().len());
        // A signed card release may have no starter decks. Exercise the same
        // local deck path as an imported list without reading a player profile.
        let mut cards = vec![serde_json::json!(["OP18-001", 1])];
        for i in 2..=14 {
            cards.push(serde_json::json!([format!("OP18-{i:03}"), if i == 14 { 2 } else { 4 }]));
        }
        let resource = info["cards"].as_array().unwrap().iter().find(|c| c["kind"] == "don").unwrap();
        cards.push(serde_json::json!([resource["id"], 10]));
        let deck = serde_json::json!({"id":"local-proof", "name":"Test", "cards": cards});
        let request = serde_json::from_value(serde_json::json!({
            "pack_id": ID, "decks": ["local-proof", "local-proof"], "human_seat": 0,
            "hub": {"match_id": "directory-proof", "mode": "program", "level": "regular", "custom_decks": [deck]}
        })).unwrap();
        let state = app.hub.start(request, || 42).unwrap();
        let saved = app.save(state["game_id"].as_u64().unwrap() as u32).unwrap();
        assert!(remove_from_library(&mut app).is_err());
        drop(app);
        let mut app = crate::hub_disk::DesktopApp::new(data.to_owned());
        app.ensure_pack(ID).unwrap();
        remove_from_library(&mut app).unwrap();
        assert!(app.hub.rules(ID).is_err());
        assert!(app.load(&saved.id).is_err());
        assert!(app.install(&PackSource::Onepiece).is_err());
        add_to_library(data, &Offline).await.unwrap();
        let mut restarted = crate::hub_disk::DesktopApp::new(data.to_owned());
        let resumed = restarted.load(&saved.id).unwrap();
        assert!(state["observation"]["view"].is_object());
        assert_eq!(resumed["observation"]["view"], state["observation"]["view"]);
        assert_eq!(fs::read_to_string(save).unwrap(), "untouched");
    }

    #[test]
    fn previously_bundled_game_is_authenticated_offline() {
        let d = tempfile::tempdir().unwrap();
        let files = crate::hub::public_files(&PackSource::Onepiece).unwrap();
        let config = pin();
        let version = config["version"].as_str().unwrap();
        let digest = &config["bundled_sha256"][version];
        keep_bundled(d.path(), version, &files).unwrap();
        let path = d.path().join(format!("{version}.json"));
        assert_eq!(previous_bundle(&path, version, digest).unwrap().1, files);
        fs::write(&path, "[]").unwrap();
        assert!(previous_bundle(&path, version, digest).is_err());
    }

    #[test]
    fn signature_hash_and_minimum_are_checked_before_install() {
        let d = tempfile::tempdir().unwrap();
        let (public, feed, mut tar) = signed("0.1.40");
        assert!(verify(&feed, &key().unwrap()).is_err());
        let bad = String::from_utf8(feed.clone())
            .unwrap()
            .replace("Updated bans", "Altered note");
        assert_eq!(
            install(d.path(), bad.as_bytes(), &tar, &public).unwrap_err(),
            BAD
        );
        tar[0] ^= 1;
        assert!(
            install(d.path(), &feed, &tar, &public)
                .unwrap_err()
                .contains("SHA-256")
        );
        let (public, feed, tar) = signed("900.0.0");
        assert_eq!(install(d.path(), &feed, &tar, &public).unwrap_err(), UPDATE);
        assert!(!d.path().join("game-releases").exists());
    }

    #[test]
    fn offline_update_leaves_live_game_and_recorded_format_intact() {
        let baseline = pin()["version"].as_str().unwrap().to_owned();
        let d = tempfile::tempdir().unwrap();
        let mut app = crate::DesktopApp::new(d.path().to_owned());
        app.install(&PackSource::Onepiece).unwrap();
        let request = |name: &str| {
            serde_json::from_value(json!({
            "pack_id": ID, "human_seat":0, "decks":["test-red","test-green"],
            "hub":{"match_id":name,"mode":"program","level":"regular","custom_decks":[],"format":"standard-2026-10-12"}
        })).unwrap()
        };
        let start = app.hub.start(request("before"), || 10).unwrap();
        let id = start["game_id"].as_u64().unwrap() as u32;
        let saved = app.save(id).unwrap();
        let (public, feed, tar) = signed("0.1.40");
        install(d.path(), &feed, &tar, &public).unwrap();
        let (version, files) = installed(d.path(), &public).pop().unwrap();
        assert_eq!(version.to_string(), "0.2.0");
        app.app.retain_game(app.hub.retain(files.clone()).unwrap());
        app.apply_included(files.clone()).unwrap();
        assert_eq!(app.hub.snapshot(id).unwrap(), start);
        assert_eq!(app.app.pack_info(ID).unwrap().pack_version, baseline);
        app.hub.close(id);
        drop(app);
        let mut app = crate::DesktopApp::new(d.path().to_owned());
        app.install(&PackSource::Onepiece).unwrap();
        app.apply_included(files).unwrap();
        assert_eq!(app.app.pack_info(ID).unwrap().pack_version, "0.2.0");
        let old = app.load(&saved.id).unwrap();
        let id = old["game_id"].as_u64().unwrap() as u32;
        assert_eq!(old["hub"]["rules_version"], baseline);
        assert_eq!(old["hub"]["format"], "standard-2026-10-12");
        let over = app.hub.concede(id).unwrap();
        app.finished(over).unwrap();
        app.export(id, None).unwrap();
        let listing = app.archives().pop().unwrap();
        let info = app.open(&ReplaySource::Saved { id: listing.id }).unwrap();
        let frame = app.hub.frame(&app.app, info.replay_id, 0, 0).unwrap();
        assert_eq!(
            frame.observation.pack_hash,
            start["observation"]["pack_hash"]
        );
        assert_eq!(
            app.hub
                .recorded_info(ID, Some(&frame.observation.pack_version), None)
                .unwrap()["pack_version"],
            baseline
        );
        let next = app.hub.start(request("after"), || 11).unwrap();
        assert_eq!(next["hub"]["rules_version"], "0.2.0");
    }
}

/// Supply per-version release directories. The first release shipped as a pinned
/// bundle. Its original archive hash and the current retained-games digest must agree.
#[tokio::test]
#[ignore = "requires the three legacy rules archives"]
async fn legacy_releases_open_rooms() {
    use tcggym_server::{Deck, host::LocalRoom};
    let root = std::path::PathBuf::from(std::env::var_os("TCGGYM_LEGACY_ROOMS_DIR").unwrap());
    let public = key().unwrap();
    for version in ["0.1.0", "0.1.1", "0.1.2-beta.1"] {
        let dir = root.join(version);
        let bytes = fs::read(dir.join(format!("tcggym-onepiece-v{version}.tar"))).unwrap();
        let files = if version == "0.1.0" {
            let files = archive::unpack(&bytes, "66ab0f8073b8840e12759fac65c17fa0d8e1bac2ec2ff2fdffd8c5698a1fb9c6").unwrap();
            archive::check_contents(&files, &pin()["bundled_sha256"][version]).unwrap();
            files
        } else {
            let signed = fs::read(dir.join("onepiece.json")).unwrap();
            let release = verify(&signed, &public).unwrap();
            assert_eq!(release.version, version);
            if is_beta(version) {
                // First opt-in on a fresh profile, then the download completes.
                // Reload through the desktop command path in the same process.
                let data = tempfile::tempdir().unwrap();
                let mut shell = crate::DesktopApp::new(data.path().to_owned());
                let source = tcggym_app::dto::PackSource::Onepiece;
                shell.install(&source).unwrap();
                let before = apply_channel(&mut shell, Some(true), false).unwrap();
                assert_ne!(before["version"], version);
                install(data.path(), &signed, &bytes, &public).unwrap();
                shell.pending_release = true;
                let pack = shell.install(&source).unwrap();
                assert_eq!(pack["pack_version"], version);
                assert!(pack["formats"].as_array().unwrap().iter().any(|f| f["beta"] == true));
                assert!(!shell.pending_release);
                let off = apply_channel(&mut shell, Some(false), false).unwrap();
                assert_eq!(off["version"], before["version"]);
            }
            checked(&release, &bytes).unwrap()
        };
        let game = tcggym_engine::Game::load(&files).unwrap();
        let info = tcggym_app::pack_info(&game, true);
        assert!(info.online_rooms && info.life_tiebreaks);
        let format = game.formats.iter().find(|f| f.beta).map(|f| f.id.as_str());
        assert_eq!(format.is_some(), is_beta(version));
        let files = tcggym_server::for_format(&files, format).unwrap();
        let (_room, seat) = LocalRoom::open(files, Deck::Registered("test-red".into())).await.unwrap();
        assert_eq!(seat.status().await.unwrap().manifest.pack_version, version);
    }
}

/// Check an actual release candidate without a network request or app install.
#[test]
#[ignore = "requires a signed game release directory"]
fn verify_release_candidate() {
    let dir = std::path::PathBuf::from(std::env::var_os("TCGGYM_GAME_CANDIDATE").unwrap());
    let public = match std::env::var_os("TCGGYM_GAME_TEST_PUBLIC_KEY") {
        Some(file) => {
            let text = fs::read_to_string(file).unwrap();
            let decoded = STANDARD.decode(text.trim()).unwrap();
            PublicKey::decode(std::str::from_utf8(&decoded).unwrap()).unwrap()
        }
        None => key().unwrap(),
    };
    // A beta candidate carries onepiece-beta.json for the beta feed.
    let signed = fs::read(dir.join("onepiece.json")).or_else(|_| fs::read(dir.join("onepiece-beta.json"))).unwrap();
    let release = verify(&signed, &public).unwrap();
    let bytes = fs::read(dir.join(format!("tcggym-onepiece-v{}.tar", release.version))).unwrap();
    let data = tempfile::tempdir().unwrap();
    install(data.path(), &signed, &bytes, &public).unwrap();
    assert_eq!(
        installed(data.path(), &public)[0].0.to_string(),
        release.version
    );
}
