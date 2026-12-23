//! Native disk access for the app's new sessions. Saves never cross the desktop bridge.
#[path = "../../../../crates/tcggym-app/src/access.rs"]
#[allow(dead_code)]
mod access;

use crate::hub::{self, Archive, Hub, Saved};
use access::Access;
use serde::Serialize;
use serde_json::Value;
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};
use tcggym_app::{App, dto::*, files};

pub struct DesktopApp {
    pub app: App,
    pub hub: Hub,
    pub data: PathBuf,
    pub access: Access,
    pub pending_release: bool,
    pub pending_pictures: bool,
    pub card_images: Option<crate::card_pictures::Images>,
    pub downloaded: Option<tcggym_server::download::Replay>,
}

impl DesktopApp {
    pub fn new(data: PathBuf) -> Self {
        Self {
            app: App::new(&data),
            hub: Hub::default(),
            access: Access::new(&data),
            pending_release: false,
            pending_pictures: false,
            card_images: None,
            downloaded: None,
            data,
        }
    }

    /// The interface loaded again and holds no game handles, so nothing can use the open games.
    /// Their saves stay, and can be opened.
    pub fn close_games(&mut self) {
        self.hub.close_all();
        self.app.close_games();
    }

    pub fn activate_pending(&mut self) -> Result<(), String> {
        if self.pending_release && !self.hub.has_live_game() && !self.app.has_live_game() {
            self.install(&PackSource::Onepiece)?;
        }
        Ok(())
    }

    pub fn retain_versions(&mut self) -> Result<Vec<(String, String)>, String> {
        if crate::game_updates::removed(&self.data) {
            return Err("Add Unofficial One Piece TCG from Home first.".into());
        }
        let key = crate::game_updates::key();
        let cards = key.as_ref().map(|key| crate::card_data::installed(&self.data, key)).unwrap_or_default();
        if !self.pending_pictures && !self.hub.has_live_game() && !self.app.has_live_game() {
            // Pictures never change a game: the newest valid package supplies faces for any card version.
            self.card_images = key.ok().and_then(|key| crate::card_pictures::newest(&self.data, &key));
        }
        self.retain_catalogs(cards, crate::card_data::community(&self.data))
    }

    /// Retain every rules version alone and with every card release (and the community source), so
    /// saves, replays and rooms reopen old combinations. Returns the files new games should use.
    pub(crate) fn retain_catalogs(
        &mut self,
        cards: Vec<tcggym_app::cards::Cards>,
        community: Option<tcggym_app::cards::Cards>,
    ) -> Result<Vec<(String, String)>, String> {
        let rules = crate::game_updates::all_rules(&self.data);
        let mut newest = Vec::new();
        let beta = crate::game_updates::beta_enabled(&self.data);
        // Saves identify both versions. Retain old combinations under their original IDs.
        // Beta versions stay retained after the channel is turned off, so their saves and replays open.
        for (version, files) in rules {
            let current = crate::game_updates::allowed(&version, beta);
            self.app.retain_game(self.hub.retain(files.clone())?);
            if current {
                newest = files.clone();
            }
            for release in cards.iter().chain(community.iter()) {
                let Some(combined) = release.combine(&files)? else { continue };
                if let Ok(game) = self.hub.retain(combined.clone()) {
                    self.app.retain_game(game);
                    // While set, the community source is used for new games ahead of official cards.
                    let follows = release.is_community()
                        || release.version().is_ok_and(|v| crate::game_updates::allowed(&v, beta));
                    if current && follows {
                        newest = combined;
                    }
                }
            }
        }
        if newest.is_empty() {
            return Err("Add Unofficial One Piece TCG from Home first.".into());
        }
        Ok(newest)
    }

    pub fn apply_included(&mut self, newest: Vec<(String, String)>) -> Result<Value, String> {
        let files = if self.hub.has_live_game() || self.app.has_live_game() {
            self.hub.catalog_files(crate::game_updates::ID).map(|f| f.to_vec()).unwrap_or(newest)
        } else {
            self.pending_release = false;
            newest
        };
        let info = self.app.load_pack_files(&files, true)?;
        let enriched = hub::decorate(info, &files);
        self.hub.install(files)?;
        Ok(enriched)
    }

