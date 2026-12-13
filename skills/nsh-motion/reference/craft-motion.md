# Motion craft

Motion directs the eye. Each move should say where to look next, then stop. These numbers are starting points at
30 fps; scale frame counts by `fps / 30` at other rates.

## Enter, hold, exit

| Move | Frames | Curve |
|---|---|---|
| Text or card enters | 14 to 22 | `spring()` with damping 16 to 20, or `Easing.out(Easing.cubic)` |
| Exit | about two thirds of the entrance | `Easing.in(Easing.cubic)` |
| Stagger between siblings | 3 to 6 | Same curve as the entrance |
| Hold before the next move | at least 2 s plus 0.3 s per word | Nothing moves but ambient detail |
| Scene transition | 12 to 20 | `linearTiming` for fades and blurs, `springTiming` for slides |
| Slow camera push over a scene | the whole scene | `interpolate` from scale 1 to 1.03 to 1.06 |

Each style carries these as data: `theme.motion.enterSpring`, `exitEasing`, `exitDurationRatio`, `staggerFrames`,
`titleHoldMinFrames` and `cutStyle`. Read them with `useTheme()` so a style change retimes the video as well as
recolouring it.

## Rules

- **One focal move at a time.** When two things move, one leads and the other follows 4 to 8 frames later.
- **Nothing visible moves linearly** except a ticker, a progress bar or a counter. Linear motion reads as a machine.
- **Leave faster than you arrive.** A slow exit holds attention on something that is ending.
- **Overlap, do not queue.** Start the next element's entrance while the last one settles, about 4 frames before
  its spring comes to rest.
- **Distance follows size.** Small text travels 20 to 40 points; full-frame cards travel 80 to 160. A large travel
  on small text looks like a glitch.
- **Settle before reading.** The words must be still for most of their hold. Ambient motion (a gradient, a grain, a
  2% scale push) may continue.
- **Cut on the beat.** With music, put scene changes on beats from `useBeats`; put the entrance on the beat and let
  it land 6 to 10 frames later.

## Match the register

| Register | Feel | Presets |
|---|---|---|
| editorial, magazine | Slow, low overshoot, dissolves | `editorial-folio`, `signal-magazine` |
| swiss, technical | Short, exact, no overshoot, wipes | `swiss-precision`, `drafting-vellum` |
| poster, broadcast | Hard cuts and fast slides, heavy type | `broadside-poster`, `kinetic-broadcast` |
| brutal, print | Snappy springs, offset shadows, hard cuts | `neobrutal-zine`, `risograph-cobalt` |
| soft, playful | Bouncy springs (damping 10 to 14), rounded cards | `atelier-bloom`, `tactile-candy` |

## Slop to cut

- Every element using `fade-up`. Pick one entrance per role (titles, cards, labels) and keep it for the video.
- Spinning or bouncing logos with no reason in the story.
- Blur, glow and particles stacked on the same scene. Use at most one effect per scene.
- Transitions longer than the content they join.
- A gradient background that moves faster than the text on top of it.
