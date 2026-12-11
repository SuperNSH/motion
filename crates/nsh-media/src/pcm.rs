use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::SystemTime;

use crate::ffmpeg::read_stderr;
use crate::util::stderr_tail;
use crate::{MediaError, ffmpeg_binary};

pub const MAX_DECODE_SECONDS: u32 = 1200;
const CACHE_ENTRIES: usize = 4;

#[derive(Debug, PartialEq)]
pub struct Pcm {
    pub sample_rate: u32,
    pub samples: Vec<f32>,
}

impl Pcm {
    pub fn seconds(&self) -> f64 {
        self.samples.len() as f64 / f64::from(self.sample_rate)
    }
}

struct Cached {
    modified: Option<SystemTime>,
    len: u64,
    pcm: Arc<Pcm>,
}

type Slot = Arc<Mutex<Option<Cached>>>;
type Entries = Vec<((PathBuf, u32), Slot)>;

fn cache() -> &'static Mutex<Entries> {
    static CACHE: OnceLock<Mutex<Entries>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(Vec::new()))
}

fn slot_for(key: (PathBuf, u32)) -> Slot {
    let mut entries = cache().lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((_, slot)) = entries.iter().find(|(existing, _)| *existing == key) {
        return slot.clone();
    }
    if entries.len() == CACHE_ENTRIES {
        entries.remove(0);
    }
    let slot = Slot::default();
    entries.push((key, slot.clone()));
    slot
}

pub fn decode_mono(path: &Path, sample_rate: u32) -> Result<Arc<Pcm>, MediaError> {
    decode_capped(path, sample_rate, MAX_DECODE_SECONDS)
}

fn decode_capped(path: &Path, sample_rate: u32, max_seconds: u32) -> Result<Arc<Pcm>, MediaError> {
    let metadata =
        std::fs::metadata(path).map_err(|error| MediaError::io(format!("read {}", path.display()), error))?;
    let modified = metadata.modified().ok();
    let len = metadata.len();
    let slot = slot_for((path.to_path_buf(), sample_rate));
    let mut cached = slot.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(entry) = cached.as_ref().filter(|entry| entry.modified == modified && entry.len == len) {
        return Ok(entry.pcm.clone());
    }
    let pcm = Arc::new(run_ffmpeg(path, sample_rate, max_seconds)?);
    *cached = Some(Cached { modified, len, pcm: pcm.clone() });
    Ok(pcm)
}

