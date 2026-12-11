# Voice

Voice-over and transcription with the speech and recognition tools already on the machine. No network and no cloud voices.

`nsh-motion voice` turns a script into one WAV and the timings that `<Narration>` reads. `nsh-motion transcribe` turns audio into word-timed captions.

## Commands

| Command | Use |
|---|---|
| `nsh-motion voice SCRIPT -o voice.wav` | Writes a 48 kHz mono 16-bit WAV and its timings JSON. Options: `--voice NAME`, `--rate WPM` (50 to 600), `--engine auto\|say\|espeak\|piper\|powershell\|command`, `--command "tool {text} {out}"`, `--timings voice.json` (default: the output's name with `.json`; it must not be the script or the WAV, even through a link or a name that differs only in case). |
| `nsh-motion voices` | Lists the voices of each speech engine found. |
| `nsh-motion transcribe AUDIO -o captions.json\|.srt\|.vtt` | Writes word-timed captions. Options: `--engine auto\|whisper-cpp\|whisper\|command`, `--model PATH`, `--command "tool {audio} {out}"`. |
| `nsh-motion doctor` | Also reports the speech and transcription engines found. |

Engines: `say` (macOS), `espeak-ng`, `powershell` (Windows System.Speech), `piper` (needs `--voice` set to an `.onnx` model) and `command`. `auto` takes the first of say, espeak-ng and powershell that is on `PATH`. `transcribe` auto picks `whisper-cli` (whisper.cpp, needs `--model` with a ggml file) and then `whisper` (openai, model `base` unless `--model` names another). When neither is installed the error names both.

## Scripts

- `.txt` and `.md`: paragraphs separated by blank lines become scenes `scene-1`, `scene-2`, and so on. In `.md`, headings, list markers and code-fence lines are dropped.
- `.json`: an array of `{"id", "text", "voice"?, "pauseAfter"?}`. Ids are unique; other keys are refused. `pauseAfter` is from 0 to 600 seconds.
- A pause of 0.5 s follows each scene except the last. `pauseAfter` (seconds) replaces it.
- Silence at both ends of each scene is trimmed, keeping 20 ms.
- `say` checks `--voice` and each scene's `voice` against `say -v ?` before it synthesises anything, so a misspelt name is an error rather than another voice. A name matches in any letter case, either as listed (`Samantha (English (US))`) or by its short name (`Samantha`). The other engines take the name as given.
- Text reaches the engine as an argument or on stdin, never through a shell. `--command` splits its words on spaces and quotes, with no expansion. `{text}`, `{out}`, `{voice}` and `{rate}` are replaced inside one argument, so text with quotes or `$()` stays plain text. Without `{text}` the text goes to stdin. `{out}` is required.

## Timings

`voice` writes `{"duration", "wordTiming": "estimated", "scenes": [{"id", "text", "start", "end", "words": [{"text", "startMs", "endMs"}]}]}`. Scene times are seconds and word times are milliseconds, both from the start of the WAV.

Word times are estimates, not alignments. Each scene's measured length is split by syllable and punctuation weight, and a boundary snaps to a silence within 150 ms when one is near. No engine here gives exact word times, so `wordTiming` is always `estimated`.

The cache is `.nsh-motion/voice-cache` beside the output. Each scene is keyed by the blake3 hash of its engine, voice, rate and text, so an unchanged scene is not synthesised again; the command prints how many came from the cache. Every scene is read back from its stored 16-bit WAV, whether it was just synthesised or came from the cache, so the same script gives the same WAV either way. Cache entries are written under a `.partial` name and renamed into place, and a failed engine run leaves nothing behind in the cache.

## Captions from transcription

`transcribe` converts the audio to 16 kHz mono WAV with ffmpeg and reads:

- whisper.cpp JSON (`transcription` with `offsets`, in ms),
- openai whisper JSON (`segments`, with `words` or, without them, a segment's text with its time split by character count),
- or `{"words": [{"text", "startMs", "endMs"}]}`.

Annotations that whisper writes for silence or music, such as `[BLANK_AUDIO]` or `(music)`, are dropped. Cues break after 42 characters, after 4 s, or at a gap of 800 ms. `.srt` and `.vtt` use the cue times; `.json` keeps the words.

## TSX

| Export | Signature | Use |
|---|---|---|
| `Narration` | `<Narration timings={VoiceTimings} src="assets/narration.wav" volume? fadeIn? fadeOut? pan? pitch? lowpass? highpass?>children</Narration>` | Plays the WAV from frame 0 of its place and provides the scenes to its children. |
| `NarrationScene` | `<NarrationScene id="intro">children</NarrationScene>` | Mounts its children only in the window of scene `id`, as a `<Sequence>`. Needs a `<Narration>` above it. |
| `useScene` | `useScene(id: string): { from: number; durationInFrames: number }` | The scene's window in frames, for animation inside `<Narration>`. |
| `sceneSequence` | `sceneSequence(timings: VoiceTimings, fps: number, options?: { pad?: number }): { id, durationInFrames, offset }[]` | Series items, one per scene: `durationInFrames` is the window plus `pad` frames, and `offset` places each item at its scene's start. Add a `component` and pass them to `series()`. |
| `narrationDuration` | `narrationDuration(timings: VoiceTimings, fps: number): number` | Whole frames, rounded up; returned from `calculateMetadata`. |
| `narrationWords` | `narrationWords(timings: VoiceTimings): CaptionWord[]` | The words for `<Captions words={...}>` in the same composition. |

Types: `VoiceTimings`, `VoiceSceneTiming`, `SceneWindow`, `SceneSlot`, `NarrationProps`, `NarrationSceneProps`.

Scene windows round to whole frames. `playbackRate` is refused: `<Narration>` plays the WAV at 1x and the scene windows are timed at 1x, so a faster sound would drift from its scenes. `<Narration>` must be given the timings and the WAV from the same `voice` run; nothing checks that they match. The example `examples/features/voice.tsx` uses `narrationDuration`, `sceneSequence`, `useScene`, `narrationWords` and `<Captions>` together.

## Example

This composition was rendered and its frames at 0, 29, 30 and 59 checked. `tone.wav` is the test fixture; `narration.json` is the timings for it (two one-second scenes).

```tsx
import { mount, View } from "nsh";
import { AbsoluteFill, Composition, Narration, NarrationScene, narrationDuration, sceneSequence } from "nsh-motion";

import timings from "./narration.json";

function Box(props: { color: string; left: number }) {
  return <View style={{ position: "absolute", left: props.left, top: 100, width: 200, height: 200, backgroundColor: props.color }} />;
}

function Scene(props: { src: string }) {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Narration timings={timings} src={props.src}>
        <NarrationScene id="a">
          <Box color="#ff0000" left={100} />
        </NarrationScene>
        <NarrationScene id="b">
          <Box color="#00ff00" left={400} />
        </NarrationScene>
      </Narration>
    </AbsoluteFill>
  );
}

mount(() => (
  <Composition id="narration" width={640} height={360} fps={30} durationInFrames={90} defaultProps={{ src: "tone.wav" }} component={Scene} />
));

mount(() => (
  <Composition
    id="narration-length"
    width={640}
    height={360}
    fps={30}
    durationInFrames={1}
    component={Scene}
    calculateMetadata={() => ({ durationInFrames: narrationDuration(timings, 30) })}
  />
));

mount(() => (
  <Composition
    id="narration-series"
    width={640}
    height={360}
    fps={30}
    durationInFrames={1}
    component={Scene}
    calculateMetadata={() => ({
      durationInFrames: sceneSequence(timings, 30, { pad: 10 }).reduce((sum, slot) => sum + slot.offset + slot.durationInFrames, 0),
    })}
  />
));
```

Frame 0 shows the red box only, frame 30 the green box only, and `narration-length` is 60 frames for the 2.0 s timings.

## Limits

- Word times are estimates. Lip sync or word-exact highlights need a transcription (`transcribe`) of the WAV. `--engine command` cannot return word times either: the command gives the audio only.
- The same script can sound different on another machine: the engine and its voices are local. The cache key includes them, so each machine synthesises its own copy.
- No SSML, no per-word pitch or emphasis. `--rate` is the engine's own words-per-minute scale, not a time stretch of the WAV.
- The WAV is 48 kHz 16-bit mono; a 300 KB file holds about 3 s of speech. `voice` refuses a narration longer than about 12 hours, the most a 16-bit WAV can hold.
