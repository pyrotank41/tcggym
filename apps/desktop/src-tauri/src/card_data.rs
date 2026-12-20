//! The public card list. Installed automatically from the signed public feed with no
//! account, kept per version so saves, replays and rooms reopen old combinations, and verified
//! again at every start. A community card source is kept apart and never treated as official.
use crate::{
    AppState, Res,
    game_updates::{self, Get, Web, beta_enabled},
    with_shell,
};
use minisign_verify::PublicKey;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};
use tcggym_app::cards::{self, BAD, Cards, MAX_FEED, MAX_TAR, Release, track_version};
use tcggym_app::files::read_capped;

pub const ROOT: &str = "card-releases";
pub const COMMUNITY: &str = "card-community";
const ENGINE: &str = env!("CARGO_PKG_VERSION");
const IO: &str = "Could not save the card list. Check disk space and folder access.";
const UNAVAILABLE: &str = "This room needs a card list that is unavailable.";
const LIVE: &str = "Finish your match before changing the card source.";
const NEEDS_RULES: &str = "This card package needs newer game rules.";
const LINK: &str = "Use a direct HTTPS link to a card package .tar file.";
pub const COMMUNITY_RULES: &str = "This community card source doesn't work with the current game rules.";
/// One card-list install at a time: the background check and a room join may both want the same version.
static INSTALLS: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Every valid official card release on this computer, oldest first.
pub fn installed(data: &Path, key: &PublicKey) -> Vec<Cards> {
    cards::valid_releases(&data.join(ROOT), key, ENGINE)
}

fn has_version(data: &Path, key: &PublicKey, version: &str) -> bool {
    track_version(version).is_ok() && cards::read_release(&data.join(ROOT).join(version), key, ENGINE).is_ok()
}

/// The community card source, if the player set one and it is still valid.
pub fn community(data: &Path) -> Option<Cards> {
    let tar = read_capped(&data.join(COMMUNITY).join("cards.tar"), MAX_TAR as u64).ok()?;
    cards::community(&tar, ENGINE).ok()
}

/// Check the newest rules this card data supports can load it. No supported rules yet is fine
/// for an official release (it waits for a rules update) but not for a community source.
fn check_with_rules(data: &Path, cards: &Cards) -> Res<bool> {
    for (_, rules) in game_updates::all_rules(data).iter().rev() {
        if let Some(files) = cards.combine(rules)? {
            cards::playable(&files)?;
            return Ok(true);
        }
    }
    Ok(false)
}

fn install(data: &Path, feed: &[u8], tar: &[u8], key: &PublicKey) -> Res<Cards> {
    let release = cards::verify(feed, key, ENGINE)?;
    let cards = cards::unpack(&release, tar, ENGINE)?;
    let root = data.join(ROOT);
    let target = root.join(&release.version);
    // Already here and valid (another install got there first): keep it.
    if let Ok(existing) = cards::read_release(&target, key, ENGINE) {
        return Ok(existing);
    }
    check_with_rules(data, &cards)?;
    fs::create_dir_all(&root).map_err(|_| IO)?;
    if !fs::symlink_metadata(&root).is_ok_and(|m| m.is_dir()) {
        return Err(IO.into());
    }
    let temp = tempfile::tempdir_in(&root).map_err(|_| IO)?;
    fs::write(temp.path().join("signed.json"), feed).map_err(|_| IO)?;
    fs::write(temp.path().join("cards.tar"), tar).map_err(|_| IO)?;
    if fs::symlink_metadata(&target).is_ok() {
        // Only an unreadable copy of this version gets here: a valid one is never fetched again.
        let old = tempfile::tempdir_in(&root).map_err(|_| IO)?;
        fs::rename(&target, old.path().join("old")).map_err(|_| IO)?;
    }
    fs::rename(temp.path(), target).map_err(|_| IO)?;
    Ok(cards)
}

/// The newest release the feeds offer. Same rules as the rules feed: the stable feed may only name
/// stable versions and the beta feed only betas, and nothing goes backwards: an offer at or below the
/// newest installed version of its own track (or of the stable track) is skipped.
fn newer(data: &Path, key: &PublicKey, offers: Vec<(Vec<u8>, bool)>) -> Res<Option<(Vec<u8>, Release)>> {
    let have: Vec<_> = installed(data, key).iter().filter_map(|c| c.version().ok()).collect();
    let mut best: Option<(semver::Version, Vec<u8>, Release)> = None;
    for (signed, beta) in offers {
        let release = cards::verify(&signed, key, ENGINE)?;
        let version = track_version(&release.version)?;
        if version.pre.is_empty() == beta {
            return Err(BAD.into());
        }
        if have.iter().any(|v| *v >= version && (v.pre.is_empty() || !version.pre.is_empty())) {
            continue;
        }
        if best.as_ref().is_none_or(|(b, _, _)| version > *b) {
            best = Some((version, signed, release));
        }
    }
    Ok(best.map(|(_, signed, release)| (signed, release)))
}

/// Install the newest card list from the public feeds, or one named version (a room may need it).
/// A version is only ever chosen by a signed feed: never take a URL from a room.
pub(crate) async fn fetch_channel(data: &Path, requested: Option<&str>, beta: bool, web: &impl Get) -> Res<Option<String>> {
    let _one = INSTALLS.lock().await;
    let pin = cards::pin();
    let key = game_updates::key()?;
    if requested.is_some_and(|v| has_version(data, &key, v)) {
        return Ok(None);
    }
    let (signed, release) = if let Some(v) = requested {
        let url = format!(
            "{}/releases/download/v{}/onepiece-cards.json",
            pin["repo"].as_str().ok_or(BAD)?,
            track_version(v)?
        );
        let signed = web.get(&url, MAX_FEED).await?;
        let release = cards::verify(&signed, &key, ENGINE)?;
        if release.version != v {
            return Err(BAD.into());
        }
        (signed, release)
    } else {
        let mut offers = vec![(web.get(pin["feed"].as_str().ok_or(BAD)?, MAX_FEED).await?, false)];
        if beta {
            // An unreachable beta feed leaves the stable result usable.
            if let Ok(bytes) = web.get(pin["beta_feed"].as_str().ok_or(BAD)?, MAX_FEED).await {
                offers.push((bytes, true));
            }
        }
        match newer(data, &key, offers)? {
            Some(found) => found,
            None => return Ok(None),
        }
    };
    let tar = web.get(&release.url, MAX_TAR).await?;
    install(data, &signed, &tar, &key)?;
    let track = if game_updates::is_beta(&release.version) { " (Preview cards beta)" } else { "" };
    let notes = if release.notes.trim().is_empty() { String::new() } else { format!(" · {}", release.notes) };
    Ok(Some(format!("New card list {}{track}{notes}", release.version)))
}

