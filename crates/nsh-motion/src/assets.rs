//! The app's `asset:/` files, as the engine, the painter and the audio mixer read them. A UI set's file is read from
//! its source (`AssetFile::source`); any other path is read from the app's directory, as `nsh test` reads them.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::Arc,
};

use nsh_core::element::{AssetFile, Registry};

use crate::error::Error;

/// Resolves `asset:/` paths: the files of the UI sets by their path among the app's assets, else the app's directory.
#[derive(Clone, Debug)]
pub struct AssetResolver {
    root: PathBuf,
    files: Arc<BTreeMap<String, PathBuf>>,
}

impl AssetResolver {
    /// The resolver of the app at `root`, with the files of `ui_sets`.
    pub fn new(root: impl Into<PathBuf>, ui_sets: &[Registry]) -> Result<Self, Error> {
        Self::from_files(root, ui_sets.iter().flat_map(|set| set.asset_files()))
    }

    /// [`AssetResolver::new`] over the files themselves. A file without a source path is an error: its bytes
    /// could only be found through the app's directory, which does not hold them.
    pub fn from_files<'a>(
        root: impl Into<PathBuf>,
        files: impl IntoIterator<Item = &'a AssetFile>,
    ) -> Result<Self, Error> {
        let mut map = BTreeMap::new();
        for file in files {
            let Some(source) = file.source else {
                return Err(Error::runner(format!(
                    "the asset {} has no source path: build its crate with nsh-core's declarations feature",
                    file.path()
                )));
            };
            map.insert(file.path().to_owned(), PathBuf::from(source));
        }
        Ok(Self { root: root.into(), files: Arc::new(map) })
    }

    /// The app's directory: where the paths without a UI set's file are read from.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The UI sets' files by their path among the app's assets, for the painter.
    pub fn files(&self) -> Arc<BTreeMap<String, PathBuf>> {
        Arc::clone(&self.files)
    }

    /// The file that `path` (among the app's assets, `@package/file`) names.
    pub fn file(&self, path: &str) -> PathBuf {
        match self.files.get(path) {
            Some(file) => file.clone(),
            None => self.root.join(path),
        }
    }
}

impl nsh_engine::Assets for AssetResolver {
    fn read(&self, uri: &str) -> Result<Vec<u8>, String> {
        let path = uri.strip_prefix("asset:/").ok_or_else(|| format!("not an asset URI: {uri}"))?;
        std::fs::read(self.file(path)).map_err(|error| error.to_string())
    }
}

#[cfg(test)]
mod tests {
    use nsh_core::element::{AssetFile, AssetKind};
    use nsh_engine::Assets;

    use super::*;

    #[test]
    fn a_ui_set_file_is_read_from_its_source_and_other_paths_from_the_directory() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let source = dir.path().join("build").join("logo.png");
        std::fs::create_dir_all(source.parent().unwrap()).unwrap();
        std::fs::write(&source, b"from the build").unwrap();
        let source: &'static str = Box::leak(source.to_string_lossy().into_owned().into_boxed_str());
        let files = [AssetFile { uri: "asset:/@pkg/logo.png", source: Some(source), kind: AssetKind::Image }];
        let app = dir.path().join("app");
        std::fs::create_dir_all(app.join("@pkg")).unwrap();
        std::fs::write(app.join("@pkg").join("note.txt"), b"from the app").unwrap();

        let resolver = AssetResolver::from_files(&app, &files).expect("resolves");
        assert_eq!(resolver.file("@pkg/logo.png"), PathBuf::from(source));
        assert_eq!(resolver.file("@pkg/note.txt"), app.join("@pkg").join("note.txt"));
        assert_eq!(resolver.read("asset:/@pkg/logo.png").unwrap(), b"from the build");
        assert_eq!(resolver.read("asset:/@pkg/note.txt").unwrap(), b"from the app");
        assert!(resolver.read("asset:/@pkg/missing.png").is_err());
        assert!(resolver.read("https://example.com/logo.png").is_err());
    }

    #[test]
    fn a_ui_set_file_without_a_source_is_an_error() {
        let files = [AssetFile { uri: "asset:/@pkg/logo.png", source: None, kind: AssetKind::Image }];
        let error = AssetResolver::from_files("/app", &files).unwrap_err();
        assert!(error.to_string().contains("declarations"), "{error}");
    }
}
