use glam::Vec3;

use crate::error::{Error, Result};

pub const MIN_SIZE: usize = 2;
pub const MAX_SIZE: usize = 65;
pub const MAX_BYTES: usize = 32 << 20;
const MIN_DOMAIN_SPAN: f32 = 1e-6;

#[derive(Clone, Debug, PartialEq)]
pub struct Lut3D {
    pub size: usize,
    pub domain_min: Vec3,
    pub domain_max: Vec3,
    pub data: Vec<Vec3>,
    pub(crate) hash: [u8; 32],
}

impl Lut3D {
    pub fn from_data(size: usize, domain_min: Vec3, domain_max: Vec3, data: Vec<Vec3>) -> Result<Self> {
        let hash = compute_hash(size, domain_min, domain_max, &data);
        let lut = Self { size, domain_min, domain_max, data, hash };
        lut.check()?;
        Ok(lut)
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        if bytes.len() > MAX_BYTES {
            return Err(Error::new(format!("post lut: file exceeds {MAX_BYTES} byte limit ({} bytes)", bytes.len())));
        }
        let text = std::str::from_utf8(bytes)
            .map_err(|error| Error::new(format!("post lut: .cube file is not valid UTF-8: {error}")))?;
        Self::parse(text)
    }

    pub fn parse(text: &str) -> Result<Self> {
        if text.len() > MAX_BYTES {
            return Err(Error::new(format!("post lut: file exceeds {MAX_BYTES} byte limit ({} bytes)", text.len())));
        }
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let mut size: Option<usize> = None;
        let mut domain_min: Option<Vec3> = None;
        let mut domain_max: Option<Vec3> = None;
        let mut data: Vec<Vec3> = Vec::new();
        let mut started_data = false;

        for (index, raw_line) in text.lines().enumerate() {
            let line_no = index + 1;
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let words: Vec<&str> = line.split_whitespace().collect();
            match words[0] {
                "TITLE" => {
                    if started_data {
                        return Err(Error::new(format!("post lut: TITLE appeared after data on line {line_no}")));
                    }
                }
                "LUT_3D_SIZE" => {
                    if started_data {
                        return Err(Error::new(format!(
                            "post lut: LUT_3D_SIZE appeared after data on line {line_no}"
                        )));
                    }
                    if size.is_some() {
                        return Err(Error::new(format!("post lut: duplicate LUT_3D_SIZE on line {line_no}")));
                    }
                    if words.len() != 2 {
                        return Err(Error::new(format!(
                            "post lut: LUT_3D_SIZE expects 1 integer on line {line_no}, got \"{line}\""
                        )));
                    }
                    let parsed = words[1].parse::<usize>().map_err(|_| {
                        Error::new(format!(
                            "post lut: LUT_3D_SIZE must be an integer from {MIN_SIZE} to {MAX_SIZE} on line {line_no}, not \"{}\"",
                            words[1]
                        ))
                    })?;
                    if !(MIN_SIZE..=MAX_SIZE).contains(&parsed) {
                        return Err(Error::new(format!(
                            "post lut: LUT_3D_SIZE must be from {MIN_SIZE} to {MAX_SIZE}, not {parsed}"
                        )));
                    }
                    size = Some(parsed);
                    data.reserve(parsed * parsed * parsed);
                }
                "DOMAIN_MIN" => {
                    if started_data {
                        return Err(Error::new(format!("post lut: DOMAIN_MIN appeared after data on line {line_no}")));
                    }
                    if domain_min.is_some() {
                        return Err(Error::new(format!("post lut: duplicate DOMAIN_MIN on line {line_no}")));
                    }
                    domain_min = Some(parse_triple(&words[1..], "DOMAIN_MIN", line_no)?);
                }
                "DOMAIN_MAX" => {
                    if started_data {
                        return Err(Error::new(format!("post lut: DOMAIN_MAX appeared after data on line {line_no}")));
                    }
                    if domain_max.is_some() {
                        return Err(Error::new(format!("post lut: duplicate DOMAIN_MAX on line {line_no}")));
                    }
                    domain_max = Some(parse_triple(&words[1..], "DOMAIN_MAX", line_no)?);
                }
                "LUT_1D_SIZE" | "LUT_1D_INPUT_RANGE" | "LUT_3D_INPUT_RANGE" => {
                    return Err(Error::new(format!(
                        "post lut: unsupported keyword \"{}\" on line {line_no}; only 3D .cube LUTs with DOMAIN_MIN/DOMAIN_MAX are supported",
                        words[0]
                    )));
                }
                first => {
                    if first.parse::<f32>().is_err() {
                        return Err(Error::new(format!(
                            "post lut: invalid line {line_no}: \"{line}\""
                        )));
                    }
                    let Some(lut_size) = size else {
                        return Err(Error::new(format!("post lut: data row before LUT_3D_SIZE on line {line_no}")));
                    };
                    let expected = lut_size * lut_size * lut_size;
                    if data.len() >= expected {
                        return Err(Error::new(format!(
                            "post lut: too many entries for LUT_3D_SIZE {lut_size} (expected {expected})"
                        )));
                    }
                    started_data = true;
                    data.push(parse_triple(&words, "data row", line_no)?);
                }
            }
        }

        let Some(size) = size else {
            return Err(Error::new("post lut: missing LUT_3D_SIZE"));
        };
        let domain_min = domain_min.unwrap_or(Vec3::ZERO);
        let domain_max = domain_max.unwrap_or(Vec3::ONE);
        let expected = size * size * size;
        if data.len() != expected {
            return Err(Error::new(format!(
                "post lut: expected {expected} entries for LUT_3D_SIZE {size}, got {}",
                data.len()
            )));
        }
        Self::from_data(size, domain_min, domain_max, data)
    }