/// Background or manual check (same setting as rules updates). Installs now; the new list is used at the
/// next idle moment through `pending_release`, never in the middle of a match.
pub async fn check(s: &AppState) -> Res<Option<String>> {
    let data = with_shell(s, |shell| Ok(shell.data.clone()))?;
    match fetch_channel(&data, None, beta_enabled(&data), &Web).await {
        Err(e) if e == cards::UPDATE => Ok(Some(e)),
        Ok(Some(notice)) => {
            with_shell(s, |shell| {
                shell.pending_release = true;
                Ok(())
            })?;
            Ok(Some(notice))
        }
        other => other,
    }
}

/// A room names `R`, `R+cards.V` or `R+community.X`. Fetch the missing rules and card versions from
/// their per-version feeds. A community source is never fetched.
pub(crate) async fn fetch_for_room(data: &Path, pack_version: &str, have_rules: bool, web: &impl Get) -> Res<()> {
    let (rules, extra) = match pack_version.split_once('+') {
        Some((rules, extra)) => (rules, Some(extra)),
        None => (pack_version, None),
    };
    let cards = match extra {
        None => None,
        Some(extra) => Some(extra.strip_prefix("cards.").ok_or(UNAVAILABLE)?),
    };
    if !have_rules {
        game_updates::fetch_channel(data, Some(rules), false, web).await?;
    }
    if let Some(version) = cards {
        if !has_version(data, &game_updates::key()?, version) {
            fetch_channel(data, Some(version), false, web).await?;
        }
    }
    Ok(())
}

fn set_community(data: &Path, tar: &[u8]) -> Res<Cards> {
    let cards = cards::community(tar, ENGINE)?;
    if !check_with_rules(data, &cards)? {
        return Err(NEEDS_RULES.into());
    }
    let temp = tempfile::tempdir_in(data).map_err(|_| IO)?;
    fs::write(temp.path().join("cards.tar"), tar).map_err(|_| IO)?;
    remove_community(data)?;
    fs::rename(temp.path(), data.join(COMMUNITY)).map_err(|_| IO)?;
    Ok(cards)
}

fn remove_community(data: &Path) -> Res<()> {
    let root = data.join(COMMUNITY);
    if fs::symlink_metadata(&root).is_err() {
        return Ok(());
    }
    let old = tempfile::tempdir_in(data).map_err(|_| IO)?;
    fs::rename(root, old.path().join(COMMUNITY)).map_err(|_| IO)?;
    old.close().map_err(|_| IO.into())
}

/// What Settings and the One Piece hub show.
pub(crate) fn status(shell: &crate::DesktopApp) -> Value {
    let official = game_updates::key()
        .map(|key| installed(&shell.data, &key))
        .unwrap_or_default();
    let community = community(&shell.data).map(|c| {
        json!({"label": c.label, "version": c.manifest.version, "count": c.manifest.count})
    });
    let active = shell
        .app
        .pack_info(game_updates::ID)
        .map(|p| p.pack_version)
        .ok();
    // The community source is used for new games whenever it works with the current rules.
    let problem = (community.is_some()
        && !shell.pending_release
        && !active.as_deref().is_some_and(|v| v.contains("+community.")))
    .then_some(COMMUNITY_RULES);
    json!({
        "version": official.last().map(|c| c.manifest.version.clone()),
        "community": community,
        "problem": problem,
        "active": active,
        "waiting": shell.pending_release,
    })
}

/// Use the changed source now when idle, or at the next idle moment.
fn reload(shell: &mut crate::DesktopApp, in_room: bool) -> Res<()> {
    if in_room || shell.hub.has_live_game() || shell.app.has_live_game() {
        shell.pending_release = true;
        return Ok(());
    }
    shell.hub.forget_cards();
    shell.app.forget_cards();
    shell.install(&tcggym_app::dto::PackSource::Onepiece).map(|_| ())
}

fn public_link(raw: &str) -> Res<url::Url> {
    let url = url::Url::parse(raw.trim()).map_err(|_| LINK)?;
    if raw.len() > 4096
        || url.scheme() != "https"
        || url.domain().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
        || url.port().is_some()
        || !url.path().to_ascii_lowercase().ends_with(".tar")
    {
        return Err(LINK.into());
    }
    Ok(url)
}

