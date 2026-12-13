# Video clips

Clips from a file are decoded natively, frame by frame. Each decoder reads on its own thread, up to 6 frames ahead of the
frame being painted, and the frames queued ahead take about 32 MB across the running decoders. `<Video>` shows the clip's
frame at each composition frame, with its sound unless muted. `<AnimatedImage>` plays an animated GIF, WebP or APNG the
same way, with each frame shown for its own delay. `useMediaInfo` reads a file's length and streams.

| Export | Signature | Purpose |
| --- | --- | --- |
| `Video` | `(props: VideoProps) => JSX` | Shows the clip at the composition's time. Sound is mixed in unless `muted`, `reverse` or `freezeAt` is set. |
| `VideoProps` | type | `src`, `style`, `trimStart`, `trimEnd`, `playbackRate`, `muted`, `loop`, `reverse`, `freezeAt`, `resizeMode`, and the sound options of `SoundProps` (`volume`, `fadeIn`, `fadeOut`, `pan`, `pitch`, `lowpass`, `highpass`; see the audio page). |
| `VideoSource` | type | `string` (an imported file or a path string) or `{ url }` (an imported asset). |
| `AnimatedImage` | `(props: AnimatedImageProps) => JSX` | A `.gif`, `.webp` or `.apng` file: muted, and looped unless `loop={false}`. |
| `AnimatedImageProps` | type | The picture props of `VideoProps`: no `muted` and no sound options. |
| `useMediaInfo` | `(src: string) => () => MediaInfo \| null` | An accessor over the file's length and streams. `null` in the live preview. Throws when the file cannot be read. |
| `MediaInfo` | type | `duration` (seconds), `hasAudio`, `hasVideo`, `width`, `height`, `fps` (`null` when the file states none). |

Props of `Video`:

- `playbackRate`: a number, or a function of the local frame that returns a positive speed for that frame. A function is
  read once for every frame when the clip mounts, and the clip's time is the running sum, so a change of speed never
  jumps the picture. A function needs a sequence with a `durationInFrames`.
- `trimStart`, `trimEnd`: the span of the clip that plays, in seconds of the clip.
- `loop`: repeats the span (`trimStart` to `trimEnd`, or to the file's end) until the sequence ends. Needs the file's
  length, which a render reads before its first frame.
- `reverse`: shows the span from its end back to its start: the first composition frame shows the span's last frame. Without
  `trimEnd` it needs the file's length. With `loop`, each pass runs backwards.
- `freezeAt`: a local frame. From that frame on, the picture holds.
- `volume`: a number from 0 to 4, or a function of the local frame returning 0 to 4. A function is sampled once when the clip mounts and
  kept as at most 64 points joined by straight lines, as `<Audio>` keeps its own envelope.

Sound:

- Without `muted`, `reverse` or `freezeAt`, the sound is posted. Without `loop`, one clip plays from the start of
  the sequence. With `loop`, one clip plays per pass, up to 1,000 passes.
- A constant `playbackRate` retimes the sound with its pitch kept unless `preservePitch` is false: the sound plays at the rate times the rate of the enclosing `<Sequence>`s, and that product must be from 0.01 to 100 or the render throws. A `playbackRate` function plays no sound: it throws unless `muted` is set. Inside a `<Loop>` the sound plays once per loop pass.
- Inside a `<Sequence>` with `trimBefore`, the sound starts `trimBefore` frames into the clip, at the clip's own `playbackRate`.
- A file without an audio track is silent.

Limits:

- `loop`, `reverse` and a `playbackRate` function need a sequence with a finite length.
- `trimEnd` past the file's length fails the render with `loop` or `reverse`: the span would never wrap.
- In the live preview the length is not read: `loop` does not wrap, and `reverse` without `trimEnd` plays forward.
- `AnimatedImage` accepts only `.gif`, `.webp` and `.apng` sources, checked on the path before any `?` or `#`. Other files throw. An animated file with no container
  duration (WebP and APNG often have none) is as long as its last frame time plus that frame's delay. A file with one frame and
  no delay has no length and throws.
- `.apng` is not an importable asset: pass it as a path string, such as `src="./anim.apng"`.
- A `src` is an imported file, a path, an `asset:/` URL or an `http(s)` URL. An `http(s)` URL downloads only with `--allow-network` (see `nsh-motion skill fonts`, Remote sources).

Snippet: a clip looped with sound, its length read by `useMediaInfo`. Rendered as a complete entry.

```tsx
import { mount, Text } from "nsh";
import { AbsoluteFill, Composition, Video, useMediaInfo, useVideoConfig } from "nsh-motion";
import clip from "./assets/clip.mp4";

function Scene() {
  const length = useMediaInfo(clip);
  const { fps } = useVideoConfig();
  return (
    <AbsoluteFill style={{ backgroundColor: "#0b1020", alignItems: "center", justifyContent: "center" }}>
      <Video src={clip} loop trimEnd={1.5} volume={0.6} style={{ width: 960, height: 540 }} />
      <Text style={{ color: "#f8fafc", fontSize: 40, marginTop: 24 }}>{`${(length()?.duration ?? 0).toFixed(1)} s clip, fps ${fps}`}</Text>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="snippet-a" width={1920} height={1080} fps={30} durationInFrames={90} component={Scene} />);
```

Snippet: a speed curve, a reversed loop, a frozen frame and a GIF. Rendered as a complete entry.

```tsx
import { mount } from "nsh";
import { AbsoluteFill, AnimatedImage, Composition, Video, interpolate } from "nsh-motion";
import clip from "./assets/clip.mp4";
import pulse from "./assets/pulse.gif";

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#0b1020", flexDirection: "row", flexWrap: "wrap", alignContent: "flex-start", gap: 32, padding: 48 }}>
      <Video src={clip} muted style={{ width: 800, height: 450 }} playbackRate={(frame) => interpolate(frame, [0, 120], [0.25, 1], { extrapolateRight: "clamp" })} />
      <Video src={clip} muted reverse loop trimEnd={2} style={{ width: 800, height: 450 }} />
      <AnimatedImage src={pulse} style={{ width: 320, height: 180 }} />
      <Video src={clip} muted freezeAt={30} style={{ width: 800, height: 450 }} />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="snippet-b" width={1920} height={1080} fps={30} durationInFrames={120} component={Scene} />);
```

The reel `examples/features/video.tsx` combines these features in one 1920x1080 composition of 8 s.
