# Studio

`nsh-motion preview --exact ENTRY` serves the composition's frames from the renderer's own stepper and painter, so a frame in the page is the picture a render writes for that frame. The page is one HTML file with no external requests. It listens on 127.0.0.1 unless `--host` names another address, checks the Host and Sec-Fetch-Site headers, and never writes to the TSX source. `--system-fonts` and `--motion-blur N` paint as `render` does with them.

## Page

- **Picture**: fit, 50, 100 and 200 %, pan by dragging; checkerboard behind the frame; action and title safe areas.
- **Timeline**: one row per `<Sequence name>`, `<Audio>` and `<Video>`, with frames and seconds on the ruler. Click or drag the ruler to seek; Ctrl and the wheel zoom; the playhead follows the frame.
- **Waveform and filmstrip**: each sound bar draws the mixed audio's waveform; Filmstrip adds twelve small frames along the ruler.
- **Range**: `[` sets the in point and `]` the out point at the playhead; `\` clears both; loop wraps inside the range.
- **Transport**: play and pause, step, one second jumps, start and end, rate 0.25 to 2x, loop, sound with mute and volume, full screen, frame counter and time.
- **Props**: a form generated from the composition's schema: numbers with a slider and a field, enums as a choice, booleans as a switch, colours as a swatch and hex field, strings, optional strings and arrays of strings. Edits rebuild the composition and keep the frame and the range; the URL holds them while they fit in 4 KB (`?props=`), and the server keeps the last props it built with. Reset returns to the schema's defaults, and Copy JSON copies the current props.
- **Props** strings with `multiline` or `rows` (`Schema.textarea`) get a text area. Save props writes the props to `<entry dir>/<id>.props.json`, or to the `--props @file` file.
- **Layers**: the paused frame's layers as a tree with kind, colour, text and size. Inspect (`i`) makes a click on the frame select the layer under the pointer, outline it, and post it to `/api/selection`.
- **Export**: Render renders this composition into the project (`out/<id>.mp4` by default) with a codec (H.264, HEVC, ProRes 4444, GIF, WebP), a size, draft quality and all frames or the in-to-out range, shows its progress and offers the file. Copy render command copies the `nsh-motion render` command for this composition with these props. Download still saves the current frame.
- **Errors**: a failed build or frame shows the message and a code frame of the source line it names, and keeps the last good picture.
- **Console**: the app's log lines, newest last; a line repeated in a row counts up as `(xN)`. The page checks for new lines every 2 seconds while it is visible; the badge counts the lines logged since the Console tab was last open.

Keys: `space` play or pause; `,` and `.` a frame back and forward (`←` and `→` too); `shift` with the arrows jumps one second; `<` and `>` jump one second; `home` and `end`; `[`, `]`, `\` range; `l` loop; `m` mute; `f` full screen; `c` checkerboard; `g` safe areas; `i` inspect; `+`, `-` and `0` the timeline's zoom; `?` the list.

## Data behind the page

| Route | Answer |
|---|---|
| `/api/state` | version, compositions with schema, selected id, props of the build, error (with `frame`), `console` lines and `consoleTotal`, the count of lines ever logged |
| `/api/timeline/{version}/{id}` | fps, length, default props, and `tracks`: `{kind: sequence\|audio\|video, name, from, end, depth, sound}` in frames; `sound` is true for a clip that plays sound |
| `/frame/{version}/{id}/{frame}.png?scale=` | one frame; a newer request supersedes an older one |
| `POST /api/props` | the props object as the JSON body, merged into the next build; 64 KB at most. A GET is refused with 405 |
| `/audio/{version}/{id}.wav` | the composition's sound as WAV, with byte ranges; 404 when it has none |
| `/api/events` | server-sent events: the version after each build |
| `/api/waveform/{version}/{id}?buckets=200` | `{buckets, rms, durationSeconds}`: peak and RMS levels from 0 to 1 of the mixed audio; 404 when it has none |
| `/api/inspect/{version}/{id}/{frame}?x=&y=` | the frame's layers: `nodes` of `{id, parent, depth, kind, bounds: {x, y, w, h}, text, color, opacity}` in composition pixels, and `hit`, the node under the point |
| POSTs | every POST is sent as `application/json`; another Origin is refused |
| `POST /api/selection`, `/api/selection` | the picked layer as `{composition, frame, node}`, or `null`; a GET reads it back |
| `POST /api/props/save` | `{composition, props}`; writes the props file and answers its `path` |
| `POST /api/render`, `/api/render/status`, `/api/render/file`, `POST /api/render/cancel` | `{composition, output, codec, scale, draft, frames: {first, last}, props}` starts a render; the status is `{state: idle\|running\|done\|failed\|cancelled, frame, total, output, error}`; the file is served once done |

The timeline is taken from posts that the studio build makes while `<Sequence>`, `<Video>` and each composition mount. A render never makes them, so a render has no timeline data.

## Exports

| Module | Export | Signature | Purpose |
|---|---|---|---|
| `player.tsx` | `PlayerOptions` | type | The inputs of `createPlayer`: `entries`, `start`, `autoPlay`, `loop`, `inFrame`, `outFrame`, and the three callbacks. |
| `player.tsx` | `PlayerState` | type | One player's signals and actions: `frame`, `playing`, `rate`, `inPoint`, `outPoint`, `play`, `pause`, `seek`, `step`, `setRate`, and more. |
| `player.tsx` | `createPlayer` | `(options: PlayerOptions) => PlayerState` | Makes a player's state. It stops its schedule when its owner ends. |
| `player.tsx` | `PlayerController` | type | The handle a `<Player controller>` attaches to. |
| `player.tsx` | `createPlayerController` | `() => PlayerController` | Makes a handle. Its reads are reactive and safe before attachment; its commands throw until a player attaches. |
| `player.tsx` | `attachPlayerController` | `(controller: PlayerController, state: PlayerState \| null) => void` | Attaches a player's state to a handle, or detaches it with `null`. |
| `player.tsx` | `previewWindow` | `(state: PlayerState) => () => JSX.Element` | The view the preview window shows over a state. |
| `player.tsx` | `PlayerSize` | type | `width`, `height`, `fps`, `durationInFrames`. |
| `player.tsx` | `PlayerProps` | type | The props of `<Player>`, listed in `docs/api.md`. |
| `player.tsx` | `Player` | `<P>(props: PlayerProps<P>) => JSX.Element` | An embedded player with a stage, a scrub bar and transport. |
| `player.tsx` | `ThumbnailProps` | type | The props of `<Thumbnail>`: a size, `component`, `frame`, `inputProps`, `style`. |
| `player.tsx` | `Thumbnail` | `<P>(props: ThumbnailProps<P>) => JSX.Element` | One frame of a composition, as a still. |
| `playback.ts` | `PLAYBACK_RATES` | `readonly number[]` | The rates the transport offers: 0.25, 0.5, 1 and 2. |
| `playback.ts` | `FrameRange` | type | `{first, last}`, both frames included. |
| `playback.ts` | `PlaybackStep` | type | `{frame, playing}`: the frame a tick reaches and whether playback goes on. |
| `playback.ts` | `frameAt` | `(startFrame, elapsedMs, fps, rate) => number` | The frame elapsed time reaches from a start frame. |
| `playback.ts` | `playbackFrame` | `(startFrame, elapsedMs, fps, rate, range, loop) => PlaybackStep` | The frame and state of a tick: it wraps inside the range when `loop`, and stops at its last frame otherwise. |
| `playback.ts` | `clampFrame` | `(frame, duration) => number` | A frame inside `0` to `duration - 1`, rounded. |
| `playback.ts` | `clampMarks` | `(inPoint, outPoint, duration) => {inPoint, outPoint}` | The marks inside the composition, with the out point not before the in point. |
| `playback.ts` | `playRange` | `(inPoint, outPoint, duration) => FrameRange` | The frames playback covers: the whole composition unless marks are set. |
| `playback.ts` | `timecode` | `(frame, fps) => string` | `mm:ss.ff`, where `ff` counts frames inside the second. |
| `playback.ts` | `playheadLabel` | `(frame, fps, duration) => string` | The readout: `00:02.13 \| 73 / 150`. |
| `playback.ts` | `fitStage` | `(width, height, boxWidth, boxHeight) => {scale, left, top}` | Where a composition sits, scaled and centred in a box. Zero when a size is not positive. |
| `preview.ts` | `previewState` | `PlayerState` | The preview window's playhead. It is top-level, so a hot reload keeps the frame and the marks. |

The TSX additions are `<Sequence name="…">`, which labels a track in the studio's timeline (a render ignores it), and `controller`, `clickToPlay`, `spaceKey`, `inFrame`, `outFrame` and the callbacks of `<Player>`.

## Snippets

Run in this repository, as the page would show it:

```sh
nsh-motion preview --exact examples/features/studio.tsx
nsh-motion still examples/features/studio.tsx -o studio.png --composition studio --frame 100 --size 960x540
```

The second line renders one frame of the example, which has five named sequences (`Intro`, `Rows`, `Sound`, `Playhead`, `Outro`), a sound clip for each tick, and a background track. Its schema drives the form.

A player in an app. This file bundles and evaluates with `nsh-motion-dev dev`; it has no composition, so the dev command stops there:

```tsx
import { mount, Text, View } from "nsh";
import { AbsoluteFill, useCurrentFrame } from "nsh-motion";
import { Player, Thumbnail, createPlayerController } from "nsh-motion/player";

