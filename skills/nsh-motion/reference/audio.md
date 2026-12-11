# Audio

## Mixing

`<Audio>` and `<Video>` take the same sound options, and each element checks its options when it mounts. A bad value throws, naming the element, the option, its range and the value it got.

| Export | Signature | Purpose |
| --- | --- | --- |
| `duck` | `duck(options: { under: { from: number; to: number }[]; to: number; fade?: number }): VolumeCurve` | A volume function that drops the clip to `to` (0 to 1) inside each `under` span. It fades down over `fade` frames (default 8) before a span and back up over the same number of frames after it. Frames are the clip's own, from 0 where it starts. Overlapping spans take the lower level. |
| `crossfade` | `crossfade(options: { at: number; duration: number }): { fadeOut: VolumeCurve; fadeIn: VolumeCurve }` | Two equal-power volume functions over `duration` frames from `at`: `fadeOut` falls from 1 to 0 for the outgoing clip, `fadeIn` rises from 0 to 1 for the incoming one. `duration` is above 0. |
| `VolumeCurve` | `(frame: number) => number` | The type of a volume function. It returns 0 to 4 per frame of its clip. |

Sound options, on `<Audio>` and `<Video>`:

| Prop | Range | Meaning |
| --- | --- | --- |
| `volume` | 0 to 4, or a function of the clip's frame | Gain; 1 is the file's level. A function is sampled at each frame of the clip. |
| `fadeIn`, `fadeOut` | frames, 0 or more | A raised-cosine rise from silence and fall to silence. The fade is folded into the clip's gain. `fadeIn` starts at the clip's start. `fadeOut` ends at the clip's `trimEnd` when set, else at the end of its sequence or the composition; a file shorter than that does not fade out at its own end. |
| `pan` | -1 to 1 | Stereo position. Constant power: the centre is unchanged and a mono clip keeps its power at every position. |
| `playbackRate` | 0.5 to 2 | Speed, with the pitch kept. For `<Video>` the same value is the picture's speed. Needs ffmpeg. |
| `pitch` | -12 to 12 semitones | Pitch shift with the length kept. Needs ffmpeg. |
| `lowpass`, `highpass` | 1 to 23999 Hz | Filter cutoffs. Need ffmpeg. |

`<Composition audio={{ loudness: -14 }}>` normalizes the whole mix to that integrated loudness, in LUFS from -70 to -5. Needs ffmpeg. The first pass measures the mix, the second applies one gain, so the result is the target within a fraction of a LU. The measurement covers the frames being rendered, so a `--frames` range gets its own gain and differs from the same frames of a full render. A mix shorter than 0.4 s has no measurable loudness: it is measured with one second of silence after it, so its gain is approximate. A silent mix is an error.

Inside `<Loop>`, each pass posts its own clip from the frame the pass starts, and a loop has at most 1000 passes: a loop that the composition's length fits in fewer passes posts only those. A `<Sequence>` inside a loop plays its span (its `from` and `durationInFrames`) in every pass. A loop nested in another loop refuses sound. A mix with more clips than fit in one command-line argument (about 100 clips of a loop) is handed to ffmpeg from a file with its `-/filter_complex` option; an ffmpeg without that option fails with its own "Unrecognized option" error.

Snippet (rendered with `nsh-motion render --out snip1.mp4 video.tsx`, 4.0 s of video and audio):

```tsx
import { mount, Text } from "nsh";
import { AbsoluteFill, Audio, Composition, Sequence, crossfade, duck, useCurrentFrame } from "nsh-motion";

const speech = duck({ under: [{ from: 30, to: 90 }], to: 0.2, fade: 8 });
const swap = crossfade({ at: 60, duration: 30 });

function Scene() {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{ backgroundColor: "#0b0d12" }}>
      <Text style={{ color: "#f8fafc", fontSize: 72 }}>{`frame ${frame()}`}</Text>
      <Audio src="assets/pad.wav" volume={speech} fadeIn={15} />
      <Audio src="assets/voice.wav" from={30} />
      <Sequence from={0} durationInFrames={90}>
        <Audio src="assets/pad.wav" volume={swap.fadeOut} />
      </Sequence>
      <Sequence from={60} durationInFrames={90}>
        <Audio src="assets/pad.wav" volume={swap.fadeIn} />
      </Sequence>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="snippet-one" width={640} height={360} fps={30} durationInFrames={120} component={Scene} />);
```

Limits:

