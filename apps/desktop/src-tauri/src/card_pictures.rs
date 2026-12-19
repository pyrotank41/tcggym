//! One Piece card pictures: a private signed package added after sign-in. Pictures supply card faces
//! for any card version and never change a game. The signed feed pins bytes, never an account's
//! temporary download link. Keep the archive closed to art exports. Read only a requested face.
use crate::{
    AppState, Res,
    accounts::Accounts,
    art_package::member,
    game_updates::{self, stable},
    hub::valid_id,
    with_shell,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use minisign_verify::PublicKey;
use semver::Version;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    time::Duration,
};
use tauri::{State, ipc::Channel};
use tcggym_app::files::read_capped;
use tcggym_engine::art_source::HARD_MAX_IMAGE_BYTES;
use zip::ZipArchive;

const ROOT: &str = "card-pictures";
const ID: &str = "onepiece-pictures";
/// The file name stays `onepiece.tcgcards` so the storage key and the download issuer stay unchanged.
const BUNDLE: &str = "onepiece.tcgcards";
const BAD: &str = "Could not verify the One Piece card pictures. Try downloading again.";
const IO: &str = "Could not save One Piece card pictures. Check disk space and folder access.";
const NETWORK: &str = "One Piece card pictures are unavailable. Try again later.";
const SIGN_IN: &str = "Sign in to add One Piece card pictures.";
const REFUSED: &str =
    "One Piece card pictures aren't available for this account. Check your account in Settings.";
const LIMITED: &str = "Too many downloads today. Try again tomorrow.";
/// The interface matches this exact text to show the card notice again.
const NOTICE: &str = "Accept the One Piece card notice to add the card pictures.";

#[derive(Deserialize, Serialize, Debug)]
#[serde(deny_unknown_fields)]
struct Release {
    bytes: u64,
    count: usize,
    id: String,
    index_sha256: String,
    min_engine: String,
    sha256: String,
    version: String,
}

fn verify(feed: &[u8], key: &PublicKey) -> Res<Release> {
    let item: Release = game_updates::authenticate(feed, key).map_err(|_| BAD)?;
    stable(&item.version)?;
    if item.id != ID
        || !(1..=10000).contains(&item.count)
        || !(1..=1536 * 1024 * 1024).contains(&item.bytes)
        || [&item.sha256, &item.index_sha256]
            .iter()
            .any(|s| s.len() != 64 || !s.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        return Err(BAD.into());
    }
    if stable(&item.min_engine)? > stable(env!("CARGO_PKG_VERSION"))? {
        return Err("Update TCGgym to use these card pictures.".into());
    }
    Ok(item)
}

/// `pictures.json`: picture SHA-256 by card ID.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Index {
    images: BTreeMap<String, String>,
}

pub struct Images {
    zip: ZipArchive<File>,
    hashes: BTreeMap<String, String>,
}
impl Images {
    fn read(&mut self, id: &str) -> Res<Vec<u8>> {
        let hash = self.hashes.get(id).ok_or(BAD)?;
        let data = member(
            &mut self.zip,
            &format!("images/{id}.webp"),
            HARD_MAX_IMAGE_BYTES,
        )?;
        if format!("{:x}", Sha256::digest(&data)) != *hash {
            return Err(BAD.into());
        }
        Ok(data)
    }
    pub fn picture(&mut self, id: &str) -> Res<Option<String>> {
        if !self.hashes.contains_key(id) {
            return Ok(None);
        }
        Ok(Some(format!(
            "data:image/webp;base64,{}",
            STANDARD.encode(self.read(id)?)
        )))
    }
    pub fn contains(&self, id: &str) -> bool {
        self.hashes.contains_key(id)
    }
}

fn open(path: &Path, release: &Release) -> Res<Images> {
    let meta = fs::symlink_metadata(path).map_err(|_| BAD)?;
    if !meta.is_file() || meta.len() != release.bytes {
        return Err(BAD.into());
    }
    let mut zip = ZipArchive::new(File::open(path).map_err(|_| BAD)?).map_err(|_| BAD)?;
    if zip.len() != release.count + 1
        || zip.has_duplicate_names()
        || zip.has_overlapping_entries().map_err(|_| BAD)?
    {
        return Err(BAD.into());
    }
    let body = member(&mut zip, "pictures.json", 4 * 1024 * 1024)?;
    if format!("{:x}", Sha256::digest(&body)) != release.index_sha256 {
        return Err(BAD.into());
    }
    let Index { images } = serde_json::from_slice(&body).map_err(|_| BAD)?;
    if images.len() != release.count || images.keys().any(|id| !valid_id(id)) {
        return Err(BAD.into());
    }
    Ok(Images { zip, hashes: images })
}

