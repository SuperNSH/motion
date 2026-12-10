//! `<Video>` pictures. The TSX component draws an `<Image>` whose key is the prefix below followed by a JSON
//! `{ "src", "t" }`, `t` being the clip's time in microseconds. The engine thread resolves each such image into
//! the clip's frame at that time before the list is hashed and painted, so a frame is a pure function of the
//! composition and the files.

use std::{collections::HashMap, collections::hash_map::Entry, path::PathBuf, sync::Arc};

use nsh_media::{DecoderKill, Frame, VideoSource};
use nsh_scene::{DisplayItem, DisplayList, display::Pixels};
use serde_json::Value;

use crate::{Error, render::resolve_media};

/// The key prefix of a `<Video>` picture; the rest of the key is the JSON request.
pub(crate) const KEY_PREFIX: &str = "nsh-motion-video:";

/// The decoded frames of the clips a render shows, one source per file.
pub(crate) struct VideoFrames {
    asset_root: PathBuf,
    decoders: DecoderKill,
    sources: HashMap<PathBuf, VideoSource>,
    /// The picture each file last gave, so that a held frame is not copied again.
    pictures: HashMap<PathBuf, (Arc<Frame>, Arc<Pixels>)>,
}

impl VideoFrames {
    pub(crate) fn new(asset_root: PathBuf, decoders: DecoderKill) -> Self {
        Self { asset_root, decoders, sources: HashMap::new(), pictures: HashMap::new() }
    }

    /// Sets the pixels of every `<Video>` picture in `list`. Other items are left as they are.
    pub(crate) fn resolve(&mut self, list: &mut DisplayList) -> Result<(), Error> {
        for item in list.items_mut() {
            let DisplayItem::Image(image) = item else {
                continue;
            };
            let Some(request) = image.key.strip_prefix(KEY_PREFIX) else {
                continue;
            };
            let pixels = self.pixels(request)?;
            image.pixels = Some(pixels);
        }
        Ok(())
    }

    /// The picture a request names: the clip's frame at its time.
    fn pixels(&mut self, request: &str) -> Result<Arc<Pixels>, Error> {
        let (src, micros) = parse_request(request)?;
        let path = resolve_media(&src, &self.asset_root, "video")?;
        let source = match self.sources.entry(path.clone()) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => entry.insert(VideoSource::open(&path, &self.decoders)?),
        };
        // A time rounded to the microsecond may sit half a microsecond either side of the instant it was
        // computed for, so the key stands for the middle of its microsecond.
        let index = source.frame_index((micros as f64 + 0.5) / 1e6);
        let frame = source.frame(index)?;
        if let Some((held, pixels)) = self.pictures.get(&path)
            && Arc::ptr_eq(held, &frame)
        {
            return Ok(Arc::clone(pixels));
        }
        let size = frame.size();
        let pixels = Arc::new(Pixels { width: size.width, height: size.height, rgba: frame.data().to_vec() });
        self.pictures.insert(path, (frame, Arc::clone(&pixels)));
        Ok(pixels)
    }
}

/// The source and the time in microseconds of a request.
fn parse_request(request: &str) -> Result<(String, u64), Error> {
    let value: Value = serde_json::from_str(request)
        .map_err(|error| Error::invalid(format!("a <Video> picture has a malformed key: {error}")))?;
    let src = value["src"]
        .as_str()
        .filter(|src| !src.is_empty())
        .ok_or_else(|| Error::invalid("a <Video> picture has no src"))?;
    let micros =
        value["t"].as_u64().ok_or_else(|| Error::invalid("a <Video> picture has no time in whole microseconds"))?;
    Ok((src.to_owned(), micros))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_names_its_source_and_time() {
        let (src, micros) = parse_request(r#"{"src":"asset:/clip.mov","t":1500000}"#).unwrap();
        assert_eq!((src.as_str(), micros), ("asset:/clip.mov", 1_500_000));
    }

    #[test]
    fn a_request_without_a_source_or_a_whole_time_is_rejected() {
        assert!(parse_request(r#"{"t":0}"#).is_err());
        assert!(parse_request(r#"{"src":"clip.mov","t":-1}"#).is_err(), "a negative time is not a clip time");
        assert!(parse_request(r#"{"src":"clip.mov","t":0.5}"#).is_err(), "times are whole microseconds");
        assert!(parse_request("not json").is_err());
    }
}
