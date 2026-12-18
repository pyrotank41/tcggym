//! Which disk paths the interface may name. The interface (web page) is not trusted with the
//! disk: it can only use a path that the Rust side obtained from a native file dialog the player
//! used (a "grant"), or that is inside the app's own data folder. Everything else is refused.
//!
//! - Pack and art folders: granted until the app forgets them (they are remembered in
//!   `grants.json` in the data folder, written only by this crate, so art keeps working after a
//!   restart).
//! - A replay file to open: granted for this run.
//! - A place to save a replay: granted once. A file that already exists is overwritten only if the
//!   save dialog was answered with an existing file (the dialog itself asks the player to confirm
//!   replacing it); nothing else is ever overwritten.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

#[derive(Default, Serialize, Deserialize)]
struct Persisted {
    pack_folders: BTreeSet<PathBuf>,
    art_folders: BTreeSet<PathBuf>,
}

pub struct Access {
    data_dir: PathBuf,
    saved: Persisted,
    replay_files: BTreeSet<PathBuf>,
    /// path -> the player confirmed replacing an existing file
    export_dests: BTreeMap<PathBuf, bool>,
}

fn canon(p: &Path) -> Result<PathBuf, String> {
    std::fs::canonicalize(p).map_err(|e| format!("cannot use `{}`: {e}", p.display()))
}

/// A path for a file that may not exist yet: its folder resolved, plus the file name.
fn canon_new(p: &Path) -> Result<PathBuf, String> {
    let name = p.file_name().ok_or_else(|| format!("`{}` has no file name", p.display()))?;
    let parent = p.parent().filter(|x| !x.as_os_str().is_empty()).unwrap_or(Path::new("."));
    Ok(canon(parent)?.join(name))
}

impl Access {
    pub fn new(data_dir: &Path) -> Access {
        let saved = std::fs::read_to_string(data_dir.join("grants.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        Access { data_dir: data_dir.to_path_buf(), saved, replay_files: BTreeSet::new(), export_dests: BTreeMap::new() }
    }

    fn persist(&self) {
        if std::fs::create_dir_all(&self.data_dir).is_ok() {
            if let Ok(t) = serde_json::to_string(&self.saved) {
                let _ = std::fs::write(self.data_dir.join("grants.json"), t);
            }
        }
    }

    fn in_data(&self, canonical: &Path) -> bool {
        std::fs::canonicalize(&self.data_dir).is_ok_and(|d| canonical.starts_with(d))
    }

    fn dir_grant(p: &Path) -> Result<PathBuf, String> {
        let c = canon(p)?;
        if !c.is_dir() {
            return Err(format!("`{}` is not a folder", p.display()));
        }
        Ok(c)
    }

    // ----- grants: called only from the Rust side after a native dialog -----

    pub fn grant_pack_folder(&mut self, p: &Path) -> Result<(), String> {
        self.saved.pack_folders.insert(Self::dir_grant(p)?);
        self.persist();
        Ok(())
    }
    pub fn grant_art_folder(&mut self, p: &Path) -> Result<(), String> {
        self.saved.art_folders.insert(Self::dir_grant(p)?);
        self.persist();
        Ok(())
    }
    pub fn grant_replay_file(&mut self, p: &Path) -> Result<(), String> {
        let c = canon(p)?;
        if !c.is_file() {
            return Err(format!("`{}` is not a file", p.display()));
        }
        self.replay_files.insert(c);
        Ok(())
    }
    pub fn grant_export_dest(&mut self, p: &Path, replace_confirmed: bool) -> Result<(), String> {
        self.export_dests.insert(canon_new(p)?, replace_confirmed);
        Ok(())
    }

    // ----- checks: called by the commands the interface can reach -----

    fn refuse(what: &str, p: &str) -> String {
        format!("{what} `{p}` was not chosen through the app's own file dialog, so it is refused")
    }

    pub fn pack_folder(&self, p: &str) -> Result<PathBuf, String> {
        let c = canon(Path::new(p))?;
        if self.saved.pack_folders.contains(&c) || self.in_data(&c) {
            Ok(c)
        } else {
            Err(Self::refuse("the pack folder", p))
        }
    }
    pub fn art_folder(&self, p: &str) -> Result<PathBuf, String> {
        let c = canon(Path::new(p))?;
        if self.saved.art_folders.contains(&c) || self.in_data(&c) {
            Ok(c)
        } else {
            Err(Self::refuse("the art folder", p))
        }
    }
    pub fn replay_file(&self, p: &str) -> Result<PathBuf, String> {
        let c = canon(Path::new(p))?;
        if self.replay_files.contains(&c) || self.in_data(&c) {
            Ok(c)
        } else {
            Err(Self::refuse("the replay file", p))
        }
    }
    /// Where a replay may be written: the path and whether replacing an existing file was
    /// confirmed. The grant is used up by `export_done`.
    pub fn export_dest(&self, p: &str) -> Result<(PathBuf, bool), String> {
        let c = canon_new(Path::new(p))?;
        match self.export_dests.get(&c) {
            Some(&ok) => Ok((c, ok)),
            None => Err(Self::refuse("the save location", p)),
        }
    }
    pub fn export_done(&mut self, c: &Path) {
        self.export_dests.remove(c);
    }
}
