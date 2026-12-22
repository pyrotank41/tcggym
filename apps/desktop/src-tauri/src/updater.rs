//! Download and verify once. Try a compatible interface in memory before
//! committing the signed app bundle. A native change needs a separate relaunch.
use crate::live_ui::{self, Active, Bundle};
use tauri::Manager;
use serde::Serialize;
use std::sync::Mutex;
use tauri::ipc::Channel;
use tauri::{AppHandle, State};
use tauri_plugin_updater::{Update, UpdaterExt};

#[derive(Default)]
pub struct UpdateState {
    pub active: Active,
    flow: Mutex<Flow>,
}

struct Download {
    update: Update,
    bytes: Vec<u8>,
    ui: Option<Bundle>,
}

#[derive(Default)]
struct Flow {
    offer: Option<Update>,
    staged: Option<Download>,
    trial: Option<Trial>,
    current: Option<String>,
    failed: Option<String>,
    installed: bool,
}

struct Trial {
    download: Download,
    previous: Option<Bundle>,
}

impl UpdateState {
    fn lock(&self) -> Res<std::sync::MutexGuard<'_, Flow>> {
        self.flow.lock().map_err(|_| "The updater is unavailable.".into())
    }

    fn rollback(&self, version: &str) -> bool {
        let Ok(mut flow) = self.lock() else { return false };
        if flow.trial.as_ref().is_none_or(|trial| trial.download.update.version != version) { return false; }
        let Some(trial) = flow.trial.take() else { return false };
        *self.active.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = trial.previous;
        flow.failed = Some(version.into());
        true
    }
}

