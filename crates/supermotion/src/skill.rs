use std::path::Path;

use crate::Error;

pub(crate) const GUIDE: &str = include_str!("../../../skills/supermotion/SKILL.md");

const REFERENCE: &[(&str, &str)] = &[
    ("design", include_str!("../../../skills/supermotion/reference/design.md")),
    ("three", include_str!("../../../skills/supermotion/reference/three.md")),
    ("api", include_str!("../../../skills/supermotion/reference/api.md")),
    ("blocks", include_str!("../../../skills/supermotion/reference/blocks.md")),
    ("charts-geo", include_str!("../../../skills/supermotion/reference/charts-geo.md")),
    ("media-fx", include_str!("../../../skills/supermotion/reference/media-fx.md")),
    ("audio-captions", include_str!("../../../skills/supermotion/reference/audio-captions.md")),
    ("review", include_str!("../../../skills/supermotion/reference/review.md")),
];

const ALIASES: &[(&str, &str)] = &[
    ("story", "design"),
    ("styles", "design"),
    ("spec", "design"),
    ("craft-motion", "design"),
    ("storyboard", "design"),
    ("genre-launch", "design"),
    ("genre-explainer", "design"),
    ("genre-data", "design"),
    ("genre-vertical", "design"),
    ("genre-three", "design"),
    ("animation", "api"),
    ("timeline", "api"),
    ("timing", "api"),
    ("transitions", "api"),
    ("morph", "api"),
    ("data", "api"),
    ("code", "blocks"),
    ("text", "blocks"),
    ("tex", "blocks"),
    ("charts", "charts-geo"),
    ("geo", "charts-geo"),
    ("video", "media-fx"),
    ("effects", "media-fx"),
    ("shapes", "media-fx"),
    ("lottie", "media-fx"),
    ("audio", "audio-captions"),
    ("voice", "audio-captions"),
    ("captions", "audio-captions"),
    ("output", "review"),
    ("studio", "review"),
    ("fonts", "review"),
    ("templates", "review"),
];

pub(crate) fn reference(area: &str) -> Result<&'static str, Error> {
    let canonical = ALIASES.iter().find(|(alias, _)| *alias == area).map_or(area, |(_, target)| *target);
    REFERENCE.iter().find(|(name, _)| *name == canonical).map(|(_, page)| *page).ok_or_else(|| {
        let known: Vec<&str> = REFERENCE.iter().map(|(name, _)| *name).collect();
        Error::invalid(format!("no reference page {area:?} (pages: {})", known.join(", ")))
    })
}

pub(crate) fn write(path: &Path, force: bool) -> Result<(), Error> {
    if path.exists() && !force {
        return Err(Error::invalid(format!("refusing to overwrite {} (pass --force)", path.display())));
    }
    if let Some(parent) = path.parent().filter(|parent| !parent.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent).map_err(|error| Error::io(format!("creating {}", parent.display()), error))?;
    }
    std::fs::write(path, GUIDE).map_err(|error| Error::io(format!("writing {}", path.display()), error))
}
