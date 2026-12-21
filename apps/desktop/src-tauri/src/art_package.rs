//! Portable card art. Never unpack a path from the archive. A complete,
//! validated generation becomes visible with a single index replacement.
use crate::{
    art, dialog, hub::valid_id, hub_disk::write_internal, with_shell, AppState, Res,
};
use image::{ImageFormat, ImageReader, Limits};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    fs::{self, File},
    io::{Cursor, Read, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};
use tauri::{ipc::Channel, State};
use tcggym_app::{
    art::{image_path, library_dir, ART_FILE_EXTS},
    files::read_capped,
};
use tcggym_engine::art_source::{valid_art_id, HARD_MAX_IMAGE_BYTES};
use tempfile::{tempdir_in, NamedTempFile};
use zip::{write::SimpleFileOptions, CompressionMethod, ZipArchive, ZipWriter};

pub mod sources;

const FORMAT: &str = "tcggym-art-v1";
const MAX: u64 = 1536 * 1024 * 1024;
const COUNT: usize = 10000;
const BAD: &str = "Invalid art package. Choose an intact .tcgart file.";
const IO: &str = "Could not save the package. Check disk space and folder access.";
const STOP: &str = "Cancelled. No changes made.";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    format: String,
    game: String,
    images: Vec<Entry>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    id: String,
    ext: String,
    bytes: u64,
    sha256: String,
}
#[derive(Serialize, Clone)]
pub struct Progress {
    phase: &'static str,
    done: u64,
    total: u64,
}
struct Job {
    cancel: Arc<AtomicBool>,
    progress: Option<Channel<Progress>>,
}
impl Job {
    fn report(&self, phase: &'static str, done: u64, total: u64) -> Res<()> {
        if self.cancel.load(Ordering::Relaxed) {
            return Err(STOP.into());
        }
        if let Some(channel) = &self.progress {
            let _ = channel.send(Progress { phase, done, total });
        }
        Ok(())
    }
}
struct Catalog {
    has_hosted: bool,
    included: BTreeSet<String>,
    game: String,
    ids: Vec<String>,
    dirs: Vec<PathBuf>,
    data: PathBuf,
}
#[derive(Serialize)]
pub struct Summary {
    game: String,
    total: usize,
    present: usize,
    missing: Vec<String>,
    shared: usize,
}
fn catalog(state: &AppState, pack: Option<String>, folder: String) -> Res<Catalog> {
    with_shell(state, |s| {
        let (id, game, ids) = s
            .app
            .art_catalog(pack.as_deref())
            .ok_or("Open a game with a card catalog first.")?;
        if !valid_id(&game) {
            return Err("Unsupported game name.".into());
        }
        let sources = sources::read(&s.data, &game)?;
        let selected = sources.as_ref().and_then(|list| list.first());
        let dirs = match selected {
            Some(source) => source.directory(&s.data, &game).into_iter().collect(),
            None => s.app.art_dirs(&id, &folder)?,
        };
        let show_hosted = selected.is_none_or(|source| source.id == "hosted");
        let included = ids.iter().filter(|key| show_hosted && id == crate::game_updates::ID &&
            s.card_images.as_ref().is_some_and(|pictures| pictures.contains(key))).cloned().collect();
        Ok(Catalog {
            has_hosted: crate::game_updates::has_feed(&id),
            included,
            game,
            ids,
            dirs,
            data: s.data.clone(),
        })
    })
}
impl Catalog {
    fn summary(&self) -> Summary {
        let shared = library_dir(&self.data, &self.game);
        let missing: Vec<_> = self
            .ids
            .iter()
            .filter(|id| !self.included.contains(*id) && image_path(&self.dirs, id).is_none())
            .cloned()
            .collect();
        let count = shared.map_or(0, |d| {
            self.ids
                .iter()
                .filter(|id| image_path(std::slice::from_ref(&d), id).is_some())
                .count()
        });
        Summary {
            game: self.game.clone(),
            total: self.ids.len(),
            present: self.ids.len() - missing.len(),
            missing,
            shared: count,
        }
    }
}

