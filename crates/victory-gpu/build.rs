//! Fingerprints the shader translator, so that cached translations
//! (`src/shader_cache.rs`) last until the translator itself changes and not
//! only until the next build of anything.

use std::path::{Path, PathBuf};

fn files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            files(&path, out);
        } else {
            out.push(path);
        }
    }
}

/// Tells cargo to build again when `path` changes, if it exists: a path
/// that does not exist counts as changed at every build, which would build
/// this crate again at every start (a zip has no `.git`).
fn watch(path: &Path) {
    if path.exists() {
        println!("cargo:rerun-if-changed={}", path.display());
    }
}

/// The commit the tree is at, short, shown on the panel so that reports name
/// it: read from `.git` without running git, else from `COMMIT.txt` (which
/// `git archive` fills in, `export-subst`), else `dev`.
fn commit(root: &Path, here: &Path) -> String {
    let short = |id: &str| {
        let id = id.trim();
        (id.len() >= 7 && id.bytes().all(|b| b.is_ascii_hexdigit())).then(|| id[..7].to_owned())
    };
    let stamped = here.join("COMMIT.txt");
    watch(&stamped);
    let from_archive = || std::fs::read_to_string(&stamped).ok().and_then(|t| short(&t));
    let mut git = root.join(".git");
    if let Ok(text) = std::fs::read_to_string(&git)
        && let Some(dir) = text.trim().strip_prefix("gitdir:")
    {
        git = root.join(dir.trim());
    }
    let head = git.join("HEAD");
    let Ok(text) = std::fs::read_to_string(&head) else {
        return from_archive().unwrap_or_else(|| "dev".into());
    };
    watch(&head);
    let text = text.trim();
    let id = match text.strip_prefix("ref:") {
        None => Some(text.to_owned()),
        Some(name) => {
            let name = name.trim();
            let file = git.join(name);
            let packed = git.join("packed-refs");
            watch(&file);
            watch(&packed);
            std::fs::read_to_string(&file).ok().or_else(|| {
                std::fs::read_to_string(&packed)
                    .ok()?
                    .lines()
                    .find(|l| l.ends_with(name))
                    .and_then(|l| l.split_whitespace().next())
                    .map(str::to_owned)
            })
        }
    };
    id.as_deref().and_then(short).or_else(from_archive).unwrap_or_else(|| "dev".into())
}

fn main() {
    let here = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap_or_default());
    let crates = here.join("..");
    let root = crates.join("..");
    println!("cargo:rustc-env=HOTSCARLETT_COMMIT={}", commit(&root, &here));
    // The translator, what it is built from, and the form entries are kept in.
    let mut all = vec![
        crates.join("victory-shader/Cargo.toml"),
        here.join("src/shader_cache.rs"),
        root.join("Cargo.lock"),
        root.join("rust-toolchain.toml"),
    ];
    let source = crates.join("victory-shader/src");
    println!("cargo:rerun-if-changed={}", source.display());
    files(&source, &mut all);
    all.sort();
    let mut hash = blake3::Hasher::new();
    for path in &all {
        println!("cargo:rerun-if-changed={}", path.display());
        // Names and line endings as they are in every checkout.
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let bytes: Vec<u8> = std::fs::read(path).unwrap_or_default().into_iter().filter(|&b| b != 13).collect();
        hash.update(name.as_bytes());
        hash.update(&(bytes.len() as u64).to_le_bytes());
        hash.update(&bytes);
    }
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rustc-env=VICTORY_TRANSLATOR={}", hash.finalize().to_hex());
}
