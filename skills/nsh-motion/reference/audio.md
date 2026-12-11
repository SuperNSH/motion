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
- A `<Video>` plays its sound at any `playbackRate` from 0.5 to 2 only with ffmpeg; `muted` removes the sound.