    pub fn install(&mut self, source: &PackSource) -> Result<Value, String> {
        // Every source is named here, without a catch-all, so a new bundled game cannot reach an
        // unhandled arm: a panic inside a webview command aborts the whole app.
        let (files, bundled) = match source {
            PackSource::Onepiece => {
                let newest = self.retain_versions()?;
                return self.apply_included(newest);
            }
            PackSource::GinRummy => (
                hub::public_files(source).ok_or("This game is not included in this build.")?,
                true,
            ),
            PackSource::Folder { path } => {
                let dir = Access::new(&self.data).pack_folder(path)?;
                (files::read_pack_files(&dir)?, false)
            }
            PackSource::Private { name } => {
                if !hub::valid_id(name) {
                    return Err("Invalid private pack name.".into());
                }
                let roots = std::env::var_os("TCGGYM_PRIVATE_PACKS")
                    .filter(|p| !p.is_empty())
                    .map(PathBuf::from)
                    .into_iter()
                    .chain(std::iter::once(self.data.join("private-packs")));
                let mut found = None;
                for dir in roots.map(|root| root.join(name)) {
                    if fs::symlink_metadata(&dir).is_ok_and(|m| m.is_symlink()) {
                        return Err(format!("Private pack `{name}` is a link."));
                    }
                    if dir.join("ruleset/ruleset.json").is_file() {
                        found = Some(dir);
                        break;
                    }
                }
                let dir = found.ok_or_else(|| format!("No private pack `{name}` was found."))?;
                let files = files::read_pack_files(&dir)
                    .map_err(|error| error.replace(&dir.display().to_string(), name))?;
                (files, false)
            }
        };
        if !bundled {
            match manifest_id(&files).as_deref() {
                Some(crate::game_updates::ID | "gin-rummy") => return Err("This game ID is reserved for an included game.".into()),
                _ => {}
            }
        }
        let info = self.app.load_pack_files(&files, bundled)?;
        let enriched = hub::decorate(crate::card_text::for_display(&self.data, info), &files);
        self.hub.install(files)?;
        Ok(enriched)
    }

    pub fn ensure_pack(&mut self, pack_id: &str) -> Result<(), String> {
        if self.hub.rules(pack_id).is_ok() {
            return Ok(());
        }
        if pack_id == crate::game_updates::ID {
            return self.install(&PackSource::Onepiece).map(|_| ());
        }
        for source in [PackSource::GinRummy] {
            let Some(files) = hub::public_files(&source) else { continue };
            if manifest_id(&files) == Some(pack_id.to_owned()) {
                self.install(&source)?;
                return Ok(());
            }
        }
        for entry in self.app.list_private_packs() {
            let source = PackSource::Private { name: entry.name };
            if let Ok(p) = self.install(&source) {
                if p["pack_id"].as_str() == Some(pack_id) {
                    return Ok(());
                }
            }
        }
        Err(format!("Load pack `{pack_id}` first."))
    }

    fn path(&self, dir: &str, id: &str, suffix: &str) -> Result<PathBuf, String> {
        if !id.starts_with("hub-") || !hub::valid_id(id) {
            return Err("Invalid saved match ID.".into());
        }
        Ok(self.data.join(dir).join(format!("{id}{suffix}")))
    }

    // Recovery uses a separate slot in the same protected directory so
    // duplicate-deal checks see it, and a manual save stays at its own turn.
    fn save_path(&self, id: &str) -> Result<PathBuf, String> {
        if let Some(original) = id.strip_prefix("auto-") {
            self.path("saves", original, ".json")?;
            return Ok(self.data.join("saves").join(format!("{id}.json")));
        }
        self.path("saves", id, ".json")
    }

    fn read_save(&self, id: &str) -> Result<Saved, String> {
        let file = self.save_path(id)?;
        let text = files::read_capped_text(&file, tcggym_engine::MAX_SAVE_BYTES as u64)?;
        serde_json::from_str(&text)
            .or_else(|_| read_local_match(&text).and_then(serde_json::from_value))
            .map_err(|_| "Could not read the saved match.".into())
    }

