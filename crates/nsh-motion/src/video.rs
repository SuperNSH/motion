//! `<Video>` pictures. The TSX component draws an `<Image>` from an `asset:/` URL, which the access check accepts:
//! `asset:/.nsh-motion-video/<t>/<src>`, `t` being the clip's time in whole microseconds and `src` the clip's source
//! escaped into one path segment (see `escape` in tsx/index.tsx). The engine thread resolves each such image into the
//! clip's frame at that time, before the list is hashed and painted, and names the image by that frame, so frames
//! that show the same source frame are held frames.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
    time::SystemTime,
};

use nsh_media::{DecoderKill, Decoders, VideoSource};
use nsh_scene::{
    DisplayItem, DisplayList,
    display::{Pixels, Size},
};

use crate::{Error, assets::AssetResolver, render::resolve_media};

use nsh_scene::display::ImageItem;
#[cfg(test)]
use nsh_scene::display::{AxisPosition, ImageFit, Radii, Rect, Rgba};

/// The URL prefix of a `<Video>` picture; the rest is `<t>/<src>`.
pub(crate) const CARRIER: &str = "asset:/.nsh-motion-video/";

/// Decoders a render runs at once, over every clip.
pub(crate) const MAX_DECODERS: usize = 6;

/// A clip as probed, and the file state it was probed under.
struct Probed {
    source: VideoSource,
    len: u64,
    mtime: Option<SystemTime>,
}

/// The clips of a render: each file is probed once, and its decoders are shared by every `<Video>` that shows it.
pub(crate) struct VideoFrames {
    assets: AssetResolver,
    decoders: Decoders,
    sources: HashMap<PathBuf, Probed>,
}

impl VideoFrames {
    pub(crate) fn new(assets: AssetResolver, killer: DecoderKill) -> Self {
        Self { assets, decoders: Decoders::new(killer, MAX_DECODERS), sources: HashMap::new() }
    }

    /// Whether the clip `src` has an audio stream.
    pub(crate) fn has_audio(&mut self, src: &str) -> Result<bool, Error> {
        let path = resolve_media(src, &self.assets, "video")?;
        Ok(probe(&mut self.sources, &mut self.decoders, &path)?.source.info().has_audio)
    }

    /// Replaces the `<Video>` pictures of `list` with the clips' frames, in the transition pictures nested in it too.
    /// Other items are left as they are.
    pub(crate) fn resolve(&mut self, list: &mut DisplayList) -> Result<(), Error> {
        let mut failure = None;
        list.visit_mut(&mut |item| {
            if let DisplayItem::Image(image) = item
                && failure.is_none()
                && let Err(error) = self.resolve_image(image)
            {
                failure = Some(error);
            }
        });
        if let Some(error) = failure {
            return Err(error);
        }
        self.decoders.end_pass();
        Ok(())
    }

    /// Resolves `image` if it is a carrier: its frame, and a key that names that frame.
    fn resolve_image(&mut self, image: &mut ImageItem) -> Result<(), Error> {
        let Some(carrier) = image.key.strip_prefix(CARRIER).map(str::to_owned) else {
            return Ok(());
        };
        let (micros, src) = parse_carrier(&carrier)?;
        let path = resolve_media(&src, &self.assets, "video")?;
        let probed = probe(&mut self.sources, &mut self.decoders, &path)?;
        // A time rounded to the microsecond may sit half a microsecond either side of the instant it was
        // computed for, so the key stands for the middle of its microsecond.
        let index = probed.source.frame_index((micros as f64 + 0.5) / 1e6);
        let picture = self.decoders.frame(&probed.source, index)?;
        let mtime = probed.mtime.and_then(|time| time.duration_since(SystemTime::UNIX_EPOCH).ok());
        // The key names the pixels: the file, its frame and the file's state. Equal keys are equal pictures.
        image.key = Arc::from(format!(
            "nsh-motion-video:{}#{index}@{}-{}",
            path.display(),
            probed.len,
            mtime.map_or(0, |time| time.as_nanos())
        ));
        let (width, height) = (picture.width(), picture.height());
        image.natural_size = Some(Size::new(width as f32, height as f32));
        image.pixels = Some(Arc::new(Pixels { width, height, rgba: Arc::clone(picture.rgba()) }));
        Ok(())
    }
}

/// The probed clip at `path`. A file whose length or modification time changed since it was probed is probed again,
/// and its decoders end, so a long-lived session shows the new file.
fn probe<'a>(
    sources: &'a mut HashMap<PathBuf, Probed>,
    decoders: &mut Decoders,
    path: &Path,
) -> Result<&'a Probed, Error> {
    let metadata =
        std::fs::metadata(path).map_err(|error| Error::io(format!("reading video {}", path.display()), error))?;
    let (len, mtime) = (metadata.len(), metadata.modified().ok());
    let current = sources.get(path).is_some_and(|probed| probed.len == len && probed.mtime == mtime);
    if !current {
        decoders.forget(path);
        let source = VideoSource::open(path)?;
        sources.insert(path.to_path_buf(), Probed { source, len, mtime });
    }
    Ok(&sources[path])
}

