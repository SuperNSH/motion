//! `nsh-motion init`: scaffolds a project with a composition, a manifest and a
//! README.

use std::path::{Path, PathBuf};

use crate::Error;

const NSH_JSON: &str = include_str!("../templates/nsh.json");
const README: &str = include_str!("../templates/README.md");
const GITIGNORE: &str = include_str!("../templates/gitignore");

const WIDTH_LINE: &str = "const WIDTH = 1920;";
const HEIGHT_LINE: &str = "const HEIGHT = 1080;";

/// The composition a scaffold writes as `video.tsx`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum Template {
    /// A title, six cards, a progress bar and an overlay scene; 9:16 and 1:1 stack the cards in columns.
    #[default]
    Blank,
    /// Timed captions read from an SRT script.
    Captions,
    /// A title, a three-step timeline, a browser with a click and an end screen.
    Explainer,
    /// Bars that grow in turn, with a stat and an end screen.
    Chart,
    /// A post, a chat, a notification and a testimonial, inside the safe margins of any frame shape.
    Social,
    /// A logo, a device with a click, a quote and an end screen.
    Product,
}

impl Template {
    fn source(self, aspect: Aspect) -> &'static str {
        match self {
            Self::Blank if aspect == Aspect::Landscape => include_str!("../templates/blank.tsx"),
            Self::Blank => include_str!("../templates/blank-stacked.tsx"),
            Self::Captions => include_str!("../templates/captions.tsx"),
            Self::Explainer => include_str!("../templates/explainer.tsx"),
            Self::Chart => include_str!("../templates/chart.tsx"),
            Self::Social => include_str!("../templates/social.tsx"),
            Self::Product => include_str!("../templates/product.tsx"),
        }
    }
}

/// The frame shape of the scaffolded composition.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum Aspect {
    /// 16:9, 1920 by 1080 points.
    #[default]
    Landscape,
    /// 9:16, 1080 by 1920 points.
    Portrait,
    /// 1:1, 1080 by 1080 points.
    Square,
}

impl Aspect {
    fn size(self) -> (u32, u32) {
        match self {
            Self::Landscape => (1920, 1080),
            Self::Portrait => (1080, 1920),
            Self::Square => (1080, 1080),
        }
    }
}

/// What [`scaffold`] wrote.
#[derive(Clone, Debug, PartialEq)]
pub struct Scaffold {
    pub dir: PathBuf,
    pub files: Vec<PathBuf>,
}

/// Writes the project into `dir` (created when missing). Existing files are
/// kept unless `force`, in which case they are replaced.
pub fn scaffold(dir: &Path, force: bool) -> Result<Scaffold, Error> {
    scaffold_with(dir, force, Template::Blank, Aspect::Landscape)
}

/// Writes the project for `template`, framed in `aspect`, into `dir`. Files are
/// kept unless `force`, as with [`scaffold`].
pub fn scaffold_with(dir: &Path, force: bool, template: Template, aspect: Aspect) -> Result<Scaffold, Error> {
    let video = frame(template.source(aspect), aspect);
    let files =
        [("video.tsx", video.as_str()), ("nsh.json", NSH_JSON), ("README.md", README), (".gitignore", GITIGNORE)];
    std::fs::create_dir_all(dir).map_err(|error| Error::io(format!("creating {}", dir.display()), error))?;
    if !force {
        let existing: Vec<PathBuf> =
            files.iter().map(|(name, _)| dir.join(name)).filter(|path| path.exists()).collect();
        if !existing.is_empty() {
            let list = existing.iter().map(|path| path.display().to_string()).collect::<Vec<_>>().join(", ");
            return Err(Error::invalid(format!("refusing to overwrite {list} (pass --force)")));
        }
    }
    let mut written = Vec::with_capacity(files.len());
    for (name, source) in files {
        let path = dir.join(name);
        std::fs::write(&path, source).map_err(|error| Error::io(format!("writing {}", path.display()), error))?;
        written.push(path);
    }
    Ok(Scaffold { dir: dir.to_path_buf(), files: written })
}

fn frame(source: &str, aspect: Aspect) -> String {
    let (width, height) = aspect.size();
    source.replacen(WIDTH_LINE, &format!("const WIDTH = {width};"), 1).replacen(
        HEIGHT_LINE,
        &format!("const HEIGHT = {height};"),
        1,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const ASPECTS: [Aspect; 3] = [Aspect::Landscape, Aspect::Portrait, Aspect::Square];

    const TEMPLATES: [Template; 6] = [
        Template::Blank,
        Template::Captions,
        Template::Explainer,
        Template::Chart,
        Template::Social,
        Template::Product,
    ];

    #[test]
    fn every_template_sets_its_frame_size_exactly_once() {
        for template in TEMPLATES {
            for aspect in ASPECTS {
                let source = template.source(aspect);
                assert_eq!(source.matches(WIDTH_LINE).count(), 1, "{template:?} at {aspect:?}");
                assert_eq!(source.matches(HEIGHT_LINE).count(), 1, "{template:?} at {aspect:?}");
            }
        }
    }

    #[test]
    fn a_portrait_frame_swaps_the_size_lines() {
        let framed = frame(Template::Social.source(Aspect::Portrait), Aspect::Portrait);
        assert!(framed.contains("const WIDTH = 1080;\nconst HEIGHT = 1920;"), "{framed}");
        assert!(!framed.contains(WIDTH_LINE));
    }

    #[test]
    fn the_landscape_blank_frame_is_the_template_as_written() {
        assert_eq!(
            frame(Template::Blank.source(Aspect::Landscape), Aspect::Landscape),
            Template::Blank.source(Aspect::Landscape)
        );
    }
}
