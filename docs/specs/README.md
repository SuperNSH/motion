# native_studio: the studio state machine, checked two ways

`native_studio.tla` is a TLA+ model of the Native NSH Studio editing state: two compositions, at most
`MaxLayers` layers, undo/redo, a drag "gesture", keyframes, transitions, markers and the transport. Its
executable mirror is `crates/supermotion/tests/studio/state.test.tsx`, which runs the real TypeScript
reducer (`tsx/native-studio-state.ts`) through a bounded BFS explorer and a seeded random walker and
checks the same properties after every transition.

## Running TLC

From the repository root, with TLC2 20261215.015602 (rev: 5e4bb0c) or later (`tlc` below is
`java -cp tla2tools.jar tlc2.TLC`). Two configurations cover one module:

```
timeout 600 tlc -config docs/specs/native_studio.cfg docs/specs/native_studio.tla -workers 6 -nowarning
timeout 600 tlc -config docs/specs/native_studio_full.cfg docs/specs/native_studio.tla -simulate num=40 -depth 100 -workers 1 -nowarning
```

The first is the exhaustive breadth-first check of the small model; the second is a random simulation of
40 traces, up to 100 steps each, through the full model. `timeout` matters for the first: the state graph is
finite but wide (see Result), and an unbounded run goes on for a long time. TLC writes a `states/` directory
where it runs; delete it afterwards.

## What the model covers

Every action of the TypeScript reducer that changes documents, history, selection or the transport is an
action of `Next`: SelectTool, AddLayer, UpdateLayer (three fields: x, opacity, duration), DeleteSelected,
DuplicateSelected, CopySelected, PasteClipboard, SelectLayer, ToggleSelectLayer, ClearSelection,
MoveSelected, ResizeLayer, RotateLayer, NudgeSelected, AlignSelected, ReorderLayer, ToggleVisible,
ToggleLock, SplitClipAt, TrimClipStart, TrimClipEnd, MoveClip, SetKeyframe, DeleteKeyframe,
SetKeyframeEasing, SetTransition, AddMarker, DeleteMarker, Seek, SetIn, SetOut, ClearMarks, TogglePlay,
SetRate, SetZoom, SetPan, Undo, Redo, SwitchComp, LoadSidecar, MarkSaved, BeginGesture, EndGesture.
Markers live inside each composition's document (`docs[cid].markers`), as they do in the TypeScript
`StudioDocument`.

A mutating action pushes the pre-step snapshot onto `undo` only when no gesture is in progress or the
gesture has not pushed yet (`Mutation`); a gesture therefore produces one undo step. `Push` drops the
oldest snapshot past `MaxUndo`.