const controller = createPlayerController();

function Clip(props: { label: string }) {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{ backgroundColor: "#101820", alignItems: "center", justifyContent: "center" }}>
      <Text style={{ color: "#ffffff", fontSize: 72 }}>{props.label + " " + Math.floor(frame())}</Text>
    </AbsoluteFill>
  );
}

mount(() => (
  <View style={{ flex: 1, padding: 24, gap: 16 }}>
    <Player
      component={Clip}
      inputProps={{ label: "Intro" }}
      width={1920}
      height={1080}
      fps={30}
      durationInFrames={90}
      controller={controller}
      inFrame={15}
      outFrame={75}
      loop
      clickToPlay
      spaceKey
      onFrame={(frame) => frame}
      onEnded={() => controller.seekTo(15)}
    />
    <Thumbnail component={Clip} inputProps={{ label: "Still" }} width={1920} height={1080} fps={30} durationInFrames={90} frame={45} />
    <Text style={{ color: "#94a3b8" }}>{"frame " + controller.currentFrame()}</Text>
  </View>
));
```

## Limits

- Props live in the server's memory and in the page's URL, and the page posts them on each change. They are not written to the source; Save props writes them to a JSON file.
- Each build steps every frame of the composition once to collect the timeline, so a long composition takes longer to build. The timeline is kept per version and cleared on the next build.
- Sound is one WAV per version, made by the render's audio path, so it is the same mix a render writes. Mute and volume act in the page only.
- Every `<Video>` is a `video` track named by its file, whether or not it plays sound; `<Audio>` clips are `audio` tracks.
- A rapid seek cancels the page's older frame requests and keeps the newest.
- Players in an app do not play sound: `<Audio>` renders nothing there.
- The studio does not edit the source or keep keyframes. One render runs at a time, and its output must be inside the entry's directory.
- Bound to the network with `--host`, anyone who reaches the port can render and write props files into the project.
