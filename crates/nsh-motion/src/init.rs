//! `nsh-motion init`: scaffolds a project with a composition, a manifest and a
//! README.

use std::path::{Path, PathBuf};

use crate::Error;

const NSH_JSON: &str = include_str!("../templates/nsh.json");
const README: &str = include_str!("../templates/README.md");
const GITIGNORE: &str = include_str!("../templates/gitignore");

const WIDTH_LINE: &str = "const WIDTH = 1920;";
const HEIGHT_LINE: &str = "const HEIGHT = 1080;";
const FRAME_RATE: u32 = 30;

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
    /// An audiogram: a spectrum of `src`, or a procedural wave without sound, with karaoke captions.
    Podcast,
    /// A pull quote that rises word by word, with its author and a closing mark.
    Quote,
    /// A launch countdown ring that turns into a live title, with the event and its time.
    Countdown,
    /// A top-five list whose rows reveal and fill in turn, with a call to action.
    Listicle,
    /// A broadcast frame with a channel bug, lower thirds for three stories and a ticker.
    News,
    /// A four-answer question with a draining timer, then the answer and its explanation.
    Quiz,
    /// A code walkthrough: a morphing listing, a terminal session and an outro.
    Code,
    /// Release notes: a version, dated changes with kind tags and a call to action.
    Changelog,
    /// A year in review: three counting numbers and a closing line.
    Stats,
    /// A race chart of features by year, with the leaders re-ranking as their values cross.
    BarRace,
    /// Kinetic type: lines of text on hard colour cuts, each with its own word animation.
    Lyrics,
    /// An invitation with the name, date, place and a QR code to RSVP.
    Event,
    /// A five-slide startup deck (title, problem, solution, traction, ask) with push transitions.
    Pitch,
    /// Fifteen cuts in one reel, each with its own transition and backdrop.
    Showreel,
}

/// What `init --list` shows for a template.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct TemplateInfo {
    /// The name `--template` takes.
    pub name: &'static str,
    /// The composition's length in frames at 30 fps.
    pub frames: u32,
    /// One line on what the composition shows.
    pub description: &'static str,
}

impl Template {
    /// Every template, in the order `init --list` prints them.
    pub const ALL: [Template; 20] = [
        Self::Blank,
        Self::Captions,
        Self::Explainer,
        Self::Chart,
        Self::Social,
        Self::Product,
        Self::Podcast,
        Self::Quote,
        Self::Countdown,
        Self::Listicle,
        Self::News,
        Self::Quiz,
        Self::Code,
        Self::Changelog,
        Self::Stats,
        Self::BarRace,
        Self::Lyrics,
        Self::Event,
        Self::Pitch,
        Self::Showreel,
    ];

    /// The name, length and description of the template.
    pub fn info(self) -> TemplateInfo {
        let (name, frames, description) = match self {
            Self::Blank => ("blank", 150, "A title, six cards, a progress bar and an overlay scene"),
            Self::Captions => ("captions", 330, "Timed captions read from an SRT script"),
            Self::Explainer => {
                ("explainer", 420, "A title, a three-step timeline, a browser with a click and an end screen")
            }
            Self::Chart => ("chart", 360, "Bars that grow in turn, with a stat and an end screen"),
            Self::Social => ("social", 420, "A post, a chat, a notification and a testimonial in the safe margins"),
            Self::Product => ("product", 390, "A logo, a device with a click, a quote and an end screen"),
            Self::Podcast => ("podcast", 480, "An audiogram from src, or a procedural wave, with karaoke captions"),
            Self::Quote => ("quote", 210, "A pull quote that rises word by word, with its author"),
            Self::Countdown => ("countdown", 240, "A launch countdown ring that turns into a live title"),
            Self::Listicle => ("listicle", 540, "A top-five list whose rows reveal and fill in turn"),
            Self::News => ("news", 480, "A channel bug, lower thirds for three stories and a ticker"),
            Self::Quiz => ("quiz", 450, "A question with a draining timer, then the answer and why"),
            Self::Code => ("code", 480, "A code walkthrough: a morphing listing, a terminal and an outro"),
            Self::Changelog => ("changelog", 420, "Release notes: a version, dated changes and a call to action"),
            Self::Stats => ("stats", 420, "A year in review: three counting numbers and a closing line"),
            Self::BarRace => ("bar-race", 300, "A race chart whose leaders re-rank as their values cross"),
            Self::Lyrics => ("lyrics", 360, "Kinetic type: lines on hard colour cuts, each with its own motion"),
            Self::Event => ("event", 360, "An invitation with the name, date, place and a QR code"),
            Self::Pitch => ("pitch", 540, "A five-slide startup deck with push transitions"),
            Self::Showreel => ("showreel", 462, "Fifteen cuts, each with its own transition and backdrop"),
        };
        TemplateInfo { name, frames, description }
    }