fn run_ffmpeg(path: &Path, sample_rate: u32, max_seconds: u32) -> Result<Pcm, MediaError> {
    let binary = ffmpeg_binary();
    let rejected = |message: String| MediaError::Audio { path: path.display().to_string(), message };
    let mut child = Command::new(&binary)
        .args(["-nostdin", "-v", "error", "-i"])
        .arg(path)
        .args(["-map", "0:a:0", "-vn", "-sn", "-dn", "-ac", "1", "-ar"])
        .arg(sample_rate.to_string())
        .args(["-f", "f32le", "-c:a", "pcm_f32le", "pipe:1"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| match error.kind() {
            std::io::ErrorKind::NotFound => MediaError::ffmpeg_not_found(&binary),
            _ => MediaError::io(format!("run {binary}"), error),
        })?;
    let errors = child.stderr.take().map(|pipe| std::thread::spawn(move || read_stderr(pipe)));
    let Some(mut stdout) = child.stdout.take() else {
        return Err(rejected("ffmpeg gave no output pipe".to_string()));
    };
    let limit = max_seconds as usize * sample_rate as usize * std::mem::size_of::<f32>();
    let read = read_capped(&mut stdout, limit);
    // why: Chocolatey's ffmpeg.exe is a shim, so killing it leaves the real ffmpeg running until its pipe closes.
    drop(stdout);
    if !matches!(read, Ok(Some(_))) {
        let _ = child.kill();
    }
    let status = child.wait().map_err(|error| MediaError::io(format!("wait for {binary}"), error))?;
    let stderr = errors.and_then(|handle| handle.join().ok()).unwrap_or_default();
    let bytes = match read {
        Ok(Some(bytes)) => bytes,
        Ok(None) => {
            return Err(rejected(format!(
                "is longer than {max_seconds} seconds; analysis reads at most {max_seconds} seconds"
            )));
        }
        Err(error) => return Err(MediaError::io(format!("read the audio of {}", path.display()), error)),
    };
    if !status.success() {
        return Err(rejected(format!("could not be decoded: {}", stderr_tail(&stderr))));
    }
    let samples = bytes.as_chunks::<4>().0.iter().map(|chunk| f32::from_le_bytes(*chunk)).collect();
    Ok(Pcm { sample_rate, samples })
}

fn read_capped(pipe: &mut impl Read, limit: usize) -> std::io::Result<Option<Vec<u8>>> {
    let mut bytes = Vec::new();
    let mut chunk = vec![0u8; 1 << 16];
    loop {
        let read = pipe.read(&mut chunk)?;
        if read == 0 {
            return Ok(Some(bytes));
        }
        bytes.extend_from_slice(&chunk[..read]);
        if bytes.len() > limit {
            return Ok(None);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::PI;

    use super::*;
    use crate::code;

    fn write_wav(path: &Path, rate: u32, samples: &[i16]) {
        let data_len = (samples.len() * 2) as u32;
        let mut bytes = Vec::with_capacity(44 + samples.len() * 2);
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&(36 + data_len).to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16u32.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&rate.to_le_bytes());
        bytes.extend_from_slice(&(rate * 2).to_le_bytes());
        bytes.extend_from_slice(&2u16.to_le_bytes());
        bytes.extend_from_slice(&16u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&data_len.to_le_bytes());
        for sample in samples {
            bytes.extend_from_slice(&sample.to_le_bytes());
        }
        std::fs::write(path, bytes).expect("a wav file");
    }

    fn tone_wav(path: &Path, rate: u32, seconds: u32) {
        let samples: Vec<i16> =
            (0..rate * seconds).map(|n| ((n as f32 * 2.0 * PI * 440.0 / rate as f32).sin() * 16384.0) as i16).collect();
        write_wav(path, rate, &samples);
    }

    #[test]
    fn a_wav_decodes_to_mono_floats_at_the_requested_rate() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let path = dir.path().join("tone.wav");
        tone_wav(&path, 8000, 1);
        let pcm = decode_capped(&path, 22050, 60).expect("a decoded tone");
        assert_eq!(pcm.sample_rate, 22050);
        assert!((pcm.seconds() - 1.0).abs() < 0.01, "{} seconds", pcm.seconds());
        let peak = pcm.samples.iter().fold(0f32, |peak, sample| peak.max(sample.abs()));
        assert!((peak - 0.5).abs() < 0.02, "peak {peak}");
    }

    #[test]
    fn the_same_file_is_decoded_once_until_it_changes() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let path = dir.path().join("cached.wav");
        tone_wav(&path, 8000, 1);
        let first = decode_capped(&path, 22050, 60).expect("a decoded tone");
        let second = decode_capped(&path, 22050, 60).expect("the cached tone");
        assert!(Arc::ptr_eq(&first, &second));
        tone_wav(&path, 8000, 2);
        let third = decode_capped(&path, 22050, 60).expect("the new tone");
        assert!((third.seconds() - 2.0).abs() < 0.01, "{} seconds", third.seconds());
    }

    #[test]
    fn a_sound_over_the_cap_fails_with_the_audio_code() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let path = dir.path().join("long.wav");
        tone_wav(&path, 8000, 3);
        let error = decode_capped(&path, 22050, 1).expect_err("the sound is longer than the cap");
        assert_eq!(error.code(), code::AUDIO);
        assert!(error.to_string().contains("longer than 1 seconds"), "{error}");
    }

    #[test]
    fn the_cache_keeps_only_a_few_files() {
        for index in 0..CACHE_ENTRIES + 2 {
            slot_for((PathBuf::from(format!("/nonexistent/cache-{index}.wav")), 22050));
        }
        assert!(cache().lock().unwrap_or_else(PoisonError::into_inner).len() <= CACHE_ENTRIES);
    }

    #[test]
    fn a_missing_file_is_an_error_before_ffmpeg_runs() {
        assert!(decode_mono(Path::new("/nonexistent/missing.wav"), 22050).is_err());
    }
}
