// Resolve the immutable input before compiling. Never read files from a dirty checkout.
mod archive;
use std::{env, fs, path::PathBuf, process::Command};

fn main() {
    for var in [
        "TCGGYM_ONEPIECE_REPO",
        "TCGGYM_ONEPIECE_ARCHIVE",
    ] {
        println!("cargo:rerun-if-env-changed={var}");
    }
    for path in ["onepiece.json", "archive.rs", "build.rs"] {
        println!("cargo:rerun-if-changed={path}");
    }
    // Normal desktop builds have no game archive input, even on a release machine.
    let files = if cfg!(any(feature = "hosted-game", feature = "test-game")) {
        game_files()
    } else {
        Vec::new()
    };
    write_games(files);
}

fn game_files() -> archive::Files {
    let pin: serde_json::Value = serde_json::from_str(include_str!("onepiece.json")).unwrap();
    let field = |key: &str| pin[key].as_str().unwrap();
    let files = if cfg!(feature = "test-game") && !cfg!(feature = "hosted-game") {
        assert_eq!(
            env::var("PROFILE").unwrap(),
            "debug",
            "Test game fixtures cannot be shipped in a release"
        );
        let root = PathBuf::from("../../tests/fixtures/onepiece");
        println!("cargo:rerun-if-changed={}", root.display());
        let mut files = Vec::new();
        read_json(&root, &root, &mut files);
        files.sort();
        files
    } else {
        let bytes = if let Some(file) = env::var_os("TCGGYM_ONEPIECE_ARCHIVE") {
            println!("cargo:rerun-if-changed={}", file.to_string_lossy());
            fs::read(file).expect("read game archive")
        } else if env::var_os("TCGGYM_ONEPIECE_REPO").is_none() {
            assert!(field("url").starts_with("https://"), "Use a secure release URL");
            let output = Command::new("curl")
                .args([
                    "--proto",
                    "=https",
                    "-fsSL",
                    "--max-time",
                    "60",
                    "--max-filesize",
                    "16777216",
                    field("url"),
                ])
                .output()
                .expect("run curl");
            assert!(
                output.status.success(),
                "Could not download the pinned game archive"
            );
            output.stdout
        } else {
            let repo = env::var_os("TCGGYM_ONEPIECE_REPO")
                .expect("Set TCGGYM_ONEPIECE_REPO or TCGGYM_ONEPIECE_ARCHIVE for the pinned game");
            let output = Command::new("git")
                .arg("-C")
                .arg(repo)
                .args([
                    "-c",
                    "tar.umask=0022",
                    "archive",
                    "--format=tar",
                    field("commit"),
                    "LICENSE",
                    "manifest.json",
                    "formats",
                    "ruleset",
                    "test-cards",
                ])
                .output()
                .expect("run git archive");
            assert!(
                output.status.success(),
                "Set TCGGYM_ONEPIECE_REPO to a checkout containing the pinned game commit"
            );
            output.stdout
        };
        archive::unpack(&bytes, field("sha256")).expect("check the pinned game archive")
    };
    archive::check_contents(&files, &pin["bundled_sha256"][field("version")])
        .expect("check game files");
    archive::validate(&files, field("id"), field("version")).expect("load the pinned game");
    files
}

fn write_games(files: archive::Files) {
    let gin_root = PathBuf::from("../../packs/gin-rummy");
    println!("cargo:rerun-if-changed={}", gin_root.display());
    let mut gin = Vec::new();
    read_json(&gin_root, &gin_root, &mut gin);
    gin.sort();
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("game_files.rs");
    fs::write(
        out,
        format!("pub const ONEPIECE_FILES: &[(&str, &str)] = &{files:?};\npub const GIN_RUMMY_FILES: &[(&str, &str)] = &{gin:?};"),
    )
    .unwrap();
}

fn read_json(dir: &std::path::Path, root: &std::path::Path, files: &mut archive::Files) {
    for item in fs::read_dir(dir).unwrap() {
        let path = item.unwrap().path();
        if path.is_dir() {
            read_json(&path, root, files);
        } else if path.extension().is_some_and(|s| s == "json") {
            let name = path
                .strip_prefix(root)
                .unwrap()
                .to_str()
                .unwrap()
                .replace('\\', "/");
            files.push((
                name.trim_start_matches("test-cards/").into(),
                fs::read_to_string(path).unwrap(),
            ));
        }
    }
}