    pub fn check(&self) -> Result<()> {
        if !(MIN_SIZE..=MAX_SIZE).contains(&self.size) {
            return Err(Error::new(format!(
                "Scene3D: post lut size must be from {MIN_SIZE} to {MAX_SIZE}, not {}",
                self.size
            )));
        }
        if !self.domain_min.is_finite() || !self.domain_max.is_finite() {
            return Err(Error::new("Scene3D: post lut DOMAIN_MIN and DOMAIN_MAX must be finite"));
        }
        let span = self.domain_max - self.domain_min;
        if span.x < MIN_DOMAIN_SPAN || span.y < MIN_DOMAIN_SPAN || span.z < MIN_DOMAIN_SPAN {
            return Err(Error::new(format!(
                "Scene3D: post lut DOMAIN_MAX {:?} must exceed DOMAIN_MIN {:?} by at least {MIN_DOMAIN_SPAN}",
                self.domain_max.to_array(),
                self.domain_min.to_array()
            )));
        }
        let expected = self.size.checked_mul(self.size).and_then(|n| n.checked_mul(self.size));
        if expected != Some(self.data.len()) {
            return Err(Error::new(format!(
                "Scene3D: post lut of size {} needs {} entries, not {}",
                self.size,
                expected.unwrap_or(0),
                self.data.len()
            )));
        }
        if self.data.iter().any(|entry| !entry.is_finite()) {
            return Err(Error::new("Scene3D: post lut contains a non-finite entry"));
        }
        Ok(())
    }

