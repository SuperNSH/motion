# Audio Mixing, Voice-Over, Reactive Visuals & Captions

Audio mixing, automatic voice ducking, local speech synthesis and transcription, beat/spectrum visuals, and word-timed captions. Every mix and visual is deterministic.

## 1. Audio Mixing & `VoiceDuck`

`<Audio>` and unmuted `<Video>` share `SoundProps`:

| Prop | Range / Values | Meaning |
|---|---|---|
| `volume` | `0..4` or `(clipFrame) => number` | Gain (`1` = file level). Function sampled per frame (up to 64 control points). |
| `fadeIn`, `fadeOut` | frames (`>= 0`) | Raised-cosine fades folded into gain (`fadeOut` ends at `trimEnd`, sequence end, or composition end). |
| `pan` | `-1..1` | Stereo pan (constant-power mono, balance stereo). |
| `playbackRate` | `0.01..100` | Speed (multiplies with enclosing `<Sequence playbackRate>`). |
| `preservePitch` | `boolean` (default `true`) | `false` shifts pitch like tape. |
| `pitch` | `-12..12` semitones | Pitch shift keeping duration (needs ffmpeg). |
| `lowpass`, `highpass` | `1..23999` Hz | Filter cutoffs (need ffmpeg). |
| `loopVolumeCurveBehavior` | `"extend"` (default) \| `"repeat"` | How a looped `volume` function reads across passes. |
| `audioStreamIndex` | `0..64` | Selects audio stream index in multi-track files. |
| `voice` | `boolean` | Marks clip as speech (`<Narration>` sets `voice={true}` by default). Never ducked. |
| `duckUnderVoice` | `true` or `VoiceDuck` | Ducks clip whenever any `voice` clip plays. Exact `VoiceDuck` keys: `{ depthDb?: -60..0 (-12), attack?: 0..60 (0.2s), hold?: 0..60 (0.3s), release?: 0..60 (0.8s), mergeGap?: 0..60 (0.8s) }`. |

| Export | Signature | Purpose |
|---|---|---|
| `duck` | `({ under: { from, to }[], to: 0..1, fade? = 8 }) => VolumeCurve` | Manual frame-based ducking curve. |
| `crossfade` | `({ at, duration }) => { fadeOut: VolumeCurve, fadeIn: VolumeCurve }` | Equal-power crossfade curves over `duration` frames. |

- **Master limiter & loudness:** All mixes pass through a stereo-linked -1 dBFS limiter (5 ms lookahead) and 5 ms edge anti-click fades. `<Composition audio={{ loudness: -14 }}>` normalizes integrated loudness (`-70..-5` LUFS, ffmpeg only).
- **Native encoder limits:** macOS native encoder refuses `volume > 1`, `pan`, `playbackRate`, `pitch`, `duckUnderVoice`, `audioStreamIndex > 0`, `repeat` loop curves, `lowpass`/`highpass`, and `audio.loudness` — pass `--encoder ffmpeg` when using them. Inside `<Loop>`, max 1,000 passes; nested `<Loop>` refuses audio.

```tsx
<Audio src="assets/music.wav" loop volume={0.35} duckUnderVoice={{ depthDb: -12, attack: 0.2, hold: 0.3, release: 0.8, mergeGap: 0.8 }} />
<Narration src="assets/voice.wav" timings={timings} />
```

## 2. Local Voice-Over & Transcription

Offline speech synthesis and transcription using local tools (`supermotion doctor` lists available engines):

- **`supermotion voice SCRIPT -o voice.wav`**: Generates 48 kHz mono 16-bit WAV + timings JSON (`--timings voice.json`, `--voice NAME`, `--rate 50..600`, `--engine auto|say|espeak|piper|powershell|command`, `--command "tool {text} {out}"`). Scripts: `.txt`/`.md` paragraphs (`scene-1`, ...) or `.json` (`[{"id", "text", "voice"?, "pauseAfter"?}]`). Scenes cache by blake3 hash in `.supermotion/voice-cache`.
- **`supermotion voices`**: Lists installed voices per engine.
- **`supermotion transcribe AUDIO -o captions.json|.srt|.vtt`**: Runs `whisper-cli` (`whisper-cpp`, requires `--model`) or `whisper` (`openai`) to produce word-timed captions (drops `[BLANK_AUDIO]`/`(music)` annotations).

| Export | Signature | Use |
|---|---|---|
| `Narration` | `<Narration src timings? voice? = true ...SoundProps>children</Narration>` | Plays narration WAV from frame 0 with `voice={true}` by default (so `<Audio duckUnderVoice>` ducks automatically) and provides optional `timings` to children. Refuses `playbackRate`. |
| `NarrationScene` | `<NarrationScene id="intro">children</NarrationScene>` | Mounts children as a `<Sequence>` during scene `id`'s window. |
| `useScene` | `(id: string) => { from: number, durationInFrames: number }` | Scene window in frames inside `<Narration>`. |
| `sceneSequence` | `(timings: VoiceTimings, fps: number, { pad? }?) => SceneSlot[]` | Builds `series()` slots from voice timings. |
| `narrationDuration` | `(timings: VoiceTimings, fps: number) => number` | Whole composition frames (use in `calculateMetadata`). |
| `narrationWords` | `(timings: VoiceTimings) => CaptionWord[]` | Extracts `CaptionWord[]` for `<Captions words={...} />`. |

Types: `VoiceTimings`, `VoiceSceneTiming`, `SceneWindow`, `SceneSlot`, `NarrationProps`, `NarrationSceneProps`.