- `volume` above 1 is mixed by ffmpeg. The macOS native encoder accepts gains of 1 or less: a `volume` above 1, or a fade, duck or volume function whose gain reaches above 1, is refused with an error that names `--encoder ffmpeg`.
- The macOS native encoder cannot pan, so a panned clip there is refused with the same hint.
- `playbackRate`, `pitch`, `lowpass`, `highpass` and `audio.loudness` are refused by every native encoder with an error that names `--encoder ffmpeg`.
- The pitch shift resamples and then time-stretches the clip (ffmpeg's `asetrate` and `atempo`). Large shifts on transient material smear; there is no formant correction.
- The exact preview's audio file applies speed, pitch, pan and filters, but not the composition's loudness.
- Sound follows the playback rate: an `<Audio>` or `<Video>` sound plays at its own `playbackRate` times the rate of the enclosing `<Sequence>`s, from 0.5 to 2, only with ffmpeg; a product outside that range throws, naming both rates. A `<Video>` at another speed needs `muted`, which removes the sound.
- Inside a `<Sequence>` with `trimBefore`, a clip starts `trimBefore / fps` seconds further into its source (times its own `playbackRate`), and a sound that would start before the composition's first frame throws.

## Reacting to sound

The sound is read once, at the composition's frame rate, and every frame of a render sees the same numbers. Read the
hooks and components in JSX; their values change with the frame.

| Export | Signature | Gives |
|---|---|---|
| `useAudioData` | `(src: string, options?: AudioDataOptions) => () => AudioData` | `at(frame)` returns the frame's `volume` (RMS), `peak` and `bands`, each 0 to 1 |
| `useBeats` | `(src: string) => Beats` | `bpm`, `beats` (seconds), `beatAt(frame)` (index of the last beat, -1 before the first) and `pulse(frame, decay?)` (1 on a beat, falling) |
| `useSilences` | `(src: string, options?: SilenceOptions) => () => readonly SilenceSpan[]` | the quiet spans of at least `minSeconds`, as `{ start, end }` in seconds |
| `Spectrum` | `(props: SpectrumProps) => JSX.Element` | log-spaced bands as `bars`, a `line`, a `circle` or `mirror`ed bars |
| `Waveform` | `(props: WaveformProps) => JSX.Element` | the whole sound as min/max bars, the part up to `progress()` in full colour |
| `VolumeMeter` | `(props: VolumeMeterProps) => JSX.Element` | the released volume on a dB scale, -50 dBFS empty to 0 dBFS full, and a peak marker held for 0.6 s |
| `BeatPulse` | `(props: BeatPulseProps) => JSX.Element` | a disc that swells on each beat and falls back before the next |

Types: `AudioSample`, `AudioData`, `AudioDataOptions` (`bands`, 1 to 64, default 32), `Beats`, `SilenceSpan`,
`SilenceOptions` (`threshold` in dBFS, default -50; `minSeconds`, default 0.5), `SpectrumKind`, `SpectrumProps`,
`WaveformProps`, `VolumeMeterProps`, `BeatPulseProps`.

`Spectrum` takes `src`, `bands` (default 32), `kind` (default `bars`), `color`, `release` (seconds for a band to
fall, default 0.12) and `style` (the canvas size, default 960 x 320). `Waveform` takes `points` (default 160) and a
`progress` function returning 0 to 1. `VolumeMeter` takes `orientation` (`vertical` or `horizontal`), `release`
(seconds, default 0.15) and `style` (default 48 x 360, or 360 x 48 horizontal). `BeatPulse` takes `size` (default 240,
the side of the square canvas) and `style`, which positions it; its `style` is merged over the square size.

### Example

A scene with a spectrum and a beat disc. It renders with `nsh-motion still` on any frame:

```tsx
import { mount } from "nsh";
import { AbsoluteFill, BeatPulse, Composition, Spectrum } from "nsh-motion";

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#060913" }}>
      <Spectrum src="assets/groove.m4a" kind="bars" bands={48} color="#38bdf8" style={{ width: 1728, height: 360, position: "absolute", left: 96, top: 340 }} />
      <BeatPulse src="assets/groove.m4a" size={160} color="#f472b6" style={{ position: "absolute", left: 96, top: 80 }} />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="pulse" width={1920} height={1080} fps={30} durationInFrames={300} component={Scene} />);
```

A readout that reads the tempo and the beat the frame is on:

```tsx
import { mount, Text } from "nsh";
import { Composition, useBeats, useCurrentFrame } from "nsh-motion";

function Tempo() {
  const frame = useCurrentFrame();
  const beats = useBeats("assets/groove.m4a");
  return <Text style={{ color: "#f8fafc", fontSize: 32 }}>{`${Math.round(beats.bpm)} BPM, beat ${beats.beatAt(frame()) + 1}`}</Text>;
}

mount(() => <Composition id="tempo" width={640} height={80} fps={30} durationInFrames={60} component={Tempo} />);
```

The full page of every component is `examples/features/analysis.tsx`.

### Limits

- Decoding runs the ffmpeg binary: `FFMPEG` when set, otherwise `ffmpeg` on `PATH`. Every hook and component on this page
  needs it, even in a render that uses no other ffmpeg feature. The first audio stream is read as mono at 22.05 kHz.
  A file longer than 20 minutes, or one without an audio stream, fails the render with `ERR_MOTION_COMPOSITION`; its
  message names the file and carries `ERR_MEDIA_AUDIO`.
- `useAudioData` covers the composition's frames; frames past the sound read as silent.
- The analysis reads the file's own timeline from its first sample at the component's frame 0. A component inside a
  `<Sequence>` reads its frame 0 at the sequence's start, so the analysis starts there. `<Audio>`'s `trimStart`,
  `playbackRate` and `loop` do not move the analysis: a visual beside a trimmed clip shows the file from its start.
- Bands are log-spaced from 40 Hz to Nyquist (11.025 kHz), tilted up 3 dB per octave and read as 0 at -60 dB.
- `useBeats` assumes one steady tempo between 60 and 180 BPM and does not follow tempo changes. Beats fall on sound
  only: a frame quieter than -50 dBFS carries no beat, so a silent stretch ends the beat chain. The beats form one
  chain, the one with the most onset energy, so a sound with a long silence reports only one of its parts. A silent
  sound, a sound shorter than about 2 seconds and a tempo under 60 BPM give `bpm` 0 and no beats. On a click track the
  beat times land within 10 ms of the clicks, the first click at 0 included.
- `useSilences` measures 10 ms RMS windows against `threshold`; a span ends at the first window above it.
- The decoded sound is kept per process for up to four files; the file added longest ago is dropped first. While a
  file stays among them, other components and the second engine reuse it, until its modification time or length
  changes.
- In a live app these hooks give their fallbacks: no volume, no bands, no beats.