fn versions(data: &Path, key: &PublicKey) -> Vec<(Version, PathBuf, Release)> {
    let root = data.join(ROOT);
    if !fs::symlink_metadata(&root).is_ok_and(|m| m.is_dir()) {
        return vec![];
    }
    let mut found: Vec<_> = fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            if !e.file_type().ok()?.is_dir() {
                return None;
            }
            let path = e.path();
            let item = verify(&read_capped(&path.join("signed.json"), 16384).ok()?, key).ok()?;
            if e.file_name().to_str()? != item.version {
                return None;
            }
            Some((stable(&item.version).ok()?, path.join(BUNDLE), item))
        })
        .collect();
    found.sort_by(|a, b| a.0.cmp(&b.0));
    found
}

/// The newest valid pictures package. Older ones are not needed: pictures never change a game.
pub fn newest(data: &Path, key: &PublicKey) -> Option<Images> {
    versions(data, key)
        .into_iter()
        .rev()
        .find_map(|(_, path, item)| open(&path, &item).ok())
}

#[derive(Serialize, Clone)]
pub struct Progress {
    phase: &'static str,
    done: u64,
    total: u64,
}
fn report(channel: &Option<Channel<Progress>>, phase: &'static str, done: u64, total: u64) {
    if let Some(c) = channel {
        let _ = c.send(Progress { phase, done, total });
    }
}

fn prepare(dir: &Path, feed: &[u8], key: &PublicKey, channel: &Option<Channel<Progress>>) -> Res<String> {
    let release = verify(feed, key)?;
    let path = dir.join(BUNDLE);
    let mut input = File::open(&path).map_err(|_| IO)?;
    let mut digest = Sha256::new();
    std::io::copy(
        &mut Read::by_ref(&mut input).take(release.bytes + 1),
        &mut digest,
    )
    .map_err(|_| IO)?;
    if format!("{:x}", digest.finalize()) != release.sha256 {
        return Err(BAD.into());
    }
    let mut images = open(&path, &release)?;
    let count = release.count as u64;
    let ids: Vec<String> = images.hashes.keys().cloned().collect();
    for (i, id) in ids.iter().enumerate() {
        if i % 16 == 0 {
            report(channel, "Verifying", i as u64, count)
        }
        // The publisher decodes every encoded picture before signing. Check the
        // signed per-image digest, type and bounds here without decoding an
        // entire collection of full-size bitmaps on the player's computer.
        let data = images.read(id)?;
        let (width, height) =
            image::ImageReader::with_format(std::io::Cursor::new(data), image::ImageFormat::WebP)
                .into_dimensions()
                .map_err(|_| BAD)?;
        if !(1..=4096).contains(&width) || !(1..=4096).contains(&height) {
            return Err(BAD.into());
        }
    }
    report(channel, "Verifying", count, count);
    fs::write(dir.join("signed.json"), feed).map_err(|_| IO)?;
    Ok(release.version)
}

#[derive(Deserialize)]
struct Grant {
    feed: String,
    url: Option<String>,
}

/// The issuer's answer in the player's words. `None` means a grant follows.
/// A 403 that names the card notice asks for the notice, not a new account.
fn refusal(status: u16, body: &[u8]) -> Option<&'static str> {
    match status {
        200 => None,
        401 => Some(SIGN_IN),
        403 if serde_json::from_slice::<Value>(body)
            .is_ok_and(|v| v.get("card_notice") == Some(&Value::Bool(false))) =>
        {
            Some(NOTICE)
        }
        403 => Some(REFUSED),
        429 => Some(LIMITED),
        _ => Some(NETWORK),
    }
}

