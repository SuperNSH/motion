use std::path::Path;

use crate::Error;

pub(crate) const GUIDE: &str = include_str!("../../../skills/nsh-motion/SKILL.md");

pub(crate) fn write(path: &Path, force: bool) -> Result<(), Error> {
    if path.exists() && !force {
        return Err(Error::invalid(format!("refusing to overwrite {} (pass --force)", path.display())));
    }
    if let Some(parent) = path.parent().filter(|parent| !parent.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent).map_err(|error| Error::io(format!("creating {}", parent.display()), error))?;
    }
    std::fs::write(path, GUIDE).map_err(|error| Error::io(format!("writing {}", path.display()), error))
}
