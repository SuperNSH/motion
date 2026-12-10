# Changelog

## [Unreleased]

- Workspace with `nsh-scene`, `nsh-render`, `nsh-media` and `nsh-motion`.
- `nsh-media`: straight RGBA frames, PNG/JPEG stills, image sequences, an ffmpeg subprocess encoder
  (H.264, HEVC, ProRes 422/4444, VP9) with BT.709 tags and audio muxing, and ffprobe inspection.
- `nsh-motion`: `Cancel` handle on `RenderJob`, `StillJob` and `FramesJob`, and `ERR_MOTION_CANCELLED`. A cancelled
  render stops between frames and returns that error; `partial_path` names the file a video is written to first.
  `Cancel::discard_partial` removes the open partial video; a second Ctrl-C uses it.
- `nsh-motion`: Ctrl-C (and SIGTERM, SIGHUP) stops `render`, `still`, `frames` and `preview` with status 130 and
  removes the partial video. A second Ctrl-C exits at once. ffmpeg runs in its own process group. If a cancelled
  render is still blocked 5 s later, ffmpeg is killed, which ends the write it is blocked in.
- `nsh-motion`: video renders are written to `<name>.partial-<pid>.<ext>` and renamed on success, so a failed render no
  longer leaves a file under the output name.
- `nsh-motion`: `preview <entry>` opens a live preview window (`nsh run`): play, scrub, frame steps, in and out points,
  loop, rates and a composition picker, reloading on save. A `<Player>` component is exported from `nsh-motion/player`.
- Breaking: `preview` without `--video` opens the window. `--watch`, `--composition`, `--props`, `--quiet` and
  `--scale` now apply only with `--video`, which keeps the half-scale MP4. Before, `preview <entry> --watch` rendered.
- `nsh-motion init` writes `nsh-motion` and `nsh-motion/player` aliases into `nsh.json`; the first `preview` of an app
  without them adds them, keeping the rest of the file.
- `nsh-motion`: `render` prints a note when `--crf` is ignored because VideoToolbox encodes at a fixed bitrate.
- Dependencies: NSH crates are pinned exactly (`=0.9.0`) in the workspace; `ctrlc` 3 handles Ctrl-C.
- CI: Windows joins the Rust matrix (ffmpeg and LLVM from Chocolatey), the Rust job renders a scaffolded project on each OS after the tests, and a nightly job checks against longbridge/nsh main.