fn validate(id: &str, ext: &str, bytes: &[u8]) -> Res<()> {
    let expected = match ext {
        "png" => ImageFormat::Png,
        "jpg" | "jpeg" => ImageFormat::Jpeg,
        "webp" => ImageFormat::WebP,
        _ => return Err(BAD.into()),
    };
    let bad = || format!("Unreadable picture for {id}. Check the file and try again.");
    if image::guess_format(bytes).ok() != Some(expected) {
        return Err(bad());
    }
    let mut reader = ImageReader::with_format(Cursor::new(bytes), expected);
    let mut limits = Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(96 * 1024 * 1024);
    reader.limits(limits);
    reader.decode().map_err(|_| bad())?;
    Ok(())
}

fn export(cat: &Catalog, path: &Path, job: &Job) -> Res<usize> {
    if path.extension().and_then(|s| s.to_str()) != Some("tcgart") {
        return Err("Save with the .tcgart extension.".into());
    }
    let mut temp = NamedTempFile::new_in(path.parent().ok_or(IO)?).map_err(|_| IO)?;
    let mut writer = ZipWriter::new(temp.as_file_mut());
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    let mut manifest = Manifest {
        format: FORMAT.into(),
        game: cat.game.clone(),
        images: vec![],
    };
    let mut seen = BTreeSet::new();
    for (i, id) in cat.ids.iter().enumerate() {
        if i % 16 == 0 {
            job.report("Packaging", i as u64, cat.ids.len() as u64)?
        }
        let Some(file) = image_path(&cat.dirs, id) else {
            continue;
        };
        if !seen.insert(id.to_ascii_lowercase()) || seen.len() > COUNT {
            return Err(BAD.into());
        }
        let ext = file.extension().and_then(|s| s.to_str()).ok_or(BAD)?;
        let bytes =
            read_capped(&file, HARD_MAX_IMAGE_BYTES).map_err(|_| format!("Cannot read {id}."))?;
        validate(id, ext, &bytes)?;
        writer
            .start_file(format!("images/{id}.{ext}"), options)
            .map_err(|_| IO)?;
        writer.write_all(&bytes).map_err(|_| IO)?;
        manifest.images.push(Entry {
            id: id.clone(),
            ext: ext.into(),
            bytes: bytes.len() as u64,
            sha256: format!("{:x}", Sha256::digest(&bytes)),
        });
    }
    let n = manifest.images.len();
    if n == 0 {
        return Err("No pictures found for this game.".into());
    }
    writer
        .start_file("manifest.json", options)
        .map_err(|_| IO)?;
    serde_json::to_writer(&mut writer, &manifest).map_err(|_| IO)?;
    let file = writer.finish().map_err(|_| IO)?;
    if file.metadata().map_err(|_| IO)?.len() > MAX {
        return Err("Package exceeds 1.5 GiB.".into());
    }
    file.sync_all().map_err(|_| IO)?;
    job.report("Packaging", n as u64, n as u64)?;
    temp.persist(path).map_err(|_| IO)?;
    Ok(n)
}

pub(crate) fn member(zip: &mut ZipArchive<File>, name: &str, cap: u64) -> Res<Vec<u8>> {
    let file = zip.by_name(name).map_err(|_| BAD)?;
    if !file.is_file()
        || file.encrypted()
        || file.name_raw() != name.as_bytes()
        || file.compression() != CompressionMethod::Stored
        || file.size() > cap
        || file.size() != file.compressed_size()
    {
        return Err(BAD.into());
    }
    let size = file.size();
    let mut bytes = Vec::new();
    file.take(cap + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| BAD)?;
    if bytes.len() as u64 != size {
        return Err(BAD.into());
    }
    Ok(bytes)
}