    pub fn sample(&self, rgb: Vec3) -> Vec3 {
        let size = self.size;
        let max_index = (size - 1) as f32;
        let norm = ((rgb - self.domain_min) / (self.domain_max - self.domain_min)).clamp(Vec3::ZERO, Vec3::ONE);
        let scaled = norm * max_index;
        let max_base = size - 2;
        let x0 = (scaled.x.floor() as usize).min(max_base);
        let y0 = (scaled.y.floor() as usize).min(max_base);
        let z0 = (scaled.z.floor() as usize).min(max_base);
        let fr = scaled.x - x0 as f32;
        let fg = scaled.y - y0 as f32;
        let fb = scaled.z - z0 as f32;
        let at = |x: usize, y: usize, z: usize| self.data[(z * size + y) * size + x];
        let c000 = at(x0, y0, z0);
        let c111 = at(x0 + 1, y0 + 1, z0 + 1);
        if fr > fg {
            if fg > fb {
                let c100 = at(x0 + 1, y0, z0);
                let c110 = at(x0 + 1, y0 + 1, z0);
                c000 + fr * (c100 - c000) + fg * (c110 - c100) + fb * (c111 - c110)
            } else if fr > fb {
                let c100 = at(x0 + 1, y0, z0);
                let c101 = at(x0 + 1, y0, z0 + 1);
                c000 + fr * (c100 - c000) + fb * (c101 - c100) + fg * (c111 - c101)
            } else {
                let c001 = at(x0, y0, z0 + 1);
                let c101 = at(x0 + 1, y0, z0 + 1);
                c000 + fb * (c001 - c000) + fr * (c101 - c001) + fg * (c111 - c101)
            }
        } else if fb > fg {
            let c001 = at(x0, y0, z0 + 1);
            let c011 = at(x0, y0 + 1, z0 + 1);
            c000 + fb * (c001 - c000) + fg * (c011 - c001) + fr * (c111 - c011)
        } else if fb > fr {
            let c010 = at(x0, y0 + 1, z0);
            let c011 = at(x0, y0 + 1, z0 + 1);
            c000 + fg * (c010 - c000) + fb * (c011 - c010) + fr * (c111 - c011)
        } else {
            let c010 = at(x0, y0 + 1, z0);
            let c110 = at(x0 + 1, y0 + 1, z0);
            c000 + fg * (c010 - c000) + fr * (c110 - c010) + fb * (c111 - c110)
        }
    }
}

fn parse_triple(words: &[&str], label: &str, line_no: usize) -> Result<Vec3> {
    if words.len() != 3 {
        return Err(Error::new(format!("post lut: {label} expects 3 numbers on line {line_no}, got {}", words.len())));
    }
    let parse = |token: &str| {
        token
            .parse::<f32>()
            .ok()
            .filter(|value| value.is_finite())
            .ok_or_else(|| Error::new(format!("post lut: {label} has invalid number \"{token}\" on line {line_no}")))
    };
    Ok(Vec3::new(parse(words[0])?, parse(words[1])?, parse(words[2])?))
}