/// Download a community package once, on request, from a public HTTPS address.
async fn download_link(link: &str) -> Res<Vec<u8>> {
    let unavailable = "Cannot reach the link. Check your connection and try again.";
    let url = public_link(link)?;
    let host = url.domain().ok_or(LINK)?.to_owned();
    let addrs = tokio::time::timeout(Duration::from_secs(6), tokio::net::lookup_host((host.as_str(), 443)))
        .await
        .map_err(|_| unavailable)?
        .map_err(|_| unavailable)?
        .collect::<Vec<_>>();
    if addrs.is_empty() || !addrs.iter().all(|a| crate::art_package::public_address(a.ip())) {
        return Err(LINK.into());
    }
    let client = crate::art::client_builder()
        .no_proxy()
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .resolve_to_addrs(&host, &addrs)
        .timeout(Duration::from_secs(600))
        .build()
        .map_err(|_| unavailable)?;
    let mut reply = client.get(url).send().await.map_err(|_| unavailable)?;
    if !reply.status().is_success() {
        return Err("The link did not return a card package.".into());
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = reply.chunk().await.map_err(|_| unavailable)? {
        if bytes.len() + chunk.len() > MAX_TAR {
            return Err("This isn't a valid card package.".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Action {
    Status,
    CommunityFile,
    CommunityLink { link: String },
    CommunityRemove,
}

#[tauri::command]
pub async fn card_data(
    app: tauri::AppHandle,
    s: tauri::State<'_, AppState>,
    rooms: tauri::State<'_, crate::online::Rooms>,
    action: Action,
) -> Res<Value> {
    if matches!(action, Action::Status) {
        return with_shell(&s, |shell| Ok(status(shell)));
    }
    let busy = |shell: &crate::DesktopApp| -> Res<()> {
        if shell.hub.has_live_game() || shell.app.has_live_game() {
            return Err(LIVE.into());
        }
        Ok(())
    };
    if rooms.in_room().await {
        return Err(LIVE.into());
    }
    let data = with_shell(&s, |shell| {
        busy(shell)?;
        Ok(shell.data.clone())
    })?;
    let tar = match action {
        Action::Status => return with_shell(&s, |shell| Ok(status(shell))),
        Action::CommunityRemove => None,
        Action::CommunityLink { link } => Some(download_link(&link).await?),
        Action::CommunityFile => {
            let picked: Option<PathBuf> = crate::dialog(app, |d| {
                d.set_title("Choose a card package")
                    .add_filter("Card package", &["tar"])
                    .blocking_pick_file()
            })
            .await?;
            let Some(path) = picked else {
                return with_shell(&s, |shell| Ok(status(shell)));
            };
            Some(read_capped(&path, MAX_TAR as u64).map_err(|_| "Could not read that file.")?)
        }
    };
    let in_room = rooms.in_room().await;
    with_shell(&s, |shell| {
        busy(shell)?;
        match &tar {
            Some(tar) => {
                set_community(&data, tar)?;
            }
            None => remove_community(&data)?,
        }
        reload(shell, in_room)?;
        Ok(status(shell))
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{DesktopApp, game_updates::ID};
    use std::{cell::RefCell, collections::HashMap};
    use tcggym_app::cards::Files;
    use tcggym_app::dto::{PackSource, ReplaySource};

    /// Signs card releases with one throwaway key and serves them like the public repository.
    pub(crate) struct Feeds {
        pub signer: game_updates::tests::TestSigner,
        pub files: RefCell<HashMap<String, Vec<u8>>>,
        pub asked: RefCell<Vec<String>>,
    }

    impl Get for Feeds {
        async fn get(&self, url: &str, max: usize) -> Res<Vec<u8>> {
            self.asked.borrow_mut().push(url.to_owned());
            let found = self.files.borrow().get(url).cloned().ok_or("404")?;
            if found.len() > max {
                return Err(BAD.into());
            }
            Ok(found)
        }
    }

    pub(crate) fn repo() -> String {
        cards::pin()["repo"].as_str().unwrap().to_owned()
    }

    /// Invented cards: the test game's cards renamed into a card release, plus optional preview cards.
    pub(crate) fn package(version: &str, previews: &[&str]) -> Vec<u8> {
        package_with(version, previews, "0.1.1", None)
    }

    /// `odd`: one card whose engine data doesn't load (an unknown kind).
    pub(crate) fn package_with(version: &str, previews: &[&str], min_rules: &str, odd: Option<&str>) -> Vec<u8> {
        let mut entries: Vec<(String, String)> = Vec::new();
        for (path, body) in crate::hub::public_files(&PackSource::Onepiece).unwrap() {
            if !path.starts_with("cards/") {
                continue;
            }
            let mut row: Value = serde_json::from_str(&body).unwrap();
            if row["kind"] == "don" {
                row["id"] = "DON".into();
            }
            if !row["block"].is_string() {
                row["block"] = "X".into();
            }
            let id = row["id"].as_str().unwrap().to_owned();
            entries.push((format!("cards/{id}.json"), row.to_string()));
            if id == "TC-R01" {
                for preview in previews {
                    let mut card = row.clone();
                    card["id"] = (*preview).into();
                    card["status"] = "preview".into();
                    entries.push((format!("cards/{preview}.json"), card.to_string()));
                }
            }
        }
        if let Some(id) = odd {
            entries.push((format!("cards/{id}.json"), json!({"id":id,"block":"4","kind":"spaceship"}).to_string()));
        }
        let count = entries.len() - 1;
        entries.push((
            "manifest.json".into(),
            json!({"count":count,"id":"onepiece-cards","pack_id":ID,"min_engine":"0.2.0","min_rules":min_rules,"version":version}).to_string(),
        ));
        entries.push(("NOTICE.md".into(), "Invented test cards.".into()));
        entries.sort();
        let mut tar = tar::Builder::new(Vec::new());
        for (name, text) in entries {
            let mut header = tar::Header::new_gnu();
            header.set_size(text.len() as u64);
            header.set_mode(0o644);
            tar.append_data(&mut header, name, text.as_bytes()).unwrap();
        }
        tar.into_inner().unwrap()
    }

    impl Feeds {
        pub(crate) fn new() -> Self {
            let feeds = Self {
                signer: game_updates::tests::TestSigner::new(),
                files: RefCell::default(),
                asked: RefCell::default(),
            };
            game_updates::TEST_KEY.with(|k| *k.borrow_mut() = Some(feeds.signer.public()));
            feeds
        }

        pub(crate) fn release(&self, version: &str, tar: &[u8]) -> Vec<u8> {
            let url = format!("{}/releases/download/v{version}/tcggym-onepiece-cards-v{version}.tar", repo());
            self.files.borrow_mut().insert(url.clone(), tar.to_vec());
            let count = cards::read_package(tar, ENGINE).map(|(m, _, _)| m.count).unwrap_or(1);
            let payload = json!({
                "count": count, "id": "onepiece-cards", "pack_id": ID, "min_engine": "0.2.0", "min_rules": "0.1.1",
                "notes": "Test cards", "sha256": format!("{:x}", <sha2::Sha256 as sha2::Digest>::digest(tar)),
                "url": url, "version": version,
            });
            let signed = self.signer.sign(&payload.to_string());
            let per_version = format!("{}/releases/download/v{version}/onepiece-cards.json", repo());
            self.files.borrow_mut().insert(per_version, signed.clone());
            signed
        }

        pub(crate) fn publish(&self, version: &str, previews: &[&str]) -> Vec<u8> {
            let signed = self.release(version, &package(version, previews));
            let feed = if game_updates::is_beta(version) { "beta_feed" } else { "feed" };
            self.files.borrow_mut().insert(cards::pin()[feed].as_str().unwrap().to_owned(), signed.clone());
            signed
        }

        pub(crate) fn withdraw(&self) {
            self.files.borrow_mut().clear();
        }
    }

    impl Drop for Feeds {
        fn drop(&mut self) {
            game_updates::TEST_KEY.with(|k| *k.borrow_mut() = None);
        }
    }

    fn block<T>(f: impl std::future::Future<Output = T>) -> T {
        tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(f)
    }

    fn reopen(data: &Path) -> DesktopApp {
        let mut app = DesktopApp::new(data.into());
        app.install(&PackSource::Onepiece).unwrap();
        app
    }

    fn version(app: &DesktopApp) -> String {
        app.app.pack_info(ID).unwrap().pack_version
    }

    /// Install one card release into `data` (for other modules' tests). Returns its key and folder.
    pub(crate) fn installed_sample(data: &Path, v: &str) -> (PublicKey, PathBuf) {
        let feeds = Feeds::new();
        let signed = feeds.release(v, &package(v, &[]));
        let tar = package(v, &[]);
        install(data, &signed, &tar, &feeds.signer.public()).unwrap();
        (feeds.signer.public(), data.join(ROOT).join(v))
    }

    #[test]
    fn installs_automatically_from_the_signed_feed_and_keeps_working_offline() {
        let data = tempfile::tempdir().unwrap();
        let feeds = Feeds::new();
        let rules = game_updates::pin()["version"].as_str().unwrap().to_owned();
        // Offline first launch: practice decks only, and the status says the list isn't installed.
        let mut app = reopen(data.path());
        assert_eq!(version(&app), rules);
        assert!(block(fetch_channel(data.path(), None, false, &feeds)).is_err());
        assert!(status(&app)["version"].is_null());
        app.hub.start(hub_request::practice("offline"), || 3).unwrap();
        drop(app);
        // Online: the stable feed installs 1.0.0 with no account.
        feeds.publish("1.0.0", &[]);
        let notice = block(fetch_channel(data.path(), None, false, &feeds)).unwrap().unwrap();
        assert_eq!(notice, "New card list 1.0.0 · Test cards");
        assert!(feeds.asked.borrow().iter().all(|u| u.starts_with("https://github.com/pyrotank41/tcggym-onepiece-cards/")));
        assert!(block(fetch_channel(data.path(), None, false, &feeds)).unwrap().is_none());
        let app = reopen(data.path());
        assert_eq!(version(&app), format!("{rules}+cards.1.0.0"));
        assert_eq!(status(&app)["version"], "1.0.0");
        assert!(app.app.pack_info(ID).unwrap().cards.iter().any(|c| c.id == "TC-R01"));
        drop(app);
        // The source is withdrawn (404): what is installed keeps working.
        feeds.withdraw();
        assert!(block(fetch_channel(data.path(), None, false, &feeds)).is_err());
        assert_eq!(version(&reopen(data.path())), format!("{rules}+cards.1.0.0"));
    }

    mod hub_request {
        use serde_json::{Value, json};
        pub type Request = crate::hub::Request;
        /// The two practice decks of the rules alone.
        pub fn practice(name: &str) -> Request {
            serde_json::from_value(json!({
                "pack_id": "onepiece-ruleset", "human_seat": 0, "decks": ["test-red", "test-green"],
                "hub": {"match_id": name, "mode": "program", "level": "regular", "custom_decks": []}
            }))
            .unwrap()
        }
        /// The same two lists as player decks, for a catalog with card data (which has no practice decks).
        pub fn with_cards(name: &str) -> Request {
            let files = crate::hub::public_files(&tcggym_app::dto::PackSource::Onepiece).unwrap();
            let deck = |color: &str| {
                let list: Value = serde_json::from_str(&files.iter().find(|(p, _)| p.ends_with(&format!("decks/test-{color}.json"))).unwrap().1).unwrap();
                let cards: Vec<Value> = list["cards"].as_array().unwrap().iter()
                    .map(|e| json!([if e["id"] == "TC-DON" { "DON" } else { e["id"].as_str().unwrap() }, e["count"]]))
                    .collect();
                json!({"id": format!("local-{color}"), "name": color, "cards": cards})
            };
            serde_json::from_value(json!({
                "pack_id": "onepiece-ruleset", "human_seat": 0, "decks": ["local-red", "local-green"],
                "hub": {"match_id": name, "mode": "program", "level": "regular", "format": "standard-2026-11-27",
                        "custom_decks": [deck("red"), deck("green")]}
            }))
            .unwrap()
        }
    }

    #[test]
    fn a_valid_signature_does_not_authorize_another_game() {
        let feeds = Feeds::new();
        let tar = package("1.0.0", &[]);
        let feed = feeds.release("1.0.0", &tar);
        let key = feeds.signer.public();
        let mut release = cards::verify(&feed, &key, ENGINE).unwrap();
        assert_eq!(release.pack_id, ID);
        release.pack_id = "gin-rummy".into();
        let wrong = feeds.signer.sign(&serde_json::to_string(&release).unwrap());
        assert!(cards::verify(&wrong, &key, ENGINE).is_err());
        assert!(cards::unpack(&release, &tar, ENGINE).is_err());
    }

    #[test]
    fn bad_signature_and_tampered_tar_install_nothing() {
        let data = tempfile::tempdir().unwrap();
        let feeds = Feeds::new();
        let signed = feeds.publish("1.0.0", &[]);
        let key = feeds.signer.public();
        let tar = package("1.0.0", &[]);
        let altered = String::from_utf8(signed.clone()).unwrap().replace("Test cards", "Other notes");
        assert_eq!(install(data.path(), altered.as_bytes(), &tar, &key).unwrap_err(), BAD);
        let other = game_updates::tests::TestSigner::new().public();
        assert_eq!(install(data.path(), &signed, &tar, &other).unwrap_err(), BAD);
        let mut bad_tar = tar.clone();
        let at = bad_tar.len() / 3;
        bad_tar[at] ^= 1;
        assert_eq!(install(data.path(), &signed, &bad_tar, &key).unwrap_err(), BAD);
        // The feed serves a tampered archive: refused, nothing kept.
        let url = format!("{}/releases/download/v1.0.0/tcggym-onepiece-cards-v1.0.0.tar", repo());
        feeds.files.borrow_mut().insert(url, bad_tar);
        assert!(block(fetch_channel(data.path(), None, false, &feeds)).is_err());
        assert!(installed(data.path(), &key).is_empty());
        assert!(fs::read_dir(data.path().join(ROOT)).map_or(true, |d| d.count() == 0));
        // A corrupted install is skipped at start, and practice decks still load.
        install(data.path(), &signed, &tar, &key).unwrap();
        fs::write(data.path().join(ROOT).join("1.0.0").join("cards.tar"), b"broken").unwrap();
        let app = reopen(data.path());
        assert!(!version(&app).contains("+cards."));
        assert!(status(&app)["version"].is_null());
    }

    #[test]
    fn feeds_carry_only_their_own_track_and_never_go_backwards() {
        let data = tempfile::tempdir().unwrap();
        let feeds = Feeds::new();
        let key = feeds.signer.public();
        let stable = feeds.release("1.0.0", &package("1.0.0", &[]));
        let beta = feeds.release("1.0.1-beta.1", &package("1.0.1-beta.1", &["TC-PV1"]));
        assert_eq!(newer(data.path(), &key, vec![(beta.clone(), false)]).err().unwrap(), BAD);
        assert_eq!(newer(data.path(), &key, vec![(stable.clone(), true)]).err().unwrap(), BAD);
        let (_, found) = newer(data.path(), &key, vec![(stable.clone(), false), (beta.clone(), true)]).unwrap().unwrap();
        assert_eq!(found.version, "1.0.1-beta.1");
        // A stable archive with a preview card is refused.
        let mixed_tar = package("1.0.2", &["TC-PV1"]);
        let mixed = feeds.release("1.0.2", &mixed_tar);
        assert_eq!(install(data.path(), &mixed, &mixed_tar, &key).unwrap_err(), BAD);
        assert!(installed(data.path(), &key).is_empty());
        // Once 1.0.1 stable is installed, the 1.0.1 beta would only go backwards.
        let official = feeds.release("1.0.1", &package("1.0.1", &[]));
        install(data.path(), &official, &package("1.0.1", &[]), &key).unwrap();
        assert!(newer(data.path(), &key, vec![(stable.clone(), false), (beta.clone(), true)]).unwrap().is_none());
        // Nothing older on its own track either: a newer beta installed skips an older beta.
        let other = tempfile::tempdir().unwrap();
        let beta2 = feeds.release("1.0.2-beta.2", &package("1.0.2-beta.2", &[]));
        install(other.path(), &beta2, &package("1.0.2-beta.2", &[]), &key).unwrap();
        let beta1 = feeds.release("1.0.2-beta.1", &package("1.0.2-beta.1", &[]));
        assert!(newer(other.path(), &key, vec![(beta1, true)]).unwrap().is_none());
        // A stable release below that beta is another track and still installs.
        let (_, found) = newer(other.path(), &key, vec![(stable, false)]).unwrap().unwrap();
        assert_eq!(found.version, "1.0.0");
    }

    #[test]
    fn preview_cards_come_from_the_beta_card_track_with_beta_rules_only() {
        let data = tempfile::tempdir().unwrap();
        let feeds = Feeds::new();
        feeds.publish("1.0.0", &[]);
        feeds.publish("1.0.1-beta.1", &["TC-PV1"]);
        // Beta off: the beta feed is not even asked.
        block(fetch_channel(data.path(), None, false, &feeds)).unwrap().unwrap();
        assert!(feeds.asked.borrow().iter().all(|u| !u.contains("beta")));
        let notice = block(fetch_channel(data.path(), None, true, &feeds)).unwrap().unwrap();
        assert!(notice.starts_with("New card list 1.0.1-beta.1 (Preview cards beta)"), "{notice}");
        let key = feeds.signer.public();
        let releases = installed(data.path(), &key);
        assert_eq!(releases.len(), 2);
        let beta_cards = &releases[1];
        let stable_rules = crate::hub::public_files(&PackSource::Onepiece).unwrap();
        let has = |files: &Files| files.iter().any(|(p, _)| p == "cards/TC-PV1.json");
        assert!(!has(&beta_cards.combine(&stable_rules).unwrap().unwrap()));
        let mut beta_rules = stable_rules.clone();
        for (path, body) in &mut beta_rules {
            if path == "manifest.json" {
                *body = body.replace("\"0.1.1\"", "\"0.1.2-beta.1\"");
            }
        }
        let standard = stable_rules.iter().find(|(p, _)| p == "formats/standard-2026-11-27.json").unwrap().1.clone();
        let mut preview: Value = serde_json::from_str(&standard).unwrap();
        preview["id"] = "preview-2026-11-27".into();
        preview["allow_preview"] = true.into();
        beta_rules.push(("formats/preview-2026-11-27.json".into(), preview.to_string()));
        let combined = beta_cards.combine(&beta_rules).unwrap().unwrap();
        assert!(has(&combined));
        let manifest = &combined.iter().find(|(p, _)| p == "manifest.json").unwrap().1;
        assert!(manifest.contains("0.1.2-beta.1+cards.1.0.1-beta.1"), "{manifest}");
        // New games follow the channel: stable cards while Preview cards (beta) is off.
        let app = reopen(data.path());
        assert!(version(&app).ends_with("+cards.1.0.0"));
        game_updates::set_beta(data.path(), true).unwrap();
        let app = reopen(data.path());
        assert!(version(&app).ends_with("+cards.1.0.1-beta.1"));
        // Stable rules have no Preview format, so the preview card stays out.
        assert!(app.app.pack_info(ID).unwrap().cards.iter().all(|c| c.id != "TC-PV1"));
    }

    #[test]
    fn community_source_is_unverified_separate_and_removable() {
        let data = tempfile::tempdir().unwrap();
        let feeds = Feeds::new();
        feeds.publish("1.0.0", &[]);
        block(fetch_channel(data.path(), None, false, &feeds)).unwrap();
        let mut app = reopen(data.path());
        let official = version(&app);
        // Not a card package: refused, nothing stored.
        assert!(set_community(data.path(), b"not a tar").is_err());
        assert!(!data.path().join(COMMUNITY).exists());
        let tar = package("7.0.0", &[]);
        let cards = set_community(data.path(), &tar).unwrap();
        reload(&mut app, false).unwrap();
        let sha = format!("{:x}", <sha2::Sha256 as sha2::Digest>::digest(&tar));
        let rules = game_updates::pin()["version"].as_str().unwrap().to_owned();
        assert_eq!(version(&app), format!("{rules}+community.{}", &sha[..12]));
        assert_eq!(cards.label, format!("community.{}", &sha[..12]));
        // Never stored with, or counted as, official card releases.
        let state = status(&app);
        assert_eq!(state["version"], "1.0.0");
        assert_eq!(state["community"]["version"], "7.0.0");
        assert_eq!(installed(data.path(), &feeds.signer.public()).len(), 1);
        assert!(!data.path().join(ROOT).join("7.0.0").exists());
        // A game on it saves and reopens after a restart while it is set.
        let start = app.hub.start(hub_request::with_cards("community"), || 5).unwrap();
        let saved = app.save(start["game_id"].as_u64().unwrap() as u32).unwrap();
        // Not while a match is open.
        reload(&mut app, false).unwrap();
        assert!(app.pending_release);
        drop(app);
        let mut app = reopen(data.path());
        assert!(version(&app).contains("+community."));
        assert!(app.load(&saved.id).is_ok());
        // Remove returns to official cards.
        remove_community(data.path()).unwrap();
        reload(&mut app, false).unwrap();
        app.hub.close(0);
        let app = reopen(data.path());
        assert_eq!(version(&app), official);
        assert!(status(&app)["community"].is_null());
        assert!(public_link("http://example.org/cards.tar").is_err());
        assert!(public_link("https://example.org/cards.zip").is_err());
        assert!(public_link("https://example.org/cards.tar").is_ok());
    }

    #[test]
    fn a_room_version_fetches_missing_rules_and_cards_from_their_version_feeds() {
        let data = tempfile::tempdir().unwrap();
        let feeds = Feeds::new();
        // Version 1.0.0 is only in its own per-version feed, not the latest feed.
        feeds.release("1.0.0", &package("1.0.0", &[]));
        let rules = game_updates::pin()["version"].as_str().unwrap().to_owned();
        let wanted = format!("{rules}+cards.1.0.0");
        block(fetch_for_room(data.path(), &wanted, true, &feeds)).unwrap();
        assert_eq!(
            feeds.asked.borrow()[0],
            "https://github.com/pyrotank41/tcggym-onepiece-cards/releases/download/v1.0.0/onepiece-cards.json"
        );
        let app = reopen(data.path());
        assert!(app.hub.version_files(ID, &wanted).is_ok());
        // Already here: nothing is downloaded again.
        feeds.asked.borrow_mut().clear();
        block(fetch_for_room(data.path(), &wanted, true, &feeds)).unwrap();
        assert!(feeds.asked.borrow().is_empty());
        // Missing rules are fetched from the rules repository's per-version feed.
        let beta = "0.1.2-beta.1";
        let files = game_updates::tests::beta_files(beta);
        let tar = game_updates::tests::tar_of(&files);
        let rules_repo = game_updates::pin()["repo"].as_str().unwrap().to_owned();
        feeds.files.borrow_mut().insert(format!("{rules_repo}/releases/download/v{beta}/onepiece.json"), feeds.signer.rules_release(beta, &tar));
        feeds.files.borrow_mut().insert("https://example.invalid/game.tar".into(), tar);
        let wanted = format!("{beta}+cards.1.0.0");
        block(fetch_for_room(data.path(), &wanted, false, &feeds)).unwrap();
        let app = reopen(data.path());
        assert!(app.hub.version_files(ID, &wanted).is_ok());
        // A community source or an unknown version is never fetched.
        assert!(block(fetch_for_room(data.path(), &format!("{rules}+community.abcdefabcdef"), true, &feeds)).is_err());
        assert!(block(fetch_for_room(data.path(), &format!("{rules}+cards.9.9.9"), true, &feeds)).is_err());
    }

    #[test]
    fn old_saves_and_card_version_saves_reopen_after_restart() {
        let data = tempfile::tempdir().unwrap();
        let feeds = Feeds::new();
        // A 0.1.x save made with rules only.
        let mut app = reopen(data.path());
        let start = app.hub.start(hub_request::practice("rules-only"), || 7).unwrap();
        let id = start["game_id"].as_u64().unwrap() as u32;
        let rules_only = app.save(id).unwrap();
        app.hub.close(id);
        drop(app);
        feeds.publish("1.0.0", &[]);
        block(fetch_channel(data.path(), None, false, &feeds)).unwrap();
        let mut app = reopen(data.path());
        let combined = app.hub.start(hub_request::with_cards("with-cards"), || 8).unwrap();
        assert!(combined["hub"]["rules_version"].as_str().unwrap().ends_with("+cards.1.0.0"));
        let id = combined["game_id"].as_u64().unwrap() as u32;
        let with_cards = app.save(id).unwrap();
        app.hub.close(id);
        let ended = app.hub.start(hub_request::with_cards("replay-cards"), || 9).unwrap();
        let ended_id = ended["game_id"].as_u64().unwrap() as u32;
        let over = app.hub.concede(ended_id).unwrap();
        app.finished(over).unwrap();
        app.export(ended_id, None).unwrap();
        drop(app);
        // A newer card release does not change the old ones.
        feeds.publish("1.0.1", &[]);
        block(fetch_channel(data.path(), None, false, &feeds)).unwrap();
        let mut app = reopen(data.path());
        assert!(version(&app).ends_with("+cards.1.0.1"));
        let old = app.load(&rules_only.id).unwrap();
        assert_eq!(old["observation"]["pack_hash"], start["observation"]["pack_hash"]);
        let again = app.load(&with_cards.id).unwrap();
        assert_eq!(again["observation"], combined["observation"]);
        let listing = app.archives().into_iter().find(|a| a.id.contains("replay-cards")).unwrap();
        let replay = app.open(&ReplaySource::Saved { id: listing.id }).unwrap();
        let frame = app.hub.frame(&app.app, replay.replay_id, 0, 0).unwrap();
        assert_eq!(frame.observation.pack_hash, ended["observation"]["pack_hash"]);
        assert!(frame.observation.pack_version.ends_with("+cards.1.0.0"));
    }

    #[test]
    fn a_version_already_installed_is_kept_and_not_fetched_again() {
        let data = tempfile::tempdir().unwrap();
        let feeds = Feeds::new();
        let key = feeds.signer.public();
        let signed = feeds.publish("1.0.0", &[]);
        let tar = package("1.0.0", &[]);
        install(data.path(), &signed, &tar, &key).unwrap();
        let folder = data.path().join(ROOT).join("1.0.0");
        fs::write(folder.join("marker"), "first").unwrap();
        // A second install of the same verified version (a room join racing the background check) succeeds in place.
        install(data.path(), &signed, &tar, &key).unwrap();
        assert_eq!(fs::read_to_string(folder.join("marker")).unwrap(), "first");
        feeds.asked.borrow_mut().clear();
        assert!(block(fetch_channel(data.path(), Some("1.0.0"), false, &feeds)).unwrap().is_none());
        assert!(feeds.asked.borrow().is_empty());
        // The two paths take turns: both finish and one copy remains.
        let wanted = format!("{}+cards.1.0.0", game_updates::pin()["version"].as_str().unwrap());
        block(async {
            let (a, b) = tokio::join!(
                fetch_channel(data.path(), Some("1.0.0"), false, &feeds),
                fetch_for_room(data.path(), &wanted, true, &feeds)
            );
            a.unwrap();
            b.unwrap();
        });
        assert_eq!(installed(data.path(), &key).len(), 1);
    }

    #[test]
    fn a_community_source_that_does_not_fit_the_current_rules_says_so() {
        let data = tempfile::tempdir().unwrap();
        let feeds = Feeds::new();
        feeds.publish("1.0.0", &[]);
        block(fetch_channel(data.path(), None, false, &feeds)).unwrap();
        // Beta rules 0.1.2-beta.1 are installed, but Preview cards (beta) is off.
        let beta = "0.1.2-beta.1";
        let rules_tar = game_updates::tests::tar_of(&game_updates::tests::beta_files(beta));
        let rules_repo = game_updates::pin()["repo"].as_str().unwrap().to_owned();
        feeds.files.borrow_mut().insert(format!("{rules_repo}/releases/download/v{beta}/onepiece.json"), feeds.signer.rules_release(beta, &rules_tar));
        feeds.files.borrow_mut().insert("https://example.invalid/game.tar".into(), rules_tar);
        block(game_updates::fetch_channel(data.path(), Some(beta), false, &feeds)).unwrap();
        // A community package that needs those beta rules.
        set_community(data.path(), &package_with("7.0.0", &[], beta, None)).unwrap();
        let mut app = reopen(data.path());
        assert!(version(&app).ends_with("+cards.1.0.0"));
        assert_eq!(status(&app)["problem"], COMMUNITY_RULES);
        assert_eq!(COMMUNITY_RULES, "This community card source doesn't work with the current game rules.");
        game_updates::apply_channel(&mut app, Some(true), false).unwrap();
        assert!(version(&app).contains("+community."));
        assert!(status(&app)["problem"].is_null());
        // A package that doesn't fit any installed rules is refused outright.
        assert!(set_community(data.path(), &package_with("8.0.0", &[], "9.0.0", None)).is_err());
    }

    #[test]
    fn room_server_and_desktop_agree_on_the_card_version() {
        use tcggym_server::{Manifest, for_format, host};
        let data = tempfile::tempdir().unwrap();
        let feeds = Feeds::new();
        feeds.publish("1.0.0", &[]);
        block(fetch_channel(data.path(), None, false, &feeds)).unwrap();
        let app = reopen(data.path());
        // The server reads the same `<V>/{signed.json, cards.tar}` layout (TCGGYM_CARD_RELEASES).
        let key = feeds.signer.public();
        let releases = host::card_releases(&data.path().join(ROOT), &key).unwrap();
        let rules = vec![crate::hub::public_files(&PackSource::Onepiece).unwrap()];
        let server = host::Server::from_catalogs(host::with_cards(rules.clone(), &releases).unwrap()).unwrap();
        for format in [None, Some("standard-2026-11-27"), Some("extra-2026-11-27")] {
            let game = tcggym_engine::Game::load(&for_format(app.hub.catalog_files(ID).unwrap(), format).unwrap()).unwrap();
            assert!(game.manifest.pack_version.ends_with("+cards.1.0.0"));
            let pin = Manifest::new(&game);
            let hosted = server.matching_game(&pin).unwrap();
            assert_eq!((Manifest::new(&hosted), &hosted.pack_hash), (pin, &game.pack_hash));
        }
        // Neither an unrelated game with the same version nor a distinct catalog
        // of that version may suppress the signed combination.
        let combined = releases[0].combine(&rules[0]).unwrap().unwrap();
        let mut other = combined.clone();
        let text = &mut other.iter_mut().find(|(p, _)| p == "manifest.json").unwrap().1;
        *text = text.replace("onepiece-ruleset", "different-game");
        let mut distinct = combined.clone();
        distinct.push(("formats/alternate.json".into(), r#"{"id":"alternate","version":"1","banned":[],"restricted":[]}"#.into()));
        let catalogs = host::with_cards(vec![rules[0].clone(), other, distinct], &releases).unwrap();
        assert_eq!(catalogs.len(), 4);
        assert!(catalogs.contains(&combined));
        assert_eq!(host::with_cards(vec![rules[0].clone(), combined], &releases).unwrap().len(), 2);
        // Rules alone still match too.
        let practice = tcggym_engine::Game::load(&rules[0]).unwrap();
        assert!(server.matching_game(&Manifest::new(&practice)).is_some());
        // Another card version is a different game.
        let other = tempfile::tempdir().unwrap();
        feeds.publish("1.0.1", &[]);
        block(fetch_channel(other.path(), None, false, &feeds)).unwrap();
        let newer = reopen(other.path());
        let game = tcggym_engine::Game::load(newer.hub.catalog_files(ID).unwrap()).unwrap();
        assert!(game.manifest.pack_version.ends_with("+cards.1.0.1"));
        assert!(server.matching_game(&Manifest::new(&game)).is_none());
        // A damaged card release stops the server instead of being skipped.
        fs::create_dir_all(data.path().join(ROOT).join("9.9.9")).unwrap();
        assert!(host::card_releases(&data.path().join(ROOT), &key).unwrap_err().contains("9.9.9"));
        assert!(host::card_releases(&data.path().join("missing"), &key).is_err());
        let empty = tempfile::tempdir().unwrap();
        assert!(host::card_releases(empty.path(), &key).unwrap_err().contains("No card releases"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let locked = tempfile::tempdir().unwrap();
            fs::create_dir(locked.path().join("1.0.0")).unwrap();
            fs::set_permissions(locked.path(), fs::Permissions::from_mode(0o000)).unwrap();
            let refused = host::card_releases(locked.path(), &key);
            fs::set_permissions(locked.path(), fs::Permissions::from_mode(0o700)).unwrap();
            assert!(refused.is_err());
        }
        // A combination that is below `min_rules` or doesn't load is skipped, and the server still starts.
        let later = cards::community(&package_with("2.0.0", &[], "9.0.0", None), ENGINE).unwrap();
        let broken = cards::community(&package_with("3.0.0", &[], "0.1.1", Some("TC-ODD")), ENGINE).unwrap();
        assert!(broken.combine(&rules[0]).unwrap().is_some());
        let catalogs = host::with_cards(rules.clone(), &[later, broken]).unwrap();
        assert_eq!(catalogs.len(), 1);
        host::Server::from_catalogs(catalogs).unwrap();
    }

    /// Check a real card release before publishing. `TCGGYM_CARD_CANDIDATE` = a folder with
    /// `onepiece-cards.json` (or `onepiece-cards-beta.json`) and the tar; `TCGGYM_CARD_DECK_A/B` = two deck
    /// exports. With `TCGGYM_PRIVATE_ROOM_DIR` (an unpacked room catalog made with the private 1.0.0
    /// package) the combined game must be identical, so old rooms, saves and replays still match.
    #[test]
    #[ignore = "requires an external signed card release and two decks"]
    fn public_card_candidate() {
        let candidate = PathBuf::from(std::env::var_os("TCGGYM_CARD_CANDIDATE").unwrap());
        let key = match std::env::var_os("TCGGYM_CARD_TEST_PUBLIC_KEY") {
            Some(path) => cards::decode_key(&fs::read_to_string(path).unwrap()).unwrap(),
            None => cards::pinned_key().unwrap(),
        };
        game_updates::TEST_KEY.with(|k| *k.borrow_mut() = Some(key.clone()));
        let feed = fs::read(candidate.join("onepiece-cards.json"))
            .or_else(|_| fs::read(candidate.join("onepiece-cards-beta.json")))
            .unwrap();
        let release = cards::verify(&feed, &key, ENGINE).unwrap();
        let tar = fs::read(candidate.join(format!("tcggym-onepiece-cards-v{}.tar", release.version))).unwrap();
        let data = tempfile::tempdir().unwrap();
        install(data.path(), &feed, &tar, &key).unwrap();
        let mut app = reopen(data.path());
        let game = app.hub.catalog(ID).unwrap();
        assert!(game.manifest.pack_version.ends_with(&format!("+cards.{}", release.version)));
        assert!(game.cards.iter().all(|c| c.block.is_some() && c.needs.is_empty()));
        if let Some(room) = std::env::var_os("TCGGYM_PRIVATE_ROOM_DIR") {
            let files = tcggym_app::files::read_pack_files(Path::new(&room)).unwrap();
            let old = tcggym_engine::Game::load(&files).unwrap();
            assert_eq!(old.pack_hash, game.pack_hash);
            assert_eq!(tcggym_server::Manifest::new(&old), tcggym_server::Manifest::new(&game));
        }
        let mut decks = Vec::new();
        let formats: Vec<_> = game.formats.iter().filter(|f| f.effective_on.is_some() && !f.allow_preview).map(|f| f.id.clone()).collect();
        for (i, name) in ["TCGGYM_CARD_DECK_A", "TCGGYM_CARD_DECK_B"].iter().enumerate() {
            let input: Value = serde_json::from_slice(&fs::read(std::env::var_os(name).unwrap()).unwrap()).unwrap();
            let deck = json!({"id":format!("local-{i}"),"name":format!("Player {i}"),"cards":input["cards"]});
            for format in &formats {
                app.hub.validate(ID, serde_json::from_value(deck.clone()).unwrap(), Some(format)).unwrap();
            }
            decks.push(deck);
        }
        // Rotation and the ban list still apply to the public card list.
        let standard = game.formats.iter().find(|f| f.id == "standard-2026-11-27").unwrap();
        let rotated = game.cards.iter().find(|c| c.block.as_deref() == Some("1") && !standard.banned.contains(&c.id)).unwrap();
        let banned = standard.banned.iter().find(|id| game.card(id).is_some()).unwrap();
        for (number, reason) in [(&rotated.id, "rotated out"), (banned, "is banned")] {
            let mut deck = decks[0].clone();
            deck["cards"][0] = json!([number, 1]);
            let err = app.hub.validate(ID, serde_json::from_value(deck).unwrap(), Some(&standard.id)).unwrap_err();
            assert!(err.contains(reason), "{err}");
        }
        let mut played = 0;
        for format in &formats {
            let request = serde_json::from_value(json!({
                "pack_id":ID,"decks":["local-0","local-1"],"human_seat":0,
                "hub":{"match_id":format!("check-{format}"),"mode":"program","level":"regular",
                "custom_decks":decks,"format":format}
            }))
            .unwrap();
            let mut state = app.hub.start(request, || 42).unwrap();
            let id = state["game_id"].as_u64().unwrap() as u32;
            for _ in 0..24 {
                state = if state["status"] == "waiting-for-opponent" {
                    app.hub.program(id).unwrap()
                } else {
                    let choice = serde_json::from_value(state["observation"]["view"]["legal_choices"][0].clone()).unwrap();
                    app.hub.choose(id, choice).unwrap()
                };
            }
            let save = app.save(id).unwrap();
            app.hub.close(id);
            let mut again = reopen(data.path());
            assert_eq!(again.load(&save.id).unwrap()["observation"], state["observation"]);
            played += 1;
        }
        println!("{} cards, version {}, {played} of {} formats played, offline save reopened", release.count, release.version, formats.len());
        game_updates::TEST_KEY.with(|k| *k.borrow_mut() = None);
    }
}
