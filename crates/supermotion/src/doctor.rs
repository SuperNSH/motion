use std::{
    collections::BTreeSet,
    path::PathBuf,
    process::{Command, Stdio},
    thread,
};

use nsh_media::{ffmpeg_binary, ffprobe_binary};
use nsh_render::Gpu;

use crate::voice;

const ENCODERS: [&str; 5] = ["libx264", "libx265", "libvpx-vp9", "prores_ks", "gif"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Status {
    Ok,
    Warn,
    Fail,
}

impl Status {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Warn => "warn",
            Self::Fail => "fail",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Check {
    pub name: &'static str,
    pub status: Status,
    pub detail: String,
}

impl Check {
    fn new(name: &'static str, status: Status, detail: impl Into<String>) -> Self {
        Self { name, status, detail: detail.into() }
    }
}

pub(crate) fn run() -> Vec<Check> {
    let ffmpeg = version_line(&ffmpeg_binary());
    let ffprobe = version_line(&ffprobe_binary());
    vec![
        match &ffmpeg {
            Some(line) => Check::new("ffmpeg", Status::Ok, line.clone()),
            None => Check::new(
                "ffmpeg",
                Status::Fail,
                format!("{} did not run: install ffmpeg or set FFMPEG", ffmpeg_binary()),
            ),
        },
        match &ffprobe {
            Some(line) => Check::new("ffprobe", Status::Ok, line.clone()),
            None => Check::new(
                "ffprobe",
                Status::Fail,
                format!("{} did not run: install ffprobe or set FFPROBE", ffprobe_binary()),
            ),
        },
        encoders_check(ffmpeg.is_some()),
        native_check(),
        fonts_check(),
        gpu_check(),
        painters_check(),
        speech_check(),
        transcribe_check(),
    ]
}

fn version_line(binary: &str) -> Option<String> {
    let output = Command::new(binary)
        .arg("-version")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()
        .filter(|output| output.status.success())?;
    String::from_utf8_lossy(&output.stdout).lines().next().map(|line| line.trim().to_owned())
}

fn encoders_check(ffmpeg_runs: bool) -> Check {
    if !ffmpeg_runs {
        return Check::new("encoders", Status::Fail, "ffmpeg is needed to list its encoders");
    }
    let listing = Command::new(ffmpeg_binary())
        .args(["-hide_banner", "-encoders"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .map(|output| String::from_utf8_lossy(&output.stdout).into_owned())
        .unwrap_or_default();
    let available = encoder_names(&listing);
    let missing: Vec<&str> = ENCODERS.into_iter().filter(|name| !available.contains(*name)).collect();
    let present: Vec<&str> = ENCODERS.into_iter().filter(|name| available.contains(*name)).collect();
    if missing.is_empty() {
        Check::new("encoders", Status::Ok, present.join(", "))
    } else {
        Check::new("encoders", Status::Warn, format!("missing {}; present {}", missing.join(", "), present.join(", ")))
    }
}

fn encoder_names(listing: &str) -> BTreeSet<String> {
    listing
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let (Some(flags), Some(name)) = (fields.next(), fields.next()) else {
                return None;
            };
            let is_encoder = flags.len() == 6 && matches!(flags.as_bytes()[0], b'V' | b'A' | b'S');
            (is_encoder && name != "=").then(|| name.to_owned())
        })
        .collect()
}

fn native_check() -> Check {
    if cfg!(target_os = "macos") {
        Check::new("native", Status::Ok, "AVFoundation: H.264, HEVC, HEVC with alpha, ProRes")
    } else if cfg!(target_os = "windows") {
        Check::new("native", Status::Ok, "Media Foundation: H.264, HEVC")
    } else if cfg!(target_os = "linux") {
        Check::new("native", Status::Ok, "GStreamer: H.264, HEVC, VP9 (its plugins are not probed here)")
    } else {
        Check::new("native", Status::Warn, "no native encoder on this platform: use ffmpeg")
    }
}

fn fonts_check() -> Check {
    let found = font_directories().into_iter().filter(|dir| dir.is_dir()).count();
    if found == 0 {
        Check::new(
            "fonts",
            Status::Warn,
            "bundled Inter Regular, SemiBold and Bold are compiled in; no system font folder found for --system-fonts",
        )
    } else {
        Check::new(
            "fonts",
            Status::Ok,
            format!("bundled Inter Regular, SemiBold and Bold; {found} system font folder(s) for --system-fonts"),
        )
    }
}

fn font_directories() -> Vec<PathBuf> {
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from);
    let mut dirs = Vec::new();
    if cfg!(target_os = "macos") {
        dirs.push(PathBuf::from("/System/Library/Fonts"));
        dirs.push(PathBuf::from("/Library/Fonts"));
        dirs.extend(home.map(|home| home.join("Library/Fonts")));
    } else if cfg!(target_os = "windows") {
        let root = std::env::var_os("SYSTEMROOT").map_or_else(|| PathBuf::from("C:\\Windows"), PathBuf::from);
        dirs.push(root.join("Fonts"));
    } else {
        dirs.push(PathBuf::from("/usr/share/fonts"));
        dirs.push(PathBuf::from("/usr/local/share/fonts"));
        dirs.extend(home.map(|home| home.join(".local/share/fonts")));
    }
    dirs
}

fn gpu_check() -> Check {
    if Gpu::lazy().available() {
        Check::new("gpu", Status::Ok, "a GPU adapter is available for shader compositions")
    } else {
        Check::new("gpu", Status::Warn, format!("{}; CPU compositions are unaffected", nsh_render::NO_ADAPTER))
    }
}

fn speech_check() -> Check {
    let found = voice::speech_engines();
    if found.is_empty() {
        Check::new(
            "speech",
            Status::Warn,
            "no speech engine: install say (macOS) or espeak-ng; voice also takes --engine command",
        )
    } else {
        Check::new("speech", Status::Ok, found.join(", "))
    }
}

fn transcribe_check() -> Check {
    let found = voice::transcribers();
    if found.is_empty() {
        Check::new(
            "transcribe",
            Status::Warn,
            "no transcriber: install whisper.cpp (whisper-cli) or openai whisper; transcribe also takes --engine command",
        )
    } else {
        Check::new("transcribe", Status::Ok, found.join(", "))
    }
}

fn painters_check() -> Check {
    let cores = thread::available_parallelism().map_or(1, usize::from);
    Check::new(
        "painters",
        Status::Ok,
        format!("{cores} core(s): renders default to {} painter thread(s)", cores.min(8)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encoder_names_come_from_the_second_field_of_each_flagged_line() {
        let listing = "Encoders:\n V..... = Video\n A..... = Audio\n ------\n V....D libx264              libx264 H.264 / AVC\n A....D aac                  AAC\n VFS... prores_ks            Apple ProRes (iCodec Pro) (codec prores)\n V....D gif                  GIF (Graphics Interchange Format)\n";
        let names: Vec<String> = encoder_names(listing).into_iter().collect();
        assert_eq!(names, ["aac", "gif", "libx264", "prores_ks"]);
    }

    #[test]
    fn the_checks_name_each_part_of_the_pipeline() {
        let names: Vec<&str> = run().iter().map(|check| check.name).collect();
        assert_eq!(
            names,
            ["ffmpeg", "ffprobe", "encoders", "native", "fonts", "gpu", "painters", "speech", "transcribe"]
        );
    }
}
