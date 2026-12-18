//! Only read from an archive AFTER Update::download verified its signature and version.
//! Use the same local origin, CSP and native commands as the embedded interface.
use std::{
    borrow::Cow,
    collections::BTreeMap,
    io::{self, Read},
    sync::{Arc, Mutex},
};
use tauri::{
    Assets, Wry,
    utils::assets::{AssetKey, AssetsIter, CspHash},
};

pub type Bundle = Arc<BTreeMap<String, Vec<u8>>>;
pub type Active = Arc<Mutex<Option<Bundle>>>;

pub struct Interface {
    pub embedded: Box<dyn Assets<Wry>>,
    pub active: Active,
}

impl Assets<Wry> for Interface {
    fn setup(&self, app: &tauri::App) {
        self.embedded.setup(app);
    }
    fn get(&self, key: &AssetKey) -> Option<Cow<'_, [u8]>> {
        if let Some(bundle) = self.active.lock().ok()?.as_ref() {
            return bundle.get(key.as_ref().trim_start_matches('/')).cloned().map(Cow::Owned);
        }
        self.embedded.get(key)
    }
    fn iter(&self) -> Box<AssetsIter<'_>> {
        self.embedded.iter()
    }
    fn csp_hashes(&self, path: &AssetKey) -> Box<dyn Iterator<Item = CspHash<'_>> + '_> {
        self.embedded.csp_hashes(path)
    }
}

pub fn compatible(bytes: &[u8]) -> io::Result<Option<Bundle>> {
    let Some(runtime) = option_env!("TCGGYM_NATIVE_ID") else {
        return Ok(None);
    };
    read_bundle(bytes, runtime)
}

pub(crate) fn read_bundle(bytes: &[u8], runtime: &str) -> io::Result<Option<Bundle>> {
    let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(bytes));
    let mut files = BTreeMap::new();
    let mut remaining = 32 * 1024 * 1024u64;
    for entry in archive.entries()? {
        let mut entry = entry?;
        if !entry.header().entry_type().is_file() {
            continue;
        }
        let path = entry.path()?;
        // The archive holds one app bundle. Its name changed from tcggym.app to TCGgym.app in 0.3.
        let mut parts = path.components();
        if !parts.next().and_then(|top| top.as_os_str().to_str()).is_some_and(|top| top.ends_with(".app")) {
            continue;
        }
        let Ok(name) = parts.as_path().strip_prefix("Contents/Resources/live-ui") else {
            continue;
        };
        let Some(name) = name.to_str().map(str::to_owned) else {
            return Err(io::ErrorKind::InvalidData.into());
        };
        if entry.size() > remaining || files.len() >= 1024 || name.split('/').any(|x| matches!(x, ".." | "." | "")) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        remaining -= entry.size();
        let mut data = Vec::new();
        entry.read_to_end(&mut data)?;
        if files.insert(name, data).is_some() {
            return Err(io::ErrorKind::InvalidData.into());
        }
    }
    if runtime.is_empty() || files.get("runtime.txt").map(Vec::as_slice) != Some(runtime.as_bytes()) {
        return Ok(None);
    }
    if !files.contains_key("index.html") || !files.keys().any(|p| p.starts_with("assets/") && p.ends_with(".js")) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(Some(Arc::new(files)))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn archive(app: &str) -> Vec<u8> {
        let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast()));
        for (name, data) in [("runtime.txt", "one"), ("index.html", "html"), ("assets/app.js", "script")] {
            let mut header = tar::Header::new_gnu();
            header.set_size(data.len() as u64);
            header.set_cksum();
            tar.append_data(&mut header, format!("{app}/Contents/Resources/live-ui/{name}"), data.as_bytes())
                .unwrap();
        }
        tar.into_inner().unwrap().finish().unwrap()
    }

    #[test]
    fn the_bundle_may_have_either_name_but_must_be_an_app() {
        for app in ["TCGgym.app", "tcggym.app"] {
            assert_eq!(read_bundle(&archive(app), "one").unwrap().unwrap()["index.html"], b"html");
        }
        assert!(read_bundle(&archive("TCGgym"), "one").unwrap().is_none());
    }

    #[test]
    fn only_matching_complete_interfaces_can_run_in_place() {
        let bytes = archive("TCGgym.app");
        assert!(read_bundle(&bytes, "two").unwrap().is_none());
        assert!(read_bundle(&bytes[..20], "one").is_err());
        assert_eq!(read_bundle(&bytes, "one").unwrap().unwrap()["assets/app.js"], b"script");
    }
}
