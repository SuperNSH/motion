#[derive(Debug, Default, PartialEq)]
pub(crate) struct Waveform {
    pub(crate) peaks: Vec<f32>,
    pub(crate) rms: Vec<f32>,
    pub(crate) duration_s: f64,
}

const PCM: u16 = 1;
const FLOAT: u16 = 3;
const EXTENSIBLE: u16 = 0xfffe;

#[derive(Clone, Copy)]
struct Layout {
    format: u16,
    channels: usize,
    rate: u32,
    bits: u16,
}

pub(crate) fn wav_waveform(bytes: &[u8], buckets: usize) -> Result<Waveform, String> {
    if buckets == 0 {
        return Err("a waveform needs at least one bucket".into());
    }
    let (layout, data) = parse(bytes)?;
    let width = usize::from(layout.bits / 8);
    let block = width * layout.channels;
    let frames = data.len() / block;
    let mut peaks = Vec::with_capacity(buckets);
    let mut rms = Vec::with_capacity(buckets);
    for bucket in 0..buckets {
        let (peak, mean_square) = if frames == 0 {
            (0.0f32, 0.0f64)
        } else {
            let at = |bucket: usize| (bucket as u64 * frames as u64 / buckets as u64) as usize;
            let start = at(bucket).min(frames - 1);
            let end = at(bucket + 1).clamp(start + 1, frames);
            let mut peak = 0.0f32;
            let mut sum = 0.0f64;
            for sample in data[start * block..end * block].chunks_exact(width) {
                let raw = read_sample(layout, sample);
                let value = if raw.is_finite() { raw.clamp(-1.0, 1.0) } else { 0.0 };
                peak = peak.max(value.abs());
                sum += f64::from(value) * f64::from(value);
            }
            (peak, sum / ((end - start) * layout.channels) as f64)
        };
        peaks.push(peak);
        rms.push(mean_square.sqrt() as f32);
    }
    Ok(Waveform { peaks, rms, duration_s: frames as f64 / f64::from(layout.rate) })
}

fn parse(bytes: &[u8]) -> Result<(Layout, &[u8]), String> {
    if bytes.len() < 12 || &bytes[..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err("the audio is not a RIFF WAVE file".into());
    }
    let mut layout = None;
    let mut at = 12;
    while at + 8 <= bytes.len() {
        let id = &bytes[at..at + 4];
        let declared = u32::from_le_bytes([bytes[at + 4], bytes[at + 5], bytes[at + 6], bytes[at + 7]]) as usize;
        let body = &bytes[at + 8..];
        let size = declared.min(body.len());
        match id {
            b"fmt " => layout = Some(read_format(&body[..size])?),
            b"data" => {
                let layout = layout.ok_or("the WAVE data comes before its format")?;
                return Ok((layout, &body[..size]));
            }
            _ => {}
        }
        at += 8 + size + (size & 1);
    }
    Err("the WAVE file has no data".into())
}

fn read_format(chunk: &[u8]) -> Result<Layout, String> {
    if chunk.len() < 16 {
        return Err("the WAVE format chunk is too short".into());
    }
    let word = |at: usize| u16::from_le_bytes([chunk[at], chunk[at + 1]]);
    let mut format = word(0);
    if format == EXTENSIBLE && chunk.len() >= 26 {
        format = word(24);
    }
    let layout = Layout {
        format,
        channels: usize::from(word(2)),
        rate: u32::from_le_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]),
        bits: word(14),
    };
    let known = matches!((layout.format, layout.bits), (PCM, 8 | 16 | 24 | 32) | (FLOAT, 32 | 64));
    if !known || layout.channels == 0 || layout.rate == 0 {
        return Err(format!("WAVE format {} with {} bits is not read", layout.format, layout.bits));
    }
    Ok(layout)
}

