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
- **Settle before reading, never freeze dead.** Primary text and cards must settle cleanly so viewers can read, while subtle continuous ambient life continues during the hold (a gently floating badge or card micro-bob, a pulsing status dot, a thin progress hairline, a ticking counter, or a smoothly gliding `Code` `activeLine`).
- **Never put `posterize` on primary layout, card or headline entrances.** Stepping a 20-frame card entrance down to 6 values looks like 10 fps lag. Reserve `posterize` strictly for tiny decorative stamps or sticker micro-wiggles, and drive all primary entrances with full-fps `spring({ ..., config: theme.motion.enterSpring })`.
- **Glide code focus smoothly.** For code walkthroughs, use `<CodeWindow theme="auto" badge={...} status={...}>` with `<Code theme="auto" activeLine={...} />` driven by `Easing.inOut(Easing.cubic)` instead of snapping discrete `highlight` strings in one frame.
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
