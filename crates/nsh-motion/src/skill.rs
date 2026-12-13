use std::path::Path;

use crate::Error;

pub(crate) const GUIDE: &str = include_str!("../../../skills/nsh-motion/SKILL.md");

const REFERENCE: &[(&str, &str)] = &[
    ("animation", include_str!("../../../skills/nsh-motion/reference/animation.md")),
    ("timeline", include_str!("../../../skills/nsh-motion/reference/timeline.md")),
    ("video", include_str!("../../../skills/nsh-motion/reference/video.md")),
    ("data", include_str!("../../../skills/nsh-motion/reference/data.md")),
    ("timing", include_str!("../../../skills/nsh-motion/reference/timing.md")),
    ("transitions", include_str!("../../../skills/nsh-motion/reference/transitions.md")),
    ("captions", include_str!("../../../skills/nsh-motion/reference/captions.md")),
    ("text", include_str!("../../../skills/nsh-motion/reference/text.md")),
    ("shapes", include_str!("../../../skills/nsh-motion/reference/shapes.md")),
    ("effects", include_str!("../../../skills/nsh-motion/reference/effects.md")),
    ("audio", include_str!("../../../skills/nsh-motion/reference/audio.md")),
    ("charts", include_str!("../../../skills/nsh-motion/reference/charts.md")),
    ("code", include_str!("../../../skills/nsh-motion/reference/code.md")),
    ("blocks", include_str!("../../../skills/nsh-motion/reference/blocks.md")),
    ("output", include_str!("../../../skills/nsh-motion/reference/output.md")),
    ("review", include_str!("../../../skills/nsh-motion/reference/review.md")),
    ("lottie", include_str!("../../../skills/nsh-motion/reference/lottie.md")),
    ("three", include_str!("../../../skills/nsh-motion/reference/three.md")),
    ("morph", include_str!("../../../skills/nsh-motion/reference/morph.md")),
    ("tex", include_str!("../../../skills/nsh-motion/reference/tex.md")),
    ("geo", include_str!("../../../skills/nsh-motion/reference/geo.md")),
    ("fonts", include_str!("../../../skills/nsh-motion/reference/fonts.md")),
    ("voice", include_str!("../../../skills/nsh-motion/reference/voice.md")),
    ("templates", include_str!("../../../skills/nsh-motion/reference/templates.md")),
    ("studio", include_str!("../../../skills/nsh-motion/reference/studio.md")),
    ("styles", include_str!("../../../skills/nsh-motion/reference/styles.md")),
];

pub(crate) fn reference(area: &str) -> Result<&'static str, Error> {
    REFERENCE.iter().find(|(name, _)| *name == area).map(|(_, page)| *page).ok_or_else(|| {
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
