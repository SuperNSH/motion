# Output

Video files, audio-only files, animated images, frame sequences and stills, with the encoder settings each one takes.
The flags are on `nsh-motion render`, `still` and `frames`; the Rust fields are on `RenderJob` (`encoding`), `StillJob` (`crop`) and `FramesJob` (`every`, `frame_pattern`).

## Exports

| Export | Signature | Purpose |
|---|---|---|
| `render` | `render(job: &RenderJob, progress) -> Result<RenderSummary, Error>` | Writes a video. Refuses an audio-only output: use `render_audio`. |
| `Segments` | `Segments::Off`, `Segments::Count(n)` (2 to 128), `Segments::Auto` | How a video render is split into segments, on `RenderJob.segments`. |
| `render_audio` | `render_audio(job: &RenderJob) -> Result<AudioSummary, Error>` | Writes the mixed sound to `.wav`, `.mp3` or `.m4a`. Nothing is painted. |
| `render_still` | `render_still(job: &StillJob) -> Result<StillSummary, Error>` | One frame as PNG, JPEG or WebP, optionally cropped. |
| `render_frames` | `render_frames(job: &FramesJob, progress) -> Result<FramesSummary, Error>` | A sequence: every Nth frame, a file pattern, PNG, JPEG or WebP. |
| `scale_to` | `scale_to(entry, composition, extensions, width, height) -> Result<f32, Error>` | The scale that makes the composition `width`x`height`. Other proportions are refused. |
| `Encoding` | fields `preset`, `tune`, `gop`, `max_rate`, `pixel_format`, `audio_bitrate`, `loop_count`, `draft`, `muted` | Encoder settings of a video render, on `RenderJob.encoding`. |
| `Crop` | `Crop::new(x, y, width, height)` | The region a still keeps, in frame pixels. |
| `AudioSummary` | fields `output`, `duration_s`, `elapsed` | What `render_audio` wrote. |
| `nsh_media::Preset`, `Tune`, `PixelFormat` | enums | The values of `Encoding`. |
| `nsh_media::encode_audio` | `encode_audio(output, audio, duration_s, bitrate, cancelled)` | Mixes clips into a `.wav`, `.mp3` or `.m4a`. |
| `nsh_media::encode_webp` | `encode_webp(frame, quality) -> Result<Vec<u8>, MediaError>` | One lossy WebP through ffmpeg's libwebp. |
| `nsh_media::crop` | `crop(frame, x, y, width, height) -> Result<Frame, MediaError>` | A region of a frame. |
| `ImageSequence::webp`, `ImageSequence::with_pattern` | `webp(dir, quality)`, `with_pattern(self, pattern) -> Result<Self, MediaError>` | WebP sequences and file names such as `shot-%04d.png`. |

## Flags

| Flag | On | Values | Notes |
|---|---|---|---|
| `--codec` | render | `h264`, `hevc`, `hevc-alpha`, `prores-proxy`, `prores-lt`, `prores-422`, `prores-hq`, `prores4444`, `vp9`, `av1`, `webp`, `apng`, `gif` | `prores` is `prores-hq`. The default comes from the extension. |
| `--preset` | render | `ultrafast` to `veryslow` | x264 and x265 names; SVT-AV1 preset 12 to 0; VP9 and AV1 `cpu-used` 8 to 0. Software only. |
| `--tune` | render | `film`, `animation`, `grain`, `stillimage`, `fastdecode`, `zerolatency` | H.264 takes all; HEVC takes no `film` or `stillimage`. |
| `--gop` | render | 1 or more | Keyframe interval for H.264, HEVC, VP9 and AV1. |
| `--max-rate` | render | `12M`, `8000k`, bits per second | H.264 and HEVC; the VBV buffer is twice the rate. |
| `--pixel-format` | render | `yuv420p`, `yuv420p10`, `yuv422p10`, `yuv444p` | H.264 and HEVC take all four; VP9 also `yuva420p` for alpha; AV1 takes the 4:2:0 two. |
| `--audio-bitrate` | render | `192k`, bits per second | AAC, Opus and MP3. WAV is uncompressed and refuses it. |
| `--loop-count` | render | 0 to 65535 | GIF, animated WebP and APNG. It counts plays: 1 plays once, 0 loops forever (the default). A GIF gets its loop count from the play count, so 1 writes no loop block. |
| `--muted` | render | | No sound track, even when the composition has audio. |
| `--segments` | render | `N` from 2 to 128, or `auto`; `1` is off | Encodes the video as N segments of equal length (the first ones one frame longer when N does not divide the frames; fewer when the video has fewer frames than N). Up to N segments are encoded at once, each by its own ffmpeg, and joined with a stream copy: the frames are those of one render and the sound is mixed once over the join. `auto` cuts segments of at least two seconds, at most 128, and encodes `--concurrency` at a time. Needs software H.264, HEVC, VP9 or AV1 through ffmpeg: `--encoder native`, `--hardware videotoolbox`, an `auto` that resolves to VideoToolbox (use `--hardware software`), ProRes, GIF and the other codecs are refused before anything is written. |
| `--draft` | render, still, frames | | Half size. Video sides are rounded to even pixels so 4:2:0 encodes. A software video also gets the fastest preset unless `--preset` is given. |
| `--size` | render, still, frames | `720p` (1280x720), `1080p`, `4k` (3840x2160), `WxH` | Keeps the composition's proportions and is refused otherwise. Conflicts with `--scale`. |
| `--every` | frames | 1 or more | Writes the frames whose index is a multiple of N, counting from frame 0. Each file is named by its composition frame: `frame-00000.png`, `frame-00003.png`, and so on. A `--frames` range with no multiple of N is an error. |
| `--image-format` | frames | `png`, `jpeg`, `webp` | `--format` still works. JPEG and WebP use `--quality`. |
| `--frame-pattern` | frames | `shot-%04d.png` | One placeholder, a file name only, with the extension of the format. |
| `--crop` | still | `x,y,w,h` in pixels | Must fit inside the frame, or nothing is written. |

