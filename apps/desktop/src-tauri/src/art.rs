//! Downloading the player's own copy of the card images, after the player has confirmed in the interface.
//!
//! What this does and does not do:
//! - It makes plain GET requests for the addresses of the pack's art source (built by `tcggym-app` from the pack's
//!   checked `art_source.json` and checked card ids) and writes the images into the player's art folder. Nothing else
//!   is sent: no cookies, no referrer, no version or user details (the user agent is just `tcggym`).
//! - `https` only, also for redirects (at most 3, each must be `https`). The client refuses plain `http` in release
//!   builds; the tests build their own client for a server on 127.0.0.1.
//! - Each image has a size cap and a time limit, must be sent as an image, and must start with the magic bytes of the
//!   file type the pack declared. It is written to a hidden `.part` file and renamed when complete; a failed or
//!   cancelled image leaves nothing behind. Downloaded data is never opened or run, only stored.
//! - An existing file for a card (of any image type) is never touched, unless the player asked to download again.
//! - At most 4 downloads at once, with a short pause after each. One bad card never stops the rest.

use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tcggym_app::art::{ArtItem, ArtPlan, ART_FILE_EXTS};
use tcggym_engine::art_source::{valid_art_id, ArtExt};

pub const PARALLEL: usize = 4;
pub const PAUSE: Duration = Duration::from_millis(150);
pub const MAX_REDIRECTS: usize = 3;
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_FAILED_IDS: usize = 30;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Progress {
    pub total: usize,
    /// Cards dealt with so far (downloaded, already there, or failed).
    pub done: usize,
    pub downloaded: usize,
    pub skipped: usize,
    pub failed: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Outcome {
    pub total: usize,
    pub downloaded: usize,
    /// Cards that already had an image (left alone).
    pub skipped: usize,
    pub failed: usize,
    /// The first few card ids that failed, and the reason of the first failure, in plain words.
    pub failed_ids: Vec<String>,
    pub first_error: Option<String>,
    pub cancelled: bool,
    /// The folder the images are in, and whether the app made it (the interface then remembers it as the art folder).
    pub folder: String,
    pub default_folder: bool,
}

#[derive(Clone, Debug)]
pub struct Job {
    pub folder: PathBuf,
    pub extension: ArtExt,
    pub max_bytes: u64,
    pub items: Vec<ArtItem>,
    pub invalid: Vec<String>,
    /// "Download again": replace the file of the declared type even when it exists.
    pub overwrite: bool,
}

impl Job {
    pub fn from_plan(p: &ArtPlan, overwrite: bool) -> Job {
        Job { folder: p.folder.clone(), extension: p.extension, max_bytes: p.max_bytes, items: p.items.clone(), invalid: p.invalid.clone(), overwrite }
    }
}

/// Redirects: a few at most, and only to `https`.
pub fn redirect_policy() -> reqwest::redirect::Policy {
    reqwest::redirect::Policy::custom(|a| {
        if a.previous().len() >= MAX_REDIRECTS {
            a.error("too many redirects")
        } else if a.url().scheme() != "https" {
            a.error("redirect to an address that is not https")
        } else {
            a.follow()
        }
    })
}

/// The common settings of every client. Release code adds `https_only`; tests do not (they talk to 127.0.0.1).
pub fn client_builder() -> reqwest::ClientBuilder {
    // reqwest is built without a bundled TLS provider (the updater does the same): install the `ring` one once.
    if rustls::crypto::CryptoProvider::get_default().is_none() {
        let _ = rustls::crypto::ring::default_provider().install_default();
    }
    reqwest::Client::builder()
        .user_agent("tcggym")
        .referer(false)
        .redirect(redirect_policy())
        .connect_timeout(Duration::from_secs(10))
        .timeout(REQUEST_TIMEOUT)
}

/// The client the app uses: `https` only.
pub fn build_client() -> Result<reqwest::Client, String> {
    client_builder().https_only(true).build().map_err(|e| format!("cannot set up the download: {e}"))
}

/// Does the file start like the declared image type?
pub fn magic_ok(ext: ArtExt, head: &[u8]) -> bool {
    match ext {
        ArtExt::Png => head.starts_with(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]),
        ArtExt::Jpg => head.starts_with(&[0xff, 0xd8, 0xff]),
        ArtExt::Webp => head.len() >= 12 && &head[..4] == b"RIFF" && &head[8..12] == b"WEBP",
    }
}
const HEAD_NEEDED: usize = 12;

