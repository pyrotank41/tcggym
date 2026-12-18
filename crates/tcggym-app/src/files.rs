//! Reading files from the user's disk with the same care as the command line: regular files
//! only, no symbolic links inside packs, size caps, bounded folder depth.

use std::path::Path;

pub const MAX_PACK_DEPTH: usize = 8;
/// Largest pack, replay or art file read (5 MB; saves may be larger, see `MAX_SAVE_BYTES`).
pub const MAX_FILE_BYTES: u64 = 5 * 1024 * 1024;

pub const MAX_PACK_FILES: usize = 20_000;
pub const MAX_PACK_BYTES: u64 = 256 * 1024 * 1024;
/// Folder entries looked at in one pack (json or not), so a huge folder cannot stall the app.
pub const MAX_PACK_ENTRIES: usize = 100_000;

/// Opens first, then checks the open handle: it must be a regular file within the size cap, and
/// (on Unix) the path must still be that same file and not a link, so a swap between the check
/// and the read cannot slip a link or another file in. Link-like paths are refused up front
/// without opening them (opening a pipe could block).
pub fn read_capped(p: &Path, cap: u64) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let io = |e: std::io::Error| format!("cannot read `{}`: {e}", p.display());
    let before = std::fs::symlink_metadata(p).map_err(io)?;
    if !before.is_file() {
        return Err(format!("`{}` is not a regular file", p.display()));
    }
    let f = std::fs::File::open(p).map_err(io)?;
    let md = f.metadata().map_err(io)?;
    if !md.is_file() {
        return Err(format!("`{}` is not a regular file", p.display()));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let after = std::fs::symlink_metadata(p).map_err(io)?;
        if !after.is_file() || after.dev() != md.dev() || after.ino() != md.ino() {
            return Err(format!("`{}` changed while it was being opened", p.display()));
        }
    }
    if md.len() > cap {
        return Err(format!("`{}` is larger than the {} MB limit", p.display(), cap / 1024 / 1024));
    }
    let mut buf = Vec::new();
    f.take(cap + 1).read_to_end(&mut buf).map_err(io)?;
    if buf.len() as u64 > cap {
        return Err(format!("`{}` is larger than the {} MB limit", p.display(), cap / 1024 / 1024));
    }
    Ok(buf)
}

pub fn read_capped_text(p: &Path, cap: u64) -> Result<String, String> {
    String::from_utf8(read_capped(p, cap)?).map_err(|_| format!("`{}` is not valid UTF-8 text", p.display()))
}

/// Every `.json` file of a pack folder, as (relative path with `/`, text).
pub fn read_pack_files(root: &Path) -> Result<Vec<(String, String)>, String> {
    read_pack_files_limited(root, MAX_PACK_FILES, MAX_PACK_BYTES)
}

/// `read_pack_files` with explicit caps on the number of json files and their total size.
pub fn read_pack_files_limited(root: &Path, max_files: usize, max_bytes: u64) -> Result<Vec<(String, String)>, String> {
    struct Budget {
        entries: usize,
        bytes: u64,
        max_files: usize,
        max_bytes: u64,
    }
    fn walk(dir: &Path, root: &Path, depth: usize, out: &mut Vec<(String, String)>, b: &mut Budget) -> Result<(), String> {
        if depth > MAX_PACK_DEPTH {
            return Err(format!("`{}` is nested deeper than {MAX_PACK_DEPTH} folders", dir.display()));
        }
        let io = |e: std::io::Error, p: &Path| format!("cannot read `{}`: {e}", p.display());
        let mut entries: Vec<_> = std::fs::read_dir(dir).map_err(|e| io(e, dir))?.collect::<Result<_, _>>().map_err(|e| io(e, dir))?;
        entries.sort_by_key(|e| e.file_name());
        for e in entries {
            b.entries += 1;
            if b.entries > MAX_PACK_ENTRIES {
                return Err(format!("the pack folder holds more than {MAX_PACK_ENTRIES} entries"));
            }
            let p = e.path();
            let ft = e.file_type().map_err(|e| io(e, &p))?;
            if ft.is_symlink() {
                return Err(format!("`{}` is a symbolic link; packs may not contain links", p.display()));
            }
            if ft.is_dir() {
                walk(&p, root, depth + 1, out, b)?;
            } else if !ft.is_file() {
                return Err(format!("`{}` is not a regular file; packs may only contain files and folders", p.display()));
            } else if p.extension().is_some_and(|x| x == "json") {
                let rel = p.strip_prefix(root).unwrap().components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>().join("/");
                if out.len() >= b.max_files {
                    return Err(format!("the pack folder has more than {} json files", b.max_files));
                }
                if b.bytes >= b.max_bytes {
                    return Err(format!("the pack folder is larger than {} MB in all", b.max_bytes / 1024 / 1024));
                }
                let text = read_capped_text(&p, MAX_FILE_BYTES.min(b.max_bytes - b.bytes)).map_err(|e| if b.max_bytes - b.bytes < MAX_FILE_BYTES { format!("{e} (or the pack is larger than {} MB in all)", b.max_bytes / 1024 / 1024) } else { e })?;
                b.bytes += text.len() as u64;
                out.push((rel, text));
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    walk(root, root, 0, &mut out, &mut Budget { entries: 0, bytes: 0, max_files, max_bytes })?;
    Ok(out)
}