async fn grant(accounts: &Accounts, download: bool) -> Res<Grant> {
    let mut reply = accounts
        .card_access()
        .await?
        .json(&serde_json::json!({"download":download}))
        .send()
        .await
        .map_err(|_| NETWORK)?;
    let status = reply.status().as_u16();
    let mut body = vec![];
    while let Some(chunk) = reply.chunk().await.map_err(|_| NETWORK)? {
        if body.len() + chunk.len() > 32768 {
            return Err(refusal(status, &[]).unwrap_or(BAD).into());
        }
        body.extend_from_slice(&chunk);
    }
    if let Some(message) = refusal(status, &body) {
        return Err(message.into());
    }
    serde_json::from_slice(&body).map_err(|_| BAD.into())
}

pub async fn check(data: &Path, accounts: &Accounts) -> Option<String> {
    let public = game_updates::key().ok()?;
    let current = versions(data, &public).pop()?.0;
    let grant = grant(accounts, false).await.ok()?;
    let item = match verify(grant.feed.as_bytes(), &public) {
        Ok(item) => item,
        Err(message) if message.starts_with("Update TCGgym") => return Some(message),
        _ => return None,
    };
    (stable(&item.version).ok()? > current)
        .then(|| format!("One Piece card pictures {} available in Game settings", item.version))
}

async fn download(
    grant: &Grant,
    item: &Release,
    path: &Path,
    channel: &Option<Channel<Progress>>,
) -> Res<()> {
    let url = url::Url::parse(grant.url.as_deref().ok_or(NETWORK)?).map_err(|_| BAD)?;
    if url.scheme() != "https"
        || !url
            .domain()
            .is_some_and(|d| d.ends_with(".r2.cloudflarestorage.com"))
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || !url.path().ends_with("/onepiece.tcgcards")
    {
        return Err(BAD.into());
    }
    let client = crate::art::client_builder()
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(1800))
        .build()
        .map_err(|_| NETWORK)?;
    let mut reply = client
        .get(url)
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|_| NETWORK)?;
    if reply.content_length() != Some(item.bytes) {
        return Err(BAD.into());
    }
    let mut file = File::create(path).map_err(|_| IO)?;
    let mut done = 0;
    let mut last = 0;
    while let Some(chunk) = reply.chunk().await.map_err(|_| NETWORK)? {
        done += chunk.len() as u64;
        if done > item.bytes {
            return Err(BAD.into());
        }
        file.write_all(&chunk).map_err(|_| IO)?;
        if done - last >= 512 * 1024 || done == item.bytes {
            report(channel, "Downloading", done, item.bytes);
            last = done;
        }
    }
    if done != item.bytes {
        return Err(NETWORK.into());
    }
    file.sync_all().map_err(|_| IO.into())
}

#[derive(Default)]
pub struct Transfers(tokio::sync::Mutex<()>);

#[derive(Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    Status,
    Install,
    Remove,
}

/// Remove `card-pictures/` only. Saves, decks, personal art and the card list stay.
fn remove(shell: &mut crate::DesktopApp) -> Res<()> {
    let root = shell.data.join(ROOT);
    if !fs::symlink_metadata(&root).is_ok_and(|m| m.is_dir()) {
        return Err(IO.into());
    }
    // Close the open package, then rename away from discovery first.
    shell.card_images = None;
    let old = tempfile::tempdir_in(&shell.data).map_err(|_| IO)?;
    fs::rename(root, old.path().join(ROOT)).map_err(|_| IO)?;
    old.close().map_err(|_| IO.into())
}

/// Move a verified package into place and use it for card faces.
fn commit(shell: &mut crate::DesktopApp, stage: &Path, version: &str) -> Res<()> {
    let root = shell.data.join(ROOT);
    let target = root.join(version);
    shell.card_images = None;
    if fs::symlink_metadata(&target).is_ok() {
        // An unreadable copy of the same version: replace it.
        let old = tempfile::tempdir_in(&root).map_err(|_| IO)?;
        fs::rename(&target, old.path().join("old")).map_err(|_| IO)?;
    }
    fs::rename(stage, &target).map_err(|_| IO)?;
    shell.card_images = newest(&shell.data, &game_updates::key()?);
    Ok(())
}

