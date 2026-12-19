//! The files a preview rebuilds for: a walk of the entry's directory, compared between polls.

use std::{
    path::{Path, PathBuf},
    time::SystemTime,
};

/// One file in a snapshot: its path, modification time and size.
pub type Entry = (PathBuf, Option<SystemTime>, u64);

/// The files next to an entry, sorted.
pub type Snapshot = Vec<Entry>;

/// The files next to the entry and in the app's Rust crates, the way `preview --video --watch` and the exact preview see them. Build output
/// (`out`, `target`, `node_modules`, `.git`) and directories deeper than eight levels are skipped.
pub fn snapshot(entry: &Path) -> Snapshot {
    let root = entry.parent().filter(|parent| !parent.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let mut out = Vec::new();
    walk(root, 0, &mut out);
    // The app's Rust crates may sit outside the entry's directory; a crate under it is walked once.
    for dir in crate::runner::watched_crates(entry) {
        walk(&dir, 0, &mut out);
    }
    out.sort();
    out.dedup();
    out
}

fn walk(dir: &Path, depth: usize, out: &mut Snapshot) {
    if depth > 8 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if matches!(name.as_ref(), "out" | "target" | "node_modules" | ".git") {
            continue;
        }
        let Ok(metadata) = entry.metadata() else { continue };
        if metadata.is_dir() {
            walk(&path, depth + 1, out);
        } else if metadata.is_file() {
            out.push((path, metadata.modified().ok(), metadata.len()));
        }
    }
}