fn read_sample(layout: Layout, bytes: &[u8]) -> f32 {
    match (layout.format, layout.bits) {
        (PCM, 8) => (f32::from(bytes[0]) - 128.0) / 128.0,
        (PCM, 16) => f32::from(i16::from_le_bytes([bytes[0], bytes[1]])) / 32_768.0,
        (PCM, 24) => (i32::from_le_bytes([0, bytes[0], bytes[1], bytes[2]]) >> 8) as f32 / 8_388_608.0,
        (PCM, _) => i32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as f32 / 2_147_483_648.0,
        (_, 32) => f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]),
        _ => f64::from_le_bytes(bytes[..8].try_into().unwrap_or([0; 8])) as f32,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wav(format: u16, channels: u16, rate: u32, bits: u16, data: &[u8]) -> Vec<u8> {
        let block = channels * bits / 8;
        let mut out = Vec::new();
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&(36 + data.len() as u32 + 10).to_le_bytes());
        out.extend_from_slice(b"WAVE");
        out.extend_from_slice(b"LIST");
        out.extend_from_slice(&1u32.to_le_bytes());
        out.extend_from_slice(&[0, 0]);
        out.extend_from_slice(b"fmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&format.to_le_bytes());
        out.extend_from_slice(&channels.to_le_bytes());
        out.extend_from_slice(&rate.to_le_bytes());
        out.extend_from_slice(&(rate * u32::from(block)).to_le_bytes());
        out.extend_from_slice(&block.to_le_bytes());
        out.extend_from_slice(&bits.to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(data);
        out
    }

    #[test]
    fn silence_then_a_half_scale_square_gives_empty_then_half_buckets() {
        let mut data = Vec::new();
        for frame in 0..400 {
            let value: i16 = if frame < 200 {
                0
            } else if frame % 2 == 0 {
                16384
            } else {
                -16384
            };
            data.extend_from_slice(&value.to_le_bytes());
            data.extend_from_slice(&(value / 2).to_le_bytes());
        }
        let waveform = wav_waveform(&wav(1, 2, 400, 16, &data), 4).expect("a waveform");
        assert_eq!(waveform.peaks, [0.0, 0.0, 0.5, 0.5]);
        assert_eq!(waveform.rms[..2], [0.0, 0.0]);
        let expected_rms = ((0.5f32 * 0.5 + 0.25 * 0.25) / 2.0).sqrt();
        assert!((waveform.rms[2] - expected_rms).abs() < 1e-3, "{:?}", waveform.rms);
        assert_eq!(waveform.duration_s, 1.0);
    }

    #[test]
    fn float_samples_are_read_and_clamped_to_one() {
        let data: Vec<u8> = [0.25f32, -2.0, 0.0, 0.0].iter().flat_map(|sample| sample.to_le_bytes()).collect();
        let waveform = wav_waveform(&wav(3, 1, 4, 32, &data), 2).expect("a waveform");
        assert_eq!(waveform.peaks, [1.0, 0.0]);
        assert_eq!(waveform.duration_s, 1.0);
    }

    #[test]
    fn samples_that_are_not_finite_count_as_silence() {
        let data: Vec<u8> =
            [f32::NAN, f32::INFINITY, 0.5, 0.5].iter().flat_map(|sample| sample.to_le_bytes()).collect();
        let waveform = wav_waveform(&wav(3, 1, 4, 32, &data), 2).expect("a waveform");
        assert_eq!(waveform.peaks, [0.0, 0.5]);
        assert_eq!(waveform.rms, [0.0, 0.5]);
    }

    #[test]
    fn more_buckets_than_frames_repeat_the_nearest_frame() {
        let data: Vec<u8> = [16384i16, 0].iter().flat_map(|sample| sample.to_le_bytes()).collect();
        let waveform = wav_waveform(&wav(1, 1, 2, 16, &data), 4).expect("a waveform");
        assert_eq!(waveform.peaks, [0.5, 0.5, 0.0, 0.0]);
    }

    #[test]
    fn a_file_that_is_not_a_pcm_wav_is_refused() {
        assert!(wav_waveform(b"not a wav", 4).is_err());
        assert!(wav_waveform(&wav(2, 1, 8000, 4, &[0; 8]), 4).is_err(), "ADPCM is not read");
        assert!(wav_waveform(&wav(1, 1, 8000, 16, &[0; 8]), 0).is_err(), "no buckets");
    }
}