#[tauri::command]
pub async fn onepiece_pictures(
    s: State<'_, AppState>,
    accounts: State<'_, Accounts>,
    transfers: State<'_, Transfers>,
    action: Action,
    on_progress: Channel<Progress>,
) -> Res<Option<String>> {
    let data = with_shell(&s, |shell| Ok(shell.data.clone()))?;
    let key = game_updates::key()?;
    let current = versions(&data, &key).pop().map(|(v, _, _)| v);
    if action == Action::Status {
        return Ok(current.map(|v| v.to_string()));
    }
    let _guard = transfers
        .0
        .try_lock()
        .map_err(|_| "A picture download is already running.")?;
    if action == Action::Remove {
        with_shell(&s, remove)?;
        return Ok(None);
    }
    let grant = grant(&accounts, true).await?;
    let item = verify(grant.feed.as_bytes(), &key)?;
    if current.is_some_and(|v| stable(&item.version).is_ok_and(|new| new <= v)) {
        return Err("You already have the latest card pictures.".into());
    }
    let root = data.join(ROOT);
    fs::create_dir_all(&root).map_err(|_| IO)?;
    if !fs::symlink_metadata(&root).is_ok_and(|m| m.is_dir()) {
        return Err(IO.into());
    }
    let stage = tempfile::tempdir_in(&root).map_err(|_| IO)?;
    let channel = Some(on_progress);
    download(&grant, &item, &stage.path().join(BUNDLE), &channel).await?;
    report(&channel, "Verifying", 0, item.count as u64);
    let (stage, version) = tauri::async_runtime::spawn_blocking(move || {
        let version = prepare(stage.path(), grant.feed.as_bytes(), &key, &channel)?;
        Ok::<_, String>((stage, version))
    })
    .await
    .map_err(|_| BAD)??;
    with_shell(&s, |shell| commit(shell, stage.path(), &version))?;
    Ok(Some(version))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DesktopApp;
    use serde_json::json;
    use std::io::Cursor;

    #[test]
    fn picture_refusals_use_plain_words() {
        assert_eq!(refusal(200, b"{}"), None);
        assert_eq!(refusal(401, b"{}"), Some("Sign in to add One Piece card pictures."));
        assert_eq!(refusal(429, b"{}"), Some("Too many downloads today. Try again tomorrow."));
        assert_eq!(refusal(403, b"{}"), Some(REFUSED));
        assert_eq!(refusal(403, b"not json"), Some(REFUSED));
        assert_eq!(refusal(403, br#"{"card_notice":true}"#), Some(REFUSED));
        assert_eq!(
            refusal(403, br#"{"error":"x","card_notice":false}"#),
            Some("Accept the One Piece card notice to add the card pictures.")
        );
        assert_eq!(refusal(503, b"{}"), Some(NETWORK));
        for message in [SIGN_IN, REFUSED, LIMITED, NOTICE] {
            assert!(!message.to_lowercase().contains("invit"));
        }
    }

    /// A pictures package with one invented card's face, signed with a throwaway key.
    fn sample(dir: &Path, version: &str) -> (PublicKey, Vec<u8>) {
        let mut image = Cursor::new(Vec::new());
        image::RgbImage::new(3, 4)
            .write_to(&mut image, image::ImageFormat::WebP)
            .unwrap();
        let image = image.into_inner();
        let index = json!({"images":{"TC-R01":format!("{:x}",Sha256::digest(&image))}}).to_string();
        let mut archive = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        archive.start_file("pictures.json", options).unwrap();
        archive.write_all(index.as_bytes()).unwrap();
        archive.start_file("images/TC-R01.webp", options).unwrap();
        archive.write_all(&image).unwrap();
        let data = archive.finish().unwrap().into_inner();
        fs::write(dir.join(BUNDLE), &data).unwrap();
        game_updates::tests::sign_payload(
            json!({
                "id":ID,"version":version,"min_engine":"0.2.0",
                "count":1,"bytes":data.len(),"sha256":format!("{:x}",Sha256::digest(&data)),
                "index_sha256":format!("{:x}",Sha256::digest(index.as_bytes()))
            })
            .to_string(),
        )
    }

    #[test]
    fn refuses_tampered_feed_and_package_before_commit() {
        let temp = tempfile::tempdir().unwrap();
        let (key, feed) = sample(temp.path(), "1.0.0");
        let invalid = String::from_utf8(feed.clone()).unwrap().replace("1.0.0", "1.0.1");
        assert!(prepare(temp.path(), invalid.as_bytes(), &key, &None).is_err());
        // The old combined card package is not a pictures package.
        let old = String::from_utf8(feed.clone()).unwrap().replace("onepiece-pictures", "onepiece-cards");
        assert!(prepare(temp.path(), old.as_bytes(), &key, &None).is_err());
        fs::write(temp.path().join(BUNDLE), b"broken").unwrap();
        assert!(prepare(temp.path(), &feed, &key, &None).is_err());
        assert!(!temp.path().join("signed.json").exists());
    }

    #[test]
    fn pictures_install_and_remove_keep_saves_decks_art_and_card_data() {
        let data = tempfile::tempdir().unwrap();
        let (cards_key, card_dir) = crate::card_data::tests::installed_sample(data.path(), "1.0.0");
        game_updates::TEST_KEY.with(|k| *k.borrow_mut() = Some(cards_key.clone()));
        for (name, body) in [("saves/hub-x.json", "save"), ("decks.json", "decks"), ("art/onepiece/TC-R01.png", "art")] {
            let path = data.path().join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, body).unwrap();
        }
        for round in 0..2 {
            let stage = tempfile::tempdir_in(data.path()).unwrap();
            let (key, feed) = sample(stage.path(), "1.0.0");
            game_updates::TEST_KEY.with(|k| *k.borrow_mut() = Some(key.clone()));
            prepare(stage.path(), &feed, &key, &None).unwrap();
            let mut app = DesktopApp::new(data.path().into());
            fs::create_dir_all(data.path().join(ROOT)).unwrap();
            commit(&mut app, stage.path(), "1.0.0").unwrap();
            let images = app.card_images.as_mut().unwrap();
            assert!(images.picture("TC-R01").unwrap().unwrap().starts_with("data:image/webp"));
            assert!(images.picture("unknown").unwrap().is_none());
            drop(app);
            // After a restart the newest package is found again, offline.
            let mut app = DesktopApp::new(data.path().into());
            app.install(&tcggym_app::dto::PackSource::Onepiece).unwrap();
            assert!(app.card_images.as_ref().unwrap().contains("TC-R01"), "round {round}");
            remove(&mut app).unwrap();
            assert!(app.card_images.is_none() && !data.path().join(ROOT).exists());
            for (name, body) in [("saves/hub-x.json", "save"), ("decks.json", "decks"), ("art/onepiece/TC-R01.png", "art")] {
                assert_eq!(fs::read_to_string(data.path().join(name)).unwrap(), body);
            }
            assert!(card_dir.join("cards.tar").is_file());
        }
        game_updates::TEST_KEY.with(|k| *k.borrow_mut() = None);
    }

    /// Check a real pictures package like the installer does:
    /// `TCGGYM_PICTURES_CANDIDATE` = a folder with `signed.json` and `onepiece.tcgcards`.
    #[test]
    #[ignore = "requires an external signed pictures package"]
    fn pictures_candidate() {
        let candidate = PathBuf::from(std::env::var_os("TCGGYM_PICTURES_CANDIDATE").unwrap());
        let key = match std::env::var_os("TCGGYM_CARD_TEST_PUBLIC_KEY") {
            Some(path) => tcggym_app::cards::decode_key(&fs::read_to_string(path).unwrap()).unwrap(),
            None => game_updates::key().unwrap(),
        };
        let feed = fs::read(candidate.join("signed.json")).unwrap();
        let release = verify(&feed, &key).unwrap();
        let data = tempfile::tempdir().unwrap();
        let dir = data.path().join(ROOT).join(&release.version);
        fs::create_dir_all(&dir).unwrap();
        fs::copy(candidate.join(BUNDLE), dir.join(BUNDLE)).unwrap();
        assert_eq!(prepare(&dir, &feed, &key, &None).unwrap(), release.version);
        let mut images = newest(data.path(), &key).unwrap();
        let first = images.hashes.keys().next().unwrap().clone();
        assert!(images.picture(&first).unwrap().unwrap().starts_with("data:image/webp"));
        println!("{} pictures, version {}", release.count, release.version);
    }
}
