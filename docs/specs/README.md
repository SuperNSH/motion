# native_studio: the studio state machine, checked two ways

`native_studio.tla` is a TLA+ model of the Native NSH Studio editing state: two compositions, at most
`MaxLayers` layers, undo/redo, a drag "gesture", keyframes, transitions, markers and the transport. Its
executable mirror is `crates/nsh-motion/tests/studio/state.test.tsx`, which runs the real TypeScript
reducer (`tsx/native-studio-state.ts`) through a bounded BFS explorer and a seeded random walker and
checks the same properties after every transition.

## Running TLC

From this directory, with TLC2 20261215 (rev 5e4bb0c) or later:

```
timeout 150 java -cp tla2tools.jar tlc2.TLC -config native_studio.cfg native_studio.tla -workers 4
```

`timeout` matters: the model is finite but wide, and an unbounded run goes on for a long time.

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

## The model bound

`CONSTRAINT Constraint` keeps the state graph finite and small: at most `MaxLayers` layers over both
compositions, one marker, one snapshot in `undo` and `redo` together, at most four issued ids, a
clipboard of at most one layer, one keyframe entry, one transition, at most two "non-default" layer
attributes plus keyframes and transitions together, a frame of at most 1 with at most one transport or
view setting changed, and the view fixed. The constants are `MaxFrames = 4`, `MaxLayers = 2`,
`MaxUndo = 1`, `Ids = {a, b, c, d}`. These bounds are a property of the model, not of the
implementation; the TypeScript checker explores the full contract (six frames, two compositions, 256
layers, every parameter domain) instead.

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
   `0..duration`.
7. `ClipSplitConservation`: the two pieces of the last split start where the original started, meet at
   the split frame, add up to the original duration, last at least one frame each and have distinct ids
   (`lastSplit` is set by `SplitClipAt` and cleared by the next step, so this is a state predicate).
8. `MarkersValidUnique`: markers are in frame order with distinct frames inside the composition.
9. `SidecarRoundTrip`: `Parse(Serialize(docs))` reproduces every composition's layers, with the sidecar
   dropping markers and empty keyframe lists. The identity-level `Serialize`/`Parse` keep the model
   small; `state.test.tsx` proves the property over the real JSON (parse, re-serialise, and
   `evalLayerAtFrame` equality over every frame).
10. `GesturePushed`: a gesture pushes at most one snapshot (the gesture record counts its pushes).

## Result

With this configuration TLC does not finish in 150 s. Its last bounded run (the command above, alarm at
150 s) had found 217,518 distinct states with 208,989 still queued and no invariant or property
violated in what it explored:

```
Finished computing initial states: 2 distinct states generated at 2026-12-16 01:23:33.
Progress(5) at 2026-12-16 01:23:36: 15,707 states generated (15,707 s/min), 7,786 distinct states found (7,786 ds/min), 7,509 states left on queue.
Progress(6) at 2026-12-16 01:24:36: 348,757 states generated (333,050 s/min), 124,678 distinct states found (116,892 ds/min), 119,691 states left on queue.
Progress(6) at 2026-12-16 01:25:36: 648,124 states generated (299,367 s/min), 217,518 distinct states found (92,840 ds/min), 208,989 states left on queue.
```

So the spec has no completed "Model checking completed" run; what is established is narrower. Each of the
ten properties was seen to fail once on a mutated copy of the module (TLC reports `Invariant X is
violated`, or `Action property X is violated` for the two step properties, within seconds), so TLC does
check all ten on every state and transition it generates. The full-contract evidence is the
TypeScript checker below.

## The executable mirror

```
cd crates/nsh-motion/tests/studio && nsh test state.test.tsx
```

runs 40 tests: the reducer rules one by one (no-op cases return the same object), the fixture parse,
serialisation and TSX export, the store against a real `createPlayer` and against the harness app, and
the model checker: a breadth-first explorer over a six-frame, two-composition domain plus a random
walker seeded with 20261215 that applies every action type (locked layers, boundary frames, empty and
multi selections, split-then-undo-then-redo chains, 30% undo/redo steps, paste with empty and full
clipboards, markers, keyframes at 0 and `duration`, transitions, drag gestures). After every transition
it checks the invariants above plus the behavioural forms: `UNDO` of a mutation restores the pushed
snapshot exactly and `REDO` restores the mutation, a mutation after `UNDO` empties `redo`, locked layers
are untouched except through the exempt actions, splits conserve their clip, and the sidecar round trip
re-evaluates every layer identically. It prints

```
TLA_MODEL_CHECKER transitions=<N> bfs=<n1> random=<n2> actions=<per-type counts JSON>
```

and requires `N >= 50000` with every action type applied at least 20 times.
