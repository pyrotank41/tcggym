//! Planning a card-art download: which images of the active pack are wanted, from which addresses, into which
//! folder. No network code is in here (the desktop shell downloads); this only builds the list from the pack's
//! checked `art_source.json` and checks that the folder is one the app may use.

use crate::dto::ArtStatus;
use crate::App;
use std::path::{Path, PathBuf};

/// Only application-created, non-linked library generations may supply pictures.
pub fn library_dir(data: &Path, game: &str) -> Option<PathBuf> {
    if !crate::valid_id(game) { return None; }
    let parent = data.join("art-library");
    let root = parent.join(game);
    for path in [&parent, &root] {
        if !std::fs::symlink_metadata(path).ok()?.is_dir() { return None; }
    }
    let index = root.join("active.json");
    let meta = std::fs::symlink_metadata(&index).ok()?;
    if !meta.is_file() || meta.len() > 100 { return None; }
    let name: String = serde_json::from_slice(&std::fs::read(index).ok()?).ok()?;
    if !name.starts_with("set-") || !crate::valid_id(&name) { return None; }
    let dir = root.join(name);
    std::fs::symlink_metadata(&dir).ok()?.is_dir().then_some(dir)
}

pub fn image_path(dirs: &[PathBuf], id: &str) -> Option<PathBuf> {
    if !valid_art_id(id) { return None; }
    dirs.iter().flat_map(|dir| ART_FILE_EXTS.iter().map(move |ext| dir.join(format!("{id}.{ext}"))))
        .find(|path| std::fs::symlink_metadata(path).is_ok_and(|m| m.is_file()))
}
use tcggym_engine::art_source::{valid_art_id, ArtExt};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArtItem {
    pub id: String,
    pub url: String,
}

#[derive(Clone, Debug)]
pub struct ArtPlan {
    pub pack_id: String,
    /// The folder the images go into (resolved; inside the app data folder or one the player picked).
    pub folder: PathBuf,
    /// True when the player had no folder and the app made its own `card-art/<pack>` folder.
    pub default_folder: bool,
    pub extension: ArtExt,
    pub max_bytes: u64,
    pub items: Vec<ArtItem>,
    /// Card ids that are not safe to use in an address or file name; they are reported as failed, never fetched.
    pub invalid: Vec<String>,
}

/// File names a card's art may already have (the same ones `App::card_art` reads).
pub const ART_FILE_EXTS: [&str; 4] = ["png", "jpg", "jpeg", "webp"];

fn safe_dir_name(pack_id: &str) -> String {
    let s: String = pack_id.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).take(64).collect();
    if s.is_empty() { "pack".into() } else { s }
}

impl App {
    /// The list of images to download for a pack. `folder` empty means: use (and create) the app's own `card-art/<pack-id>` folder.
    pub fn art_plan(&mut self, pack_id: &str, folder: &str) -> Result<ArtPlan, String> {
        let (g, _) = self.packs.get(pack_id).ok_or_else(|| format!("pack `{pack_id}` is not loaded"))?;
        let src = g.art_source.clone().ok_or("this pack has no card art source")?;
        let mut seen = std::collections::BTreeSet::new();
        let (mut items, mut invalid) = (Vec::new(), Vec::new());
        for c in g.cards.iter() {
            if !seen.insert(c.id.clone()) {
                continue;
            }
            match src.url_for(&c.id) {
                Some(url) => items.push(ArtItem { id: c.id.clone(), url }),
                None => invalid.push(c.id.clone()),
            }
        }
        let default_folder = folder.is_empty();
        let path = if default_folder {
            let d = self.data_dir.join("card-art").join(safe_dir_name(pack_id));
            std::fs::create_dir_all(&d).map_err(|e| format!("cannot create the card art folder: {e}"))?;
            d.display().to_string()
        } else {
            folder.to_string()
        };
        let folder = self.access.art_folder(&path)?;
        Ok(ArtPlan { pack_id: pack_id.into(), folder, default_folder, extension: src.extension, max_bytes: src.max_image_bytes(), items, invalid })
    }

    /// A fresh install can already have local scans. Never create folders, grant new
    /// paths or start downloads while looking them up. An explicit choice wins.
    pub(super) fn local_art_dir(&self, pack_id: &str, folder: &str) -> Result<Option<PathBuf>, String> {
        let parent = self.data_dir.join("card-art");
        // Older downloads stored an app-managed pack directory as a global preference.
        // Keep custom choices, but resolve managed directories per pack.
        if !folder.is_empty() && std::path::Path::new(folder).parent() != Some(parent.as_path()) {
            return self.access.art_folder(folder).map(Some);
        }
        let dir = parent.join(safe_dir_name(pack_id));
        if ![&parent, &dir].iter().all(|p| std::fs::symlink_metadata(p).is_ok_and(|m| m.is_dir())) {
            return Ok(None);
        }
        self.access.art_folder(&dir.to_string_lossy()).map(Some)
    }

    pub fn art_dirs(&self, pack: &str, folder: &str) -> Result<Vec<PathBuf>, String> {
        let (g, _) = self.packs.get(pack).ok_or("Choose a card pack first.")?;
        let mut dirs = Vec::new();
        let shared = library_dir(&self.data_dir, &g.manifest.game);
        match self.local_art_dir(pack, folder) {
            Ok(Some(dir)) => dirs.push(dir),
            Err(e) if shared.is_none() => return Err(e),
            _ => {}
        }
        dirs.extend(shared);
        Ok(dirs)
    }

    /// Pick the widest loaded catalog for this game. Exclude resource faces rendered by the table.
    pub fn art_catalog(&self, selected: Option<&str>) -> Option<(String, String, Vec<String>)> {
        let game = selected.and_then(|id| self.packs.get(id)).filter(|(g,_)| g.manifest.art != "own-faces")
            .map(|(g,_)| &g.manifest.game);
        if selected.is_some() && game.is_none() { return None; }
        let (id,(g,_)) = self.packs.iter()
            .filter(|(_, (g,_))| g.manifest.art != "own-faces" && game.is_none_or(|key| key == &g.manifest.game))
            .max_by_key(|(_, (g,_))| g.cards.len())?;
        Some((id.clone(), g.manifest.game.clone(), g.cards.iter()
            .filter(|c| valid_art_id(&c.id) && c.supplied_by.is_none() && !(g.manifest.game == "onepiece" && c.id == "DON"))
            .map(|c| c.id.clone()).collect()))
    }

    pub fn art_status(&self, pack_id: &str, folder: &str) -> Result<ArtStatus, String> {
        let (g, _) = self.packs.get(pack_id).ok_or("Choose a card pack first.")?;
        let dirs = self.art_dirs(pack_id, folder)?;
        let cards = g.cards.iter().filter(|c| c.supplied_by.is_none() && !(g.manifest.game == "onepiece" && c.id == "DON"));
        let total = cards.clone().count();
        let present = cards.filter(|c| image_path(&dirs, &c.id).is_some()).count();
        Ok(ArtStatus { total, present })
    }
}