A `.mkv` output takes H.264, HEVC, VP9 and AV1. `.webp` and `.apng` outputs are animations with no sound.

A `.wav`, `.mp3` or `.m4a` output is sound only. `render` takes `--frames` for it and refuses the video flags (`--codec`, `--preset`, `--size`, `--loop-count` and the rest) for it, and `--muted`, which would leave nothing to write.

Opaque 8-bit 4:2:0 H.264, HEVC, VP9 and AV1 video takes NV12 from the painter threads, so ffmpeg gets 1.5 bytes a pixel instead of 4. The chroma is a 2x2 box average and the colour conversion is BT.709 limited range; the converter matches a scalar reference exactly. On grey and white content the decoded video stays within 2 levels per channel of the RGBA path's at lossless quality. On coloured content the box average differs from the RGBA path's swscale chroma filter at colour edges: a 64x48 colour gradient with text differs by up to 13 levels, and an ffmpeg testsrc2 colour-bars frame at 320x180 by up to 33, so the 2-level bound does not hold there. At the default crf 18 the two paths differ more, up to 42 levels on the grey fixture, because each encode quantises its own input. `--frame-hashes` keeps the RGBA path, so the hashes stay those of RGBA pixels.

Alpha: a transparent background (`background="transparent"`) keeps its alpha in VP9 (`yuva420p`), animated WebP and APNG, `hevc-alpha` and ProRes 4444. GIF keeps only a 1-bit transparency. Other codecs composite the frame over opaque black. `--pixel-format` that drops the alpha of a transparent composition in VP9 is refused.

## Limits

- `--encoder native` refuses `--preset`, `--tune`, `--gop`, `--max-rate`, `--pixel-format`, `--audio-bitrate` and `--loop-count` with `needs ffmpeg`. `Auto` falls back to the native encoder only without ffmpeg, and then refuses them the same way.
- With `--hardware auto`, any of `--preset`, `--tune`, `--gop`, `--max-rate` or `--pixel-format` selects the software encoder. `--hardware videotoolbox` with them is refused.
- Named sizes are 16:9 landscape. A portrait or square composition takes `WxH`.
- Each needs an ffmpeg encoder: AV1 libsvtav1 or libaom-av1, animated WebP libwebp_anim, APNG apng, MP3 libmp3lame, WebP stills libwebp. A missing one is named in the error.
- Animated GIF, WebP and APNG have no sound; GIF stays at 50 fps or below.
- `--segments` steps the composition once, in order, on one thread. Every segment shares one painter pool, and the queue between the engine and the painters holds two tasks a painter, so stepping waits for painting and the display lists held in memory stay bounded however long the video is. Each frame goes to the segment encoder that owns it.
- VP9 always runs with 4 threads, so its bytes match across machines. A different thread count gives different bytes for the same render.
- WebP frames and stills start one ffmpeg per image. They are much slower than PNG.
- NVENC, QSV, VAAPI and AMF are not added. The Windows and Linux native encoders were not run for these options.

## Checked

A composition at `examples/features/output.tsx` rendered at frames 0, 45, 90, 130, 170, 230, 270 and 299. A still at frame 130 with the current binary:

```sh
nsh-motion still examples/features/output.tsx -o frame.png --frame 130
```

It prints the output path, the frame number, the size and the time taken.

Loop counts were checked against the headers that ffmpeg 9.0.2 wrote: a GIF with `-loop -1` has no NETSCAPE block, and `-loop 2` writes 2 repeats; an animated WebP with `-loop 3` writes ANIM loop count 3; an APNG with `-plays 3` writes acTL plays 3. VP9 with `-threads 4` gave the same decoded frames at 4 and 8 threads, and different ones at 1.

The ffmpeg argument vectors for the new encoders were run directly with ffmpeg 9.0.2: APNG with `-pred mixed -plays`, animated WebP with `-lossless 0 -quality 90 -loop 0`, SVT-AV1 with `-preset`, `-crf 32 -b:v 0` and `-g`, VP9 with `-row-mt -threads -tile-columns 2 -cpu-used`, x264 at 10-bit with `-tune animation -maxrate -bufsize`, x265 at 4:4:4 with `-tune grain`, ProRes Proxy, MP3 and WebP stills. The CLI flags above are not run end to end in this document.
