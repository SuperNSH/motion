VERDICT: CHANGES NEEDED

# P1-D audit — TSX authoring API + engine frame driver

Read-only audit on 2026-12-10, 01:09–01:40 PKT. Scope: `crates/supermotion/src/bundle.rs`,
`driver.rs`, `error.rs`, `lib.rs`, `main.rs` (the `dev` subcommand), `crates/supermotion/tests/`,
`tsx/**`, and `docs/progress/P1-D.md`.

The repo has no commits (`git log` fails); every file is untracked, so "changed" means the working
tree. The tree moved during the audit: `motion-integrate` rewrote `main.rs` to a `cli.rs` module,
added `render.rs`, `init.rs`, `assets.rs` and `templates/`, and changed `driver.rs`/`error.rs`/`lib.rs`/
`tsx/index.tsx`/`tsx/host.ts` at 01:20–01:26 while this audit ran. The P1-D files audited below are
`bundle.rs` (01:04), `driver.rs` (01:20), `tsx/*` (01:20), `tests/driver.rs` (01:07) and
`docs/progress/P1-D.md` (01:09); their hashes are at the end. The integrator's later edits are noted
but not audited as P1-D.

## Gates

### 01:07, the P1-D tree before the integrator's edits (full workspace)

`cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace`

| step | result |
|---|---|
| fmt | exit 0, no output |
| clippy | exit 0; one Cargo manifest warning (`unused workspace dependency nsh-testing`) and a linker `__eh_frame section too large` warning |
| test | exit 0: nsh-media 34 unit + 12 integration; supermotion 2 unit + 15 integration; nsh-render 1 unit + 8 painter + 4 text_engine; nsh-scene 20; all doc-tests 0 |

### 01:26, the P1-D files after the integrator's driver/tsx edits (scoped)

| command | result |
|---|---|
| `cargo test -p supermotion --test driver` | 15 passed, 0 failed (0.23 s) |
| `cargo test -p supermotion --lib` | 2 passed, 0 failed |
| `cargo clippy -p supermotion --lib --tests -- -D warnings` | exit 0 |
| `rustfmt --edition 2024 --check --config-path rustfmt.toml crates/supermotion/src/{bundle,driver,error}.rs crates/supermotion/tests/driver.rs` | exit 0 |

These runs are the ones that describe P1-D. `cargo test -p supermotion` as a whole now also builds the
integrator's `cli.rs`/`render.rs`; see the next row.

### 01:35, current mixed tree (integrator/P1-C files included)

- `cargo fmt --all -- --check`: **exit 1**. Diffs in `crates/supermotion/tests/render.rs`,
  `crates/supermotion/src/init.rs`, `crates/supermotion/src/lib.rs`, `crates/supermotion/src/render.rs`,
  `crates/nsh-render/src/painter.rs`, `crates/nsh-render/tests/*`, `crates/nsh-scene/src/tree.rs`. None
  of the P1-D files is in this list.
- `cargo clippy --workspace --all-targets -- -D warnings`: **exit 101**.
- `cargo test --workspace`: **exit 101**. Both fail compiling `nsh-render` while it is mid-edit:
  `crates/nsh-render/src/painter.rs:143` `Paint::is_transparent` not found and
  `crates/nsh-render/src/painter.rs:763` `TextRun::background` not found. `supermotion` depends on
  `nsh-render`, so `cargo test -p supermotion` cannot build in this state either. This is the
  integrator/P1-C failure the task said to separate, not a P1-D failure.

`just check`/`just test` were not used for the verdict; they run the same commands.

## Checks run against the P1-D contract

- **interpolate**: single-segment left/mid/right, exact interior/last boundaries, reverse output,
  `extend`/`clamp`/`identity`, easing inside and outside the range, descending/flat/one-point/length
  mismatch rejection all pass. Descending ranges are rejected with a clear error (Remotion-compatible);
  a NaN input returns NaN (see finding 5).
- **spring**: closed form matches RK4 integration to at most `6.3e-13` over eight mass/stiffness/damping
  configurations and frames 0–610; no non-finite values in 100,000 samples; frame 0 = 0, negative
  frames clamp to 0, overshoot clamping, `from`/`to`, and `durationInFrames` reach the target.
- **Easing.bezier**: endpoints and clamping are exact; worst deviation from a 200-step bisection
  reference is `1.65e-6` on the nearly flat `(0.7,0,1,0.6)` curve and `<=2.3e-7` on the common curves.
  That is visually negligible; x1/x2 are not validated (finding 5).
