# P1-D — TSX authoring API (M1) + engine frame driver (M2 engine half)

Status: **done**. Date: 2026-12-10. Owner: `motion-driver`. Repo `/Users/hmziq/nsh/motion`, not committed.
Gates: `cargo fmt -p supermotion -- --check`, `cargo clippy -p supermotion --all-targets -- -D warnings`,
`cargo test -p supermotion` all pass: 6 unit tests in `bundle`/`driver` (plus 2 in `render`), 29 driver
integration tests, and motion-integrate's 12 render tests.

## What was built

- `tsx/` — the authoring module (`index.tsx`, `host.ts`, `math.ts`), embedded into the binary with
  `include_str!` and extracted into a scratch app on every build by `supermotion`.
- `crates/supermotion/src/bundle.rs` — `compile`/`compile_with`: bundling, the deterministic `Math.random`
  prelude, QuickJS bytecode and capability merge.
- `crates/supermotion/src/driver.rs` — `Driver<M: TextEngine>`: one `LocalEngine` on a manual clock, host
  channel frame delivery, `Animator` tick and finish feedback, the ready gate.
- `crates/supermotion/src/error.rs` — `Error` with stable `ERR_MOTION_*` codes.
- `crates/supermotion/src/cli.rs` — the `dev` subcommand (moved out of `main.rs` by motion-integrate)
  that prints compositions and the texts each frame committed; the render subcommands and `render.rs`
  are motion-integrate's P1-C work.
- `crates/supermotion/tests/` — 24 fixtures (23 TSX files and the `app/` directory) and 29 integration
  tests.

## Part A — the TSX API

```tsx
import { mount, Text } from "nsh";
import { AbsoluteFill, Composition, Sequence, useCurrentFrame } from "supermotion";

function Card() {
  const frame = useCurrentFrame();          // an accessor: read it in JSX
  return <Text>{`card ${frame()}`}</Text>;  // inside an expression, so it tracks
}

mount(() => (
  <Composition id="main" width={1920} height={1080} fps={30} durationInFrames={180} component={Card} />
));
```

`useCurrentFrame()` returns `() => number`, not a number, because NSH calls components untracked
(G1 §5.4): a value read once at the top of a component never re-renders. The accessor itself is stable;
calling it inside a JSX expression is what the compiler wraps in a getter. `Sequence` rebases it through
an NSH `context` (0.9.0), so nested components get the sequence-local frame per frame and per nesting
level; this was verified with nested sequences (test `frames_deliver_relative_offsets_and_sequences_mount_and_unmount`).

### Components

| export | props | behaviour |
|---|---|---|
| `<Composition>` | `id: string`, `width: number`, `height: number`, `fps: number`, `durationInFrames: number`, `component: (props) => JSX`, `defaultProps?: object`, `seed?: number` | Posts its metadata to the driver when it mounts (`supermotion:composition`) and renders `component` with `defaultProps`, overridden by the renderer's `supermotion:props`, only while the driver has selected this id. `seed` also reseeds `Math.random` when it mounts; the last composition with a seed wins, so use one seed per file. |
| `<Sequence>` | `from?: number` (default 0), `durationInFrames?: number`, `name?: string` | Provides a child frame context (`frame - from`, start/end) and mounts its children under `<If when={from <= frame < from + duration}>`, so mounting and unmounting are reactive. Children sit in an absolutely positioned, full-size `View`, like Remotion's sequence box. |
| `<AbsoluteFill>` | `style?: ViewStyle` | A `View` with `position: "absolute"`, zero insets, merged over `style`. |
| `<Audio>` | `src: string`, `from?: number` (frames), `trimStart?: number`, `trimEnd?: number` (seconds), `volume?: number` (0..1) | Posts one clip (`supermotion:audio`) with its absolute start and its enclosing sequence's end, accounting for nested sequences; renders nothing. Register it where it mounts at the composition's start, or the driver only sees it once that sequence shows. |
| `<Img>` | `src: string`, `style?: ViewStyle` | NSH `Image` passthrough; the renderer's image preloads gate frames later. |

### Hooks

- `useCurrentFrame(): () => number` — the frame relative to the enclosing `<Sequence>` (or 0-based
  composition frames outside one).
- `useVideoConfig(): { width, height, fps, durationInFrames }` — the selected composition's static
  settings from a context each `<Composition>` provides.

### Timing helpers (pure, deterministic)