## 3. Audio-Reactive Visuals & Mix Analysis

Analysis hooks decode the first audio stream via `ffmpeg` (mono 22.05 kHz, max 20 min, up to 4 cached files per process) starting from file sample 0 at the component's local frame 0.

| Export | Signature | Gives |
|---|---|---|
| `useAudioData` | `(src, { bands? = 32 }?) => () => AudioData` | `at(frame)` returns `{ volume, peak, bands }` (`0..1`, log-spaced 40 Hz..11 kHz, 1..64 bands). |
| `useWaveform` | `(src, { points? = 1024 }?) => () => WaveformData` | Min/max peak pairs (`points <= 4096`) + `seconds`. |
| `getWaveformPortion` | `(data, { startTimeInSeconds, durationInSeconds, numberOfSamples }) => WaveformBar[]` | `{ index, low, high, amplitude }` slice for zoomed waveforms. |
| `smoothedBands` | `(data, frame, { fps, release? = 0.12 }) => number[]` | Band levels with exponential peak release (seconds). |
| `smoothedVolume` | `(data, frame, { fps, release? = 0.12 }) => number` | Volume with peak release. |
| `useBeats` | `(src) => Beats` | `{ bpm, beats, beatAt(frame), pulse(frame, decay?) }` for steady 60–180 BPM tracks. |
| `useSilences` | `(src, { threshold? = -50, minSeconds? = 0.5 }?) => () => readonly SilenceSpan[]` | Quiet `{ start, end }` spans in seconds. |
| `Spectrum` | `<Spectrum src bands? = 32 kind?: "bars"\|"line"\|"circle"\|"mirror" color? release? = 0.12 style? />` | Log-spaced spectrum canvas (default `960x320`). |
| `Waveform` | `<Waveform src points? = 160 progress color? style? />` | Full waveform highlighted up to `progress()`. |
| `VolumeMeter` | `<VolumeMeter src orientation?: "vertical"\|"horizontal" release? = 0.15 style? />` | `-50..0` dBFS meter with 0.6 s peak hold. |
| `BeatPulse` | `<BeatPulse src size? = 240 color? style? />` | Disc pulsing on detected beats. |

### Checking a Mix from CLI
- `supermotion audio analyze <entry-or-file> [--frames RANGE] [--waveform out.png] [--json]`: ITU-R BS.1770 / EBU R128 integrated LUFS, LRA, momentary/short-term max, sample & 4× true peak, clipped samples, silent ranges, and per-`<Sequence>` loudness.
- `supermotion audio at <entry> <TIMES> [--json]`: Lists active clips, file time, gain, `voice`, ducked dB, rate, and pan at any time spec (`0.5s,Intro@50%,end`).
- `supermotion audio beats <file> [--json]`: Prints detected BPM, beat timestamps, and onset timestamps.

## 4. Word-Timed Captions

`<Captions>` renders word-timed pages without reflowing lines as active words change. Counts time from its enclosing `<Sequence>`.

### Taste Rule for Captions
- **Never ship loud yellow `<Captions preset="bold">` on warm parchment or dark cinematic acts.**
- Use `preset="glass"` (dark translucent scrim `rgba(10,15,28,0.84)`, crisp `1px` border, subtle accent-tinted active word) or omit `preset` inside `<ThemeProvider>` to inherit the style's contrast-checked caption styling automatically.

| Export | Signature | Notes |
|---|---|---|
| `Captions` | `<Captions words mode? preset? stylePreset? placement? = "bottom" safeArea? = true maxLines? = 2 maxWords? = 4 maxGapMs? = 600 offsetMs? style? wordStyle? activeStyle? spokenStyle? upcomingStyle? renderWord? />` | `mode`: `"page"`, `"word"`, `"highlight"`, `"karaoke"`, `"reveal"`, `"pop"`, `"pill"`. `preset`: `"glass"`, `"clean"`, `"bold"`, `"news"`, `"neon"`, `"tiktok"`. Explicit `preset` overrides `stylePreset` and `<ThemeProvider>`. |
| `captionPages` | `(words, { maxWords?, maxGapMs?, maxEm? }?) => CaptionPage[]` | Groups words into pages (`spaceBefore: false` glues tokens without counting toward `maxWords`). |
| `captionPageAt` / `captionWordAt` | `(pages, ms) => number` / `(words, ms) => number` | Active page/word index at `ms` (`-1` if none). |
| `startsRightToLeft` | `(words) => boolean` | Detects RTL script on a page (flips karaoke sweep). |
| `parseSrt` / `parseVtt` | `(text: string) => CaptionWord[]` | Parses SRT / WebVTT (`WEBVTT` header required; inline VTT word times preserved). |
| `chunkCaptions` | `(words, { maxChars? = 42, maxMs? = 4000, gapMs? = 800 }?) => CaptionCue[]` | Groups words into exportable cues (splits on speaker change). |
| `serializeSrt` / `serializeVtt` | `(cues: CaptionCue[]) => string` | Writes SRT or WebVTT. |
| `captionsFromWhisper` | `(json: unknown) => CaptionWord[]` | Reads Whisper `segments[].words` or segments. |
| `captionsFromOpenAi` | `(json: unknown) => CaptionWord[]` | Reads OpenAI transcription `verbose_json`. |
| `captionsFromElevenLabs` | `(json: unknown) => CaptionWord[]` | Reads ElevenLabs STT `words` (drops spacing/events). |

```tsx
<Captions words={narrationWords(timings)} mode="highlight" preset="glass" placement="bottom" maxLines={2} />
```