fn install(cat: &Catalog, path: &Path, job: &Job, source: sources::Source, replace: Option<String>) -> Res<usize> {
    let meta = fs::symlink_metadata(path).map_err(|_| BAD)?;
    if !meta.is_file() || meta.len() > MAX {
        return Err(BAD.into());
    }
    let mut zip = ZipArchive::new(File::open(path).map_err(|_| BAD)?).map_err(|_| BAD)?;
    if zip.len() < 2
        || zip.len() > COUNT + 1
        || zip.has_duplicate_names()
        || zip.has_overlapping_entries().map_err(|_| BAD)?
    {
        return Err(BAD.into());
    }
    let manifest: Manifest =
        serde_json::from_slice(&member(&mut zip, "manifest.json", 2 * 1024 * 1024)?)
            .map_err(|_| BAD)?;
    if manifest.format != FORMAT || manifest.images.len() + 1 != zip.len() {
        return Err(BAD.into());
    }
    if !valid_id(&manifest.game) || manifest.game != cat.game {
        return Err("This package is for a different game.".into());
    }
    let root = sources::root(&cat.data, &cat.game)?;
    let stage = tempdir_in(&root).map_err(|_| IO)?;
    let known: BTreeSet<_> = cat.ids.iter().collect();
    let mut seen = BTreeSet::new();
    let mut added = 0;
    let total = manifest.images.len() as u64;
    for (i, e) in manifest.images.iter().enumerate() {
        if i % 16 == 0 {
            job.report("Verifying", i as u64, total)?
        }
        if !valid_art_id(&e.id)
            || !seen.insert(e.id.to_ascii_lowercase())
            || !ART_FILE_EXTS.contains(&e.ext.as_str())
            || e.bytes > HARD_MAX_IMAGE_BYTES
        {
            return Err(BAD.into());
        }
        let name = format!("{}.{}", e.id, e.ext);
        let bytes = member(&mut zip, &format!("images/{name}"), e.bytes)?;
        if e.bytes != bytes.len() as u64 || e.sha256 != format!("{:x}", Sha256::digest(&bytes)) {
            return Err(format!("{} failed its checksum. No changes made.", e.id));
        }
        validate(&e.id, &e.ext, &bytes)?;
        fs::write(stage.path().join(name), bytes).map_err(|_| IO)?;
        added += 1;
    }
    if !known
        .iter()
        .any(|id| seen.contains(&id.to_ascii_lowercase()))
    {
        return Err("No cards in this package match the installed catalog.".into());
    }
    job.report("Verifying", total, total)?;
    sources::publish(&root, source, stage, replace, cat.has_hosted)?;
    Ok(added)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn job() -> Job {
        Job {
            cancel: Arc::new(AtomicBool::new(false)),
            progress: None,
        }
    }
    fn fixture(base: &Path) -> Catalog {
        let source = base.join("source");
        fs::create_dir(&source).unwrap();
        for n in 1..=2 {
            image::RgbImage::from_pixel(3, 4, image::Rgb([n, 0, 128]))
                .save(source.join(format!("TEST-{n}.png")))
                .unwrap();
        }
        Catalog {
            game: "sample".into(),
            has_hosted: true,
            included: BTreeSet::new(),
            dirs: vec![source],
            ids: vec!["TEST-1".into(), "TEST-2".into()],
            data: base.to_owned(),
        }
    }

    fn install(cat: &Catalog, path: &Path, job: &Job) -> Res<usize> {
        super::install(cat, path, job, sources::Source::new("file", "Example"), None)
    }

    #[test]
    fn migrated_sources_reorder_across_restarts_and_delete_only_the_selected_copy() {
        use crate::{DesktopApp, game_updates, card_pictures};
        use sources::{Edit, change};
        let data = tempfile::tempdir().unwrap();
        let original = tempfile::tempdir().unwrap();
        let personal = original.path().join("TC-R01.png");
        image::RgbImage::from_pixel(3, 4, image::Rgb([1u8, 0, 128])).save(&personal).unwrap();
        let root = sources::root(data.path(), "onepiece").unwrap();
        let old = "set-0123456789abcdef";
        fs::create_dir(root.join(old)).unwrap();
        image::RgbImage::from_pixel(3, 4, image::Rgb([99u8, 0, 128])).save(root.join(old).join("TC-R01.png")).unwrap();
        write_internal(&root.join("active.json"), &old).unwrap();
        let stage = data.path().join("card-pictures/1.0.0");
        fs::create_dir_all(&stage).unwrap();
        let (key, feed) = card_pictures::tests::sample(&stage, "1.0.0");
        fs::write(stage.join("signed.json"), feed).unwrap();
        game_updates::TEST_KEY.with(|k| *k.borrow_mut() = Some(key.clone()));
        let pack = game_updates::ID.to_string();
        let folder = original.path().to_string_lossy().to_string();
        let open = || {
            let mut app = DesktopApp::new(data.path().into());
            app.install(&tcggym_app::dto::PackSource::Onepiece).unwrap();
            AppState(std::sync::Mutex::new(app))
        };
        let app = open();
        app.0.lock().unwrap().app.grant_art_folder(original.path()).unwrap();
        let cat = catalog(&app, Some(pack.clone()), folder.clone()).unwrap();
        let list = change(&cat, Edit::List).unwrap();
        assert_eq!(list.len(), 3);
        assert_eq!(list[1].id, old);
        assert_eq!(list[2].id, "hosted");
        assert!(!stage.exists());
        assert!(root.join("hosted/1.0.0/signed.json").is_file());
        let first = list[0].id.clone();
        let face = |app: &AppState| crate::do_card_art(app, pack.clone(), folder.clone(), "TC-R01".into()).unwrap().unwrap();
        let before = face(&app);
        assert!(before.starts_with("data:image/png"));
        assert_eq!(change(&cat, Edit::List).unwrap(), list);
        change(&cat, Edit::Select { id: "hosted".into() }).unwrap();
        drop(app);
        let app = open();
        assert!(face(&app).starts_with("data:image/webp"));
        change(&cat, Edit::Select { id: first.clone() }).unwrap();
        assert_eq!(face(&app), before);
        // The other sources still have this card. The selected folder does not.
        fs::remove_file(root.join(&first).join("TC-R01.png")).unwrap();
        assert!(crate::do_card_art(&app, pack.clone(), folder.clone(), "TC-R01".into()).unwrap().is_none());
        assert!(catalog(&app, Some(pack.clone()), folder.clone()).unwrap().summary().missing.iter().any(|id| id == "TC-R01"));
        assert!(change(&cat, Edit::Remove { id: "../outside".into() }).is_err());
        change(&cat, Edit::Remove { id: first.clone() }).unwrap();
        assert!(personal.is_file() && root.join(old).is_dir() && !root.join(first).exists());
        assert!(face(&app).starts_with("data:image/webp"));
        change(&cat, Edit::Select { id: old.into() }).unwrap();
        assert_ne!(face(&app), before);
        assert!(face(&app).starts_with("data:image/png"));
        assert!(sources::read(data.path(), "other").unwrap().is_none());
        assert!(sources::root(data.path(), "..").is_err());
        game_updates::TEST_KEY.with(|k| *k.borrow_mut() = None);
    }

    #[test]
    fn a_failed_update_preserves_the_offline_copy_and_a_valid_one_keeps_its_place() {
        let data = tempfile::tempdir().unwrap();
        let cat = fixture(data.path());
        let path = &cat.dirs[0];
        sources::import_folder(&cat, path, &job(), None, None).unwrap();
        let saved = sources::read(data.path(), "sample").unwrap().unwrap();
        let id = saved.last().unwrap().id.clone();
        let copy = saved.last().unwrap().directory(data.path(), "sample").unwrap();
        fs::write(path.join("TEST-1.png"), "unavailable").unwrap();
        assert!(sources::import_folder(&cat, path, &job(), Some(id.clone()), None).is_err());
        assert_eq!(sources::read(data.path(), "sample").unwrap().unwrap(), saved);
        assert!(copy.join("TEST-1.png").is_file());
        fs::copy(path.join("TEST-2.png"), path.join("TEST-1.png")).unwrap();
        sources::import_folder(&cat, path, &job(), Some(id), None).unwrap();
        fs::remove_dir_all(path).unwrap();
        let next = sources::read(data.path(), "sample").unwrap().unwrap();
        assert_eq!(next.len(), saved.len());
        assert!(!copy.exists());
        assert!(next.last().unwrap().directory(data.path(), "sample").unwrap().join("TEST-1.png").is_file());
    }

    #[test]
    fn overlapping_packages_keep_separate_copies_and_cannot_cross_games() {
        let d = tempfile::tempdir().unwrap();
        let mut c = fixture(d.path());
        let p = d.path().join("sample.tcgart");
        export(&c, &p, &job()).unwrap();
        assert_eq!(install(&c, &p, &job()).unwrap(), 2);
        fs::copy(c.dirs[0].join("TEST-2.png"), c.dirs[0].join("TEST-1.png")).unwrap();
        export(&c, &p, &job()).unwrap();
        assert_eq!(install(&c, &p, &job()).unwrap(), 2);
        let list = sources::read(d.path(), "sample").unwrap().unwrap();
        let copies: Vec<_> = list.iter().filter_map(|s| s.directory(d.path(), "sample"))
            .map(|dir| fs::read(dir.join("TEST-1.png")).unwrap()).collect();
        assert_eq!(copies.len(), 2);
        assert_ne!(copies[0], copies[1]);
        c.game = "other".into();
        assert!(install(&c, &p, &job()).is_err());
    }

    #[test]
    fn reject_bad_members_and_cancellation_without_changing_active_library() {
        let d = tempfile::tempdir().unwrap();
        let c = fixture(d.path());
        let p = d.path().join("sample.tcgart");
        export(&c, &p, &job()).unwrap();
        let stopped = job();
        stopped.cancel.store(true, Ordering::Relaxed);
        assert_eq!(install(&c, &p, &stopped).unwrap_err(), STOP);
        assert!(sources::read(d.path(), "sample").unwrap().is_none());
        install(&c, &p, &job()).unwrap();
        let first = sources::read(d.path(), "sample").unwrap();
        for kind in [
            "path",
            "checksum",
            "corrupt",
            "version",
            "extra",
            "collision",
        ] {
            let mut writer = ZipWriter::new(File::create(&p).unwrap());
            let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
            let mut manifest = Manifest {
                format: FORMAT.into(),
                game: c.game.clone(),
                images: vec![],
            };
            if kind == "version" {
                manifest.format = "tcggym-art-v2".into()
            }
            for (i, id) in ["TEST-1", "TEST-3"].iter().enumerate() {
                let mut bytes = fs::read(c.dirs[0].join("TEST-1.png")).unwrap();
                let mut key = id.to_string();
                if i == 1 {
                    match kind {
                        "path" => key = "../outside".into(),
                        "corrupt" => bytes.truncate(10),
                        "collision" => key = "test-1".into(),
                        _ => {}
                    }
                }
                writer
                    .start_file(format!("images/{key}.png"), opts)
                    .unwrap();
                writer.write_all(&bytes).unwrap();
                manifest.images.push(Entry {
                    id: key,
                    ext: "png".into(),
                    bytes: bytes.len() as u64,
                    sha256: if kind == "checksum" && i == 1 {
                        String::new()
                    } else {
                        format!("{:x}", Sha256::digest(&bytes))
                    },
                });
            }
            if kind == "extra" {
                writer.start_file("extra", opts).unwrap();
            }
            writer.start_file("manifest.json", opts).unwrap();
            serde_json::to_writer(&mut writer, &manifest).unwrap();
            writer.finish().unwrap();
            assert!(install(&c, &p, &job()).is_err(), "{kind}");
            assert_eq!(sources::read(d.path(), "sample").unwrap(), first);
            assert!(!d.path().join("outside.png").exists());
        }
    }

    #[test]
    fn links_are_direct_and_public() {
        assert!(public_url("https://example.org/library.tcgart?token=temp").is_ok());
        for url in [
            "https://example.org/index.html",
            "http://example.org/p.tcgart",
            "https://user@example.org/p.tcgart",
            "file:///tmp/p.tcgart",
            "https://127.0.0.1/p.tcgart",
        ] {
            assert!(public_url(url).is_err());
        }
        for ip in [
            "127.0.0.1",
            "::1",
            "10.0.0.1",
            "169.254.1.1",
            "100.64.0.1",
            "::ffff:192.168.0.1",
            "fc00::1",
        ] {
            assert!(!public_address(ip.parse().unwrap()));
        }
    }
}

