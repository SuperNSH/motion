---- MODULE native_studio ----
EXTENDS Reals, Sequences, FiniteSets, TLC

CONSTANT MaxFrames, MaxLayers, MaxUndo, Ids, Model

Kinds == {"text"}
Tools == {"select", "hand"}
Rates == {1, 2}
Labels == {"m1"}

IdOrder == <<"a", "b", "c", "d", "e", "f", "g", "h">>
Min(a, b) == IF a <= b THEN a ELSE b
Max(a, b) == IF a >= b THEN a ELSE b
Rank(id) == CHOOSE k \in 1..Cardinality(Ids) : IdOrder[k] = id
FreshId(n) == IdOrder[Min(n, Cardinality(Ids))]
Comps == {"c1", "c2"}
CompFrames(cid) == MaxFrames
NoFrame == -1
GestureNone == [active |-> FALSE, pushed |-> FALSE, pushes |-> 0]
Frames == 0..MaxFrames - 1
Durations == 1..MaxFrames
KeyframeFrames == {-1, MaxFrames}
Positions == {0, 1}
Sizes == {1}
Opacities == {0, 1}
Values == {0}
Small == Model = "small"
Rotations == IF Small THEN {0, 90} ELSE {0, 90, 360}
Easings == IF Small THEN {"linear"} ELSE {"linear", "spring"}
Props == IF Small THEN {"x"} ELSE {"x", "opacity"}
Edges == IF Small THEN {"left"} ELSE {"left", "top"}
Directions == IF Small THEN {"up"} ELSE {"up", "front"}
Transitions == IF Small THEN {"fade"} ELSE {"fade", "slideUp"}
TransitionDurations == {1}
Keyframes == {[frame |-> f, value |-> v, easing |-> e] : f \in 0..MaxFrames, v \in Values, e \in Easings}
EmptyKeyframes == [p \in Props |-> <<>>]
NoTransition == [kind |-> "none", duration |-> 0, easing |-> "none"]
MissingLayer == [id |-> "none", kind |-> "text", locked |-> FALSE, visible |-> TRUE, from |-> 0, duration |-> 1,
                  x |-> 0, y |-> 0, w |-> 1, h |-> 1, rotation |-> 0, opacity |-> 1,
                  keyframes |-> EmptyKeyframes, transitionIn |-> NoTransition, transitionOut |-> NoTransition]
MissingSnapshot == [comp |-> "none", layers |-> <<>>, selected |-> {}, markers |-> <<>>]
NoSaved == [none |-> TRUE]
TransitionRecs == {NoTransition} \union {[kind |-> k, duration |-> d, easing |-> e] : k \in Transitions, d \in TransitionDurations, e \in Easings}
Markers == {[frame |-> f, label |-> l] : f \in Frames, l \in Labels}
Zooms == {0, 1}
Pans == {[x |-> 0, y |-> 0], [x |-> 1, y |-> 1]}
Gesture == {[active |-> a, pushed |-> p, pushes |-> n] : a, p \in BOOLEAN, n \in 0..2 * MaxUndo}
StageWidth == 2
StageHeight == 2

Map(s, f(_)) == [i \in 1..Len(s) |-> f(s[i])]
MapIndex(s, f(_, _)) == [i \in 1..Len(s) |-> f(i, s[i])]
Filter(s, p(_)) ==
  LET F[n \in 0..Len(s)] == IF n = 0 THEN <<>> ELSE IF p(s[n]) THEN Append(F[n - 1], s[n]) ELSE F[n - 1]
  IN F[Len(s)]
LayerSet(layers) == {layers[i] : i \in 1..Len(layers)}
IdsOf(layers) == {l.id : l \in LayerSet(layers)}
LockedLayers(layers) == {l \in LayerSet(layers) : l.locked}
FindLayer(layers, id) ==
  LET HasId(L) == L.id = id
      hits == Filter(layers, HasId)
  IN IF Len(hits) = 0 THEN MissingLayer ELSE hits[1]
Targets(layers, sel) == {l \in LayerSet(layers) : l.id \in sel /\ ~l.locked}
Index(layers, id) == CHOOSE i \in 1..Len(layers) : layers[i].id = id
Insert(s, i, x) == SubSeq(s, 1, i - 1) \o <<x>> \o SubSeq(s, i, Len(s))
Front(s) == SubSeq(s, 1, Max(Len(s) - 1, 0))
Top(s) == IF Len(s) = 0 THEN MissingSnapshot ELSE s[Len(s)]
Push(stack, snap) == IF Len(stack) >= MaxUndo THEN Append(SubSeq(stack, 2, Len(stack)), snap) ELSE Append(stack, snap)
ClampPosition(v) == Min(Max(v, 0), 1)
Upsert(list, kf) ==
  LET F[n \in 0..Len(list)] ==
        IF n = 0 THEN <<>>
        ELSE IF list[n].frame < kf.frame THEN Append(F[n - 1], list[n])
        ELSE IF list[n].frame = kf.frame THEN Append(F[n - 1], kf)
        ELSE IF n = 1 \/ list[n - 1].frame < kf.frame THEN Append(Append(F[n - 1], kf), list[n])
        ELSE Append(F[n - 1], list[n])
  IN IF Len(list) = 0 \/ Top(list).frame < kf.frame THEN Append(F[Len(list)], kf) ELSE F[Len(list)]
UpsertMarker(ms, m) ==
  LET F[n \in 0..Len(ms)] ==
        IF n = 0 THEN <<>>
        ELSE IF ms[n].frame < m.frame THEN Append(F[n - 1], ms[n])
        ELSE IF n = 1 \/ ms[n - 1].frame < m.frame THEN Append(Append(F[n - 1], m), ms[n])
        ELSE Append(F[n - 1], ms[n])
  IN IF Len(ms) = 0 \/ Top(ms).frame < m.frame THEN Append(F[Len(ms)], m) ELSE F[Len(ms)]
SortedUnique(list) == \A i \in 1..Len(list) - 1 : list[i].frame < list[i + 1].frame
ClipTo(list, lo, hi) ==
  LET Within(K) == K.frame >= lo /\ K.frame < hi
      Shifted(K) == [K EXCEPT !.frame = K.frame - lo]
  IN Map(Filter(list, Within), Shifted)
