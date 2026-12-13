# Genre: explainer and tutorial

An explainer moves the viewer from a question to an answer in steps they could repeat. It runs 45 to 120 s.

## Start

`nsh-motion init --template explainer` (title, timeline, browser with a click, end screen) or `--template code`
(code morph and terminal). Calm styles keep attention on the content: `atelier-bloom`, `swiss-precision`,
`drafting-vellum` for technical material.

## Beats

| Beat | Share of length | Parts |
|---|---|---|
| Question | 5 to 10% | `TitleCard` with the question as the viewer would ask it |
| Map of steps | 5 to 10% | `Milestones`, `ListReveal` |
| Each step | 15 to 25% each, 3 to 5 steps | `BrowserFrame` and `Cursor`, `CodeWindow` and `CodeMorph`, `Terminal`, `FlowDiagram`, `Connector` |
| Result | 10% | The finished thing on screen |
| Recap and next step | 5 to 10% | `EndScreen` |

## Craft

- Show the map before the territory: list all steps once, then walk them, and keep a step counter or highlighted
  `Milestones` item visible so the viewer knows where they are.
- Change one thing per step. In code, `CodeMorph` between versions instead of cutting to a new block; the viewer
  sees only what moved.
- Point before you explain. A `Cursor`, `Spotlight` or `HighlightText` lands 6 to 10 frames before the words
  that describe it.
- Code on screen: at most 12 lines, at least 30 points at 1920 by 1080, one highlighted line at a time.
- Diagrams build in reading order, left to right or top to bottom, one node every 6 to 10 frames.
- Narration leads the picture by about 0.3 s; captions follow the voice exactly (`reference/captions.md`).

## Checks

- Every step's key frame reads without the voice-over.
- No code line or terminal output is clipped at the right edge; `check` reports it as `MOTION_E001` or `W009`.
