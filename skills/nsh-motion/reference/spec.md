# Spec

A spec is the contract between the story and the code. Write it in the composition file's header area as constants
and a schema, so the numbers that define the video live in one place and `--props` can change them.

## Fields

| Field | Example | Becomes |
|---|---|---|
| Goal | "Get beta sign-ups for version 1" | The ask beat and the end card |
| Audience | "Video editors who script in TypeScript" | Vocabulary on screen |
| Platform and frame | Reels, 9:16, 1080 by 1920 | `--format 9:16`, `WIDTH`, `HEIGHT` |
| Length | 30 s at 30 fps | `DURATION = 900` |
| Style | `kinetic-broadcast` | `const STYLE: StyleId`, `<ThemeProvider>` |
| Beats | Table of name, from, frames, line | `<Sequence from durationInFrames>` or `transitionSeries` items |
| Assets | logo.svg, demo.mp4, voice.wav | `import` lines; files under the app folder |
| Props | title, date, CTA label | `Schema.object({...})` with defaults |
| Acceptance stills | frame 0, each beat's key frame, last frame | The `nsh-motion still` commands you run |

## Frames, not seconds

Convert every time to frames once, at the top of the file, and derive the rest:

```tsx
const FPS = 30;
const HOOK = 45;
const STEP = 90;
const STEPS_FROM = HOOK;
const END_FROM = STEPS_FROM + STEP * 3;
const DURATION = END_FROM + 75;
```

Each beat's `from` is the previous beat's `from` plus its length. A beat that starts at a literal number drifts out of
place as soon as an earlier beat changes length.

## Props

Put text a viewer reads, and the style, in the schema; keep layout constants out of it.

```tsx
const schema = Schema.object({
  title: Schema.string({ minLength: 1, maxLength: 60, default: "Launch night" }),
  cta: Schema.string({ maxLength: 24, default: "Join the beta" }),
  style: styleSchema({ default: "kinetic-broadcast" }),
});
```

`maxLength` is a layout promise: set it to the longest string that still fits the frame at the chosen size, and
check that string with a still.

## Acceptance

The spec is done when these stills exist and pass the review in `reference/review.md`:

- frame 0, which must already show the hook;
- the key frame of each beat;
- the middle frame of each transition;
- the last frame, `DURATION - 1`.

Run `nsh-motion check video.tsx` before the full render; clipped text and pops show up there first.
