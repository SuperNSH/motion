# My motion video

A headless video project: every visual is a function of the frame, so a render
is reproducible.

## Render

```sh
nsh-motion render video.tsx -o out.mp4
```

Useful flags:

```sh
nsh-motion render video.tsx -o out.mp4 --frames 30-89   # a range only
nsh-motion render video.tsx -o out.mp4 --scale 0.5      # half resolution
nsh-motion still  video.tsx -o poster.png --frame 42
nsh-motion frames video.tsx -o frames/ --frames 0-29    # PNG sequence
nsh-motion preview video.tsx                            # live preview window
nsh-motion preview video.tsx --video --watch            # half-scale MP4, re-renders on edit
nsh-motion compositions video.tsx                       # list the compositions
```

Review without opening the video:

```sh
nsh-motion strip video.tsx -o sheet.png --every 1s      # contact sheet, each frame labelled
nsh-motion check video.tsx                              # clipped or tiny text, blank or frozen spans, pops, audio
nsh-motion check video.tsx --json                       # one JSON object; exits 1 on an error
nsh-motion bench video.tsx --concurrency 1,2,4,8        # time per painter count
nsh-motion diff old.mp4 new.mp4 --threshold 0.98        # per-frame similarity; exits 1 below the threshold
```

`ffmpeg` and `ffprobe` are needed for `inspect`, `<Video>` clips, `--encoder ffmpeg` and Opus audio. They must be on
`PATH`, or set `FFMPEG` and `FFPROBE`. Without ffmpeg, `render` uses the platform's native encoder when it has one for the
codec. `preview --video` opens its MP4 with the system's default player.

## Edit

`video.tsx` mounts one `<Composition>`. Read `useCurrentFrame()` only
inside JSX expressions: NSH calls components untracked, so a value read once at
the top of a component never updates. `<Sequence>` mounts its children only
inside its range and gives components the rebased frame through
`useCurrentFrame()`; an inline expression in the parent's JSX keeps the parent
frame (same as Remotion).