#[derive(Deserialize, Copy, Clone)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    Import,
    Folder,
    Export,
    Download,
}
// The first visit to a game migrates local pictures off the UI thread.
// Future visits use the saved order and never revisit the original folder.
pub async fn status(s: State<'_, AppState>, pack: String, folder: String) -> Res<tcggym_app::dto::ArtStatus> {
    let cat = catalog(&s, Some(pack), folder)?;
    tauri::async_runtime::spawn_blocking(move || {
        if sources::read(&cat.data, &cat.game)?.is_none() {
            sources::change(&cat, sources::Edit::List)?;
        }
        let result = cat.summary();
        Ok(tcggym_app::dto::ArtStatus { total: result.total, present: result.present })
    }).await.map_err(|_| IO)?
}

#[tauri::command]
pub async fn library_status(
    s: State<'_, AppState>,
    pack: Option<String>,
    folder: String,
) -> Res<Summary> {
    let cat = catalog(&s, pack, folder)?;
    tauri::async_runtime::spawn_blocking(move || cat.summary())
        .await
        .map_err(|_| "Cannot check artwork.".into())
}

pub(crate) fn public_address(addr: std::net::IpAddr) -> bool {
    match addr.to_canonical() {
        std::net::IpAddr::V4(a) => {
            !a.is_private()
                && !a.is_loopback()
                && !a.is_link_local()
                && !a.is_documentation()
                && !matches!(
                    a.octets(),
                    [0 | 224..=255, _, _, _]
                        | [100, 64..=127, _, _]
                        | [192, 0, 0, _]
                        | [198, 18..=19, _, _]
                )
        }
        std::net::IpAddr::V6(a) => {
            matches!(a.segments()[0], 0x2000..=0x3fff)
                && !matches!(a.segments(), [0x2001, 0 | 0xdb8, ..] | [0x2002, ..])
        }
    }
}