| export | signature | notes |
|---|---|---|
| `interpolate` | `(input, inputRange, outputRange, { easing?, extrapolateLeft?, extrapolateRight? }) => number` | Remotion-compatible segments; defaults `extrapolate*: "extend"`, supports `"clamp"` and `"identity"`; validates ranges. |
| `Easing` | `linear, quad, cubic, sin, exp, circle`, `bezier(x1,y1,x2,y2)`, `in(fn)`, `out(fn)`, `inOut(fn)` | `bezier` is a Newton + bisection cubic solver with fixed iteration counts. |
| `spring` | `({ frame, fps, config?, from?, to?, durationInFrames? }) => number` | Closed-form damped spring (under/critical/over-damped), defaults mass 1, stiffness 100, damping 10. `durationInFrames` scales time to the spring's settle time (|1-x| ≤ 0.001, cached per config); `overshootClamping` holds the peak at `to`. |
| `stagger` | `(index, step = 1) => number` | `index * step`. |
| `random` | `(seed: string \| number) => number` | FNV-1a / bit-mixed seed + mulberry32 draw, in `0..1`. |
| `noise` | `(x, seed = 0) => number` | Smooth 1-D value noise in `-1..1`, built on `random`. |
| `delayRender` | `(label?: string) => number` | Registers a handle with the driver's ready gate (30 s default, configurable on the driver). |
| `continueRender` | `(handle: number) => void` | Releases one handle; other handles still hold the gate. |

Types are exported for every prop and option: `CompositionProps`, `SequenceProps`, `AudioProps`,
`ImgProps`, `AbsoluteFillProps`, `VideoConfig`, `FrameInfo`, `InterpolateOptions`, `Extrapolate`,
`SpringConfig`, `SpringOptions`.

## Part B — the driver

```rust
let bundle = supermotion::compile(Path::new("video.tsx"))?;
let mut driver = supermotion::Driver::start(&bundle, viewport, 1.0, ApproxTextEngine)?;
let meta = driver.select(Some("main"))?;     // or None: the first registered
for k in 0..meta.duration_in_frames {
    let output = driver.step(k)?;            // FrameOutput { frame, time, batches }
    // nsh_scene::Scene::apply(&batch) for each; painters use its display list
}
```

- `Driver::start(bundle, viewport, pixel_ratio, text_engine)` starts one `LocalEngine` with the environment
  pinned: manual clock at `UNIX_EPOCH + 1_700_000_000 s`, `Locale::EN_US`, `TimeZone::UTC`,
  `reduce_motion: false`, zero safe area, the given pixel ratio and `ColorScheme::Light`; content culling off.
- `select(id)` resizes the root view to the composition's width and height (the viewport passed to
  `start` only matters before selection), sends `supermotion:select`, settles, then takes the first
  Animator tick at `t = 0` so every animation starts there.
- `step(k)` is G1 §4.2 with the frame index over the host channel: for `k > 0` `advance_clock` to
  `k / fps` and pump; `host.send("supermotion:frame", k)`; `control.frame()`; settle until flush reports
  idle; drain batches; apply them to an `Animator` mirror; `tick(k / fps)`; feed `finished` back with
  `control.animations_finished` and settle/tick again (64 rounds; more is an engine error). Frames must
  be stepped in order from 0.
- **Integration with `nsh-scene`:** keep `track_animations` on (the default). The driver's mirror
  reports finishes inside `step`, so promise-chained animations land in the same frame; the scene keeps
  its own Animator only to compute values for `display_list()`, and its `Scene::tick` finished list can
  be ignored. `DriverOptions { track_animations: false }` exists for a caller that wants the graph
  entirely: it gets batches only and must call `report_finished` itself, whose follow-up batches arrive
  with the next step (one frame later).