fn compute_hash(size: usize, domain_min: Vec3, domain_max: Vec3, data: &[Vec3]) -> [u8; 32] {
    let mut hasher = blake3::Hasher::new();
    hasher.update(&(size as u64).to_le_bytes());
    for v in [domain_min, domain_max] {
        for c in v.to_array() {
            hasher.update(&c.to_bits().to_le_bytes());
        }
    }
    for v in data {
        for c in v.to_array() {
            hasher.update(&c.to_bits().to_le_bytes());
        }
    }
    *hasher.finalize().as_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn identity_cube(size: usize) -> String {
        let mut out = format!("# Identity LUT\nTITLE \"Identity {size}\"\nLUT_3D_SIZE {size}\n");
        let denom = (size - 1) as f32;
        for b in 0..size {
            for g in 0..size {
                for r in 0..size {
                    out.push_str(&format!("{:.6} {:.6} {:.6}\n", r as f32 / denom, g as f32 / denom, b as f32 / denom));
                }
            }
        }
        out
    }

    #[test]
    fn parses_identity_cube_with_comments_bom_and_title() -> Result<()> {
        let text = format!("\u{feff}# leading comment\r\n{}", identity_cube(3).replace('\n', "\r\n"));
        let lut = Lut3D::parse(&text)?;
        assert_eq!(lut.size, 3);
        assert_eq!(lut.domain_min, Vec3::ZERO);
        assert_eq!(lut.domain_max, Vec3::ONE);
        assert_eq!(lut.data.len(), 27);
        for sample in [
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(1.0, 1.0, 1.0),
            Vec3::new(0.25, 0.5, 0.75),
            Vec3::new(0.8, 0.1, 0.4),
            Vec3::new(0.3, 0.9, 0.2),
            Vec3::new(0.1, 0.3, 0.9),
            Vec3::new(0.6, 0.6, 0.2),
            Vec3::new(0.2, 0.6, 0.6),
            Vec3::new(0.6, 0.2, 0.6),
        ] {
            let out = lut.sample(sample);
            assert!(out.distance(sample) < 1e-5, "{sample:?} -> {out:?}");
        }
        Ok(())
    }

    #[test]
    fn respects_domain_min_and_domain_max() -> Result<()> {
        let text = "\
DOMAIN_MIN 0.2 0.2 0.2
DOMAIN_MAX 0.6 0.6 0.6
LUT_3D_SIZE 2
0 0 0
1 0 0
0 1 0
1 1 0
0 0 1
1 0 1
0 1 1
1 1 1
";
        let lut = Lut3D::parse(text)?;
        assert_eq!(lut.domain_min, Vec3::splat(0.2));
        assert_eq!(lut.domain_max, Vec3::splat(0.6));
        assert!(lut.sample(Vec3::splat(0.1)).distance(Vec3::ZERO) < 1e-6);
        assert!(lut.sample(Vec3::splat(0.8)).distance(Vec3::ONE) < 1e-6);
        assert!(lut.sample(Vec3::new(0.4, 0.3, 0.5)).distance(Vec3::new(0.5, 0.25, 0.75)) < 1e-5);
        Ok(())
    }

    #[test]
    fn tetrahedral_interpolation_preserves_channel_swaps_and_inverts() -> Result<()> {
        let text = "\
LUT_3D_SIZE 2
0 0 0
0 0 1
1 0 0
1 0 1
0 1 0
0 1 1
1 1 0
1 1 1
";
        let swap = Lut3D::parse(text)?;
        let c = Vec3::new(0.17, 0.53, 0.89);
        assert!(swap.sample(c).distance(Vec3::new(c.y, c.z, c.x)) < 1e-5);

        let invert_text = "\
LUT_3D_SIZE 2
1 1 1
0 1 1
1 0 1
0 0 1
1 1 0
0 1 0
1 0 0
0 0 0
";
        let invert = Lut3D::parse(invert_text)?;
        assert!(invert.sample(c).distance(Vec3::ONE - c) < 1e-5);
        Ok(())
    }

    #[test]
    fn rejects_malformed_and_oversized_cubes_naming_post_lut() {
        let cases = [
            ("missing size", "0 0 0\n1 1 1\n".to_owned()),
            ("size 1", "LUT_3D_SIZE 1\n0 0 0\n".to_owned()),
            ("size 66", "LUT_3D_SIZE 66\n".to_owned()),
            ("1d lut", "LUT_1D_SIZE 2\n0 0 0\n1 1 1\n".to_owned()),
            ("short data", "LUT_3D_SIZE 2\n0 0 0\n1 1 1\n".to_owned()),
            ("extra data", format!("{}0 0 0\n", identity_cube(2))),
            ("nan entry", "LUT_3D_SIZE 2\nNaN 0 0\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n".to_owned()),
            ("bad domain", format!("DOMAIN_MIN 0.5 0 0\nDOMAIN_MAX 0.5 1 1\n{}", identity_cube(2))),
            ("dup size", format!("LUT_3D_SIZE 2\n{}", identity_cube(2))),
            ("bad keyword", "FOOBAR 1\n".to_owned()),
            ("two cols", "LUT_3D_SIZE 2\n0 0\n".to_owned()),
            ("keyword after data", "LUT_3D_SIZE 2\n0 0 0\nDOMAIN_MIN 0 0 0\n".to_owned()),
        ];
        for (name, input) in cases {
            let err = Lut3D::parse(&input).expect_err(name).message().to_owned();
            assert!(err.contains("post") && err.contains("lut"), "{name}: {err}");
        }
    }
}
