//! Reads the app's bundled `asset:/` files from its directory, as `nsh test` does.
//!
//! The engine asks for these when a composition imports an image, a font or a sound through the
//! bundler's asset plugin; without a provider, `asset:/` URIs never resolve and image mount items
//! carry no bytes.

use std::path::{Path, PathBuf};

/// `asset:/…` files relative to the app directory (its bundle's asset root).
#[derive(Clone, Debug)]
pub struct DirectoryAssets {
    root: PathBuf,
}

impl DirectoryAssets {
    /// Reads from `root`, the directory the bundle names its assets from.
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// The directory the files resolve against.
    pub fn root(&self) -> &Path {
        &self.root
    }
}

impl nsh_engine::Assets for DirectoryAssets {
    fn read(&self, uri: &str) -> Result<Vec<u8>, String> {
        let path = uri.strip_prefix("asset:/").ok_or_else(|| format!("not an asset URI: {uri}"))?;
        std::fs::read(self.root.join(path)).map_err(|error| error.to_string())
    }
}