fn between_games(app: &AppHandle) -> Res<()> {
    crate::with_shell(&app.state(), |shell| {
        if shell.hub.has_live_game() || shell.app.has_live_game() {
            return Err("Finish the current game first.".into());
        }
        Ok(())
    })?;
    if app.state::<crate::art::ArtState>().0.lock().map_err(|_| "Art unavailable")?.is_some() {
        return Err("Wait for the card images to finish downloading.".into());
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    pub version: String,
    pub current_version: String,
    pub notes: Option<String>,
    pub date: Option<String>,
}

/// Download progress, sent to the window while an update downloads.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(tag = "event", rename_all = "camelCase")]
pub enum Progress {
    Started { total: Option<u64> },
    Chunk { downloaded: u64 },
    Finished,
}

type Res<T> = Result<T, String>;

/// Only an HTTPS address with a host is accepted; the updater itself refuses anything else.
pub fn parse_endpoint(raw: &str) -> Res<url::Url> {
    let u = url::Url::parse(raw.trim()).map_err(|_| "That update server address is not a valid web address.".to_string())?;
    if u.scheme() != "https" || u.host_str().is_none() {
        return Err("The update server address must start with https://.".into());
    }
    Ok(u)
}

/// Plain-language text for the player. The first line of the technical reason stays in brackets.
pub fn friendly(e: &tauri_plugin_updater::Error) -> String {
    use tauri_plugin_updater::Error as E;
    match e {
        E::Reqwest(_) | E::Network(_) => "Can't reach the update server. Check your internet connection.".into(),
        E::ReleaseNotFound => "The update server has no update information yet.".into(),
        E::TargetNotFound(_) | E::TargetsNotFound(_) => "The update server has no version for this computer's type.".into(),
        E::Minisign(_) | E::Base64(_) | E::SignatureUtf8(_) | E::SignedVersionMismatch { .. } | E::MissingSignedVersion => {
            "The update did not pass its safety check (signature), so it was not installed.".into()
        }
        E::InsecureTransportProtocol => "This update server address must use https.".into(),
        E::EmptyEndpoints => "No update server address is set.".into(),
        E::Serialization(_) | E::Semver(_) | E::InvalidUpdaterFormat => "The update server answered, but not in a form this app understands.".into(),
        other => format!("The update could not be completed ({other})."),
    }
}

// Minisign signs (file signature || trusted comment) separately from the
// archive. Authenticate the version before advertising it.
// Tauri also verifies the entire file and version on download.
fn signed_offer(encoded: &str, version: &str) -> Option<()> {
    use base64::{engine::general_purpose::STANDARD, Engine};
    use ring::signature::{UnparsedPublicKey, ED25519};

    let config: serde_json::Value = serde_json::from_str(include_str!("../tauri.conf.json")).ok()?;
    let public = STANDARD.decode(config["plugins"]["updater"]["pubkey"].as_str()?).ok()?;
    let public = STANDARD.decode(std::str::from_utf8(&public).ok()?.lines().nth(1)?).ok()?;
    let envelope = STANDARD.decode(encoded).ok()?;
    let mut lines = std::str::from_utf8(&envelope).ok()?.lines();
    let file = STANDARD.decode(lines.nth(1)?).ok()?;
    let comment = lines.next()?.strip_prefix("trusted comment: ")?;
    let global = STANDARD.decode(lines.next()?).ok()?;
    if public.len() != 42 || file.len() != 74 || &file[..2] != b"ED" || file[2..10] != public[2..10] {
        return None;
    }
    let mut versions = comment.split_ascii_whitespace().filter_map(|s| s.strip_prefix("version:"));
    if versions.next()? != version || versions.next().is_some() {
        return None;
    }
    let message = [&file[10..], comment.as_bytes()].concat();
    UnparsedPublicKey::new(&ED25519, &public[10..]).verify(&message, &global).ok()
}

fn info(u: &Update) -> UpdateInfo {
    UpdateInfo {
        version: u.version.clone(),
        current_version: u.current_version.clone(),
        notes: u.body.clone().filter(|s| !s.trim().is_empty()),
        date: u.date.map(|d| d.date().to_string()),
    }
}

#[tauri::command]
pub fn app_version(app: AppHandle) -> String {
    app.state::<UpdateState>().lock().ok().and_then(|f| f.current.clone()).unwrap_or_else(|| app.package_info().version.to_string())
}

#[tauri::command]
pub async fn update_check(app: AppHandle, state: State<'_, UpdateState>, endpoint: String) -> Res<Option<UpdateInfo>> {
    let url = parse_endpoint(&endpoint)?;
    let current = app_version(app.clone());
    let baseline = semver::Version::parse(&current).map_err(|_| "Unknown running version.")?;
    let updater = app
        .updater_builder()
        .version_comparator(move |_, remote| remote.version > baseline)
        .endpoints(vec![url])
        .map_err(|e| friendly(&e))?
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|e| friendly(&e))?;
    let found = updater.check().await.map_err(|e| friendly(&e))?;
    let mut flow = state.lock()?;
    if flow.trial.is_some() || flow.installed { return Err("An update is already in progress.".into()); }
    if found.as_ref().is_some_and(|u| Some(&u.version) == flow.failed.as_ref()) {
        return Err("The new interface could not start. The previous version was restored.".into());
    }
    if found.as_ref().is_some_and(|u| signed_offer(&u.signature, &u.version).is_none()) {
        flow.offer = None;
        return Err("The update version could not be verified.".into());
    }
    let mut out = found.as_ref().map(info);
    if let Some(i) = &mut out { i.current_version = current; }
    flow.offer = found;
    flow.staged = None;
    Ok(out)
}

/// macOS runs an app opened from its disk image, or straight from Downloads, from a read-only
/// folder. An update can't replace it there, so say what to do before downloading anything.
fn read_only_folder(folder: &std::path::Path) -> bool {
    tempfile::tempfile_in(folder).is_err_and(|e| e.kind() == std::io::ErrorKind::ReadOnlyFilesystem)
}

fn installed_somewhere_writable() -> Res<()> {
    // .../TCGgym.app/Contents/MacOS/tcggym-desktop: the folder that holds the app.
    let folder = std::env::current_exe().ok().and_then(|exe| exe.ancestors().nth(4).map(std::path::Path::to_path_buf));
    if cfg!(target_os = "macos") && folder.is_some_and(|f| read_only_folder(&f)) {
        return Err("Quit TCGgym, drag it into your Applications folder and open it from there. Then it can update.".into());
    }
    Ok(())
}