    fn saved(&self) -> impl Iterator<Item = (PathBuf, Saved)> + '_ {
        self.data
            .join("saves")
            .read_dir()
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| {
                let id = entry.file_name();
                let id = id.to_str()?.strip_suffix(".json")?;
                self.read_save(id).ok().map(|saved| (entry.path(), saved))
            })
    }

    pub fn scans(&self) -> Vec<SaveInfo> {
        self.saved()
            .filter_map(|(path, saved)| {
                let mut info = saved.info().ok()?;
                if path.file_stem()?.to_str()? == format!("auto-{}", info.id) {
                    info.id = format!("auto-{}", info.id);
                }
                info.modified = modified(&path);
                Some(info)
            })
            .collect()
    }

    pub fn save(&self, id: u32) -> Result<SaveInfo, String> {
        self.persist_match(id, false)
    }

    pub fn persist_match(&self, id: u32, recovery: bool) -> Result<SaveInfo, String> {
        // A built-in rules game keeps one resumable save per match, the automatic one, so a manual save can never
        // leave an older position of the same match behind (resuming it would let a seen stock card be redone).
        let single = self.hub.is_family(id);
        let (saved, mut info) = self.hub.save(id)?;
        let manual = self.save_path(&info.id)?;
        if recovery || single {
            info.id = format!("auto-{}", info.id);
        }
        let file = self.save_path(&info.id)?;
        write_internal(&file, &saved)?;
        if single {
            let _ = fs::remove_file(manual);
        }
        info.modified = modified(&file);
        Ok(info)
    }

    pub fn load(&mut self, id: &str) -> Result<Value, String> {
        let saved = self.read_save(id)?;
        let info = saved.info()?;
        if id.strip_prefix("auto-").unwrap_or(id) != info.id {
            return Err("The saved match ID does not match this file.".into());
        }
        self.ensure_pack(&info.pack_id)?;
        self.hub.restore(saved)
    }

    pub fn delete_save(&self, id: &str) -> Result<(), String> {
        fs::remove_file(self.save_path(id)?).map_err(|e| e.to_string())
    }

    // A duplicate deal or a save that could not be retired is still playable.
    pub fn reviewable(&self, mut snapshot: Value) -> Result<Value, String> {
        if snapshot.get("final_zones").is_some() {
            let id = snapshot["game_id"].as_u64().ok_or("Missing game ID.")? as u32;
            if self.hub.archive(id).and_then(|(archive, _)| self.check_no_save(&archive)).is_err() {
                if let Some(fields) = snapshot.as_object_mut() {
                    fields.remove("final_zones");
                }
            }
        }
        Ok(snapshot)
    }

    pub fn finished(&self, snapshot: Value) -> Result<Value, String> {
        if snapshot["status"] == "over" {
            if let Some(id) = snapshot["hub"]["match_id"].as_str() {
                for key in [format!("hub-{id}"), format!("auto-hub-{id}")] {
                    // reviewable still blocks disclosure if retirement fails.
                    let _ = fs::remove_file(self.save_path(&key)?);
                }
            }
        }
        self.reviewable(snapshot)
    }

    pub fn export(&mut self, id: u32, dest: Option<&str>) -> Result<String, String> {
        let (archive, info) = self.hub.archive(id)?;
        self.write_archive(&archive, &info, dest)
    }

    pub fn write_archive(&mut self, archive: &Archive, info: &ReplayListing, dest: Option<&str>) -> Result<String, String> {
        self.check_no_save(archive)?;
        if let Some(dest) = dest {
            let (path, replace) = self.access.export_dest(dest)?;
            if path.extension().is_none_or(|ext| ext != "json") {
                return Err("A replay file name must end in .json.".into());
            }
            let body = serde_json::to_vec(&archive).map_err(|e| e.to_string())?;
            let mut options = fs::OpenOptions::new();
            options.write(true);
            if replace && fs::symlink_metadata(&path).is_ok_and(|m| m.is_file()) {
                options.truncate(true);
            } else {
                options.create_new(true);
            }
            options
                .open(&path)
                .and_then(|mut f| f.write_all(&body))
                .map_err(|e| e.to_string())?;
            self.access.export_done(&path);
            Ok(path.display().to_string())
        } else {
            let path = self.path("replays", &info.id, ".replay.json")?;
            write_internal(&path, &archive)?;
            Ok(path.display().to_string())
        }
    }

    pub fn check_no_save(&self, archive: &Archive) -> Result<(), String> {
        let has_save = self
            .data
            .join("saves")
            .read_dir()
            .into_iter()
            .flatten()
            .flatten()
            .any(|entry| {
                if entry.path().extension().is_none_or(|ext| ext != "json") {
                    return false;
                }
                files::read_capped_text(&entry.path(), tcggym_engine::MAX_SAVE_BYTES as u64)
                    .ok()
                    .and_then(|text| serde_json::from_str::<Value>(&text).ok())
                    .is_some_and(|save| archive.matches_save(&save))
            });
        if has_save {
            return Err(
                "This deal has a resumable save. Delete that save before watching its replay."
                    .into(),
            );
        }
        Ok(())
    }

    pub fn archives(&self) -> Vec<ReplayListing> {
        self.data
            .join("replays")
            .read_dir()
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| {
                let name = entry.file_name();
                if !name.to_str()?.starts_with("hub-") {
                    return None;
                }
                let path = entry.path();
                let mut info = read_archive(&path).ok()??.info().ok()?;
                info.modified = modified(&path);
                Some(info)
            })
            .collect()
    }

    pub fn open(&mut self, source: &ReplaySource) -> Result<ReplayInfo, String> {
        let archive = match source {
            ReplaySource::Saved { id } if id.starts_with("hub-") => {
                read_archive(&self.path("replays", id, ".replay.json")?)?
            }
            ReplaySource::Path { path } => read_archive(&self.access.replay_file(path)?)?,
            _ => None,
        };
        let Some(archive) = archive else {
            if !crate::game_updates::removed(&self.data) && !crate::game_updates::all_rules(&self.data).is_empty() {
                self.ensure_pack(crate::game_updates::ID)?;
            }
            return self.app.open_replay(source);
        };
        self.check_no_save(&archive)?;
        self.ensure_pack(&archive.info()?.pack_id)?;
        self.hub.open_archive(&mut self.app, archive)
    }
}

