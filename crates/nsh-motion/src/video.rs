//! `<Video>` pictures. The TSX component draws an `<Image>` from an `asset:/` URL, which the access check accepts:
//! `asset:/.nsh-motion-video/<t>/<src>`, `t` being the clip's time in whole microseconds and `src` the clip's source
//! escaped into one path segment (see `escape` in tsx/video.tsx). The engine thread resolves each such image into the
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

#[cfg(test)]
use nsh_media::HARD_DECODER_CAP;
use nsh_scene::display::ImageItem;
#[cfg(test)]
use nsh_scene::display::{AxisPosition, ImageFit, Radii, Rect, Rgba};

/// The URL prefix of a `<Video>` picture; the rest is `<t>/<src>`.
pub(crate) const CARRIER: &str = "asset:/.nsh-motion-video/";

/// The decoders a render runs at once, over every clip. A frame may need more than this: see `Decoders`.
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
        Ok(())
    }

    /// Marks the end of a composition frame: the decoders no frame has used for a while are ended.
    pub(crate) fn end_pass(&mut self) {
        self.decoders.end_pass();
    }

    /// Resolves `image` if it is a carrier: its frame, and a key that names that frame. A carrier with an empty box
    /// cannot be seen: it gets a transparent pixel instead, and its clip is not read.
    fn resolve_image(&mut self, image: &mut ImageItem) -> Result<(), Error> {
        let Some(carrier) = image.key.strip_prefix(CARRIER).map(str::to_owned) else {
            return Ok(());
        };
        if image.rect.width <= 0.0 || image.rect.height <= 0.0 {
            image.key = Arc::from("nsh-motion-video:unseen");
            image.pixels =
                Some(Arc::new(Pixels { width: 1, height: 1, rgba: Arc::new(vec![0; 4]).into(), premultiplied: false }));
            return Ok(());
        }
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
        image.pixels =
            Some(Arc::new(Pixels { width, height, rgba: Arc::clone(picture.rgba()).into(), premultiplied: false }));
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
        let source = VideoSource::open(path, &decoders.killer())?;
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
        DisplayItem::Image(Box::new(ImageItem {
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
        }))
    }

    /// The carrier of `name` at `micros`, with an empty box: nothing of it can be seen.
    fn carrier_item_empty(name: &str, micros: u64) -> DisplayItem {
        let mut item = carrier_item(name, micros);
        if let DisplayItem::Image(image) = &mut item {
            image.rect = Rect::new(0.0, 0.0, 0.0, 48.0);
        }
        item
    }

    fn clip_copies(dir: &Path, count: usize) -> Option<Vec<String>> {
        let clip = dir.join("clip.mov");
        let status = std::process::Command::new(nsh_media::ffmpeg_binary())
            .args(["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc=size=64x48:rate=30:duration=1", "-c:v", "qtrle"])
            .arg(&clip)
            .status();
        if !status.is_ok_and(|status| status.success()) {
            eprintln!("skipping: ffmpeg is not available");
            return None;
        }
        Some(
            (0..count)
                .map(|index| {
                    let name = format!("copy-{index}.mov");
                    std::fs::copy(&clip, dir.join(&name)).unwrap();
                    name
                })
                .collect(),
        )
    }

    #[test]
    fn clips_of_one_frame_keep_their_decoders_up_to_the_hard_cap() {
        let dir = tempfile::tempdir().unwrap();
        let Some(names) = clip_copies(dir.path(), 30) else {
            return;
        };
        let killer = DecoderKill::default();
        let mut videos = VideoFrames::new(AssetResolver::new(dir.path(), &[]).expect("a resolver"), killer.clone());
        for frame in 0..2u64 {
            let mut list = DisplayList::new(Size::new(64.0, 48.0), 1.0, Rgba::BLACK);
            for name in &names {
                list.push(carrier_item(name, frame * 33_333));
            }
            videos.resolve(&mut list).unwrap();
            videos.end_pass();
            assert!(killer.running() <= HARD_DECODER_CAP, "{} decoders run", killer.running());
            let shown =
                list.items().iter().filter(|item| matches!(item, DisplayItem::Image(i) if i.pixels.is_some())).count();
            assert_eq!(shown, 30, "every clip shows its frame");
        }
        drop(videos);
        assert_eq!(killer.running(), 0, "no decoder outlives the render");
    }

    #[test]
    fn an_invisible_item_gets_a_transparent_picture_and_its_clip_is_not_read() {
        let dir = tempfile::tempdir().unwrap();
        let mut list = DisplayList::new(Size::new(64.0, 48.0), 1.0, Rgba::BLACK);
        // The clip does not exist: only a visible item may open it.
        list.push(carrier_item_empty("missing.mov", 0));
        let mut videos =
            VideoFrames::new(AssetResolver::new(dir.path(), &[]).expect("a resolver"), DecoderKill::default());
        videos.resolve(&mut list).expect("an invisible item is not an error");
        let DisplayItem::Image(image) = &list.items()[0] else {
            panic!("an image");
        };
        let pixels = image.pixels.as_ref().expect("a picture");
        assert_eq!(
            (pixels.width, pixels.height, pixels.rgba.load().expect("bytes").as_slice()),
            (1, 1, &[0u8, 0, 0, 0][..])
        );

        let mut visible = DisplayList::new(Size::new(64.0, 48.0), 1.0, Rgba::BLACK);
        visible.push(carrier_item("missing.mov", 0));
        assert!(videos.resolve(&mut visible).is_err(), "a visible item of a missing clip is an error");
    }
}