#[tauri::command]
pub async fn update_download(state: State<'_, UpdateState>, on_progress: Channel<Progress>) -> Res<()> {
    installed_somewhere_writable()?;
    let update = state.lock()?.offer.take().ok_or("Check for updates first.")?;
    let mut downloaded = 0u64;
    let chunk_ch = on_progress.clone();
    let _ = on_progress.send(Progress::Started { total: None });
    let mut started = false;
    let bytes = update
        .download(
            move |n, total| {
                if !started {
                    started = true;
                    let _ = chunk_ch.send(Progress::Started { total });
                }
                downloaded += n as u64;
                let _ = chunk_ch.send(Progress::Chunk { downloaded });
            },
            {
                let ch = on_progress.clone();
                move || {
                    let _ = ch.send(Progress::Finished);
                }
            },
        )
        .await
        .map_err(|e| friendly(&e))?;
    let ui = live_ui::compatible(&bytes).map_err(|_| "The update has an unreadable interface.")?;
    state.lock()?.staged = Some(Download { update, bytes, ui });
    Ok(())
}

fn reload(app: &AppHandle) -> Res<()> {
    app.get_webview_window("main").ok_or("No app window.")?.reload().map_err(|e| e.to_string())
}

/// True means the window is reloading in this process. False means a native restart is needed.
#[tauri::command]
pub async fn update_apply(app: AppHandle, state: State<'_, UpdateState>, restart: Option<bool>) -> Res<bool> {
    between_games(&app)?;
    let version = {
        let mut flow = state.lock()?;
        let mut download = flow.staged.take().ok_or("Download an update first.")?;
        let Some(ui) = download.ui.take().filter(|_| restart != Some(true)) else {
            download.update.install(&download.bytes).map_err(|e| friendly(&e))?;
            flow.installed = true;
            return Ok(false);
        };
        let version = download.update.version.clone();
        let previous = state.active.lock().map_err(|_| "The updater is unavailable.")?.replace(ui);
        flow.trial = Some(Trial { download, previous });
        version
    };
    if let Err(error) = reload(&app) {
        state.rollback(&version);
        return Err(error);
    }
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(20));
        if app.state::<UpdateState>().rollback(&version) { let _ = reload(&app); }
    });
    Ok(true)
}

/// Only the JS built for this release can acknowledge the trial. A missing
/// acknowledgement leaves the on-disk app untouched.
#[tauri::command]
pub async fn update_confirm(app: AppHandle, state: State<'_, UpdateState>, version: String) -> Res<()> {
    let mut flow = state.lock()?;
    let Some(trial) = flow.trial.as_ref() else {
        return if flow.failed.is_some() { Err("The previous interface was restored.".into()) } else { Ok(()) };
    };
    if version != trial.download.update.version { return Err("Waiting for the new interface.".into()); }
    if let Err(e) = trial.download.update.install(&trial.download.bytes) {
        drop(flow);
        if state.rollback(&version) { reload(&app)?; }
        return Err(friendly(&e));
    }
    flow.current = Some(version);
    flow.trial = None;
    Ok(())
}