fn manifest_id(files: &[(String, String)]) -> Option<String> {
    let (_, text) = files.iter().find(|(path, _)| path == "manifest.json")?;
    serde_json::from_str::<Value>(text)
        .ok()?
        .get("pack_id")?
        .as_str()
        .map(str::to_owned)
}

// Upgrade the mode only in local files, leaving originals untouched. Network
// requests and new saves always use the current names.
fn read_local_match(text: &str) -> serde_json::Result<Value> {
    let mut data: Value = serde_json::from_str(text)?;
    if let Some(mode) = data.pointer_mut("/request/hub/mode") {
        if mode == "ai" {
            *mode = Value::String("program".into());
        }
    }
    Ok(data)
}

fn read_archive(path: &Path) -> Result<Option<Archive>, String> {
    let text = files::read_capped_text(path, files::MAX_FILE_BYTES)?;
    let data = read_local_match(&text).map_err(|_| "Could not read the replay.")?;
    if data.get("hub_replay").is_none() {
        return Ok(None);
    }
    serde_json::from_value(data)
        .map(Some)
        .map_err(|_| "Could not read the match replay.".into())
}

fn modified(path: &Path) -> Option<u64> {
    fs::metadata(path)
        .ok()?
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .map(|d| d.as_secs())
}

pub fn write_internal(path: &Path, body: &impl Serialize) -> Result<(), String> {
    let parent = path.parent().ok_or("No app data folder.")?;
    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let temporary = parent.join(format!(".hub-{:016x}.tmp", tcggym_app::fresh_seed()));
    let result = (|| {
        let mut options = fs::OpenOptions::new();
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut file = options
            .write(true)
            .create_new(true)
            .open(&temporary)
            .map_err(|e| e.to_string())?;
        serde_json::to_writer(&mut file, body).map_err(|e| e.to_string())?;
        file.sync_all().map_err(|e| e.to_string())?;
        fs::rename(&temporary, path).map_err(|e| e.to_string())
    })();
    if result.is_err() {
        let _ = fs::remove_file(temporary);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tcggym_engine::state::Choice;

    fn request(value: Value) -> hub::Request {
        serde_json::from_value(value).unwrap()
    }

    fn setup(name: &str) -> DesktopApp {
        let data =
            std::env::temp_dir().join(format!("tcggym-{name}-{:016x}", tcggym_app::fresh_seed()));
        let mut shell = DesktopApp::new(data);
        shell.install(&PackSource::Onepiece).unwrap();
        shell
    }

    /// 0.2.1 crashed on every launch: the home screen installs Gin Rummy through this path, and
    /// a bundled game other than One Piece reached `unreachable!()`.
    #[test]
    fn bundled_gin_rummy_installs_plays_and_reopens_after_restart() {
        let data =
            std::env::temp_dir().join(format!("tcggym-gin-install-{:016x}", tcggym_app::fresh_seed()));
        let mut app = DesktopApp::new(data.clone());
        let info = app.install(&PackSource::GinRummy).unwrap();
        assert_eq!(info["pack_id"], "gin-rummy");
        assert_eq!(info["bundled"], true);
        assert!(info["rules_markdown"].as_str().is_some_and(|text| !text.is_empty()));
        // Installing again (the home screen reloads its tiles) is harmless.
        app.install(&PackSource::GinRummy).unwrap();
        let start = app.hub.start(request(json!({
            "pack_id":"gin-rummy", "decks":["standard","standard"], "human_seat":0,
            "hub":{"match_id":"gin-disk", "mode":"program", "level":"regular", "custom_decks":[]}
        })), || 3).unwrap();
        let id = start["game_id"].as_u64().unwrap() as u32;
        let saved = app.save(id).unwrap();
        // A fresh start of the app finds the bundled game again when it opens the save.
        let mut again = DesktopApp::new(data.clone());
        assert!(again.load(&saved.id).is_ok());
        fs::remove_dir_all(data).unwrap();
    }

    #[test]
    fn private_folders_cannot_replace_either_included_game() {
        let mut app = setup("reserved");
        for (name, source) in [("onepiece-ruleset", PackSource::Onepiece), ("gin-rummy", PackSource::GinRummy)] {
            let dir = app.data.join("private-packs").join(name);
            for (path, text) in hub::public_files(&source).unwrap() {
                let file = dir.join(path);
                fs::create_dir_all(file.parent().unwrap()).unwrap();
                fs::write(file, text).unwrap();
            }
            let error = app.install(&PackSource::Private { name: name.into() }).unwrap_err();
            assert!(error.contains("reserved"), "{error}");
            assert_eq!(app.install(&source).unwrap()["bundled"], true);
        }
        fs::remove_dir_all(app.data).unwrap();
    }

    #[test]
    fn same_deal_guards_use_the_original_pack_across_versions() {
        let mut app = setup("pack-save");
        let start = |pack: &str, name: &str| request(json!({
            "pack_id":pack,"decks":["test-red","test-green"],"human_seat":0,
            "hub":{"match_id":name,"mode":"program","level":"regular","custom_decks":[]}
        }));
        let mut other = hub::public_files(&PackSource::Onepiece).unwrap();
        let manifest = &mut other.iter_mut().find(|(p, _)| p == "manifest.json").unwrap().1;
        *manifest = manifest.replace("onepiece-ruleset", "another-game");
        app.hub.install(other).unwrap();
        let first = app.hub.start(start("onepiece-ruleset", "one"), || 42).unwrap()["game_id"].as_u64().unwrap() as u32;
        let second = app.hub.start(start("another-game", "two"), || 42).unwrap()["game_id"].as_u64().unwrap() as u32;
        app.save(second).unwrap();
        app.hub.concede(first).unwrap();
        let (archive, _) = app.hub.archive(first).unwrap();
        app.check_no_save(&archive).unwrap();
        let mut save = serde_json::to_value(app.saved().next().unwrap().1).unwrap();
        save["state"]["pack_version"] = json!("0.0.1");
        assert!(!archive.matches_save(&save));
        save["request"]["pack_id"] = json!("onepiece-ruleset");
        assert!(archive.matches_save(&save));
        app.hub.start(start("onepiece-ruleset", "three"), || 42).unwrap();
        assert!(app.hub.archive(first).is_err());
        fs::remove_dir_all(app.data).unwrap();
    }

    #[test]
    fn no_pack_source_panics_on_a_fresh_profile() {
        let data =
            std::env::temp_dir().join(format!("tcggym-every-source-{:016x}", tcggym_app::fresh_seed()));
        let mut app = DesktopApp::new(data.clone());
        for source in [
            PackSource::Onepiece,
            PackSource::GinRummy,
            PackSource::Folder { path: "/nowhere".into() },
            PackSource::Private { name: "missing".into() },
            PackSource::Private { name: "../escape".into() },
        ] {
            let _ = app.install(&source);
        }
        assert!(app.ensure_pack("gin-rummy").is_ok());
        assert!(app.ensure_pack("onepiece-ruleset").is_ok());
        assert!(app.ensure_pack("no-such-game").is_err());
        let _ = fs::remove_dir_all(data);
    }

    #[test]
    fn previous_local_mode_loads_without_rewriting_the_file() {
        let mut app = setup("local-upgrade");
        let start = app.hub.start(request(json!({
            "pack_id":"onepiece-ruleset", "decks":["test-red","test-green"], "human_seat":0,
            "hub":{"match_id":"old", "mode":"program", "level":"regular", "custom_decks":[]}
        })), || 9).unwrap();
        let id = start["game_id"].as_u64().unwrap() as u32;
        let info = app.save(id).unwrap();
        let path = app.save_path(&info.id).unwrap();
        let mut prior: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        prior["request"]["hub"]["mode"] = json!("ai");
        let original = serde_json::to_vec(&prior).unwrap();
        fs::write(&path, &original).unwrap();
        app.hub.close(id);
        assert_eq!(app.load(&info.id).unwrap()["hub"]["mode"], "program");
        assert_eq!(fs::read(path).unwrap(), original);
        fs::remove_dir_all(app.data).unwrap();
    }

    #[test]
    fn crash_recovery_survives_a_fresh_host_and_keeps_manual_save_separate() {
        let mut shell = setup("recovery");
        let start = shell.hub.start(request(json!({
            "pack_id":"onepiece-ruleset", "decks":["test-red", "test-green"], "human_seat":0,
            "hub":{"match_id":"round", "mode":"program", "level":"regular", "custom_decks":[]}
        })), || 9).unwrap();
        let id = start["game_id"].as_u64().unwrap() as u32;
        let manual = shell.save(id).unwrap();
        let path = shell.save_path(&manual.id).unwrap();
        let bytes = fs::read(&path).unwrap();
        let mut last = start;
        for _ in 0..5 {
            last = if last["status"] == "waiting-for-opponent" {
                shell.hub.program(id).unwrap()
            } else {
                let choice = serde_json::from_value(last["observation"]["view"]["legal_choices"][0].clone()).unwrap();
                shell.hub.choose(id, choice).unwrap()
            };
            assert_eq!(shell.persist_match(id, true).unwrap().id, "auto-hub-round");
        }
        // A page that loads again can recover the match while the app stays open.
        assert!(shell.load("auto-hub-round").unwrap_err().contains("already open"));
        shell.close_games();
        assert_eq!(shell.load("auto-hub-round").unwrap()["observation"], last["observation"]);
        let dir = shell.data.clone();
        drop(shell);
        let mut fresh = DesktopApp::new(dir.clone());
        assert_eq!(fresh.scans().len(), 2);
        assert_eq!(fs::read(path).unwrap(), bytes);
        assert!(fresh.load("auto-hub-../../round").is_err());
        let restored = fresh.load("auto-hub-round").unwrap();
        assert_eq!(restored["observation"], last["observation"]);
        assert!(restored.get("state").is_none() && restored.get("seed").is_none());
        let done = fresh.hub.concede(restored["game_id"].as_u64().unwrap() as u32).unwrap();
        fresh.finished(done).unwrap();
        assert!(fresh.scans().is_empty());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn practice_can_branch_repeatedly_without_sharing_private_saves() {
        let mut shell = setup("history");
        let new = shell.hub.start(request(json!({
            "pack_id":"onepiece-ruleset", "decks":["test-red", "test-green"], "human_seat":0,
            "hub":{"match_id":"practice", "mode":"program", "level":"regular", "custom_decks":[]}
        })), || 9).unwrap();
        let id = new["game_id"].as_u64().unwrap() as u32;
        let mut positions = Vec::new();
        for i in 0..4 {
            let mut before = shell.hub.snapshot(id).unwrap();
            while before["status"] == "waiting-for-opponent" {
                before = shell.hub.program(id).unwrap();
            }
            positions.push(before["observation"].clone());
            shell.hub.checkpoint(id, i.to_string(), |_| Ok(())).unwrap();
            let choice = serde_json::from_value(before["observation"]["view"]["legal_choices"][0].clone()).unwrap();
            shell.hub.choose(id, choice).unwrap();
        }
        let live = shell.hub.snapshot(id).unwrap();
        assert!(shell.hub.rewind(id, "2", |_| Err("disk".into())).is_err());
        assert_eq!(shell.hub.snapshot(id).unwrap(), live);
        let earlier = shell.hub.rewind(id, "1", |_| Ok(())).unwrap();
        assert_eq!(earlier["observation"], positions[1]);
        assert!(earlier.get("state").is_none() && earlier.get("seed").is_none());
        assert!(shell.hub.rewind(id, "3", |_| Ok(())).is_err());
        shell.hub.checkpoint(id, "branch".into(), |_| Ok(())).unwrap();
        let choice = serde_json::from_value(positions[1]["view"]["legal_choices"][0].clone()).unwrap();
        shell.hub.choose(id, choice).unwrap();
        assert_eq!(shell.hub.rewind(id, "0", |_| Ok(())).unwrap()["observation"], positions[0]);
        shell.hub.concede(id).unwrap();
        assert!(shell.hub.rewind(id, "0", |_| Ok(())).is_err());
    }

    #[test]
    fn handover_contains_no_observation_and_resume_requires_another_handover() {
        let mut shell = setup("handover");
        let new = shell.hub.start(request(json!({
            "pack_id":"onepiece-ruleset", "decks":["test-red", "test-green"], "human_seat":0,
            "hub":{"match_id":"share-one", "mode":"friend", "level":"regular", "custom_decks":[]}
        })), || 9).unwrap();
        let id = new["game_id"].as_u64().unwrap() as u32;
        assert_eq!(
            new,
            json!({"game_id":id, "pack_id":"onepiece-ruleset", "handover":1, "hub":{"match_id":"share-one", "mode":"friend"}})
        );
        assert!(shell.hub.checkpoint(id, "no".into(), |_| Ok(())).is_err());
        assert!(shell.hub.choose(id, Choice::EndPhase).is_err());
        let first = shell.hub.reveal(id).unwrap();
        assert_eq!(first["observation"]["view"]["viewer"], 1);
        let mut update = first;
        while update.get("handover").is_none() {
            let choice = serde_json::from_value(update["observation"]["view"]["legal_choices"][0].clone()).unwrap();
            update = shell.hub.choose(id, choice).unwrap();
        }
        assert_eq!(
            update,
            json!({"game_id":id, "pack_id":"onepiece-ruleset", "handover":0, "hub":{"match_id":"share-one", "mode":"friend"}})
        );
        let saved = shell.save(id).unwrap();
        shell.hub.close(id);
        let loaded = shell.load(&saved.id).unwrap();
        let next = loaded["game_id"].as_u64().unwrap() as u32;
        assert_eq!(
            loaded,
            json!({"game_id":next, "pack_id":"onepiece-ruleset", "handover":0, "hub":{"match_id":"share-one", "mode":"friend"}})
        );
        let second = shell.hub.reveal(next).unwrap();
        let view = &second["observation"]["view"];
        let first_hand = view["players"][1]["zones"]
            .as_array()
            .unwrap()
            .iter()
            .find(|z| z["name"] == "hand")
            .unwrap();
        assert_eq!(view["viewer"], 0);
        assert!(first_hand["cards"].is_null());
        fs::remove_dir_all(&shell.data).unwrap();
    }

    #[test]
    fn local_round_review_consumes_the_game_and_respects_the_cutoff_and_saves() {
        let mut shell = setup("round-review");
        let start = json!({
            "pack_id":"onepiece-ruleset", "decks":["test-red", "test-green"], "human_seat":0,
            "hub":{"match_id":"review-round", "mode":"program", "level":"regular", "custom_decks":[]}
        });
        let play = |shell: &mut DesktopApp, steps| {
            let mut next = shell.hub.start(request(start.clone()), || 33).unwrap();
            let id = next["game_id"].as_u64().unwrap() as u32;
            for _ in 0..steps {
                next = if next["status"] == "your-move" {
                    let choice = serde_json::from_value(next["observation"]["view"]["legal_choices"][0].clone()).unwrap();
                    shell.hub.choose(id, choice).unwrap()
                } else {
                    shell.hub.program(id).unwrap()
                };
            }
            id
        };
        // Advance both copies beyond setup. Only in-play positions support rewind.
        let first = play(&mut shell, 6);
        let (_, expected) = shell.hub.finish_round(first, false).unwrap();
        assert!(shell.hub.snapshot(first).is_err());
        let id = play(&mut shell, 7);
        shell.save(id).unwrap();
        let (archive, zones) = shell.hub.finish_round(id, true).unwrap();
        assert_eq!(zones, expected);
        assert!(shell.check_no_save(&archive).is_err());
        fs::remove_dir_all(&shell.data).unwrap();
    }

    #[test]
    fn a_ranked_custom_deck_is_validated_and_replays_open_after_restart() {
        let mut shell = setup("ranked");
        let pack = shell.app.pack_info("onepiece-ruleset").unwrap();
        let custom = json!({"id":"local-example", "name":"Example", "cards":pack.decks[0].cards});
        let mut start = json!({
            "pack_id":"onepiece-ruleset", "decks":["local-example", "test-green"], "human_seat":0, "seed":"10",
            "hub":{"match_id":"ranked-one", "mode":"ranked", "level":"challenger", "custom_decks":[custom]}
        });
        let mut invalid = start.clone();
        invalid["hub"]["custom_decks"][0]["cards"] = json!([]);
        assert!(shell.hub.start(request(invalid), || 23).is_err());
        start["hub"]["format"] = json!("alternative");
        assert!(shell.hub.start(request(start.clone()), || 23).is_err());
        start["hub"]["format"] = Value::Null;
        let live = shell.hub.start(request(start), || 33).unwrap();
        let id = live["game_id"].as_u64().unwrap() as u32;
        assert!(live["hub"].get("custom_decks").is_none());
        assert!(live.get("final_zones").is_none());
        let base = shell
            .app
            .start_game(&StartRequest {
                pack_id: "onepiece-ruleset".into(),
                decks: vec!["test-red".into(), "test-green".into()],
                human_seat: 0,
                seed: Some("73".into()),
            })
            .unwrap();
        assert_eq!(live["observation"]["pack_hash"], base.observation.pack_hash);
        shell.app.close_game(base.game_id);
        assert!(shell.export(id, None).is_err());
        let first = serde_json::from_value(live["observation"]["view"]["legal_choices"][0].clone());
        if live["status"] == "your-move" {
            shell.hub.choose(id, first.unwrap()).unwrap();
        } else {
            shell.hub.program(id).unwrap();
        }
        let save = shell.save(id).unwrap();
        assert_eq!(shell.scans()[0].id, save.id);
        let over = shell.hub.concede(id).unwrap();
        assert!(shell.reviewable(over.clone()).unwrap().get("final_zones").is_none());
        assert_eq!(over["outcome"]["seed"], "33");
        let piles = over["final_zones"].clone();
        assert!(!piles[1]["hand"].as_array().unwrap().is_empty());
        assert!(!piles[1]["deck"].as_array().unwrap().is_empty());
        assert_eq!(shell.finished(over).unwrap()["final_zones"], piles);
        assert!(shell.scans().is_empty());
        shell.export(id, None).unwrap();

        let mut reopened = DesktopApp::new(shell.data.clone());
        let listing = reopened.archives().pop().unwrap();
        assert_eq!(listing.pack_id, "onepiece-ruleset");
        let replay = reopened
            .open(&ReplaySource::Saved { id: listing.id })
            .unwrap();
        assert_eq!(replay.outcome.unwrap().winner, Some(1));
        let last = reopened.hub.frame(&reopened.app, replay.replay_id, replay.total_steps, 0).unwrap();
        assert_eq!(serde_json::to_value(last.final_zones).unwrap(), piles);
        assert_eq!(
            reopened
                .hub
                .frame(&reopened.app, replay.replay_id, 0, 1)
                .unwrap()
                .observation
                .view
                .viewer,
            1
        );
        fs::remove_dir_all(&shell.data).unwrap();
    }

    fn play_first(shell: &mut DesktopApp, id: u32, update: Value) -> Value {
        let choice = serde_json::from_value(update["observation"]["view"]["legal_choices"][0].clone()).unwrap();
        shell.hub.choose(id, choice).unwrap()
    }

    #[test]
    fn a_solo_game_saves_lists_its_mode_and_continues_at_the_deciding_seat() {
        let mut shell = setup("solo");
        let mut update = shell.hub.start(request(json!({
            "pack_id":"onepiece-ruleset", "decks":["test-red", "test-green"], "human_seat":0,
            "hub":{"match_id":"solo-one", "mode":"solo", "level":"regular", "custom_decks":[]}
        })), || 9).unwrap();
        let id = update["game_id"].as_u64().unwrap() as u32;
        let mut seats = std::collections::BTreeSet::new();
        for _ in 0..60 {
            assert!(update.get("handover").is_none());
            assert_eq!(update["status"], "your-move");
            let seat = update["human_seat"].as_u64().unwrap();
            assert_eq!(update["observation"]["view"]["viewer"], seat);
            // Only the deciding seat's hand is listed in this update.
            let other = update["observation"]["view"]["players"].as_array().unwrap().iter().find(|p| p["seat"] != seat).unwrap();
            let hand = other["zones"].as_array().unwrap().iter().find(|z| z["name"] == "hand").unwrap();
            assert!(hand["cards"].is_null());
            seats.insert(seat);
            update = play_first(&mut shell, id, update);
        }
        assert_eq!(seats.len(), 2, "the view followed both seats");
        let saved = shell.persist_match(id, true).unwrap();
        assert_eq!(saved.id, "auto-hub-solo-one");
        let listed = shell.scans().pop().unwrap();
        assert_eq!(listed.mode.as_deref(), Some("solo"));
        assert_eq!(listed.level.as_deref(), Some("regular"));
        assert!(listed.format.is_some());
        let leaders = listed.leaders.clone().unwrap();
        assert!(leaders.len() == 2 && leaders.iter().all(Option::is_some), "{leaders:?}");
        // Both decks are the player's own in solo.
        assert_eq!(listed.decks, vec!["test-red".to_string(), "test-green".into()]);
        let dir = shell.data.clone();
        drop(shell);
        let mut fresh = DesktopApp::new(dir.clone());
        let back = fresh.load("auto-hub-solo-one").unwrap();
        assert!(back.get("handover").is_none());
        assert_eq!(back["hub"]["mode"], "solo");
        assert_eq!(back["observation"], update["observation"]);
        assert_eq!(back["human_seat"], update["human_seat"]);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn saves_from_before_modes_and_leaders_were_listed_still_list_and_load() {
        let mut shell = setup("old-listing");
        let start = shell.hub.start(request(json!({
            "pack_id":"onepiece-ruleset", "decks":["test-red", "test-green"], "human_seat":0,
            "hub":{"match_id":"before", "mode":"program", "level":"rookie", "custom_decks":[]}
        })), || 9).unwrap();
        let id = start["game_id"].as_u64().unwrap() as u32;
        let info = shell.save(id).unwrap();
        assert_eq!(info.mode.as_deref(), Some("program"));
        assert_eq!(info.level.as_deref(), Some("rookie"));
        assert!(info.leaders.as_ref().is_some_and(|l| l.len() == 2));
        // The opponent's deck stays hidden in the list; its leader is face up on the table from the start.
        assert_eq!(info.decks, vec!["test-red".to_string(), "Player 2".into()]);
        shell.hub.close(id);
        let path = shell.save_path(&info.id).unwrap();
        let mut old: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        for field in ["label", "format", "leaders"] {
            old.as_object_mut().unwrap().remove(field);
        }
        old["request"]["hub"].as_object_mut().unwrap().remove("mode");
        fs::write(&path, serde_json::to_vec(&old).unwrap()).unwrap();
        let listed = shell.scans().pop().unwrap();
        assert_eq!(listed.mode.as_deref(), Some("program"));
        assert!(listed.leaders.is_none() && listed.format.is_none() && listed.label.is_none());
        let json = serde_json::to_value(&listed).unwrap();
        assert!(json.get("leaders").is_none(), "absent fields stay out of the reply");
        assert_eq!(shell.load(&info.id).unwrap()["hub"]["mode"], "program");
        fs::remove_dir_all(&shell.data).unwrap();
    }
}