ClipKf(kf, lo, hi) == [p \in Props |-> ClipTo(kf[p], lo, hi)]
NormalizeRotation(r) == IF r <= -360 THEN 360 ELSE IF r < 0 THEN r + 360 ELSE IF r >= 360 THEN 360 ELSE r

VARIABLES comps, active, docs, selected, frame, playing, loop, rate, inFrame, outFrame, tool, zoom, pan,
          clipboard, undo, redo, dirty, saved, nextId, gesture, copies, lastSplit

vars == <<comps, active, docs, selected, frame, playing, loop, rate, inFrame, outFrame, tool, zoom, pan,
          clipboard, undo, redo, dirty, saved, nextId, gesture, copies, lastSplit>>
Transport == <<frame, playing, loop, rate, inFrame, outFrame>>
View == <<tool, zoom, pan>>
Core == <<active, docs, selected, clipboard, undo, redo, saved, nextId, gesture>>

Pick == [comp |-> active, layers |-> docs[active].layers, selected |-> selected, markers |-> docs[active].markers]

IsLayer(l) ==
  /\ l.id \in Ids /\ l.kind \in Kinds /\ l.locked \in BOOLEAN /\ l.visible \in BOOLEAN
  /\ l.from \in Frames /\ l.duration \in Durations /\ l.from + l.duration <= MaxFrames
  /\ l.x \in Positions /\ l.y \in Positions /\ l.w \in Sizes /\ l.h \in Sizes
  /\ l.rotation \in Rotations /\ l.opacity \in Opacities
  /\ l.keyframes \in [Props -> Seq(Keyframes)]
  /\ l.transitionIn \in TransitionRecs /\ l.transitionOut \in TransitionRecs

LayerKeyframesOk(l) ==
  \A p \in Props : SortedUnique(l.keyframes[p]) /\ \A i \in 1..Len(l.keyframes[p]) : l.keyframes[p][i].frame < l.duration

IsDoc(d) == \A l \in LayerSet(d.layers) : IsLayer(l) /\ d.markers \in Seq(Markers)
MarkersOk(ms) == \A i \in 1..Len(ms) : ms[i].frame \in Frames /\ ms[i].label \in Labels
             /\ \A a, b \in 1..Len(ms) : a < b => ms[a].frame < ms[b].frame
IsSnapshot(s) == s.comp \in Comps /\ \A l \in LayerSet(s.layers) : IsLayer(l)
                 /\ s.selected \in SUBSET Ids /\ s.markers \in Seq(Markers)
IsSaved(s) == IF s = NoSaved THEN TRUE ELSE (DOMAIN s) = Comps /\ \A cid \in Comps : (DOMAIN s[cid]) = {"layers", "markers"} /\ IsDoc(s[cid])
DirtyOf(d, s) == IF s = NoSaved THEN \E cid \in Comps : d[cid].layers # <<>> \/ d[cid].markers # <<>> ELSE d # s
IsSplit(r) == (DOMAIN r) = {"recorded", "orig", "left", "right"} /\ r.recorded \in BOOLEAN
          /\ (~r.recorded \/ (IsLayer(r.orig) /\ IsLayer(r.left) /\ IsLayer(r.right)))
NoSplit == [recorded |-> FALSE, orig |-> MissingLayer, left |-> MissingLayer, right |-> MissingLayer]
AllSnapshots == {undo[i] : i \in 1..Len(undo)} \union {redo[i] : i \in 1..Len(redo)}