- **random/noise**: 200,000 draws are in `[0,1)`, mean within 0.005 of 0.5, distinct and repeatable;
  `noise` stays in `[-1,1]`, is continuous at integer lattice points and deterministic.
- **Sequence**: the existing 60-frame test verifies nested offsets (`inside K-10` for 10..30, `nested
  K-15` for 15..20), mounting exactly at `from` and unmounting at `from+duration`. I also checked the
  negative-`from`, zero-duration and parent-end clamping paths by inspection; they are consistent.
- **Untracked-component trap**: no top-of-component read of a frame value in `tsx/`. `Sequence` and
  `Audio` read the static context value (whose `frame` closure is dynamic); `useCurrentFrame` returns
  the accessor; `Composition` reads no frame. The warning in the docs is correct and the fixtures all
  read inside JSX.
- **Frame clock**: with no gate, `clock-plain.tsx` prints `p 0.000, 33.333, 66.667, 100.000` at frames
  0–3, exactly `k/fps`; the gated cases fail finding 1.
- **Determinism**: the existing two-driver test passes; two separate processes running
  `supermotion dev random.tsx --frames 40` produce byte-identical output. Driver state uses `Vec`/
  `BTreeMap`; no `HashMap` iteration reaches the batch stream. `Instant::now` is used for timeouts and
  the ready-hook gate; the hook gate leaks into output (finding 2).
- **Bundle**: the prelude is truly first: a module-scope `Math.random()` is identical in two processes
  and equals the first xorshift32 draw from `DEFAULT_SEED` (`0.8794664280827449`). The scratch temp dirs
  are gone after dozens of compiles (0 left under the temp dir). The capabilities merge keeps a
  declared app's network restriction and adds `supermotion:*` (test passes). Relative aliases/theme/
  translations do not survive the scratch app (finding 3).
- **Repo isolation**: `/Users/hmziq/frameworks/nsh` `git status --short` is empty before and after;
  `/Users/hmziq/nsh/skia` is empty; no file under `/Users/hmziq/nsh` outside `motion` changed after
  00:50. The only writes this audit made are under the scratchpad and `docs/audits/P1-D.md`.

## Findings

1. **major** — `crates/supermotion/src/driver.rs:356-360` and `:397-411`; claim at
   `docs/progress/P1-D.md:105-109`
   The ready gate advances the manual clock 1 ms per round, but `epoch` is never re-anchored:
   `advance_to` computes `target = epoch + k/fps` and `saturating_duration_since` cannot move the clock
   back. A gate longer than one frame therefore leaves the clock ahead of frame k for every following
   frame until the original target passes. Reproduced with the audited binary:
   - `gate-frame0.tsx` (a 100 ms `delayRender` timer, 30 fps): frame 0's re-rendered text is
     `f 0 ready true p 100.000`; frames 1–2 are `p 100.000` instead of 33.333/66.667.
   - `clock-delay.tsx` (a 1,000 ms gate, 10-frame composition): frames 1–3 are all `p 1000.000`, so the
     whole 333 ms video sees a clock one second ahead.
   - `timer-gated.tsx` (a 100 ms `setTimeout` plus a 200 ms gate) shows the flag at frame 0;
     `timer-plain.tsx` shows it at frame 3. The gate changes when a timer fires in the video.
   This contradicts `P1-D.md:109` ("gate time is caught up on the next step"). It is deterministic for
   timer releases but wrong as a frame timeline; the same code with a real-time release is not
   deterministic (finding 2). Fix: re-anchor `epoch` after every `settle_ready` that moved the clock —
   for the next frame k, set `epoch = clock.now() - frame_duration(k, fps)` — so `advance_to` never
   saturates and frames stay exactly one interval apart. If `performance.now()`/`Date.now()` are meant to
   include load time (NSH has no public clock-origin reset), document that explicitly and test it;
   otherwise avoid advancing the clock for gates that wait on real work. Add a test that compares a
   0 ms and a 1,000 ms gate on the same fixed-timer composition: the frame where the timer fires and
   the per-frame `performance.now()` values must be identical, or match the documented value.

