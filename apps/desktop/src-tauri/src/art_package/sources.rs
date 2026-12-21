//! Per-game picture sources. Named folders use a safe label and a generated ID.
//! A source update always stages a fresh folder. The index is the commit point for imports and order changes.
use super::*;
use std::sync::Mutex;

const INDEX: &str = "sources.json";
const INVALID: &str = "Could not read the picture sources. Your pictures have been left in place.";
static EDIT: Mutex<()> = Mutex::new(());

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Source {
    pub id: String,
    kind: String,
    name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    link: Option<String>,
    #[serde(default)]
    named: bool,
}
impl Source {
    pub(crate) fn new(kind: &str, name: &str) -> Self {
        Self {
            id: format!("set-{:016x}", tcggym_app::fresh_seed()),
            kind: kind.into(),
            link: None,
            named: false,
            name: name.chars().filter(|c| !c.is_control()).take(100).collect(),
        }
    }
    pub(super) fn from_link(raw: &str, remember: bool) -> Res<Self> {
        let url = public_url(raw)?;
        let mut source = Self::new("link", url.domain().ok_or(LINK)?);
        // Query strings often carry temporary access tokens.
        if remember && url.query().is_none() && url.as_str().len() <= 4096 {
            source.link = Some(url.into());
        }
        Ok(source)
    }
    fn hosted() -> Self {
        Self {
            id: "hosted".into(),
            kind: "hosted".into(),
            name: "TCGgym".into(),
            link: None,
            named: false,
        }
    }
    pub(super) fn with_name(mut self, name: Option<&str>) -> Res<Self> {
        if let Some(name) = name {
            let name = name.trim();
            if name.is_empty() || name.chars().count() > 48 || name.chars().any(char::is_control) {
                return Err("Enter a source name of up to 48 characters.".into());
            }
            self.name = name.to_owned();
            self.named = true;
        }
        Ok(self)
    }
    fn folder(&self) -> String {
        if !self.named {
            return self.id.clone();
        }
        // Never use a raw label as a path. The suffix also keeps replacements
        // distinct until the new index has been committed.
        let prefix: String = self
            .name
            .chars()
            .take(48)
            .map(|c| {
                if c.is_alphanumeric() || matches!(c, ' ' | '-' | '_') {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        format!("{prefix} - {}", self.id)
    }
    pub fn directory(&self, data: &Path, game: &str) -> Option<PathBuf> {
        if self.id == "hosted" {
            return None;
        }
        let dir = data.join("art-library").join(game).join(self.folder());
        fs::symlink_metadata(&dir).ok()?.is_dir().then_some(dir)
    }
}

fn checked_dir(path: &Path) -> Res<()> {
    if !fs::symlink_metadata(path).is_ok_and(|m| m.is_dir()) {
        return Err(IO.into());
    }
    Ok(())
}

pub fn root(data: &Path, game: &str) -> Res<PathBuf> {
    if !valid_id(game) {
        return Err(INVALID.into());
    }
    let parent = data.join("art-library");
    let root = parent.join(game);
    for path in [&parent, &root] {
        if let Err(e) = fs::create_dir(path) {
            if e.kind() != std::io::ErrorKind::AlreadyExists {
                return Err(IO.into());
            }
        }
        checked_dir(path)?;
    }
    Ok(root)
}

pub fn read(data: &Path, game: &str) -> Res<Option<Vec<Source>>> {
    if !valid_id(game) {
        return Err(INVALID.into());
    }
    let parent = data.join("art-library");
    let root = parent.join(game);
    for path in [&parent, &root] {
        match fs::symlink_metadata(path) {
            Ok(m) if m.is_dir() => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            _ => return Err(INVALID.into()),
        }
    }
    load(&root)
}

fn load(root: &Path) -> Res<Option<Vec<Source>>> {
    let file = root.join(INDEX);
    match fs::symlink_metadata(&file) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Ok(m) if m.is_file() => {}
        _ => return Err(INVALID.into()),
    }
    let list: Vec<Source> =
        serde_json::from_slice(&read_capped(&file, 512 * 1024).map_err(|_| INVALID)?)
            .map_err(|_| INVALID)?;
    let mut seen = BTreeSet::new();
    for s in &list {
        if !seen.insert(&s.id)
            || !(s == &Source::hosted()
                || (s
                    .id
                    .strip_prefix("set-")
                    .is_some_and(|v| v.len() == 16 && v.bytes().all(|b| b.is_ascii_hexdigit()))
                    && matches!(
                        s.kind.as_str(),
                        "file" | "link" | "folder" | "game" | "library"
                    )))
        {
            return Err(INVALID.into());
        }
    }
    if !list.contains(&Source::hosted()) {
        return Err(INVALID.into());
    }
    Ok(Some(list))
}

fn save(root: &Path, list: &[Source]) -> Res<()> {
    if list.len() > 512 {
        return Err("Remove a picture source before adding another.".into());
    }
    if serde_json::to_vec(list).map_err(|_| IO)?.len() > 512 * 1024 {
        return Err("Remove a picture source before adding another.".into());
    }
    write_internal(&root.join(INDEX), &list).map_err(|_| IO.into())
}

fn image_count(dir: &Path) -> usize {
    fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| {
            e.file_type().is_ok_and(|t| t.is_file())
                && e.path()
                    .extension()
                    .and_then(|v| v.to_str())
                    .is_some_and(|ext| ART_FILE_EXTS.contains(&ext))
        })
        .count()
}

fn copy_folder(cat: &Catalog, path: &Path, stage: &Path, job: Option<&Job>) -> Res<usize> {
    checked_dir(path)?;
    let mut count = 0;
    let mut size = 0;
    for (i, id) in cat.ids.iter().enumerate() {
        if let Some(job) = job {
            if i % 16 == 0 {
                job.report("Copying", i as u64, cat.ids.len() as u64)?;
            }
        }
        let Some(file) = image_path(&[path.to_owned()], id) else {
            continue;
        };
        let bytes = match read_capped(&file, HARD_MAX_IMAGE_BYTES) {
            Ok(bytes) => bytes,
            Err(_) if job.is_none() => continue,
            Err(_) => return Err(IO.into()),
        };
        size += bytes.len() as u64;
        if size > MAX || count >= COUNT {
            return Err("This picture folder is too large.".into());
        }
        let ext = file.extension().and_then(|x| x.to_str()).ok_or(BAD)?;
        if job.is_some() {
            validate(id, ext, &bytes)?;
        } else if image::guess_format(&bytes).is_err() {
            // A stray damaged image must not prevent the rest of a legacy
            // folder from migrating. Its original stays where it was.
            continue;
        }
        fs::write(stage.join(format!("{id}.{ext}")), bytes).map_err(|_| IO)?;
        count += 1;
    }
    Ok(count)
}

// Old profiles used a granted personal folder first, then one shared generation,
// then the signed archive. Copy only recognized card files, never delete originals.
fn migrate(cat: &Catalog, root: &Path) -> Res<Vec<Source>> {
    if let Some(list) = load(root)? {
        return Ok(list);
    }
    if root.join("active.json").exists() && library_dir(&cat.data, &cat.game).is_none() {
        return Err(INVALID.into());
    }
    let mut list = Vec::new();
    let shared = library_dir(&cat.data, &cat.game);
    for dir in &cat.dirs {
        if Some(dir) == shared.as_ref() {
            let id = dir.file_name().and_then(|v| v.to_str()).ok_or(INVALID)?;
            if !id
                .strip_prefix("set-")
                .is_some_and(|v| v.len() == 16 && v.bytes().all(|b| b.is_ascii_hexdigit()))
            {
                return Err(INVALID.into());
            }
            list.push(Source {
                id: id.to_string(),
                kind: "library".into(),
                name: "Imported pictures".into(),
                link: None,
                named: false,
            });
        } else {
            let stage = tempdir_in(root).map_err(|_| IO)?;
            if copy_folder(cat, dir, stage.path(), None)? > 0 {
                let source = Source::new("folder", label(dir));
                fs::rename(stage.path(), root.join(source.folder())).map_err(|_| IO)?;
                list.push(source);
            }
        }
    }
    list.push(Source::hosted());
    save(root, &list)?;
    Ok(list)
}

pub(super) fn label(path: &Path) -> &str {
    path.file_name()
        .and_then(|v| v.to_str())
        .unwrap_or("My pictures")
}

fn delete(root: &Path, source: &Source) -> Res<()> {
    if source.id == "hosted" {
        return Err(INVALID.into());
    }
    let dir = root.join(source.folder());
    if !dir.try_exists().map_err(|_| IO)? {
        return Ok(());
    }
    checked_dir(&dir)?;
    fs::remove_dir_all(dir).map_err(|_| IO.into())
}

pub(crate) fn publish(
    root: &Path,
    source: Source,
    stage: tempfile::TempDir,
    replace: Option<String>,
    has_hosted: bool,
) -> Res<()> {
    let _guard = EDIT.lock().map_err(|_| IO)?;
    let mut list = load(root)?.unwrap_or_else(|| vec![Source::hosted()]);
    if source.named
        && list.iter().any(|s| {
            Some(&s.id) != replace.as_ref() && s.name.to_lowercase() == source.name.to_lowercase()
        })
    {
        return Err("That source name is already in use. Choose another name.".into());
    }
    let old = if let Some(id) = replace {
        let entry = list
            .iter_mut()
            .find(|s| s.id == id && s.kind == source.kind && s.id != "hosted")
            .ok_or(INVALID)?;
        Some(std::mem::replace(entry, source.clone()))
    } else {
        // Games without a hosted feed use their first custom source.
        if list.len() == 1 && !has_hosted {
            list.insert(0, source.clone());
        } else {
            list.push(source.clone());
        }
        None
    };
    fs::rename(stage.path(), root.join(source.folder())).map_err(|_| IO)?;
    if let Err(e) = save(root, &list) {
        let _ = delete(root, &source);
        return Err(e);
    }
    if let Some(previous) = old {
        delete(root, &previous)?;
    }
    Ok(())
}

pub(super) fn import_folder(
    cat: &Catalog,
    path: &Path,
    job: &Job,
    replace: Option<String>,
    name: Option<&str>,
) -> Res<usize> {
    let root = root(&cat.data, &cat.game)?;
    let stage = tempdir_in(&root).map_err(|_| IO)?;
    let count = copy_folder(cat, path, stage.path(), Some(job))?;
    if count == 0 {
        return Err("No pictures matched the card numbers in this game.".into());
    }
    job.report("Copying", count as u64, count as u64)?;
    publish(
        &root,
        Source::new("folder", label(path)).with_name(name)?,
        stage,
        replace,
        cat.has_hosted,
    )?;
    Ok(count)
}

pub fn game_target(
    data: &Path,
    game: &str,
    name: &str,
) -> Res<(PathBuf, Source, tempfile::TempDir, Option<String>)> {
    let root = root(data, game)?;
    let list = load(&root)?.ok_or("Open Card pictures before downloading.")?;
    let id = list.iter().find(|s| s.kind == "game").map(|s| s.id.clone());
    let stage = tempdir_in(&root).map_err(|_| IO)?;
    Ok((root, Source::new("game", name), stage, id))
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Edit {
    List,
    Open,
    Remove { id: String },
    Select { id: String },
}

pub(super) fn change(cat: &Catalog, edit: Edit) -> Res<Vec<Source>> {
    let _guard = EDIT.lock().map_err(|_| IO)?;
    let root = root(&cat.data, &cat.game)?;
    let mut list = migrate(cat, &root)?;
    let index = |id: &str| list.iter().position(|s| s.id == id).ok_or(INVALID);
    match edit {
        Edit::List => {}
        Edit::Open => {
            open::that(&root).map_err(|_| "Could not open the picture folder.")?;
        }
        Edit::Remove { id } => {
            if id == "hosted" {
                return Err(INVALID.into());
            }
            let i = index(&id)?;
            let old = list.remove(i);
            if i == 0 && cat.has_hosted {
                if let Some(default) = list.iter().position(|s| s.id == "hosted") {
                    list.swap(0, default);
                }
            }
            let dir = root.join(old.folder());
            if dir.exists() {
                checked_dir(&dir)?;
            }
            save(&root, &list)?;
            delete(&root, &old)?;
        }
        Edit::Select { id } => {
            let i = index(&id)?;
            let source = list.remove(i);
            list.insert(0, source);
            save(&root, &list)?;
        }
    }
    Ok(list)
}

#[tauri::command]
pub async fn picture_sources(
    s: State<'_, AppState>,
    pack: String,
    folder: String,
    edit: Edit,
) -> Res<Vec<serde_json::Value>> {
    let cat = catalog(&s, Some(pack.clone()), folder)?;
    let hosted = with_shell(&s, |shell| {
        Ok(shell
            .card_images
            .as_ref()
            .filter(|_| crate::game_updates::has_feed(&pack))
            .map(|images| (images.version.clone(), images.count(), images.updated)))
    })?;
    tauri::async_runtime::spawn_blocking(move || {
        let list = change(&cat, edit)?;
        let selected = list.first().map(|s| s.id.clone());
        Ok(list
            .into_iter()
            .filter_map(|source| {
                let (version, count, updated) = if source.id == "hosted" {
                    let (version, count, updated) = hosted.clone()?;
                    (Some(version), count, updated)
                } else {
                    let dir = source.directory(&cat.data, &cat.game)?;
                    let time = fs::metadata(&dir)
                        .ok()?
                        .modified()
                        .ok()?
                        .duration_since(std::time::UNIX_EPOCH)
                        .ok()?;
                    (None, image_count(&dir), time.as_secs())
                };
                Some(
                    serde_json::json!({"id":source.id, "name":source.name, "kind":source.kind,
                "selected":Some(&source.id) == selected.as_ref(), "link":source.link, "count":count, "version":version, "updated":updated}),
                )
            })
            .collect())
    })
    .await
    .map_err(|_| IO)?
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_link_is_separate_from_default_and_updates_in_place() {
        let dir = tempfile::tempdir().unwrap();
        let root = &dir.path().join("onepiece");
        fs::create_dir(root).unwrap();
        let stage = || tempdir_in(root).unwrap();
        let link = "https://example.org/first.tcgart";
        let first = Source::from_link(link, true)
            .unwrap()
            .with_name(Some("My / pictures"))
            .unwrap();
        let other = Source::from_link("https://example.org/second.tcgart", false).unwrap();
        publish(root, first.clone(), stage(), None, true).unwrap();
        publish(root, other.clone(), stage(), None, true).unwrap();
        let mut sources = load(root).unwrap().unwrap();
        assert_eq!(sources[0], Source::hosted());
        assert_eq!(sources[1].link.as_deref(), Some(link));
        assert_eq!(sources[2].link, None);
        assert!(first.folder().starts_with("My _ pictures - "));
        assert!(root.join(first.folder()).is_dir());
        let duplicate = Source::new("file", "")
            .with_name(Some(" my / PICTURES "))
            .unwrap();
        assert!(publish(root, duplicate, stage(), None, true).is_err());
        sources.swap(0, 1);
        save(root, &sources).unwrap();
        let changed = Source::from_link("https://another.example/new.tcgart?key=temporary", true)
            .unwrap()
            .with_name(Some("My / pictures"))
            .unwrap();
        assert!(publish(root, changed.clone(), stage(), Some("missing".into()), true).is_err());
        assert_eq!(load(root).unwrap().unwrap(), sources);
        publish(root, changed.clone(), stage(), Some(first.id.clone()), true).unwrap();
        assert_eq!(
            load(root).unwrap().unwrap(),
            [changed, Source::hosted(), other]
        );
        assert!(!root.join(first.folder()).exists());
        let index = fs::read_to_string(root.join(INDEX)).unwrap();
        assert!(!index.contains("temporary") && !index.contains("first.tcgart"));
    }
}