const LINK: &str = "Use a direct HTTPS link to a .tcgart file.";
fn public_url(raw: &str) -> Res<url::Url> {
    let url = url::Url::parse(raw).map_err(|_| LINK)?;
    if raw.len() > 4096
        || url.scheme() != "https"
        || url.domain().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
        || url.port().is_some()
        || !url.path().to_ascii_lowercase().ends_with(".tcgart")
    {
        return Err(LINK.into());
    }
    Ok(url)
}

async fn fetch(cat: &Catalog, job: &Job, link: Option<String>) -> Res<NamedTempFile> {
    let link = link.as_deref().map(str::trim);
    let client = art::client_builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(8))
        .timeout(Duration::from_secs(1200));
    let setup = "Could not start download.";
    let unavailable = "Cannot reach the library. Check your connection and try again.";
    let request = {
        let url = public_url(link.ok_or(LINK)?)?;
        let host = url.domain().ok_or(LINK)?;
        let addrs =
            tokio::time::timeout(Duration::from_secs(6), tokio::net::lookup_host((host, 443)))
                .await
                .map_err(|_| unavailable)?
                .map_err(|_| unavailable)?
                .collect::<Vec<_>>();
        if addrs.is_empty() || !addrs.iter().all(|a| public_address(a.ip())) {
            return Err(LINK.into());
        }
        client
            .https_only(true)
            .resolve_to_addrs(host, &addrs)
            .build()
            .map_err(|_| setup)?
            .get(url)
    };
    let mut reply = request.send().await.map_err(|_| unavailable)?;
    if !reply.status().is_success() {
        return Err(
            "The link did not return a package. Check access or import the file directly.".into(),
        );
    }
    let total = reply
        .content_length()
        .filter(|n| (1..=MAX).contains(n))
        .ok_or(BAD)?;
    let mut file = NamedTempFile::new_in(&cat.data).map_err(|_| IO)?;
    let mut done = 0;
    job.report("Downloading", 0, total)?;
    while let Some(chunk) = reply
        .chunk()
        .await
        .map_err(|_| "Interrupted download. Try again.")?
    {
        let start = done;
        done += chunk.len() as u64;
        if done > total {
            return Err(BAD.into());
        }
        file.write_all(&chunk).map_err(|_| IO)?;
        if done / 4194304 != start / 4194304 || done == total {
            job.report("Downloading", done, total)?
        }
    }
    if done != total {
        return Err(BAD.into());
    }
    Ok(file)
}
#[tauri::command]
pub async fn card_package(
    app: tauri::AppHandle,
    s: State<'_, AppState>,
    run: State<'_, art::ArtState>,
    action: Action,
    replace: Option<String>,
    link: Option<String>,
    remember_link: Option<bool>,
    source_name: Option<String>,
    pack: Option<String>,
    folder: String,
    on_progress: Channel<Progress>,
) -> Res<Option<usize>> {
    let cat = catalog(&s, pack, folder)?;
    if sources::read(&cat.data, &cat.game)?.is_none() {
        return Err("Open Card pictures before changing sources.".into());
    }
    if matches!(action, Action::Download) && cat.game == "onepiece" {
        use tauri::Manager;
        app.state::<crate::accounts::Accounts>().require_one_piece().await?;
    }
    let cancel = Arc::new(AtomicBool::new(false));
    {
        let mut busy = run.0.lock().map_err(|_| IO)?;
        if busy.is_some() {
            return Err("Another art transfer is running.".into());
        }
        *busy = Some(cancel.clone());
    }
    let job = Job {
        cancel,
        progress: Some(on_progress),
    };
    let result = async {
        let mut download = None;
        let mut linked_source = None;
        let path = match action {
            Action::Folder => dialog(app, |d| d.set_title("Choose a picture folder").blocking_pick_folder()).await?,
            Action::Import => {
                dialog(app, |d| {
                    d.set_title("Import card art")
                        .add_filter("TCGgym artwork", &["tcgart"])
                        .blocking_pick_file()
                })
                .await?
            }
            Action::Export => {
                let name = format!("{}.tcgart", cat.game);
                dialog(app, move |d| {
                    d.set_title("Export card art")
                        .add_filter("TCGgym artwork", &["tcgart"])
                        .set_file_name(name)
                        .blocking_save_file()
                })
                .await?
            }
            Action::Download => {
                linked_source = Some(sources::Source::from_link(link.as_deref().ok_or(LINK)?, remember_link == Some(true))?);
                let tmp = tokio::select! {
                    result=fetch(&cat,&job,link)=>result?,
                    _=art::cancelled(&job.cancel)=>return Err(STOP.into())
                };
                let path = tmp.path().to_path_buf();
                download = Some(tmp);
                Some(path)
            }
        };
        let Some(path) = path else { return Ok(None) };
        tauri::async_runtime::spawn_blocking(move || {
            let _keep = download;
            match action {
                Action::Export => export(&cat, &path, &job),
                Action::Folder => sources::import_folder(&cat, &path, &job, replace, source_name.as_deref()),
                _ => {
                    let source = linked_source.unwrap_or_else(|| sources::Source::new("file", sources::label(&path)));
                    install(&cat, &path, &job, source.with_name(source_name.as_deref())?, replace)
                }
            }
            .map(Some)
        })
        .await
        .map_err(|_| "Could not process the package.")?
    }
    .await;
    *run.0.lock().map_err(|_| IO)? = None;
    result
}