fn exists_any(folder: &Path, id: &str) -> bool {
    ART_FILE_EXTS.iter().any(|e| std::fs::symlink_metadata(folder.join(format!("{id}.{e}"))).is_ok())
}

pub(crate) async fn cancelled(flag: &AtomicBool) {
    while !flag.load(Ordering::Relaxed) {
        tokio::time::sleep(Duration::from_millis(40)).await;
    }
}

/// Fetch one image into `<folder>/<id>.<ext>`. The error is a sentence for the player.
async fn fetch_one(client: &reqwest::Client, job: &Job, item: &ArtItem, flag: &AtomicBool) -> Result<(), String> {
    use std::io::Write;
    if !valid_art_id(&item.id) {
        return Err("the card id is not safe to use".into());
    }
    let name = format!("{}.{}", item.id, job.extension.as_str());
    let target = job.folder.join(&name);
    let tmp = job.folder.join(format!(".{name}.part"));
    if target.parent() != Some(job.folder.as_path()) {
        return Err("the file would be outside the art folder".into());
    }
    let mut resp = client.get(&item.url).header("Accept", "image/*").send().await.map_err(|e| {
        if e.is_timeout() {
            "the server took too long".to_string()
        } else if e.is_redirect() {
            "the server sent us somewhere that is not allowed".to_string()
        } else {
            "could not reach the server".to_string()
        }
    })?;
    if !resp.status().is_success() {
        return Err(if resp.status().as_u16() == 404 { "not found on the server (404)".into() } else { format!("the server answered {}", resp.status().as_u16()) });
    }
    let is_image = resp.headers().get("content-type").and_then(|v| v.to_str().ok()).is_some_and(|v| v.trim().to_ascii_lowercase().starts_with("image/"));
    if !is_image {
        return Err("the server did not send an image".into());
    }
    if resp.content_length().is_some_and(|n| n > job.max_bytes) {
        return Err("the image is bigger than the allowed size".into());
    }
    let mut file: Option<std::fs::File> = None;
    let mut pending: Vec<u8> = Vec::new();
    let mut total: u64 = 0;
    let result: Result<(), String> = async {
        loop {
            let chunk = resp.chunk().await.map_err(|_| "the download was interrupted".to_string())?;
            let Some(chunk) = chunk else { break };
            total += chunk.len() as u64;
            if total > job.max_bytes {
                return Err("the image is bigger than the allowed size".into());
            }
            if flag.load(Ordering::Relaxed) {
                return Err("cancelled".into());
            }
            if file.is_none() {
                pending.extend_from_slice(&chunk);
                if pending.len() < HEAD_NEEDED {
                    continue;
                }
                if !magic_ok(job.extension, &pending) {
                    return Err(format!("the file is not a real {} image", job.extension.as_str()));
                }
                let _ = std::fs::remove_file(&tmp);
                let mut f = std::fs::OpenOptions::new().write(true).create_new(true).open(&tmp).map_err(|_| "cannot write into the art folder".to_string())?;
                f.write_all(&pending).map_err(|_| "cannot write into the art folder".to_string())?;
                file = Some(f);
            } else if let Some(f) = file.as_mut() {
                f.write_all(&chunk).map_err(|_| "cannot write into the art folder (disk full?)".to_string())?;
            }
        }
        let Some(mut f) = file.take() else {
            return Err(if pending.is_empty() { "the server sent an empty file".into() } else { format!("the file is not a real {} image", job.extension.as_str()) });
        };
        f.flush().map_err(|_| "cannot write into the art folder".to_string())?;
        drop(f);
        if std::fs::symlink_metadata(&target).is_ok_and(|m| m.is_dir()) {
            return Err("a folder is in the way of the image".into());
        }
        std::fs::rename(&tmp, &target).map_err(|_| "cannot save the image into the art folder".to_string())
    }
    .await;
    if result.is_err() {
        drop(file);
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

struct Shared {
    next: AtomicUsize,
    downloaded: AtomicUsize,
    skipped: AtomicUsize,
    failed: AtomicUsize,
    errors: Mutex<Vec<(String, String)>>,
}

/// Run a whole download. `cancel` set to true stops it quickly (images being fetched are dropped, nothing partial stays).
pub async fn run(client: reqwest::Client, job: Job, cancel: Arc<AtomicBool>, pause: Duration, on_progress: impl Fn(Progress) + Send + Sync + 'static) -> Outcome {
    let total = job.items.len() + job.invalid.len();
    let job = Arc::new(job);
    let on_progress = Arc::new(on_progress);
    let sh = Arc::new(Shared { next: AtomicUsize::new(0), downloaded: AtomicUsize::new(0), skipped: AtomicUsize::new(0), failed: AtomicUsize::new(job.invalid.len()), errors: Mutex::new(Vec::new()) });
    for id in &job.invalid {
        sh.errors.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push((id.clone(), "the card id is not safe to use in an address".into()));
    }
    let report = {
        let (sh, f) = (sh.clone(), on_progress.clone());
        move || {
            let (d, s, x) = (sh.downloaded.load(Ordering::Relaxed), sh.skipped.load(Ordering::Relaxed), sh.failed.load(Ordering::Relaxed));
            f(Progress { total, done: d + s + x, downloaded: d, skipped: s, failed: x });
        }
    };
    report();
    // Stale temp files of an earlier crashed run.
    for it in &job.items {
        let _ = std::fs::remove_file(job.folder.join(format!(".{}.{}.part", it.id, job.extension.as_str())));
    }
    let mut workers = tokio::task::JoinSet::new();
    for _ in 0..PARALLEL.min(job.items.len().max(1)) {
        let (job, sh, cancel, client) = (job.clone(), sh.clone(), cancel.clone(), client.clone());
        let report = report.clone();
        workers.spawn(async move {
            loop {
                if cancel.load(Ordering::Relaxed) {
                    break;
                }
                let i = sh.next.fetch_add(1, Ordering::SeqCst);
                let Some(item) = job.items.get(i) else { break };
                if !job.overwrite && exists_any(&job.folder, &item.id) {
                    sh.skipped.fetch_add(1, Ordering::Relaxed);
                    report();
                    continue;
                }
                let r = tokio::select! {
                    r = fetch_one(&client, &job, item, &cancel) => r,
                    _ = cancelled(&cancel) => Err("cancelled".to_string()),
                };
                match r {
                    Ok(()) => {
                        sh.downloaded.fetch_add(1, Ordering::Relaxed);
                    }
                    Err(e) if e == "cancelled" => {
                        let _ = std::fs::remove_file(job.folder.join(format!(".{}.{}.part", item.id, job.extension.as_str())));
                        break;
                    }
                    Err(e) => {
                        sh.failed.fetch_add(1, Ordering::Relaxed);
                        sh.errors.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push((item.id.clone(), e));
                    }
                }
                report();
                tokio::time::sleep(pause).await;
            }
        });
    }
    while workers.join_next().await.is_some() {}
    let errors = sh.errors.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
    Outcome {
        total,
        downloaded: sh.downloaded.load(Ordering::Relaxed),
        skipped: sh.skipped.load(Ordering::Relaxed),
        failed: sh.failed.load(Ordering::Relaxed),
        first_error: errors.first().map(|(_, e)| e.clone()),
        failed_ids: errors.into_iter().take(MAX_FAILED_IDS).map(|(i, _)| i).collect(),
        cancelled: cancel.load(Ordering::Relaxed),
        folder: job.folder.display().to_string(),
        default_folder: false,
    }
}

/// The flag of the run in progress, so Cancel can reach it. Only one run at a time.
pub struct ArtState(pub Mutex<Option<Arc<AtomicBool>>>);

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    fn png(n: usize) -> Vec<u8> {
        let mut v = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
        v.resize(n.max(8), 7);
        v
    }

    /// A tiny local web server: the path says what it does.
    async fn serve() -> (String, tokio::task::JoinHandle<()>) {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", l.local_addr().unwrap());
        let b2 = base.clone();
        let h = tokio::spawn(async move {
            loop {
                let Ok((mut s, _)) = l.accept().await else { return };
                let base = b2.clone();
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 4096];
                    let n = s.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]).to_string();
                    let path = req.split_whitespace().nth(1).unwrap_or("/").to_string();
                    let ua_ok = req.to_ascii_lowercase().contains("user-agent: tcggym\r\n") && !req.to_ascii_lowercase().contains("referer:") && !req.to_ascii_lowercase().contains("cookie:");
                    let reply = |status: &str, ctype: &str, body: &[u8], extra: &str| {
                        let mut v = format!("HTTP/1.1 {status}\r\ncontent-type: {ctype}\r\ncontent-length: {}\r\nconnection: close\r\n{extra}\r\n", body.len()).into_bytes();
                        v.extend_from_slice(body);
                        v
                    };
                    let out = if !ua_ok {
                        reply("400 Bad Request", "text/plain", b"bad headers", "")
                    } else if path.starts_with("/ok") {
                        reply("200 OK", "image/png", &png(2000), "")
                    } else if path.starts_with("/missing") {
                        reply("404 Not Found", "text/plain", b"nope", "")
                    } else if path.starts_with("/html") {
                        reply("200 OK", "text/html", &png(100), "")
                    } else if path.starts_with("/fake") {
                        reply("200 OK", "image/png", b"this is not a png at all, just text", "")
                    } else if path.starts_with("/big") {
                        reply("200 OK", "image/png", &png(50_000), "")
                    } else if path.starts_with("/liar") {
                        // no honest length: a body that grows past the cap, announced as small
                        let mut v = b"HTTP/1.1 200 OK\r\ncontent-type: image/png\r\nconnection: close\r\n\r\n".to_vec();
                        v.extend_from_slice(&png(50_000));
                        v
                    } else if path.starts_with("/redir") {
                        reply("302 Found", "text/plain", b"", &format!("location: {base}/ok-after\r\n"))
                    } else if path.starts_with("/slow") {
                        tokio::time::sleep(Duration::from_secs(5)).await;
                        reply("200 OK", "image/png", &png(2000), "")
                    } else {
                        reply("404 Not Found", "text/plain", b"", "")
                    };
                    let _ = s.write_all(&out).await;
                    let _ = s.shutdown().await;
                });
            }
        });
        (base, h)
    }

    fn scratch(name: &str) -> PathBuf {
        let d = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../target/art-test-scratch").join(name);
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::canonicalize(&d).unwrap()
    }

    fn job(folder: &Path, base: &str, paths: &[(&str, &str)]) -> Job {
        Job {
            folder: folder.to_path_buf(),
            extension: ArtExt::Png,
            max_bytes: 10_000,
            items: paths.iter().map(|(id, p)| ArtItem { id: id.to_string(), url: format!("{base}{p}") }).collect(),
            invalid: vec![],
            overwrite: false,
        }
    }

    /// Tests may use plain http to 127.0.0.1: this client has no `https_only`; everything else is the release client.
    fn test_client() -> reqwest::Client {
        client_builder().build().unwrap()
    }

    async fn go(j: Job) -> Outcome {
        run(test_client(), j, Arc::new(AtomicBool::new(false)), Duration::from_millis(1), |_| {}).await
    }

    fn names(d: &Path) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(d).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        v.sort();
        v
    }

    #[test]
    fn the_release_client_can_be_built_with_a_tls_provider() {
        build_client().expect("client");
    }

    #[tokio::test]
    async fn the_release_client_refuses_plain_http() {
        let (base, _s) = serve().await;
        let d = scratch("release-http");
        let j = job(&d, &base, &[("A-1", "/ok")]);
        let o = run(build_client().unwrap(), j, Arc::new(AtomicBool::new(false)), Duration::from_millis(1), |_| {}).await;
        assert_eq!((o.downloaded, o.failed), (0, 1));
        assert!(names(&d).is_empty());
    }

    #[test]
    fn magic_bytes_match_only_their_own_type() {
        assert!(magic_ok(ArtExt::Png, &png(20)) && !magic_ok(ArtExt::Jpg, &png(20)));
        assert!(magic_ok(ArtExt::Jpg, &[0xff, 0xd8, 0xff, 0xe0, 0, 0, 0, 0, 0, 0, 0, 0]));
        assert!(magic_ok(ArtExt::Webp, b"RIFF\x10\0\0\0WEBPVP8 "));
        assert!(!magic_ok(ArtExt::Webp, b"RIFF\x10\0\0\0WAVEfmt "));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn good_images_are_saved_with_progress_and_nothing_is_left_over() {
        let (base, _s) = serve().await;
        let d = scratch("ok");
        let seen = Arc::new(Mutex::new(Vec::new()));
        let s2 = seen.clone();
        let j = job(&d, &base, &[("A-1", "/ok1"), ("A-2", "/ok2"), ("A-3", "/ok3"), ("A-4", "/ok4"), ("A-5", "/ok5")]);
        let o = run(test_client(), j, Arc::new(AtomicBool::new(false)), Duration::from_millis(1), move |p| s2.lock().unwrap().push(p)).await;
        assert_eq!((o.total, o.downloaded, o.skipped, o.failed, o.cancelled), (5, 5, 0, 0, false));
        assert_eq!(names(&d), ["A-1.png", "A-2.png", "A-3.png", "A-4.png", "A-5.png"]);
        assert_eq!(std::fs::read(d.join("A-3.png")).unwrap(), png(2000));
        let seen = seen.lock().unwrap();
        assert_eq!(seen.first().unwrap().done, 0);
        let last = seen.last().unwrap();
        assert_eq!((last.total, last.done, last.downloaded, last.failed), (5, 5, 5, 0));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn one_bad_card_never_stops_the_rest_and_each_failure_has_a_reason() {
        let (base, _s) = serve().await;
        let d = scratch("bad");
        let mut j = job(&d, &base, &[("G-1", "/ok"), ("M-1", "/missing"), ("H-1", "/html"), ("F-1", "/fake"), ("B-1", "/big"), ("L-1", "/liar"), ("R-1", "/redir"), ("G-2", "/ok2")]);
        j.invalid = vec!["../evil".into()];
        let o = go(j).await;
        assert_eq!((o.total, o.downloaded, o.failed), (9, 2, 7), "{o:?}");
        assert_eq!(names(&d), ["G-1.png", "G-2.png"], "failed cards leave no file and no .part file");
        assert!(o.failed_ids.contains(&"M-1".to_string()) && o.failed_ids.contains(&"R-1".to_string()) && o.failed_ids.contains(&"../evil".to_string()));
        assert!(o.first_error.is_some());
        // run again for the retry: the good ones are skipped, the bad ones fail again, nothing is lost
        let j2 = job(&d, &base, &[("G-1", "/ok"), ("M-1", "/ok")]);
        let o2 = go(j2).await;
        assert_eq!((o2.skipped, o2.downloaded, o2.failed), (1, 1, 0));
    }

    #[tokio::test]
    async fn the_reasons_are_plain_words() {
        let (base, _s) = serve().await;
        let d = scratch("reasons");
        let c = test_client();
        let flag = AtomicBool::new(false);
        for (path, needle) in [("/missing", "404"), ("/html", "did not send an image"), ("/fake", "not a real png"), ("/big", "bigger"), ("/liar", "bigger"), ("/redir", "not allowed")] {
            let j = job(&d, &base, &[("X-1", path)]);
            let e = fetch_one(&c, &j, &j.items[0], &flag).await.unwrap_err();
            assert!(e.contains(needle), "{path}: {e}");
        }
        assert!(names(&d).is_empty());
    }

    #[tokio::test]
    async fn a_redirect_to_plain_http_is_refused() {
        let (base, _s) = serve().await;
        let d = scratch("redir");
        let o = go(job(&d, &base, &[("R-1", "/redir")])).await;
        assert_eq!((o.downloaded, o.failed), (0, 1));
        assert!(names(&d).is_empty());
    }

    #[tokio::test]
    async fn existing_files_are_skipped_and_replaced_only_on_request() {
        let (base, _s) = serve().await;
        let d = scratch("skip");
        std::fs::write(d.join("A-1.png"), b"mine").unwrap();
        std::fs::write(d.join("A-2.jpg"), b"mine too").unwrap();
        let j = job(&d, &base, &[("A-1", "/ok"), ("A-2", "/ok"), ("A-3", "/ok")]);
        let o = go(j.clone()).await;
        assert_eq!((o.skipped, o.downloaded), (2, 1));
        assert_eq!(std::fs::read(d.join("A-1.png")).unwrap(), b"mine");
        assert_eq!(std::fs::read(d.join("A-2.jpg")).unwrap(), b"mine too");
        assert!(!d.join("A-2.png").exists());
        let again = Job { overwrite: true, ..j };
        let o = go(again).await;
        assert_eq!((o.skipped, o.downloaded), (0, 3));
        assert_eq!(std::fs::read(d.join("A-1.png")).unwrap(), png(2000));
        assert_eq!(std::fs::read(d.join("A-2.jpg")).unwrap(), b"mine too", "only the declared type is replaced");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn cancel_stops_quickly_and_leaves_no_partial_files() {
        let (base, _s) = serve().await;
        let d = scratch("cancel");
        let items: Vec<(String, String)> = (0..8).map(|i| (format!("S-{i}"), "/slow".to_string())).collect();
        let refs: Vec<(&str, &str)> = items.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
        let flag = Arc::new(AtomicBool::new(false));
        let f2 = flag.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(300)).await;
            f2.store(true, Ordering::Relaxed);
        });
        // Build the client first: on macOS it loads the system's root certificates, which can take seconds and is
        // not part of cancelling.
        let client = test_client();
        let t = std::time::Instant::now();
        let o = run(client, job(&d, &base, &refs), flag, Duration::from_millis(1), |_| {}).await;
        assert!(t.elapsed() < Duration::from_secs(3), "cancel took {:?}", t.elapsed());
        assert!(o.cancelled);
        assert_eq!((o.downloaded, o.failed), (0, 0), "{o:?}");
        assert!(names(&d).is_empty());
    }

    #[tokio::test]
    async fn a_failed_save_removes_its_temp_file() {
        let (base, _s) = serve().await;
        let d = scratch("tmp");
        std::fs::create_dir(d.join("A-1.png")).unwrap(); // a folder is in the way: the final rename cannot work
        let o = go(Job { overwrite: true, ..job(&d, &base, &[("A-1", "/ok")]) }).await;
        assert_eq!((o.downloaded, o.failed), (0, 1));
        assert_eq!(names(&d), ["A-1.png"], "no .part file left");
        let o = go(job(&d, &base, &[("A-1", "/ok")])).await;
        assert_eq!((o.skipped, o.failed), (1, 0), "an existing entry is left alone");
        // a stale temp file of a crashed run is cleaned up at the start
        let d2 = scratch("stale");
        std::fs::write(d2.join(".B-1.png.part"), b"half").unwrap();
        let o = go(job(&d2, &base, &[("B-1", "/ok")])).await;
        assert_eq!(o.downloaded, 1);
        assert_eq!(names(&d2), ["B-1.png"]);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn at_most_four_run_at_once() {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", l.local_addr().unwrap());
        let (now, peak) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let (n2, p2) = (now.clone(), peak.clone());
        tokio::spawn(async move {
            loop {
                let Ok((mut s, _)) = l.accept().await else { return };
                let (n, p) = (n2.clone(), p2.clone());
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 2048];
                    let _ = s.read(&mut buf).await;
                    let c = n.fetch_add(1, Ordering::SeqCst) + 1;
                    p.fetch_max(c, Ordering::SeqCst);
                    tokio::time::sleep(Duration::from_millis(120)).await;
                    n.fetch_sub(1, Ordering::SeqCst);
                    let body = png(100);
                    let mut v = format!("HTTP/1.1 200 OK\r\ncontent-type: image/png\r\ncontent-length: {}\r\nconnection: close\r\n\r\n", body.len()).into_bytes();
                    v.extend_from_slice(&body);
                    let _ = s.write_all(&v).await;
                });
            }
        });
        let d = scratch("par");
        let items: Vec<(String, String)> = (0..16).map(|i| (format!("P-{i}"), format!("/{i}"))).collect();
        let refs: Vec<(&str, &str)> = items.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
        let o = go(job(&d, &base, &refs)).await;
        assert_eq!(o.downloaded, 16);
        assert!(peak.load(Ordering::SeqCst) <= PARALLEL && peak.load(Ordering::SeqCst) >= 2, "peak {}", peak.load(Ordering::SeqCst));
    }
}