#[tauri::command]
pub fn update_restart(app: AppHandle) -> Res<()> {
    between_games(&app)?;
    if !app.state::<UpdateState>().lock()?.installed { return Err("No update to restart into.".into()); }
    app.restart();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_https_addresses_are_accepted() {
        assert!(parse_endpoint("http://localhost:8767/tcggym/latest.json").is_err());
        assert!(parse_endpoint(" https://example.org/x.json ").is_ok());
        assert!(parse_endpoint("file:///etc/passwd").is_err());
        assert!(parse_endpoint("javascript:alert(1)").is_err());
        assert!(parse_endpoint("not a url").is_err());
        assert!(parse_endpoint("").is_err());
    }

    #[test]
    fn a_read_only_folder_is_told_apart_from_a_writable_or_missing_one() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!read_only_folder(dir.path()));
        assert!(!read_only_folder(&dir.path().join("missing")));
        // The macOS system volume is mounted read-only, like a disk image or a quarantined app.
        #[cfg(target_os = "macos")]
        assert!(read_only_folder(std::path::Path::new("/")));
        assert!(installed_somewhere_writable().is_ok());
    }

    #[test]
    fn errors_are_in_plain_language() {
        use tauri_plugin_updater::Error as E;
        assert_eq!(friendly(&E::Network("boom".into())), "Can't reach the update server. Check your internet connection.");
        assert!(friendly(&E::SignatureUtf8("x".into())).contains("safety check"));
        assert!(friendly(&E::ReleaseNotFound).contains("no update information"));
    }

    /// The configuration the app ships with: public key present, HTTPS required,
    /// updater artifacts created, and no private key material anywhere in it.
    #[test]
    fn shipped_config_is_wired_for_our_own_signed_updates() {
        let raw = include_str!("../tauri.conf.json");
        let v: serde_json::Value = serde_json::from_str(raw).unwrap();
        let u = &v["plugins"]["updater"];
        let key = u["pubkey"].as_str().unwrap();
        assert!(key.len() > 60 && !key.contains("PRIVATE") && !key.contains("REPLACE"));
        assert_eq!(u["dangerousInsecureTransportProtocol"], false);
        assert_eq!(u["requireSignedVersion"], true);
        assert_eq!(v["bundle"]["createUpdaterArtifacts"], true);
        assert_eq!(u["endpoints"][0], "https://github.com/pyrotank41/tcggym/releases/latest/download/latest.json");
        // The public key is a minisign key the verifier can parse.
        let decoded = String::from_utf8(base64_decode(key)).unwrap();
        minisign_verify::PublicKey::from_base64(decoded.lines().nth(1).unwrap()).expect("public key parses");
    }

    fn base64_decode(s: &str) -> Vec<u8> {
        use base64::Engine;
        base64::engine::general_purpose::STANDARD.decode(s).unwrap()
    }

    /// Release check (not run by default): every platform entry of a real feed carries a signature that
    /// verifies, with our public key, over the archive it points at.
    /// `TCGGYM_FEED_DIR=/path/to/update-feed/tcggym cargo test -p tcggym-desktop feed_signatures -- --ignored`
    #[test]
    #[ignore]
    fn feed_signatures_verify_with_the_public_key() {
        let dir = std::path::PathBuf::from(std::env::var("TCGGYM_FEED_DIR").expect("set TCGGYM_FEED_DIR"));
        let conf: serde_json::Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let pk_text = String::from_utf8(base64_decode(conf["plugins"]["updater"]["pubkey"].as_str().unwrap())).unwrap();
        let pk = minisign_verify::PublicKey::from_base64(pk_text.lines().nth(1).unwrap()).unwrap();
        let m: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(dir.join("latest.json")).unwrap()).unwrap();
        let mut n = 0;
        for (_, e) in m["platforms"].as_object().unwrap() {
            let name = e["url"].as_str().unwrap().rsplit('/').next().unwrap();
            let bytes = std::fs::read(dir.join(name)).unwrap();
            let sig = String::from_utf8(base64_decode(e["signature"].as_str().unwrap())).unwrap();
            let sig = minisign_verify::Signature::decode(&sig).unwrap();
            pk.verify(&bytes, &sig, false).expect("signature verifies");
            let version = m["version"].as_str().unwrap();
            let encoded = e["signature"].as_str().unwrap();
            assert!(signed_offer(encoded, version).is_some());
            assert!(signed_offer(encoded, "999.0.0").is_none());
            let altered = String::from_utf8(base64_decode(encoded)).unwrap().replace(
                &format!("version:{version}"), "version:999.0.0");
            use base64::Engine;
            assert!(signed_offer(&base64::engine::general_purpose::STANDARD.encode(altered), "999.0.0").is_none());
            let comment = sig.trusted_comment();
            assert!(comment.split_whitespace().any(|s| s.strip_prefix("version:") == Some(version)),
                "signature must bind the advertised version");
            if let Ok(runtime) = std::env::var("TCGGYM_TEST_RUNTIME") {
                let files = live_ui::read_bundle(&bytes, &runtime).unwrap().expect("compatible signed UI");
                assert!(files["index.html"].starts_with(b"<!doctype html>"));
            }
            // A flipped byte must fail.
            let mut bad = bytes.clone();
            bad[100] ^= 1;
            assert!(pk.verify(&bad, &sig, false).is_err());
            n += 1;
        }
        assert!(n >= 1);
    }
}
