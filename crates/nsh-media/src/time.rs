use std::fmt;

use crate::MediaError;

/// Frames per second as an exact rational.
///
/// The frame timebase is the reciprocal, so `30000/1001` keeps NTSC timing exact instead of
/// rounding to 29.97.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Fps {
    num: u32,
    den: u32,
}

impl Fps {
    /// A rate known to be non-zero, for literals and constants.
    ///
    /// # Panics
    ///
    /// Panics if `num` or `den` is zero. Use [`Fps::try_new`] for rates parsed from CLI or TSX
    /// input.
    pub const fn new(num: u32, den: u32) -> Self {
        assert!(num != 0 && den != 0, "an Fps rate must be positive");
        Self { num, den }
    }

    /// A rate built from untrusted input; zero parts become `ERR_MEDIA_INVALID_CONFIG`.
    pub fn try_new(num: u32, den: u32) -> Result<Self, MediaError> {
        if num == 0 || den == 0 {
            return Err(MediaError::invalid_config(format!("an Fps rate must be positive, got {num}/{den}")));
        }
        Ok(Self { num, den })
    }

    pub const fn num(self) -> u32 {
        self.num
    }

    pub const fn den(self) -> u32 {
        self.den
    }

    pub fn as_f64(self) -> f64 {
        f64::from(self.num) / f64::from(self.den)
    }

    /// The value ffmpeg accepts for `-r`.
    pub fn as_arg(self) -> String {
        format!("{}/{}", self.num, self.den)
    }

    /// Duration of `frames` frames at this rate, in seconds.
    pub fn duration_s(self, frames: u64) -> f64 {
        frames as f64 / self.as_f64()
    }
}

/// Pixel dimensions of a frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FrameSize {
    pub width: u32,
    pub height: u32,
}

impl FrameSize {
    pub const fn new(width: u32, height: u32) -> Self {
        Self { width, height }
    }

    pub const fn pixel_count(self) -> usize {
        self.width as usize * self.height as usize
    }

    /// Byte length of a straight RGBA8 buffer.
    pub const fn rgba_len(self) -> usize {
        self.pixel_count() * 4
    }
}

impl fmt::Display for FrameSize {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}x{}", self.width, self.height)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fps_keeps_rational_timing() {
        let fps = Fps::new(30_000, 1001);
        assert_eq!(fps.as_arg(), "30000/1001");
        assert!((fps.as_f64() - 29.970_029).abs() < 1e-6);
        assert!((fps.duration_s(300) - 10.01).abs() < 1e-9);
    }

    #[test]
    fn try_new_rejects_zero_rates() {
        for (num, den) in [(0, 30), (30, 0), (0, 0)] {
            let error = Fps::try_new(num, den).unwrap_err();
            assert_eq!(error.code(), crate::code::INVALID_CONFIG);
        }
        assert_eq!(Fps::try_new(30_000, 1001).unwrap().as_arg(), "30000/1001");
    }

    #[test]
    fn validate_rejects_a_zero_fps_built_inside_the_crate() {
        // Private fields make this the only place a zero rate can be built; validate still rejects it.
        let fps = Fps { num: 0, den: 30 };
        let config = crate::EncoderConfig::new("out.mp4", crate::FrameSize::new(320, 240), fps, 30, crate::Codec::H264);
        assert_eq!(config.validate().unwrap_err().code(), crate::code::INVALID_CONFIG);
    }

    #[test]
    fn frame_size_byte_length() {
        let size = FrameSize::new(320, 240);
        assert_eq!(size.pixel_count(), 76_800);
        assert_eq!(size.rgba_len(), 307_200);
        assert_eq!(size.to_string(), "320x240");
    }
}