    fn source(self, aspect: Aspect) -> &'static str {
        match self {
            Self::Blank if aspect == Aspect::Landscape => include_str!("../templates/blank.tsx"),
            Self::Blank => include_str!("../templates/blank-stacked.tsx"),
            Self::Captions => include_str!("../templates/captions.tsx"),
            Self::Explainer => include_str!("../templates/explainer.tsx"),
            Self::Chart => include_str!("../templates/chart.tsx"),
            Self::Social => include_str!("../templates/social.tsx"),
            Self::Product => include_str!("../templates/product.tsx"),
            Self::Podcast => include_str!("../templates/podcast.tsx"),
            Self::Quote => include_str!("../templates/quote.tsx"),
            Self::Countdown => include_str!("../templates/countdown.tsx"),
            Self::Listicle => include_str!("../templates/listicle.tsx"),
            Self::News => include_str!("../templates/news.tsx"),
            Self::Quiz => include_str!("../templates/quiz.tsx"),
            Self::Code => include_str!("../templates/code.tsx"),
            Self::Changelog => include_str!("../templates/changelog.tsx"),
            Self::Stats => include_str!("../templates/stats.tsx"),
            Self::BarRace => include_str!("../templates/bar-race.tsx"),
            Self::Lyrics => include_str!("../templates/lyrics.tsx"),
            Self::Event => include_str!("../templates/event.tsx"),
            Self::Pitch => include_str!("../templates/pitch.tsx"),
            Self::Showreel => include_str!("../templates/showreel.tsx"),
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

/// The table `init --list` prints: one template per line, its name, length and description.
pub fn listing() -> String {
    let width = Template::ALL.iter().map(|template| template.info().name.len()).max().unwrap_or(0);
    Template::ALL
        .iter()
        .map(|template| {
            let info = template.info();
            format!("{:<width$}  {:>7}  {}", info.name, length(info.frames), info.description)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn length(frames: u32) -> String {
    if frames.is_multiple_of(FRAME_RATE) {
        format!("{} s", frames / FRAME_RATE)
    } else {
        format!("{:.1} s", f64::from(frames) / f64::from(FRAME_RATE))
    }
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

    fn constant(source: &str, name: &str) -> Option<u32> {
        let prefix = format!("const {name} = ");
        source.lines().find_map(|line| line.strip_prefix(&prefix)?.strip_suffix(';')?.parse().ok())
    }

    #[test]
    fn every_template_sets_its_frame_size_exactly_once() {
        for template in Template::ALL {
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

    #[test]
    fn every_template_is_30_fps_for_the_length_the_listing_gives() {
        for template in Template::ALL {
            let source = template.source(Aspect::Landscape);
            let info = template.info();
            assert_eq!(constant(source, "FPS"), Some(FRAME_RATE), "{}", info.name);
            assert_eq!(constant(source, "DURATION"), Some(info.frames), "{}", info.name);
        }
    }

    #[test]
    fn template_names_are_unique_and_the_listing_has_a_line_each() {
        let mut names: Vec<&str> = Template::ALL.iter().map(|template| template.info().name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), Template::ALL.len());
        assert_eq!(listing().lines().count(), Template::ALL.len());
        assert!(listing().lines().any(|line| line.starts_with("bar-race") && line.contains("10 s")), "{}", listing());
    }
}