/// The time in microseconds and the source of a carrier URL's rest, `<t>/<src>`.
fn parse_carrier(rest: &str) -> Result<(u64, String), Error> {
    let (micros, escaped) =
        rest.split_once('/').ok_or_else(|| Error::invalid("a <Video> picture has no source after its time"))?;
    let micros =
        micros.parse::<u64>().map_err(|_| Error::invalid("a <Video> picture has no time in whole microseconds"))?;
    let src = unescape(escaped)?;
    if src.is_empty() {
        return Err(Error::invalid("a <Video> picture has no src"));
    }
    Ok((micros, src))
}

/// Reads a source the TSX escaped: `~` stands for `%`, and the percent-encoded UTF-8 decodes to the source.
pub(crate) fn unescape(escaped: &str) -> Result<String, Error> {
    let encoded = escaped.replace('~', "%");
    let bytes = encoded.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'%' {
            let hex = bytes
                .get(at + 1..at + 3)
                .and_then(|pair| std::str::from_utf8(pair).ok())
                .and_then(|pair| u8::from_str_radix(pair, 16).ok())
                .ok_or_else(|| Error::invalid("a <Video> source has a bad percent escape"))?;
            out.push(hex);
            at += 3;
        } else {
            out.push(bytes[at]);
            at += 1;
        }
    }
    String::from_utf8(out).map_err(|_| Error::invalid("a <Video> source is not UTF-8"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the TSX escape makes of `asset:/a b~c/ü.mp4`: `encodeURIComponent`, then `~` as `%7E`, then `%` as `~`.
    const ESCAPED: &str = "asset~3A~2Fa~20b~7Ec~2F~C3~BC.mp4";

    #[test]
    fn a_carrier_names_its_time_and_its_source() {
        let (micros, src) = parse_carrier(&format!("1500000/{ESCAPED}")).unwrap();
        assert_eq!(micros, 1_500_000);
        assert_eq!(src, "asset:/a b~c/ü.mp4");
    }

    #[test]
    fn a_source_escape_is_read_back_exactly() {
        assert_eq!(unescape(ESCAPED).unwrap(), "asset:/a b~c/ü.mp4");
        assert_eq!(unescape("clip.mov").unwrap(), "clip.mov");
        assert!(unescape("bad~zz").is_err(), "a percent escape needs two hex digits");
    }

    #[test]
    fn a_carrier_without_a_time_or_a_source_is_rejected() {
        assert!(parse_carrier(&format!("x/{ESCAPED}")).is_err());
        assert!(parse_carrier("1500000").is_err());
        assert!(parse_carrier("1500000/").is_err());
    }

    /// A carrier image of `name` at `micros` in a 64 x 48 list.
    fn carrier_item(name: &str, micros: u64) -> DisplayItem {
        DisplayItem::Image(ImageItem {
            rect: Rect::new(0.0, 0.0, 64.0, 48.0),
            radii: Radii::default(),
            key: Arc::from(format!("{CARRIER}{micros}/{name}")),
            data: None,
            fit: ImageFit::Contain,
            natural_size: None,
            position_x: AxisPosition::CENTER,
            position_y: AxisPosition::CENTER,
            opacity: 1.0,
            tint: None,
            blur: 0.0,
            pixels: None,
        })
    }

    #[test]
    fn a_series_of_clips_never_runs_more_than_six_decoders() {
        let dir = tempfile::tempdir().unwrap();
        let clip = dir.path().join("clip.mov");
        let status = std::process::Command::new(nsh_media::ffmpeg_binary())
            .args(["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc=size=64x48:rate=30:duration=1", "-c:v", "qtrle"])
            .arg(&clip)
            .status();
        if !status.is_ok_and(|status| status.success()) {
            eprintln!("skipping: ffmpeg is not available");
            return;
        }
        let names: Vec<String> = (0..12)
            .map(|index| {
                let name = format!("copy-{index}.mov");
                std::fs::copy(&clip, dir.path().join(&name)).unwrap();
                name
            })
            .collect();
        let killer = DecoderKill::default();
        let mut videos = VideoFrames::new(AssetResolver::new(dir.path(), &[]).expect("a resolver"), killer.clone());
        for frame in 0..4u64 {
            let mut list = DisplayList::new(Size::new(64.0, 48.0), 1.0, Rgba::BLACK);
            for name in &names {
                list.push(carrier_item(name, frame * 33_333));
            }
            videos.resolve(&mut list).unwrap();
            assert!(killer.running() <= MAX_DECODERS, "{} decoders run", killer.running());
            let shown =
                list.items().iter().filter(|item| matches!(item, DisplayItem::Image(i) if i.pixels.is_some())).count();
            assert_eq!(shown, 12, "every clip shows its frame");
        }
        drop(videos);
        assert_eq!(killer.running(), 0, "no decoder outlives the render");
    }
}