2. **major** — `crates/supermotion/src/driver.rs:263-266` and `:397-411`
   The ready hook is checked after every round, but the loop unconditionally calls
   `advance_clock(1ms)` when either a `delayRender` handle or the hook is holding. When only the hook
   holds and the engine is idle, this is a tight loop that advances video time at CPU speed; the amount
   depends on how long the real work behind the hook takes and how fast the machine is. Measured with a
   scratch driver and a hook that returns false for 20 ms: 373 hook calls and frame 1 printed
   `p 372.000` instead of 33.333. A 30-second hook can advance many minutes of engine time and fire
   every app timer. This is a determinism leak, not just a clock shift. Fix: separate the two holds. If
   `busy` is false and only `hook_ready` is false, sleep 1 ms of real time and re-check without moving
   the manual clock; a hook that needs engine time should use a `delayRender` handle. Cap the rounds and
   add a test that a hook returning false for N ms leaves the engine clock at 0 and calls the hook a
   bounded number of times.

3. **major** — `crates/supermotion/src/bundle.rs:109-116`, `:165-186`, `:208-212`; claim at
   `docs/progress/P1-D.md:129-132`
   The user's `nsh.json` is copied verbatim into the scratch app, so every path relative to that config
   now resolves against the temp dir:
   - `resolve.alias` values are joined to the scratch dir by `nsh-bundler`'s `ResolveSetup::read`
     (`alias_base = dir` of the config). A scratch app with
     `"alias": { "@lib": "./lib/hello.tsx" }` fails with
     `[RESOLVE_ERROR] Could not resolve '@lib'` and "Matched alias not found".
   - A `"theme": "./theme.json"` string fails with
     `nsh.json: theme: ./theme.json: No such file or directory (os error 2)` because `theme_json`
     reads `dir.join(file)` from the scratch dir.
   - `locales/` translations are read from the scratch dir by `nsh_i18n::read_translations` (via
     `nsh-bundler`'s `i18n_json`), so an app's translation files are silently dropped.
   The progress report says the user's aliases/theme "survive"; they survive syntactically but not
   functionally. Fix: before writing the scratch config, absolutize path-like values against `app`
   (`resolve.alias` strings beginning `./` or `../`, and a string `theme`); `Path::join` on an absolute
   path returns it, so nsh-bundler then reads the right file. Copy (or symlink) `app/locales` into the
   scratch app, or pass the translations through the bundler API. Add an app-directory fixture with an
   alias, a theme file and a locales dir; assert the build succeeds and the alias/theme are used.

4. **minor** — `crates/supermotion/src/driver.rs:356-360`, `:397-411`
   A `delayRender` handle released from a `requestAnimationFrame` callback never releases the gate:
   the manual clock does not move with frames (`Clock::manual`, not `with_frames`), and `advance_clock`
   during `settle_ready` runs timers but not display frames. A fixture that registers a handle at module
   scope and calls `continueRender` in `requestAnimationFrame` times out:
   `ERR_MOTION_DELAY_RENDER: delayRender held the gate for 150 ms (labels: raf-release)`. This is a
   plausible pattern for "wait one frame". Fix: while gating, if a frame has been requested, call
   `control.frame()` at the current clock (or advance with frames enabled) before giving up; or document
   that only timers/promises may release handles and return a clear error for a frame request. Add the
   fixture as a test either way.

5. **minor** — `crates/supermotion/src/driver.rs:525-549`, `:558-565`; `tsx/math.ts:56-117`, `:176`
   Input validation is incomplete:
   - `positive_u32` checks `value > 0` and then rounds. `width: 0.4`, `height: 0.4` or
     `durationInFrames: 0.4` pass and become 0, violating the "positive" invariant documented on
     `CompositionMeta`; the TSX `Composition` passes the raw numbers through.
   - `parse_audio` validates only `start`/`end`. `trimStart: -1`, `trimEnd: -1`, `volume: 2` or
     `volume: NaN` reach `AudioClip` (TSX says `volume` is 0..1 and the trims are seconds) and fail
     later in `nsh-media`.
   - `interpolate(NaN, …)` returns NaN instead of a typed error; `Easing.bezier` accepts x1/x2 outside
     0..1 (the solver then explores a non-monotone x); `spring` silently maps infinite stiffness/mass
     through NaN; the infinite-config repro returns `to` instead of rejecting.
   Fix: round then require the result >= 1 (or require integers) for width/height/duration; require
   finite, non-negative trims and a finite 0..1 volume; validate finite interpolate input and bezier x
   control points; reject non-finite spring configuration. Add tests for each.

6. **minor** — `crates/supermotion/tests/driver.rs:46-271`
   The 15 integration tests cover the happy path but not the behaviours that failed above or the new
   API: no test for `set_ready_hook`; none for `DriverOptions { track_animations: false }` +
   `report_finished`; one `delayRender` handle only (no multiple handles or a release during a frame);
   no invalid audio start/end/trim/volume; no gate-clock or timer-firing test; no alias/theme/locales
   merge; no prelude-before-module test; no test of `set_props`/`propsOverride` (added at 01:20) and no
   `tsx/math.ts` unit tests at all (the math fixture exercises one value per helper). Fix: add the
   focused tests; the math checks in this report are a ready-made starting point.

7. **minor** — `docs/progress/P1-D.md:46`, `:109`, `:111-118`, `:129-132`, `:146`;
   `crates/supermotion/src/driver.rs:282-309`; `tsx/index.tsx:89`, `tsx/host.ts:27,35`
   The progress report is stale against the current authoring API:
   - `Composition` now merges `propsOverride()` over `defaultProps` and the driver has
     `set_props`/`PROPS_EVENT` (`supermotion:props`), but the props table and the host-protocol table
     omit them. It also still says "the full render command is built later" while `render.rs`/`cli.rs`
     now exist.
   - `:109` says gate time is caught up; it is not (finding 1).
   - `:131` says aliases/theme survive; they do not (finding 3).
   - `:146` says a 12-line prelude; the generated prelude is 10 lines (`bundle.rs:272-285`).
   - `Driver::select`'s doc says "sends select, settles, resizes"; the code resizes before sending.
   Fix the report after the code fixes, and keep the protocol table complete; these are exactly the
   status claims a reader will rely on.

8. **minor** — `crates/supermotion/src/bundle.rs:134-145`
   The source map is generated for `bundled.code` but the bytecode is compiled from
   `prelude(options.seed) + "\n" + bundled.code`, and that same map is attached to the engine. Any
   stack line in the combined source is therefore shifted by the prelude's lines. In the throw fixture,
   the user frame stayed at `bundle.js:112:12` (unmapped), so the reported line cannot be trusted.
   Fix: prepend the prelude's line count to the map's `mappings` (semicolons) or compile the prelude as
   a separate module, and add a throw fixture that asserts the reported source line. This only affects
   diagnostics, not frames.

9. **minor** — `crates/supermotion/src/driver.rs:335`, `:363-370`, `:376-389`
   `LocalEngine::pump` returns `None` when the engine stopped (VM stopped, shutdown, OOM), but every
   call ignores it. Then `settle` polls the full `delay_timeout` (30 s by default) and reports
   `ERR_MOTION_ENGINE: the engine did not go idle`; `advance_clock` reports "advance_clock was
   withdrawn" although the real cause is a stopped engine. Fix: check the `pump` result in `settle`,
   `advance_clock` and `step` and return a typed "the engine stopped" error immediately; add a test
   that a stopped engine does not wait for the timeout.

10. **minor** — `crates/supermotion/src/driver.rs:439-452`
    The finish-feedback loop is capped at 8 rounds. A composition with more than eight chained
    `timing()`/composite finishes gets the rest one frame later, which can change which frame a
    promise-chained animation starts on. The cap is documented but not tested. Fix: loop until
    `finished` is empty with a higher hard cap and an error when it is exceeded, or document the
    one-frame deferral and add a >8-chain test.

## Notes

- `Cargo.toml:18` still has the unused `nsh-testing` workspace dependency (Cargo warning; it does not
  fail `-D warnings`). `crates/supermotion/Cargo.toml`'s description also promises a worker pool that is
  not in this task.
- The `supermotion dev` evidence above was produced by the P1-D binary before the integrator replaced
  `main.rs` with `cli.rs`; the `dev` command itself moved to `cli.rs` and was not audited as P1-D.
- No blocker in the P1-D files themselves. The current workspace gate is red only in the integrator's
  `nsh-render`/`nsh-scene`/`init`/`render` work; the P1-D test target was green at 01:26.

## Audited bytes (sha256 prefix, current working tree)

`bundle.rs 1d50d1a3d5f62505`, `driver.rs 47125e2aa94a9c6f`, `error.rs 66fcfd9eb167b22b` (integrator
added two public constructors at 01:25; P1-D behaviour unchanged), `lib.rs c035c01a843f80f4`,
`main.rs 180443e3a255193f` (integrator's cli entry point; P1-D's `dev` body was in the 101-line file
audited at 01:09), `tests/driver.rs 32e4a5d83109fd24`, `tsx/index.tsx 95736785676fb7cf`,
`tsx/host.ts 88d0908b9123be7`, `tsx/math.ts 1917ed5107582a3b`,
`docs/progress/P1-D.md fa061ef5a4e2dc49`.