`copies` counts the copies already made from the current clipboard: `DuplicateSelected` and `PasteClipboard`
offset each copy by `copies + 1` (clamped to the model's positions, as the old fixed offset was) and add
one to the count, `CopySelected` and `LoadSidecar` reset it, and `Undo`, `Redo` and `SwitchComp` leave it
alone because it is not part of a snapshot.

`dirty` is not written by any action: `saved` is `NoSaved` until `MarkSaved` or `LoadSidecar` records the
documents, and `Next` derives `dirty'` from `docs'` and `saved'`. The TypeScript `MARK_SAVED` may also carry the
documents a Save wrote, which become `saved` as they are; `MarkSaved` here is the payload-less form
(`saved' = docs`), the only one the mirror generates, and `Next` derives `dirty'` from either the same way.
`ClipTo` only filters keyframes to the kept range, its end exclusive as the TypeScript `clipKeyframes`: every
keyframe value in the model is 0, so the value a real cut resamples at its boundary cannot be told from the
hold, and that property is the TypeScript checker's. So is the rule that an edit of an
animated property writes the keyframe at the playhead (`UpdateLayer` in the model writes the field only), and
the memory of in and out points per composition (`marksByComp` in the TypeScript state): the model's
compositions share one length, so a mark never needs remembering there.

## Limitations of the reducer, by design

- A split or trim resamples every integer frame of the keyframe segments that cross the cut, so both pieces
  evaluate exactly as the original did; when a piece has more frames than `MAX_KEYFRAMES` (512) the cut bakes
  one keyframe at the boundary instead and the eased curve is re-parameterised from there.
- A split or trim inside a transition window bakes the transition into per-frame keyframes for the kinds
  that map onto keyframable properties (fade, the four slides, scalePop) and drops it on the piece that
  loses it; a window longer than `MAX_KEYFRAMES` is baked with at most 512 evenly spaced samples, exact for
  a linear easing and a polyline approximation otherwise. A trim that leaves the clip shorter than a
  transition's window bakes that transition over the frames the clip keeps, so it is never replayed over
  the shorter window. A baked `scalePop` clamps its scale samples at 0.01, the smallest value the sidecar
  accepts, because a spring pop overshoots below 0 as it leaves (those frames are at opacity 0 anyway). No cut,
  keyframe or bake writes a keyframe on or past the clip's last frame, where the sidecar refuses it.
  `blur`, `wipe` and `circleIris` have no keyframe equivalent: the piece that keeps such a transition inside
  a shortened clip replays it over the shorter window.
- A paste or duplicate into a shorter composition cuts the copy like a trim of its end: a transition whose window
  lies beyond the cut is dropped and one that straddles it is baked, so the frames the copy keeps draw as the source did.

## The model bound

`CONSTRAINT Constraint` keeps the state graph finite and small: at most `MaxLayers` layers over both
compositions, one marker, one snapshot in `undo` and `redo` together, at most four issued ids, a
clipboard of at most one layer, a copy count of at most 2, one keyframe entry, one transition, at most two "non-default" layer
attributes plus keyframes and transitions together, a frame of at most 1 with at most one transport or
view setting changed, and the view fixed. `native_studio.cfg` sets `MaxFrames = 2`, `MaxLayers = 2`,
`MaxUndo = 1`, `Ids = {"a", "b", "c"}` and `Model = "small"`; `native_studio_full.cfg` sets `MaxFrames = 4`, `Ids = {"a", "b", "c", "d"}`
and `Model = "full"`. `Model = "small"` narrows the domains (one
rotation beyond 0, linear easing, the `x` property, the left edge, the up direction, the fade transition)
and tightens the constraint (a selection of at most one layer, an empty clipboard, no markers, split pieces
of different lengths, one gesture push, rate 1, a budget of one). These bounds are a property of the model,
not of the implementation; the TypeScript checker explores the full contract (six frames, two compositions,
1024 layers, every parameter domain) instead.

## Invariants

1. `TypeOK`: every variable, snapshot and layer field is in its domain; frames lie inside the
   composition; marks are ordered; every layer's id ranks below `nextId`.
2. `UniqueLayerIds`: no two layers of one composition share an id.
3. `SelectionValid`: the selection only names layers of the active composition.
4. `LockedImmutable`: a transition leaves every locked layer unchanged, unless it is the target of
   `ToggleVisible` or `ToggleLock`, or the transition is `Undo`, `Redo`, `LoadSidecar` or `SwitchComp`.
   It is a `[][step]_vars` safety property (listed under `PROPERTY`), checked on every generated
   transition, because recording the previous state in variables would make every transition a state.
5. `UndoRedoExactInverse`: a mutating step pushes exactly the pre-step snapshot (once per gesture) and
   clears `redo`; `Undo` restores `Top(undo)` exactly and pushes the pre-step snapshot onto `redo`;
   `Redo` is the mirror; a reset step empties both stacks; any other step leaves them alone. Also a
   `[][step]_vars` safety property.
6. `KeyframesSortedUnique`: each property's keyframes are strictly increasing by frame and lie within
   `0..duration - 1`; `SetKeyframe` clamps its frame into that range and every cut keeps only keyframes inside
   the piece.
7. `ClipSplitConservation`: the two pieces of the last split start where the original started, meet at
   the split frame, add up to the original duration, last at least one frame each and have distinct ids
   (`lastSplit` is set by `SplitClipAt` and cleared by the next step, so this is a state predicate).
8. `MarkersValidUnique`: markers are in frame order with distinct frames inside the composition.
9. `SidecarRoundTrip`: `Parse(Serialize(docs))` reproduces every composition's layers and markers; only
   empty keyframe lists are left out of the sidecar. The identity-level `Serialize`/`Parse` keep the model
   small; `state.test.tsx` proves the property over the real JSON (parse, re-serialise, and
   `evalLayerAtFrame` equality over every frame).
10. `GesturePushed`: a gesture pushes at most one snapshot (the gesture record counts its pushes).
11. `DirtyDerived`: `dirty = DirtyOf(docs, saved)`, true iff some document holds a layer or a marker while
    nothing is saved, and iff `docs # saved` afterwards. An undo back to the saved documents cleans, a
    redo dirties, and a selection never dirties.

## Result

Both runs below were taken on the final module (TLC2 2026.12.15.015602, rev: 5e4bb0c, 2026-12-18 01:48–01:58),
from a scratch copy of the module and the two configurations, with the two commands above.

Exhaustive breadth-first search of the small model (`native_studio.cfg`, `-workers 6`, alarm at 600 s): it does
not exhaust the graph in ten minutes. Every state it reached satisfied all eleven properties; the last
progress line before the alarm was

```
Progress(10) at 2026-12-18 01:57:08: 3,799,392 states generated (402,737 s/min), 320,164 distinct states found (34,032 ds/min), 240,692 states left on queue.
```

No `Invariant … is violated` or `Action property … is violated` line appeared. The graph is wide because the
state carries its own undo snapshot, so every combination of a document, a selection, a transport setting, a
gesture and a snapshot of each is a distinct state; the bound above keeps it finite, not small.

Random simulation of the full model (`native_studio_full.cfg`, 40 traces of up to 100 steps, one worker):

```
The number of states generated: 183457
Finished in 04min 15s at (2026-12-18 01:52:20)
```

No property was violated on any of the 183,457 states. The two properties this revision tightened were each
seen to fail on a copy of the module that still had the previous actions (`Parse` resetting markers,
`SetKeyframe` clamping to `duration`, `ClipTo` keeping its end frame), under the full model's simulation:
`Error: Invariant SidecarRoundTrip is violated.` after 10 states, and `Error: Invariant
KeyframesSortedUnique is violated.` after 4,452. On 2026-12-16 each of the eleven properties was seen to fail
once on a mutated copy of the then-current module (`DirtyDerived` on a copy whose `Next` leaves `dirty` alone;
TLC reports `Invariant X is violated`, or `Action property X is violated` for the two step properties, within
seconds), so TLC does check all eleven on every state and transition it generates. The full-contract evidence is
the TypeScript checker below, which runs the real reducer.

## The executable mirror

```
cd crates/supermotion/tests/studio && nsh test state.test.tsx
```

runs its tests: the reducer rules one by one (no-op cases return the same object), the fixture parse,
serialisation and TSX export, the store against a real `createPlayer` and against the harness app, and
the model checker: a breadth-first explorer over a six-frame, two-composition domain plus a random
walker seeded with 20261215 that applies every action type (locked layers, boundary frames, empty and
multi selections, split-then-undo-then-redo chains, 30% undo/redo steps, paste with empty and full
clipboards, markers, keyframes at 0 and `duration - 1`, transitions, drag gestures). After every transition
it checks the invariants above (including `dirty === derived` and the type of `saved`) plus the
behavioural forms: `UNDO` of a mutation restores the pushed snapshot exactly and `REDO` restores the
mutation, a mutation after `UNDO` empties `redo`, locked layers are untouched except through the exempt
actions, splits conserve their clip, the sidecar round trip re-evaluates every layer identically, and
after every `SPLIT_CLIP_AT`, `TRIM_CLIP_START` and `TRIM_CLIP_END` each keyframed property of a piece
evaluates as the original layer did at every integer frame of the piece when its keys are linear (within
1e-9), and otherwise at the original keyframes and at the cut, where the two pieces of a split meet; once
a cut has baked a transition into a piece, the placed piece (left, top, scale, rotation, opacity) is held
to the original's at every frame where the original is drawn. It prints

```
TLA_MODEL_CHECKER transitions=<N> bfs=<n1> random=<n2> actions=<per-type counts JSON>
```

and requires `N >= 50000` with every action type applied at least 20 times.