- The ready gate (`settle_ready`) flushes until idle, takes batches, and repeats while `delayRender`
  handles are open or the optional hook (`set_ready_hook`, the renderer's `Painter::preload`) returns
  false. A handle is released by app code, so its wait moves the manual clock to the next due timer and
  re-anchors the frame's epoch: the frame that waited is `gate` seconds later, and every later frame is
  still exactly one frame interval after it. The hook waits on real work, so it sleeps 1 ms of real time
  and never moves the clock; the timeout (default 30 s, `set_delay_timeout`) is real time and returns
  `ERR_MOTION_DELAY_RENDER` with the open labels (or says the hook held it). A frame the app requested
  while a handle is open runs at the clock's time, so `continueRender` from a `requestAnimationFrame`
  callback works.
- `audio_clips()` returns `AudioClip { src, start_s, end_s, trim_start_s, trim_end_s, volume }`, ready to
  map onto `nsh_media::AudioInput`.

### Host protocol

| message | direction | payload |
|---|---|---|
| `supermotion:frame` | driver → app | frame index (number) |
| `supermotion:select` | driver → app | composition id (string) |
| `supermotion:props` | driver → app | the renderer's props object, merged over `defaultProps` |
| `supermotion:composition` | app → driver | `{ id, width, height, fps, durationInFrames, seed }` |
| `supermotion:audio` | app → driver | `{ src, start, end, trimStart, trimEnd, volume }` (seconds; `end` null when unbounded) |
| `supermotion:delay-render` | app → driver | `{ id, label }` |
| `supermotion:continue-render` | app → driver | `{ id }` |

## Decisions (and why)

- **Bare `supermotion` imports resolve through a scratch app.** In 0.9.0 the bundler resolves bare
  specifiers only from `nsh.json` `resolve.alias` and `nsh.lock`, for the directory of the entry's
  nearest `nsh.json`. `compile` therefore writes the embedded TSX into a temp app
  (`supermotion/index.tsx`, `host.ts`, `math.ts`), writes `nsh.json` there with
  `resolve.alias["supermotion"] = "./supermotion/index.tsx"`, and bundles a `wrapper.tsx` that imports the
  user's entry by relative path. The user's `nsh.json` is merged in with path values made absolute
  (`resolve.alias`'s `./` and `../` paths, a relative `theme`), their `locales/` copied into the scratch
  app and their `nsh.lock` copied with absolute package paths, so aliases, theme, translations and
  installed nshm TSX still resolve. `asset_root_from` keeps their app as the asset root.
- **Capabilities.** NSH never grants `host` calls without a declaration (`Capabilities::all()` leaves
  `host` empty), so the merged config always declares capabilities: the app's own when it has them, else
  `Capabilities::all()`, with `supermotion:*` appended to `host`. A declared app keeps every restriction it
  had; an undeclared one gets exactly the default reach plus host.
- **UI sets.** The build passes `nsh_base::registry()` to the bundler and bytecode compiler, and the
  driver puts the same registry on the engine, so `nsh/base` components (Button, Input, …) compile and
  run as they do under `nsh run`. Tested with a Button composition.
- **Sequence context.** `context` is an NSH 0.9.0 export; components are untracked but providers and
  conditional branches run under their owner, so a component mounted inside a sequence reads the right
  context. Nested sequences and late mounts (frame 10, nested frame 15) are in the tests.
- **Frame source.** The host channel, not rAF: the composition's frame is an exact integer the driver
  sends before settling, and needs no origin capture.
- **Math.random.** `compile` prepends a 10-line xorshift32 prelude (G1 §10) before the bundled body, so it
  runs before any inlined app module; `DEFAULT_SEED` is G1's `0x2545f491`. `<Composition seed>` reseeds the
  same generator when it mounts.
- **The mirror Animator.** G1 §4.2 needs `finished` events from *an* Animator to resolve JS promises.
  The driver keeps its own so it is self-contained and testable; `nsh-scene` can own the real one (it does
  layout and display lists) and pass `track_animations: false`, reporting its finishes instead.
- **`dev` subcommand.** `supermotion dev <file.tsx> [--frames N] [--select ID]` prints the registered
  compositions and the text items committed per frame. It uses `ApproxTextEngine` (text metrics are not
  the final ones) because `nsh-render`'s Skia engine is not a dependency of this crate yet.

## Evidence (commands actually run)

```
cargo fmt -p supermotion -- --check                                    pass
cargo clippy -p supermotion --all-targets -- -D warnings               pass
cargo test -p supermotion
  unit tests (bundle, driver, render):  8 passed
  driver integration tests:            29 passed (0.29 s)
  render integration tests:            12 passed (1.5 s)
```

Integration tests (`crates/supermotion/tests/driver.rs`): metadata registration; `nsh/base` Button
renders; frames 0..60 with
`hello frame K of 60` at every K, `inside K-10` only for 10..30 and `nested K-15` only for 15..20 (nested
sequence); `Img` produces an Image item; math helpers (`interp 25` at 15, `interp 100` at 30 clamped,
spring 0 at 0, overshoot clamp at 1, bezier 0.5, stagger); two drivers' 40-frame `Debug` batch streams are
equal and Math.random is seeded; `<Composition seed>` changes the draws and is stable; `delayRender` holds
selection until a 40 ms timer continues it and `ready 0` is the frame-0 text; an unreleased handle times
out with its label; audio registers at frame 10 with `start_s 0.5`, `end_s 1.0`, trims 1/3 and volume 0.5;
multi-composition default and by-id selection; misuse errors; duplicate composition ids;
app-directory entry with a restricted `nsh.json` (network `example.com` kept, `supermotion:*` host added, viewport resized 100×100 → 320×180);
missing entry is `ERR_MOTION_IO`.

The audit added the behaviours that used to be untested: the ready hook's real-time wait, two
`delayRender` handles with one released, a handle released from `requestAnimationFrame`, a fatal app error
during a gate, the 0 ms/200 ms/1 s timer frames, the 1 s gate's clock shift, `set_props`, the prelude
before the app module, the mapped source line of a throw, the 13-animation chain, `track_animations:
false` with a caller Animator, the app directory's alias/theme/locales, invalid audio, the math helpers'
own checks and their typed rejections.

Cross-process determinism of the seeded stream:

```
supermotion dev .../random.tsx --frames 40 > run1.json
supermotion dev .../random.tsx --frames 40 > run2.json
diff -q run1.json run2.json   ->  IDENTICAL
supermotion dev .../gated-timer.tsx --frames 4 > g1.json
supermotion dev .../gated-timer.tsx --frames 4 > g2.json
diff -q g1.json g2.json       ->  IDENTICAL (a timer-driven gate is deterministic too)
```

Frame delivery sample (`basic.tsx`, frames 8–11):

```
8  ["hello frame 8 of 60"]
9  ["hello frame 9 of 60"]
10 ["inside 0", "hello frame 10 of 60"]
11 ["inside 1", "hello frame 11 of 60"]
```

## Limits / not verified

- No Skia here: the driver is generic and tested with `ApproxTextEngine`; `nsh_render::SkiaTextEngine`
  must be constructed on the engine thread and passed to `Driver::start`. Text layout awaited from the
  real engine may change wrapping/line counts but not the batch contract.
- No painting, encoding or worker pool; those are other crates/parts. `FrameOutput::batches` is the handoff.
- A `delayRender` handle released by a timer makes the gate advance the video clock to that timer: the
  wait is app time, frames stay exactly one interval apart after it, and a timer scheduled before the gate
  fires during it. A network-driven release waits in real time, so the clock shifts by however long it
  took (not deterministic); the ready hook (the renderer's preloads) never moves the clock. `performance.now()`
  and `Date.now()` follow the video clock, including a gate's shift.
- A fatal app error (a stopped VM, a throwing component) ends the frame at once with `ERR_MOTION_ENGINE`.
  `LocalEngine::pump`'s `Option<Instant>` is its next deadline, not a stop signal; a stop shows as the
  engine not answering `flush`/`advance_clock` (reported as an engine error) or as the sink's error.
- A `Composition` must be mounted (`mount(() => <Composition …/>)`); a module-scope JSX value that is
  never mounted registers nothing.
- The scratch app is a fresh temp dir per `compile`; a cache keyed by source hash is a later optimization.

## Fixes after audit (2026-12-10)

`docs/audits/P1-D.md`'s ten findings, in order. Everything below is covered by `cargo test -p
supermotion` (6 unit tests in `bundle`/`driver`, 29 driver integration) and the three gates.

1. **Gate clock drift (major).** `settle_ready` now re-anchors `epoch = clock.now() - frame_duration(frame)`
   after every wait that moved the clock, so `advance_to` never saturates and frames are exactly one
   interval apart. A `delayRender` wait moves the clock to the next due timer (not 1 ms per round), so a
   1 s release jumps in two advances instead of a thousand. Because the manual clock cannot rewind, that
   wait is app time: frame 0 of `gated-timer.tsx` sees the 200 ms flag and `p 200.000`, frame 1 is
   `p 1033.333` and frame 2 `p 1066.667` (`a_delay_render_gate_shifts_the_clock_once_and_frames_stay_even`).
   `timer.tsx` without a gate fires the same timer at frame 6 (`a_timer_fires_on_the_frame_whose_time_reaches_it`).
   A gate that waits on a timer therefore does move the timer's firing frame relative to a gate-free run;
   that is documented under Limits. Gates that wait on real work do not move it (finding 2).
2. **Hook gates spun video time (major).** The two holds are separate: open handles advance the clock to
   the next due timer; the hook (`set_ready_hook`) sleeps 1 ms of real time and never touches the clock.
   `the_ready_hook_waits_in_real_time_without_moving_the_clock` holds selection for 20 ms and asserts frame
   0 is `p 0.000`, frames 1/2 are `33.333`/`66.667`, and the hook is called more than once and fewer than
   400 times.
3. **The scratch app broke the user's relative paths (major).** `merged_config` makes `resolve.alias`
   values starting `./`/`../` and a relative `theme` absolute against the app directory, and
   `write_scratch` copies `app/locales/` into the scratch app (`bundle.rs`: `absolutize_paths`,
   `copy_locales`). The `app/` fixture now has `@lib` → `lib/hello.tsx`, `theme.json`
   (`primary: #7c3aed`) and `locales/en.json`; the test asserts the build uses the aliased component, the
   translated text and `token("primary") == "#7c3aedff"`, and that the merged config's paths are absolute.
4. **`requestAnimationFrame` could not release a handle.** While a handle is open, a display frame the app
   asked for (`Sink::frame_wanted`) runs at the clock's time; `raf.tsx` registers a handle at module scope
   and continues it from `requestAnimationFrame` (`a_delay_render_can_be_released_from_a_frame_callback`).
5. **Input validation.** `positive_u32` rounds and requires at least 1 (so `width: 0.4` fails instead of
   becoming 0); `parse_audio` rejects non-finite or negative starts/trims, a `trimEnd` not after
   `trimStart`, and a volume outside `0..=1`; `interpolate` rejects non-finite input and range values;
   `Easing.bezier` requires `x1`/`x2` in `0..1` and finite `y`s; `spring` rejects non-finite
   frame/fps/from/to/duration/config values. Unit tests cover the composition and audio parsers;
   `invalid.tsx` checks the eight typed JS errors.
6. **Missing tests.** All the behaviours above have tests (the audit's list: hook, two handles, a release
   during a frame, invalid audio, timer/gate clocks, alias/theme/locales, prelude-before-module,
   `set_props`, the math helpers). `math-check.tsx` runs the math checks inside the engine (`ok` or the
   failures as text): interpolation boundaries and rejections, bezier/easing values, spring endpoints,
   50 000 random draws in `0..1` with mean 0.5, noise bounds/continuity.
7. **Stale report.** Gates, component/props table, host protocol (`supermotion:props`), `select`'s order,
   the gate description, the alias/theme claim, the 10-line prelude, the 64 finish rounds and the test
   counts are fixed here; `docs/api.md` gets the props override, the validation and the gate semantics.
8. **Source map offset.** `compile` prepends the prelude and shifts the bundle map's `mappings` by its
   lines (`shift_source_map`), so a throw reports the app's line. `throw.tsx` throws at line 5;
   `a_throwing_component_reports_its_app_source_line` asserts `throw.tsx:5:`.
9. **Stopped engine.** `pump()`'s `Option` is a deadline in 0.9.0, not a stop signal, so the driver detects
   a stop by the engine not answering (`flush`, `advance_clock`: "the engine stopped before it could …")
   and by the sink's errors. `settle` checks reported errors every round, so an app error during a gate
   ends the frame at once instead of waiting out the 30 s timeout
   (`an_app_error_ends_a_gated_frame_at_once`, under 5 s). The exit-path error messages name the stop;
   they stay `Error::Engine` (`ERR_MOTION_ENGINE`, documented as a stopped engine) rather than a new
   variant, which would break exhaustive matches in motion-integrate's code.
10. **Finish feedback cap.** `tick` loops up to `MAX_FINISH_ROUNDS = 64` and errors when exceeded instead
    of silently deferring. `chain.tsx` runs 12 zero-duration timings then a 100 ms one; all 12 resolve at
    `t = 0`, so the last ends at frame 3 (`more_than_eight_chained_animation_finishes_feed_back_in_one_tick`);
    with the old cap of 8 the step failed at frame 0.

`spring({ durationInFrames })` now returns `to` exactly from that frame on (not within the 0.001 settle
tolerance): `math_helpers_are_pure_functions_of_the_frame` asserts `stretched == 1.0` at frame 30 instead
of the old `0.99987`, and `math-check.tsx` checks frames 20 and 40.

Not changed: `Cargo.toml`'s unused `nsh-testing` dependency and `crates/supermotion/Cargo.toml`'s "worker
pool" description are outside this task's files (the worker pool is motion-integrate's).