Serialize(doc) ==
  LET WriteKeyframes(L) == [L EXCEPT !.keyframes = {[prop |-> p, list |-> L.keyframes[p]] : p \in {q \in Props : L.keyframes[q] # <<>>}}]
  IN [layers |-> Map(doc.layers, WriteKeyframes), markers |-> doc.markers]
Parse(sidecar) ==
  LET ReadKeyframes(L) == [L EXCEPT !.keyframes = [p \in Props |->
          LET hits == {pair.list : pair \in {q \in L.keyframes : q.prop = p}}
          IN IF hits = {} THEN <<>> ELSE CHOOSE list \in hits : TRUE]]
  IN [layers |-> Map(sidecar.layers, ReadKeyframes), markers |-> sidecar.markers]
SerializeAll(d) == [cid \in Comps |-> Serialize(d[cid])]
ParseAll(s) == [cid \in Comps |-> Parse(s[cid])]
SidecarRoundTrip == \A cid \in Comps : Parse(Serialize(docs[cid])) = docs[cid]
AllLayers == UNION {LayerSet(docs[cid].layers) : cid \in Comps}
MaxRankInUse ==
  LET ranks == {Rank(l.id) : l \in AllLayers} \union {0}
  IN CHOOSE r \in ranks : \A q \in ranks : q <= r

TypeOK ==
  /\ comps = Comps /\ active \in Comps
  /\ (DOMAIN docs) = Comps
  /\ \A cid \in Comps : (DOMAIN docs[cid]) = {"layers", "markers"} /\ IsDoc(docs[cid]) /\ Len(docs[cid].layers) <= MaxLayers
  /\ selected \in SUBSET Ids /\ frame \in Frames /\ playing \in BOOLEAN /\ loop \in BOOLEAN /\ rate \in Rates
  /\ inFrame \in Frames \union {NoFrame} /\ outFrame \in Frames \union {NoFrame}
  /\ (inFrame = NoFrame \/ outFrame = NoFrame \/ inFrame <= outFrame)
  /\ tool \in Tools /\ zoom \in Zooms /\ pan \in Pans
  /\ \A l \in LayerSet(clipboard) : IsLayer(l)
  /\ \A s \in AllSnapshots : IsSnapshot(s)
  /\ Len(undo) <= MaxUndo /\ Len(redo) <= MaxUndo
  /\ dirty \in BOOLEAN /\ IsSaved(saved) /\ nextId \in 1..Cardinality(Ids) + 1 /\ gesture \in Gesture
  /\ copies \in Nat
  /\ Ids = {IdOrder[i] : i \in 1..Cardinality(Ids)}
  /\ IsSplit(lastSplit)
  /\ \A cid \in Comps : \A l \in LayerSet(docs[cid].layers) : Rank(l.id) < nextId

UniqueLayerIds == \A cid \in Comps : \A i, j \in 1..Len(docs[cid].layers) : i # j => docs[cid].layers[i].id # docs[cid].layers[j].id
SelectionValid == selected \subseteq IdsOf(docs[active].layers)
KeyframesSortedUnique == \A cid \in Comps : \A l \in LayerSet(docs[cid].layers) : LayerKeyframesOk(l)
MarkersValidUnique == \A cid \in Comps : MarkersOk(docs[cid].markers)

ClipSplitConservation ==
  ~lastSplit.recorded
  \/ /\ lastSplit.left.from = lastSplit.orig.from
     /\ lastSplit.left.from + lastSplit.left.duration = lastSplit.right.from
     /\ lastSplit.left.duration + lastSplit.right.duration = lastSplit.orig.duration
     /\ lastSplit.left.duration >= 1 /\ lastSplit.right.duration >= 1
     /\ lastSplit.left.id # lastSplit.right.id

GesturePushed == ~gesture.active \/ gesture.pushes <= 1
DirtyDerived == dirty = DirtyOf(docs, saved)

AllKeyframeEntries == UNION {UNION {UNION { {<<cid, l.id, p, i>> : i \in 1..Len(l.keyframes[p])} : p \in Props} : l \in LayerSet(docs[cid].layers)} : cid \in Comps}
AllTransitionEntries == UNION {UNION {{<<cid, l.id, t>> : t \in {u \in {l.transitionIn, l.transitionOut} : u # NoTransition}} : l \in LayerSet(docs[cid].layers)} : cid \in Comps}
NonDefaultIn(ls) == {m \in LayerSet(ls) : m.from # 0 \/ m.duration # 1 \/ m.x # 0 \/ m.y # 0 \/ m.locked \/ ~m.visible \/ m.rotation # 0 \/ m.opacity # 1}
NonDefaultLayers == UNION { {<<cid, l.id>> : l \in NonDefaultIn(docs[cid].layers)} : cid \in Comps }
TransportFlags == (IF tool = "hand" THEN 1 ELSE 0) + (IF zoom = 1 THEN 1 ELSE 0) + (IF pan.x = 1 THEN 1 ELSE 0)
                + (IF playing THEN 1 ELSE 0) + (IF loop THEN 1 ELSE 0) + (IF rate = 2 THEN 1 ELSE 0)
                + (IF inFrame # NoFrame THEN 1 ELSE 0) + (IF outFrame # NoFrame THEN 1 ELSE 0)
LayerCount == Len(docs["c1"].layers) + Len(docs["c2"].layers)
MarkerCount == Len(docs["c1"].markers) + Len(docs["c2"].markers)
Snapshots == {undo[i] : i \in 1..Len(undo)} \union {redo[i] : i \in 1..Len(redo)}
HiddenNonDefault == {<<l.id>> : l \in NonDefaultIn(clipboard)}
                    \union UNION {{<<l.id>> : l \in NonDefaultIn(s.layers)} : s \in Snapshots}
Constraint ==
  /\ LayerCount <= MaxLayers /\ MarkerCount <= 1
  /\ frame <= MaxFrames - 1 /\ Len(undo) + Len(redo) <= 1
  /\ nextId <= 4
  /\ Len(clipboard) <= 1
  /\ copies <= 2
  /\ Cardinality(AllKeyframeEntries) <= 1
  /\ Cardinality(AllTransitionEntries) <= 1
  /\ frame + TransportFlags <= 1
  /\ tool = "select" /\ zoom = 0 /\ pan = [x |-> 0, y |-> 0]
  /\ Cardinality(AllKeyframeEntries) + Cardinality(AllTransitionEntries) + Cardinality(NonDefaultLayers)
    + Cardinality(HiddenNonDefault) <= (IF Small THEN 1 ELSE 2)
  /\ ~Small \/ ((Cardinality(selected) <= 1 /\ Len(clipboard) = 0 /\ MarkerCount = 0)
                      /\ (~lastSplit.recorded \/ lastSplit.left.duration # lastSplit.right.duration)
                      /\ gesture.pushes <= 1 /\ rate = 1)

MutatePush ==
  /\ undo' = Push(undo, Pick)
  /\ redo' = <<>>
  /\ saved' = saved
  /\ gesture' = (IF gesture.active THEN [gesture EXCEPT !.pushed = TRUE, !.pushes = @ + 1] ELSE GestureNone)
MutateCoalesce ==
  /\ undo' = undo
  /\ redo' = redo
  /\ gesture' = gesture
  /\ saved' = saved
Mutation == IF (~gesture.active \/ ~gesture.pushed) THEN MutatePush ELSE MutateCoalesce

SelectTool(t) == t \in Tools /\ tool' = t /\ UNCHANGED <<Transport, Core, zoom, pan, copies>> /\ lastSplit' = NoSplit
SetZoom(z) == z \in Zooms \union {99} /\ zoom' = (IF z \in Zooms THEN z ELSE zoom) /\ UNCHANGED <<Transport, Core, tool, pan, copies>> /\ lastSplit' = NoSplit
SetPan(p) == p \in Pans \union {[x |-> 99, y |-> 0]} /\ pan' = (IF p \in Pans THEN p ELSE pan) /\ UNCHANGED <<Transport, Core, tool, zoom, copies>> /\ lastSplit' = NoSplit
SelectLayer(id, extend) ==
  /\ id \in Ids /\ extend \in BOOLEAN /\ FindLayer(docs[active].layers, id) # MissingLayer
  /\ selected' = (IF extend THEN (IF id \in selected THEN selected \ {id} ELSE selected \union {id}) ELSE {id})
  /\ UNCHANGED <<Transport, View, active, docs, clipboard, undo, redo, saved, nextId, gesture, copies>> /\ lastSplit' = NoSplit
ToggleSelectLayer(id) ==
  /\ id \in Ids /\ FindLayer(docs[active].layers, id) # MissingLayer
  /\ selected' = IF id \in selected THEN selected \ {id} ELSE selected \union {id}
  /\ UNCHANGED <<Transport, View, active, docs, clipboard, undo, redo, saved, nextId, gesture, copies>> /\ lastSplit' = NoSplit
ClearSelection == selected' = {} /\ UNCHANGED <<Transport, View, active, docs, clipboard, undo, redo, saved, nextId, gesture, copies>> /\ lastSplit' = NoSplit

AddLayer(kind, at) ==
  /\ kind \in Kinds /\ at \in Positions \X Positions
  /\ Len(docs[active].layers) < MaxLayers /\ nextId <= Cardinality(Ids)
  /\ LET l == [id |-> FreshId(nextId), kind |-> kind, locked |-> FALSE, visible |-> TRUE, from |-> frame, duration |-> MaxFrames - frame,
                x |-> at[1], y |-> at[2], w |-> 1, h |-> 1, rotation |-> 0, opacity |-> 1,
                keyframes |-> EmptyKeyframes, transitionIn |-> NoTransition, transitionOut |-> NoTransition]
     IN /\ docs' = [docs EXCEPT ![active].layers = Append(@, l)]
        /\ selected' = {l.id}
        /\ nextId' = nextId + 1
  /\ Mutation
  /\ UNCHANGED <<Transport, View, active, clipboard, copies>> /\ lastSplit' = NoSplit

PatchFields == {"x", "opacity", "duration"}
PatchValues(f) == CASE f = "x" -> Positions [] f = "opacity" -> Opacities [] f = "duration" -> {1, MaxFrames} [] OTHER -> {}
UpdateLayer(id, f, v) ==
  /\ id \in Ids /\ f \in PatchFields /\ v \in PatchValues(f)
  /\ LET l == FindLayer(docs[active].layers, id)
         duration == IF l.from + v > MaxFrames THEN MaxFrames - l.from ELSE v
         Patched(L) == CASE f = "x" -> [L EXCEPT !.x = v] []
                           f = "opacity" -> [L EXCEPT !.opacity = v] []
                           OTHER -> [L EXCEPT !.duration = duration, !.keyframes = ClipKf(L.keyframes, 0, duration)]
         Edited(L) == IF L.id = id THEN Patched(L) ELSE L
     IN l # MissingLayer /\ ~l.locked /\ Patched(l) # l
        /\ docs' = [docs EXCEPT ![active].layers = Map(@, Edited)]
  /\ Mutation
  /\ UNCHANGED <<Transport, View, active, selected, clipboard, nextId, copies>> /\ lastSplit' = NoSplit

DeleteSelected ==
  /\ LET doomed == {l.id : l \in Targets(docs[active].layers, selected)}
         Kept(L) == L.id \notin doomed
     IN doomed # {} /\ docs' = [docs EXCEPT ![active].layers = Filter(@, Kept)]
  /\ selected' = {}
  /\ Mutation
  /\ UNCHANGED <<Transport, View, active, clipboard, nextId, copies>> /\ lastSplit' = NoSplit

CopySelected ==
  /\ LET IsTarget(L) == L \in Targets(docs[active].layers, selected)
     IN clipboard' = Filter(docs[active].layers, IsTarget)
  /\ copies' = 0
  /\ UNCHANGED <<Transport, View, active, docs, selected, undo, redo, saved, nextId, gesture>> /\ lastSplit' = NoSplit

FreshCopies(sources, first, n) ==
  LET Copy(i, L) == [L EXCEPT !.id = FreshId(first + i - 1), !.x = Min(L.x + n, 1), !.y = Min(L.y + n, 1), !.locked = FALSE]
  IN MapIndex(sources, Copy)

DuplicateSelected ==
  /\ LET IsTarget(L) == L \in Targets(docs[active].layers, selected)
         sources == Filter(docs[active].layers, IsTarget)
         made == FreshCopies(sources, nextId, copies + 1)
     IN Len(sources) > 0
        /\ Len(docs[active].layers) + Len(made) <= MaxLayers
        /\ nextId + Len(made) <= Cardinality(Ids) + 1
        /\ docs' = [docs EXCEPT ![active].layers = @ \o made]
        /\ selected' = IdsOf(made)
        /\ nextId' = nextId + Len(made)
        /\ copies' = copies + 1
  /\ Mutation
  /\ UNCHANGED <<Transport, View, active, clipboard>> /\ lastSplit' = NoSplit

PasteClipboard ==
  /\ LET made == FreshCopies(clipboard, nextId, copies + 1)
     IN Len(clipboard) > 0
        /\ Len(docs[active].layers) + Len(made) <= MaxLayers
        /\ nextId + Len(made) <= Cardinality(Ids) + 1
        /\ docs' = [docs EXCEPT ![active].layers = @ \o made]
        /\ selected' = IdsOf(made)
        /\ nextId' = nextId + Len(made)
        /\ copies' = copies + 1
  /\ Mutation
  /\ UNCHANGED <<Transport, View, active, clipboard>> /\ lastSplit' = NoSplit

ShiftLayer(l, dx, dy) == [l EXCEPT !.x = ClampPosition(l.x + dx), !.y = ClampPosition(l.y + dy)]
ShiftTargets(dx, dy) ==
  LET IsTarget(L) == L \in Targets(docs[active].layers, selected)
      Moved(L) == IF IsTarget(L) THEN ShiftLayer(L, dx, dy) ELSE L
  IN Map(docs[active].layers, Moved)
MoveSelected(dx, dy) ==
  /\ <<dx, dy>> \in {<<1, 0>>, <<0, 1>>}
  /\ (dx # 0 \/ dy # 0)
  /\ ShiftTargets(dx, dy) # docs[active].layers
  /\ docs' = [docs EXCEPT ![active].layers = ShiftTargets(dx, dy)]
  /\ Mutation
  /\ UNCHANGED <<Transport, View, active, selected, clipboard, nextId, copies>> /\ lastSplit' = NoSplit

NudgeSelected(d) ==
  /\ d \in {1}
  /\ ShiftTargets(d, 0) # docs[active].layers
  /\ docs' = [docs EXCEPT ![active].layers = ShiftTargets(d, 0)]
  /\ Mutation
  /\ UNCHANGED <<Transport, View, active, selected, clipboard, nextId, copies>> /\ lastSplit' = NoSplit

ResizeLayer(id, x, y, w, h) ==
  /\ id \in Ids
  /\ <<x, y>> \in {<<1, 0>>, <<0, 1>>}
  /\ <<w, h>> \in {<<1, 1>>}
  /\ LET l == FindLayer(docs[active].layers, id)
         Resized(L) == [L EXCEPT !.x = x, !.y = y, !.w = w, !.h = h]
         Edited(L) == IF L.id = id THEN Resized(L) ELSE L
     IN l # MissingLayer /\ ~l.locked /\ (l.x # x \/ l.y # y \/ l.w # w \/ l.h # h)
        /\ docs' = [docs EXCEPT ![active].layers = Map(@, Edited)]
  /\ Mutation
  /\ UNCHANGED <<Transport, View, active, selected, clipboard, nextId, copies>> /\ lastSplit' = NoSplit

RotateLayer(id, r) ==
  /\ id \in Ids /\ r \in {90}
  /\ LET l == FindLayer(docs[active].layers, id)
         Rotated(L) == [L EXCEPT !.rotation = NormalizeRotation(r)]
         Edited(L) == IF L.id = id THEN Rotated(L) ELSE L
     IN l # MissingLayer /\ ~l.locked /\ NormalizeRotation(r) # l.rotation
        /\ docs' = [docs EXCEPT ![active].layers = Map(@, Edited)]
  /\ Mutation
  /\ UNCHANGED <<Transport, View, active, selected, clipboard, nextId, copies>> /\ lastSplit' = NoSplit

MinOf(S) == CHOOSE v \in S : \A q \in S : v <= q
MaxOf(S) == CHOOSE v \in S : \A q \in S : q <= v
AlignTargets == Targets(docs[active].layers, selected)
Aligned(edge, l) ==
  LET ts == AlignTargets
      single == Cardinality(ts) = 1
      left == MinOf({t.x : t \in ts})
      right == MaxOf({t.x + t.w : t \in ts})
      top == MinOf({t.y : t \in ts})
      bottom == MaxOf({t.y + t.h : t \in ts})
  IN CASE edge = "left" -> [l EXCEPT !.x = IF single THEN 0 ELSE left] []
         edge = "right" -> [l EXCEPT !.x = IF single THEN StageWidth - l.w ELSE right - l.w] []
         edge = "top" -> [l EXCEPT !.y = IF single THEN 0 ELSE top] []
         OTHER -> [l EXCEPT !.y = IF single THEN StageHeight - l.h ELSE bottom - l.h]
AlignSelected(edge) ==
  /\ edge \in Edges
  /\ LET ts == AlignTargets
         MaybeAligned(L) == IF L \in ts THEN Aligned(edge, L) ELSE L
         aligned == Map(docs[active].layers, MaybeAligned)
     IN Cardinality(ts) > 0
        /\ \A l \in LayerSet(aligned) : l.x \in Positions /\ l.y \in Positions
        /\ aligned # docs[active].layers
        /\ docs' = [docs EXCEPT ![active].layers = aligned]
  /\ Mutation
  /\ UNCHANGED <<Transport, View, active, selected, clipboard, nextId, copies>> /\ lastSplit' = NoSplit

ReorderLayer(id, dir) ==
  /\ id \in Ids /\ dir \in Directions
  /\ LET ls == docs[active].layers
         i == Index(ls, id)
         target == CASE dir = "up" -> Min(i + 1, Len(ls)) [] dir = "down" -> Max(i - 1, 1) [] dir = "front" -> Len(ls) [] OTHER -> 1
         Others(L) == L.id # id
         rest == Filter(ls, Others)
     IN FindLayer(ls, id) # MissingLayer /\ ~FindLayer(ls, id).locked /\ target # i
        /\ docs' = [docs EXCEPT ![active].layers = Insert(rest, target, ls[i])]
  /\ Mutation
  /\ UNCHANGED <<Transport, View, active, selected, clipboard, nextId, copies>> /\ lastSplit' = NoSplit

ToggleVisible(id) ==
  /\ id \in Ids
  /\ LET Edited(L) == IF L.id = id THEN [L EXCEPT !.visible = ~L.visible] ELSE L
     IN FindLayer(docs[active].layers, id) # MissingLayer /\ docs' = [docs EXCEPT ![active].layers = Map(@, Edited)]
  /\ Mutation
  /\ UNCHANGED <<Transport, View, active, selected, clipboard, nextId, copies>> /\ lastSplit' = NoSplit

ToggleLock(id) ==
  /\ id \in Ids
  /\ LET Edited(L) == IF L.id = id THEN [L EXCEPT !.locked = ~L.locked] ELSE L
     IN FindLayer(docs[active].layers, id) # MissingLayer /\ docs' = [docs EXCEPT ![active].layers = Map(@, Edited)]
  /\ Mutation
  /\ UNCHANGED <<Transport, View, active, selected, clipboard, nextId, copies>> /\ lastSplit' = NoSplit

SplitClipAt(id, f) ==
  /\ id \in Ids /\ f \in {1, 2}
  /\ LET l == FindLayer(docs[active].layers, id)
         left == [l EXCEPT !.duration = f - l.from, !.transitionOut = NoTransition, !.keyframes = ClipKf(l.keyframes, 0, f - l.from)]
         right == [l EXCEPT !.id = FreshId(nextId), !.from = f, !.duration = l.from + l.duration - f, !.transitionIn = NoTransition,
                        !.keyframes = ClipKf(l.keyframes, f - l.from, l.duration)]
         ls == docs[active].layers
         i == Index(ls, id)
     IN l # MissingLayer /\ ~l.locked /\ l.from < f /\ f < l.from + l.duration /\ nextId <= Cardinality(Ids) /\ Len(ls) < MaxLayers
        /\ docs' = [docs EXCEPT ![active].layers = SubSeq(ls, 1, i - 1) \o <<left, right>> \o SubSeq(ls, i + 1, Len(ls))]
        /\ selected' = {right.id}
        /\ nextId' = nextId + 1
        /\ lastSplit' = [recorded |-> TRUE, orig |-> l, left |-> left, right |-> right]
  /\ Mutation
  /\ UNCHANGED <<Transport, View, active, clipboard, copies>>

TrimClipStart(id, nf) ==
  /\ id \in Ids /\ nf \in {0, 1}
  /\ LET l == FindLayer(docs[active].layers, id)
         Trimmed(L) == [L EXCEPT !.from = nf, !.duration = L.from + L.duration - nf, !.keyframes = ClipKf(L.keyframes, nf - L.from, L.duration)]
         Edited(L) == IF L.id = id THEN Trimmed(L) ELSE L
     IN l # MissingLayer /\ ~l.locked /\ nf # l.from /\ nf < l.from + l.duration
        /\ docs' = [docs EXCEPT ![active].layers = Map(@, Edited)]
  /\ Mutation
  /\ UNCHANGED <<Transport, View, active, selected, clipboard, nextId, copies>> /\ lastSplit' = NoSplit

TrimClipEnd(id, e) ==
  /\ id \in Ids /\ e \in {1, MaxFrames}
  /\ LET l == FindLayer(docs[active].layers, id)
         Trimmed(L) == [L EXCEPT !.duration = e - L.from, !.keyframes = ClipKf(L.keyframes, 0, e - L.from)]
         Edited(L) == IF L.id = id THEN Trimmed(L) ELSE L
     IN l # MissingLayer /\ ~l.locked /\ e > l.from /\ e # l.from + l.duration
        /\ docs' = [docs EXCEPT ![active].layers = Map(@, Edited)]
  /\ Mutation
  /\ UNCHANGED <<Transport, View, active, selected, clipboard, nextId, copies>> /\ lastSplit' = NoSplit

MoveClip(id, nf) ==
  /\ id \in Ids /\ nf \in {0, 1}
  /\ LET l == FindLayer(docs[active].layers, id)
         MovedClip(L) == [L EXCEPT !.from = nf]
         Edited(L) == IF L.id = id THEN MovedClip(L) ELSE L
     IN l # MissingLayer /\ ~l.locked /\ nf # l.from /\ nf + l.duration <= MaxFrames
        /\ docs' = [docs EXCEPT ![active].layers = Map(@, Edited)]
  /\ Mutation
  /\ UNCHANGED <<Transport, View, active, selected, clipboard, nextId, copies>> /\ lastSplit' = NoSplit

WithKeyframes(l, p, list) == [l EXCEPT !.keyframes = [l.keyframes EXCEPT ![p] = list]]
SetKeyframe(id, p, f, v, e) ==
  /\ id \in Ids /\ p \in Props /\ v \in Values /\ e \in Easings
  /\ LET l == FindLayer(docs[active].layers, id)
         at == Min(Max(f, 0), l.duration - 1)
         list == Upsert(l.keyframes[p], [frame |-> at, value |-> v, easing |-> e])
         Edited(L) == IF L.id = id THEN WithKeyframes(L, p, list) ELSE L
     IN l # MissingLayer /\ ~l.locked /\ f \in KeyframeFrames /\ list # l.keyframes[p]
        /\ docs' = [docs EXCEPT ![active].layers = Map(@, Edited)]
  /\ Mutation
  /\ UNCHANGED <<Transport, View, active, selected, clipboard, nextId, copies>> /\ lastSplit' = NoSplit

DeleteKeyframe(id, p, f) ==
  /\ id \in Ids /\ p \in Props /\ f \in Frames
  /\ LET l == FindLayer(docs[active].layers, id)
         Others(K) == K.frame # f
         list == Filter(l.keyframes[p], Others)
         Edited(L) == IF L.id = id THEN WithKeyframes(L, p, list) ELSE L
     IN l # MissingLayer /\ ~l.locked /\ Len(list) # Len(l.keyframes[p])
        /\ docs' = [docs EXCEPT ![active].layers = Map(@, Edited)]
  /\ Mutation
  /\ UNCHANGED <<Transport, View, active, selected, clipboard, nextId, copies>> /\ lastSplit' = NoSplit

SetKeyframeEasing(id, p, f, e) ==
  /\ id \in Ids /\ p \in Props /\ f \in Frames /\ e \in Easings
  /\ LET l == FindLayer(docs[active].layers, id)
         Eased(K) == IF K.frame = f THEN [K EXCEPT !.easing = e] ELSE K
         list == Map(l.keyframes[p], Eased)
         Edited(L) == IF L.id = id THEN WithKeyframes(L, p, list) ELSE L
     IN l # MissingLayer /\ ~l.locked /\ list # l.keyframes[p]
        /\ docs' = [docs EXCEPT ![active].layers = Map(@, Edited)]
  /\ Mutation
  /\ UNCHANGED <<Transport, View, active, selected, clipboard, nextId, copies>> /\ lastSplit' = NoSplit

SetTransition(id, edge, t) ==
  /\ id \in Ids /\ edge \in {"in", "out"} /\ t \in TransitionRecs
  /\ LET l == FindLayer(docs[active].layers, id)
         field == IF edge = "in" THEN "transitionIn" ELSE "transitionOut"
         Edited(L) == IF L.id = id THEN [L EXCEPT ![field] = t] ELSE L
     IN l # MissingLayer /\ ~l.locked /\ l[field] # t
        /\ docs' = [docs EXCEPT ![active].layers = Map(@, Edited)]
  /\ Mutation
  /\ UNCHANGED <<Transport, View, active, selected, clipboard, nextId, copies>> /\ lastSplit' = NoSplit

MarkerRemove(f) ==
  LET Others(M) == M.frame # f
  IN [docs EXCEPT ![active].markers = Filter(@, Others)]
MarkerAdd(f, lbl) == [docs EXCEPT ![active].markers = UpsertMarker(@, [frame |-> f, label |-> lbl])]
AddMarker(f, lbl) ==
  /\ f \in Frames /\ lbl \in Labels
  /\ (IF \E m \in 1..Len(docs[active].markers) : docs[active].markers[m].frame = f
     THEN docs' = MarkerRemove(f)
     ELSE (Len(docs[active].markers) < 2 /\ docs' = MarkerAdd(f, lbl)))
  /\ Mutation
  /\ UNCHANGED <<Transport, View, active, selected, clipboard, nextId, copies>> /\ lastSplit' = NoSplit

DeleteMarker(f) ==
  /\ f \in Frames
  /\ \E m \in 1..Len(docs[active].markers) : docs[active].markers[m].frame = f
  /\ docs' = MarkerRemove(f)
  /\ Mutation
  /\ UNCHANGED <<Transport, View, active, selected, clipboard, nextId, copies>> /\ lastSplit' = NoSplit

Seek(f) == f \in Frames /\ frame' = f /\ UNCHANGED <<playing, loop, rate, inFrame, outFrame, View, Core, copies>> /\ lastSplit' = NoSplit
SetIn ==
  /\ inFrame' = frame
  /\ outFrame' = (IF outFrame # NoFrame /\ outFrame < frame THEN frame ELSE outFrame)
  /\ UNCHANGED <<frame, playing, loop, rate, View, Core, copies>> /\ lastSplit' = NoSplit
SetOut ==
  /\ outFrame' = frame
  /\ inFrame' = (IF inFrame # NoFrame /\ inFrame > frame THEN frame ELSE inFrame)
  /\ UNCHANGED <<frame, playing, loop, rate, View, Core, copies>> /\ lastSplit' = NoSplit
ClearMarks == inFrame' = NoFrame /\ outFrame' = NoFrame /\ UNCHANGED <<frame, playing, loop, rate, View, Core, copies>> /\ lastSplit' = NoSplit
TogglePlay ==
  /\ playing' = ~playing
  /\ frame' = (IF (~playing /\ ~loop /\ frame >= (IF outFrame # NoFrame THEN outFrame ELSE MaxFrames - 1))
              THEN (IF inFrame # NoFrame THEN inFrame ELSE 0) ELSE frame)
  /\ UNCHANGED <<loop, rate, inFrame, outFrame, View, Core, copies>> /\ lastSplit' = NoSplit
SetRate(r) == r \in Rates \union {3} /\ rate' = (IF r \in Rates THEN r ELSE rate) /\ UNCHANGED <<frame, playing, loop, inFrame, outFrame, View, Core, copies>> /\ lastSplit' = NoSplit

Undo ==
  /\ undo # <<>>
  /\ LET snap == Top(undo)
     IN /\ undo' = Front(undo)
        /\ redo' = Push(redo, Pick)
        /\ active' = snap.comp
        /\ docs' = [docs EXCEPT ![snap.comp] = [layers |-> snap.layers, markers |-> snap.markers]]
        /\ selected' = snap.selected
  /\ gesture' = GestureNone
  /\ UNCHANGED <<Transport, View, clipboard, nextId, saved, copies>> /\ lastSplit' = NoSplit

Redo ==
  /\ redo # <<>>
  /\ LET snap == Top(redo)
     IN /\ redo' = Front(redo)
        /\ undo' = Push(undo, Pick)
        /\ active' = snap.comp
        /\ docs' = [docs EXCEPT ![snap.comp] = [layers |-> snap.layers, markers |-> snap.markers]]
        /\ selected' = snap.selected
  /\ gesture' = GestureNone
  /\ UNCHANGED <<Transport, View, clipboard, nextId, saved, copies>> /\ lastSplit' = NoSplit

SwitchComp(cid) ==
  /\ cid \in Comps /\ cid # active
  /\ active' = cid
  /\ selected' = {} /\ undo' = <<>> /\ redo' = <<>> /\ gesture' = GestureNone
  /\ frame' = Min(frame, CompFrames(cid) - 1)
  /\ inFrame' = (IF (inFrame # NoFrame /\ inFrame >= CompFrames(cid)) THEN CompFrames(cid) - 1 ELSE inFrame)
  /\ outFrame' = (IF (outFrame # NoFrame /\ outFrame >= CompFrames(cid)) THEN CompFrames(cid) - 1 ELSE outFrame)
  /\ UNCHANGED <<playing, loop, rate, View, docs, clipboard, nextId, saved, copies>> /\ lastSplit' = NoSplit

LoadSidecar ==
  /\ docs' = ParseAll(SerializeAll(docs))
  /\ selected' = {} /\ undo' = <<>> /\ redo' = <<>> /\ saved' = docs' /\ gesture' = GestureNone /\ copies' = 0
  /\ nextId' = MaxRankInUse + 1
  /\ UNCHANGED <<Transport, View, active, clipboard>> /\ lastSplit' = NoSplit

MarkSaved == saved' = docs /\ UNCHANGED <<Transport, View, active, docs, selected, clipboard, undo, redo, nextId, gesture, copies>> /\ lastSplit' = NoSplit
BeginGesture ==
  /\ (~gesture.active \/ gesture.pushed)
  /\ gesture' = [active |-> TRUE, pushed |-> FALSE, pushes |-> 0]
  /\ UNCHANGED <<Transport, View, active, docs, selected, clipboard, undo, redo, saved, nextId, copies>> /\ lastSplit' = NoSplit
EndGesture ==
  /\ gesture.active
  /\ gesture' = GestureNone
  /\ UNCHANGED <<Transport, View, active, docs, selected, clipboard, undo, redo, saved, nextId, copies>> /\ lastSplit' = NoSplit

AnyAddLayer == \E kind \in Kinds : AddLayer(kind, <<0, 0>>)
AnyUpdateLayer == \E id \in Ids : \E f \in PatchFields : \E v \in PatchValues(f) : UpdateLayer(id, f, v)
AnySelectLayer == \E id \in Ids : \E extend \in BOOLEAN : SelectLayer(id, extend)
AnyToggleSelectLayer == \E id \in Ids : ToggleSelectLayer(id)
AnyMoveSelected == \E d \in {<<1, 0>>, <<0, 1>>} : MoveSelected(d[1], d[2])
AnyNudgeSelected == \E d \in {1} : NudgeSelected(d)
AnyResizeLayer == \E id \in Ids : \E p \in {<<1, 0>>, <<0, 1>>} : ResizeLayer(id, p[1], p[2], 1, 1)
AnyRotateLayer == \E id \in Ids : RotateLayer(id, 90)
AnyAlignSelected == \E edge \in Edges : AlignSelected(edge)
AnyReorderLayer == \E id \in Ids : \E dir \in Directions : ReorderLayer(id, dir)
AnyToggleVisible == \E id \in Ids : ToggleVisible(id)
AnyToggleLock == \E id \in Ids : ToggleLock(id)
AnyToggle == AnyToggleVisible \/ AnyToggleLock
AnySplitClipAt == \E id \in Ids : \E f \in {1, 2} : SplitClipAt(id, f)
AnyTrimClipStart == \E id \in Ids : \E nf \in {0, 1} : TrimClipStart(id, nf)
AnyTrimClipEnd == \E id \in Ids : \E e \in {1, MaxFrames} : TrimClipEnd(id, e)
AnyMoveClip == \E id \in Ids : \E nf \in {0, 1} : MoveClip(id, nf)
AnySetKeyframe == \E id \in Ids : \E p \in Props : \E f \in KeyframeFrames : \E v \in Values : \E e \in Easings : SetKeyframe(id, p, f, v, e)
AnyDeleteKeyframe == \E id \in Ids : \E p \in Props : \E f \in Frames : DeleteKeyframe(id, p, f)
AnySetKeyframeEasing == \E id \in Ids : \E p \in Props : \E f \in Frames : \E e \in Easings : SetKeyframeEasing(id, p, f, e)
AnySetTransition == \E id \in Ids : \E edge \in {"in", "out"} : \E t \in TransitionRecs : SetTransition(id, edge, t)
AnyAddMarker == \E f \in Frames : \E lbl \in Labels : AddMarker(f, lbl)
AnyDeleteMarker == \E f \in Frames : DeleteMarker(f)
AnySeek == \E f \in Frames : Seek(f)
AnySetRate == \E r \in Rates \union {3} : SetRate(r)
AnySetTool == \E t \in Tools : SelectTool(t)
AnySetZoom == \E z \in Zooms \union {99} : SetZoom(z)
AnySetPan == \E p \in Pans \union {[x |-> 99, y |-> 0]} : SetPan(p)
AnySwitchComp == \E cid \in Comps : SwitchComp(cid)

MutatingStep ==
  \/ AnyAddLayer \/ AnyUpdateLayer \/ DeleteSelected \/ DuplicateSelected \/ PasteClipboard
  \/ AnyMoveSelected \/ AnyNudgeSelected \/ AnyResizeLayer \/ AnyRotateLayer \/ AnyAlignSelected \/ AnyReorderLayer
  \/ AnyToggle \/ AnySplitClipAt \/ AnyTrimClipStart \/ AnyTrimClipEnd \/ AnyMoveClip
  \/ AnySetKeyframe \/ AnyDeleteKeyframe \/ AnySetKeyframeEasing \/ AnySetTransition
  \/ AnyAddMarker \/ AnyDeleteMarker
ResetStep == LoadSidecar \/ AnySwitchComp

ToggleTargets == {FindLayer(docs[active].layers, id) : id \in {i \in Ids : ToggleVisible(i) \/ ToggleLock(i)}}
PickOf(cid, ls, sel, ms) == [comp |-> cid, layers |-> ls, selected |-> sel, markers |-> ms]

LockedLayersUnchanged ==
  \A l \in (LockedLayers(docs[active].layers) \ ToggleTargets) : \E m \in LayerSet(docs'[active].layers) : m = l
LockedImmutable == [][LockedLayersUnchanged \/ Undo \/ Redo \/ ResetStep]_vars

MutationConsistency ==
  IF (~gesture.active \/ ~gesture.pushed)
  THEN /\ undo' = Push(undo, Pick)
       /\ redo' = <<>>
       /\ (~gesture.active \/ gesture'.pushed)
  ELSE /\ undo' = undo
       /\ redo' = redo
UndoRestores == undo' = Front(undo) /\ redo' = Push(redo, Pick) /\ PickOf(active', docs'[active'].layers, selected', docs'[active'].markers) = Top(undo) /\ ~gesture'.active
RedoRestores == redo' = Front(redo) /\ undo' = Push(undo, Pick) /\ PickOf(active', docs'[active'].layers, selected', docs'[active'].markers) = Top(redo) /\ ~gesture'.active
ResetClears == undo' = <<>> /\ redo' = <<>> /\ selected' = {} /\ ~gesture'.active
UndoRedoExactInverse ==
  [][    (MutatingStep /\ MutationConsistency)
     \/ (Undo /\ UndoRestores)
     \/ (Redo /\ RedoRestores)
     \/ (ResetStep /\ ResetClears)
     \/ (~MutatingStep /\ ~Undo /\ ~Redo /\ ~ResetStep /\ undo' = undo /\ redo' = redo)]_vars

Step ==
  \/ AnySetTool \/ AnyAddLayer \/ AnyUpdateLayer \/ DeleteSelected \/ DuplicateSelected \/ CopySelected \/ PasteClipboard
  \/ AnySelectLayer \/ AnyToggleSelectLayer \/ ClearSelection
  \/ AnyMoveSelected \/ AnyNudgeSelected \/ AnyResizeLayer \/ AnyRotateLayer \/ AnyAlignSelected \/ AnyReorderLayer
  \/ AnyToggle \/ AnySplitClipAt \/ AnyTrimClipStart \/ AnyTrimClipEnd \/ AnyMoveClip
  \/ AnySetKeyframe \/ AnyDeleteKeyframe \/ AnySetKeyframeEasing \/ AnySetTransition
  \/ AnyAddMarker \/ AnyDeleteMarker \/ AnySeek \/ SetIn \/ SetOut \/ ClearMarks \/ TogglePlay \/ AnySetRate
  \/ AnySetZoom \/ AnySetPan \/ Undo \/ Redo \/ ResetStep \/ MarkSaved \/ BeginGesture \/ EndGesture

Next == Step /\ comps' = comps /\ dirty' = DirtyOf(docs', saved')


Init ==
  /\ comps = Comps
  /\ active \in Comps
  /\ docs = [cid \in Comps |-> [layers |-> <<>>, markers |-> <<>>]]
  /\ selected = {}
  /\ frame = 0 /\ playing = FALSE /\ loop = FALSE /\ rate = 1
  /\ inFrame = NoFrame /\ outFrame = NoFrame
  /\ tool = "select" /\ zoom = 0 /\ pan = [x |-> 0, y |-> 0]
  /\ clipboard = <<>> /\ undo = <<>> /\ redo = <<>> /\ dirty = FALSE /\ saved = NoSaved
  /\ nextId = 1 /\ gesture = GestureNone /\ copies = 0 /\ lastSplit = NoSplit

Spec == Init /\ [][Next]_vars
====
