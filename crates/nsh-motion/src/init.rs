//! `nsh-motion init`: scaffolds a project with a composition, a manifest and a
//! README.

use std::path::{Path, PathBuf};

use crate::Error;

const VIDEO: &str = include_str!("../templates/video.tsx");
const NSH_JSON: &str = include_str!("../templates/nsh.json");
const README: &str = include_str!("../templates/README.md");
const GITIGNORE: &str = include_str!("../templates/gitignore");

/// The files a scaffold writes, in order.
const FILES: &[(&str, &str)] =
    &[("video.tsx", VIDEO), ("nsh.json", NSH_JSON), ("README.md", README), (".gitignore", GITIGNORE)];

/// What [`scaffold`] wrote.
#[derive(Clone, Debug, PartialEq)]
pub struct Scaffold {
    pub dir: PathBuf,
    pub files: Vec<PathBuf>,
}

/// Writes the project into `dir` (created when missing). Existing files are
/// kept unless `force`, in which case they are replaced.
pub fn scaffold(dir: &Path, force: bool) -> Result<Scaffold, Error> {
    std::fs::create_dir_all(dir).map_err(|error| Error::io(format!("creating {}", dir.display()), error))?;
    if !force {
        let existing: Vec<PathBuf> =
            FILES.iter().map(|(name, _)| dir.join(name)).filter(|path| path.exists()).collect();
        if !existing.is_empty() {
            let list = existing.iter().map(|path| path.display().to_string()).collect::<Vec<_>>().join(", ");
            return Err(Error::invalid(format!("refusing to overwrite {list} (pass --force)")));
        }
    }
    let mut files = Vec::with_capacity(FILES.len());
    for (name, source) in FILES {
        let path = dir.join(name);
        std::fs::write(&path, source).map_err(|error| Error::io(format!("writing {}", path.display()), error))?;
        files.push(path);
    }
    Ok(Scaffold { dir: dir.to_path_buf(), files })
}
