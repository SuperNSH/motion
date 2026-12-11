import type { AnimatedNode } from "nsh";
import { FrameContext, type FrameInfo } from "./host";
import { interpolateColors } from "./color";
import { Easing } from "./math";

export type TimelineValue = number | string;

export type TimelineEase = (progress: number) => number;

export type TimelineShape = Record<string, Record<string, TimelineValue>>;

export type TimelineStep<R = void> = Iterable<TimelineCommand, R, unknown>;

export type TimelineTask = { readonly id: number };

export type TimelineOptions = {
  markers?: Record<string, number>;
};

export type TimelineTrack<P extends Record<string, TimelineValue>> = {
  readonly name: string;
  to(values: Partial<P>, frames: number, easing?: TimelineEase): TimelineStep;
};

export type TimelineBuilder<S extends TimelineShape = TimelineShape> = {
  track<K extends keyof S & string>(name: K, initial: S[K]): TimelineTrack<S[K]>;
};

export type Timeline<S extends TimelineShape = TimelineShape> = {
  readonly duration: number;
  readonly tracks: { readonly [K in keyof S]: Readonly<S[K]> };
  at<K extends keyof S & string, P extends keyof S[K] & string>(track: K, prop: P, frame: number): S[K][P];
};

export type TimelineTrackView<P extends Record<string, TimelineValue>> = { readonly [K in keyof P]: () => P[K] } & {
  animated(prop: keyof P & string): AnimatedNode;
};

export type TimelineView<S extends TimelineShape = TimelineShape> = { readonly duration: number } & {
  readonly [K in keyof S]: TimelineTrackView<S[K]>;
};

type Segment = {
  readonly start: number;
  end: number;
  readonly frames: number;
  from: TimelineValue;
  to: TimelineValue;
  easing: TimelineEase;
  readonly owner: number;
};

type Lane = {
  readonly track: string;
  readonly prop: string;
  readonly initial: TimelineValue;
  readonly segments: Segment[];
};

type Write = { readonly lane: Lane; readonly to: TimelineValue };

type TimelineCommand =
  | { readonly kind: "wait"; readonly frames: number }
  | { readonly kind: "until"; readonly target: number | string }
  | { readonly kind: "clock" }
  | { readonly kind: "tween"; readonly writes: readonly Write[]; readonly frames: number; readonly easing: TimelineEase }
  | { readonly kind: "spawn"; readonly step: TimelineStep<unknown> }
  | { readonly kind: "join"; readonly task: Task }
  | { readonly kind: "cancel"; readonly task: Task }
  | { readonly kind: "race"; readonly tasks: readonly Task[] };

type Compiled = {
  readonly duration: number;
  readonly lanes: ReadonlyMap<string, ReadonlyMap<string, Lane>>;
};

const MAX_STEPS_PER_FRAME = 100000;
const MAX_FRAMES = 1000000;
const MAX_SPAWN_DEPTH = 128;
const ZERO_LOOP_LIMIT = 256;
const DEFAULT_EASING: TimelineEase = Easing.out(Easing.cubic);
const CLOCK_COMMAND: TimelineCommand = { kind: "clock" };

class CommandStep implements TimelineStep {
  readonly command: TimelineCommand;

  constructor(command: TimelineCommand) {
    this.command = command;
  }

  [Symbol.iterator](): Iterator<TimelineCommand, void, unknown> {
    let done = false;
    const command = this.command;
    return {
      next(): IteratorResult<TimelineCommand, void> {
        if (done) return { value: undefined, done: true };
        done = true;
        return { value: command, done: false };
      },
    };
  }
}

const WAIT_ZERO = new CommandStep({ kind: "wait", frames: 0 });
const WAIT_ONE = new CommandStep({ kind: "wait", frames: 1 });

function describe(value: unknown): string {
  if (typeof value === "string") return JSON.stringify(value);
  if (typeof value === "function") return "a function";
  if (typeof value === "object") return value === null ? "null" : "an object";
  return String(value);
}

function checkFrames(label: string, frames: number): number {
  if (!Number.isInteger(frames) || frames < 0) {
    throw new Error(label + ": frames must be a whole number of frames, 0 or more; got " + describe(frames));
  }
  return frames;
}

function checkEasing(label: string, easing: unknown): TimelineEase {
  if (typeof easing !== "function") {
    throw new Error(label + ": easing must be a function of progress, such as Easing.out(Easing.cubic); got " + describe(easing));
  }
  return easing as TimelineEase;
}

function checkEased(track: string, progress: number, eased: unknown): number {
  if (typeof eased !== "number" || !Number.isFinite(eased)) {
    throw new Error(
      "timeline: " +
        JSON.stringify(track) +
        ".to(): easing must return a finite number; it returned " +
        describe(eased) +
        " at progress " +
        progress,
    );
  }
  return eased;
}

function nullRecord<T>(): Record<string, T> {
  return Object.create(null) as Record<string, T>;
}

function isColor(text: string): boolean {
  try {
    interpolateColors(0, [0, 1], [text, text]);
    return true;
  } catch {
    return false;
  }
}

function checkValue(label: string, initial: TimelineValue, value: unknown): TimelineValue {
  if (typeof initial === "number") {
    if (typeof value !== "number" || !Number.isFinite(value)) {
      throw new Error(label + " takes a finite number; got " + describe(value));
    }
    return value;
  }
  if (typeof value !== "string" || !isColor(value)) {
    throw new Error(
      label + " takes a CSS color (#rgb, #rrggbb, rgb(), rgba() or transparent); got " + describe(value),
    );
  }
  return value;
}

function isStep(value: unknown): value is TimelineStep<unknown> {
  return typeof value === "object" && value !== null && Symbol.iterator in value;
}

function checkStep(label: string, value: unknown): TimelineStep<unknown> {
  if (!isStep(value)) {
    throw new Error(label + " needs a timeline step, such as box.to(...) or a Tl verb; got " + describe(value));
  }
  return value;
}

function checkSteps(label: string, steps: readonly unknown[]): void {
  steps.forEach((step, index) => checkStep(label + " argument " + index, step));
}

function checkBody(label: string, body: unknown): () => TimelineStep<unknown> {
  if (typeof body !== "function") {
    throw new Error(label + " takes a function returning a step, such as () => box.to(...); got " + describe(body));
  }
  return body as () => TimelineStep<unknown>;
}

function taskOf(label: string, value: TimelineTask): Task {
  if (!(value instanceof Task)) throw new Error(label + " needs a task from Tl.spawn; got " + describe(value));
  return value;
}

function defer<R>(make: () => Generator<TimelineCommand, R, unknown>): TimelineStep<R> {
  return { [Symbol.iterator]: make };
}

function precedes(a: Task, b: Task): boolean {
  return a.wakeAt < b.wakeAt || (a.wakeAt === b.wakeAt && a.id < b.id);
}

const COMMAND_KINDS: ReadonlySet<string> = new Set([
  "wait",
  "until",
  "clock",
  "tween",
  "spawn",
  "join",
  "cancel",
  "race",
]);

function checkCommand(value: unknown): TimelineCommand {
  if (typeof value === "object" && value !== null) {
    const kind = (value as { kind?: unknown }).kind;
    if (typeof kind === "string" && COMMAND_KINDS.has(kind)) {
      return value as TimelineCommand;
    }
  }
  throw new Error(
    "timeline: the generator yielded " + describe(value) + "; use yield* with a step such as box.to(...) or a Tl verb",
  );
}

class Task {
  readonly id: number;
  readonly iterator: Iterator<TimelineCommand, unknown, unknown>;
  readonly children: Task[] = [];
  readonly lanes = new Set<Lane>();
  readonly waiters: Array<() => void> = [];
  done = false;
  blocked = false;
  token = 0;
  wakeAt = 0;

  constructor(id: number, iterator: Iterator<TimelineCommand, unknown, unknown>) {
    this.id = id;
    this.iterator = iterator;
  }
}

function valueIn(track: string, segment: Segment, frame: number): TimelineValue {
  const reached = Math.min(Math.max(frame, segment.start), segment.end);
  const finish = segment.start + segment.frames;
  if (reached >= finish) return segment.to;
  const progress = (reached - segment.start) / segment.frames;
  if (typeof segment.from === "number" && typeof segment.to === "number") {
    const eased = checkEased(track, progress, segment.easing(progress));
    return segment.from + (segment.to - segment.from) * eased;
  }
  return interpolateColors(reached, [segment.start, finish], [String(segment.from), String(segment.to)], {
    easing: (p: number): number => checkEased(track, p, segment.easing(p)),
  });
}

function readLane(lane: Lane, frame: number): TimelineValue {
  const segments = lane.segments;
  const count = segments.length;
  if (count === 0) return lane.initial;
  const last = segments[count - 1];
  if (last.start <= frame) return valueIn(lane.track, last, frame);
  let low = 0;
  let high = count - 2;
  let found = -1;
  while (low <= high) {
    const middle = (low + high) >> 1;
    if (segments[middle].start <= frame) {
      found = middle;
      low = middle + 1;
    } else {
      high = middle - 1;
    }
  }
  return found < 0 ? lane.initial : valueIn(lane.track, segments[found], frame);
}

function cutLane(lane: Lane, at: number): void {
  const segments = lane.segments;
  let index = segments.length - 1;
  while (index >= 0 && segments[index].end > at) {
    if (segments[index].start >= at) segments.splice(index, 1);
    else segments[index].end = at;
    index -= 1;
  }
}

function cutOwned(lane: Lane, owner: number, at: number): void {
  const segments = lane.segments;
  for (let index = segments.length - 1; index >= 0 && segments[index].end > at; index -= 1) {
    const segment = segments[index];
    if (segment.owner !== owner) continue;
    if (segment.start >= at) segments.splice(index, 1);
    else segment.end = at;
  }
}

class Scheduler {
  private readonly queue: Task[] = [];
  private readonly tasks: Task[] = [];
  private readonly markers: ReadonlyMap<string, number>;
  private now = 0;
  private steps = 0;
  private stepFrame = 0;
  private end = 0;
  private nesting = 0;

  constructor(markers: ReadonlyMap<string, number>) {
    this.markers = markers;
  }

  run(root: Iterator<TimelineCommand, unknown, unknown>): number {
    this.advance(this.newTask(root), undefined);
    for (let next = this.pop(); next !== undefined; next = this.pop()) {
      if (next.done) continue;
      this.now = next.wakeAt;
      this.advance(next, undefined);
    }
    const stuck = this.tasks.find((task) => !task.done);
    if (stuck !== undefined) {
      throw new Error("timeline: task " + stuck.id + " waits for a task that never finishes");
    }
    return this.end;
  }

  private newTask(iterator: Iterator<TimelineCommand, unknown, unknown>): Task {
    const task = new Task(this.tasks.length, iterator);
    this.tasks.push(task);
    return task;
  }

  private advance(task: Task, input: unknown): void {
    let result = this.resume(task, input);
    while (!task.done) {
      if (result.done) {
        this.finish(task);
        return;
      }
      const command = checkCommand(result.value);
      switch (command.kind) {
        case "wait":
          if (command.frames > 0) {
            this.schedule(task, this.now + command.frames);
            return;
          }
          result = this.resume(task, undefined);
          break;
        case "until": {
          const at = this.frameOf(command.target);
          if (at > this.now) {
            this.schedule(task, at);
            return;
          }
          result = this.resume(task, undefined);
          break;
        }
        case "tween":
          this.tween(task, command.writes, command.frames, command.easing);
          if (command.frames > 0) {
            this.schedule(task, this.now + command.frames);
            return;
          }
          result = this.resume(task, undefined);
          break;
        case "clock":
          result = this.resume(task, this.now);
          break;
        case "spawn": {
          const child = this.newTask(command.step[Symbol.iterator]());
          task.children.push(child);
          if (this.nesting >= MAX_SPAWN_DEPTH) {
            throw new Error(
              "timeline: tasks spawn " +
                MAX_SPAWN_DEPTH +
                " deep at frame " +
                this.now +
                " without time passing; a spawn chain needs a wait or a tween",
            );
          }
          this.nesting += 1;
          this.advance(child, undefined);
          this.nesting -= 1;
          if (task.done) return;
          result = this.resume(task, child);
          break;
        }
        case "join":
          if (command.task.done) {
            result = this.resume(task, undefined);
            break;
          }
          this.blockOn(task, [command.task]);
          return;
        case "race":
          if (command.tasks.some((other) => other.done)) {
            for (const other of command.tasks) this.cancel(other);
            result = this.resume(task, undefined);
            break;
          }
          this.blockOn(task, command.tasks, () => {
            for (const other of command.tasks) this.cancel(other);
          });
          return;
        case "cancel":
          this.cancel(command.task);
          if (task.done) return;
          result = this.resume(task, undefined);
          break;
      }
    }
  }

  private resume(task: Task, input: unknown): IteratorResult<TimelineCommand, unknown> {
    if (this.now !== this.stepFrame) {
      this.stepFrame = this.now;
      this.steps = 0;
    }
    this.steps += 1;
    if (this.steps > MAX_STEPS_PER_FRAME) {
      throw new Error(
        "timeline: more than " +
          MAX_STEPS_PER_FRAME +
          " steps at frame " +
          this.now +
          " without time passing; a loop needs a wait or a tween on each pass",
      );
    }
    return task.iterator.next(input);
  }

  private frameOf(target: number | string): number {
    if (typeof target === "number") return target;
    const frame = this.markers.get(target);
    if (frame === undefined) {
      const names = [...this.markers.keys()].join(", ") || "none";
      throw new Error("timeline: waitUntil(" + JSON.stringify(target) + ") names no marker; markers: " + names);
    }
    return frame;
  }

  private tween(task: Task, writes: readonly Write[], frames: number, easing: TimelineEase): void {
    const now = this.now;
    const owner = task.id;
    for (let index = 0; index < writes.length; index += 1) {
      const write = writes[index];
      const lane = write.lane;
      const segments = lane.segments;
      const count = segments.length;
      if (frames === 0 && count > 0) {
        const last = segments[count - 1];
        if (last.start === now && last.end === now && last.owner === owner) {
          last.from = last.to;
          last.to = write.to;
          last.easing = easing;
          continue;
        }
      }
      const from = readLane(lane, now);
      cutLane(lane, now);
      task.lanes.add(lane);
      segments.push({
        start: now,
        end: now + frames,
        frames,
        from,
        to: write.to,
        easing,
        owner,
      });
    }
  }

  private schedule(task: Task, at: number): void {
    if (at > MAX_FRAMES) {
      throw new Error(
        "timeline: a task runs past frame " + MAX_FRAMES + "; a timeline is at most " + MAX_FRAMES + " frames",
      );
    }
    task.wakeAt = at;
    this.push(task);
  }

  private blockOn(task: Task, targets: readonly Task[], onFirst?: () => void): void {
    task.blocked = true;
    task.token += 1;
    const token = task.token;
    let settled = false;
    for (const target of targets) {
      target.waiters.push(() => {
        if (settled || !task.blocked || task.token !== token) return;
        settled = true;
        task.blocked = false;
        if (onFirst !== undefined) onFirst();
        this.schedule(task, this.now);
      });
    }
  }

  private finish(task: Task): void {
    task.done = true;
    this.end = Math.max(this.end, this.now);
    this.notify(task);
  }

  private cancel(task: Task): void {
    const live = !task.done;
    if (live) {
      task.done = true;
      task.blocked = false;
      this.end = Math.max(this.end, this.now);
    }
    for (const child of task.children) this.cancel(child);
    for (const lane of task.lanes) cutOwned(lane, task.id, this.now);
    if (live) this.notify(task);
  }

  private notify(task: Task): void {
    const waiters = task.waiters.splice(0);
    for (const wake of waiters) wake();
  }

  private push(task: Task): void {
    const queue = this.queue;
    queue.push(task);
    let index = queue.length - 1;
    while (index > 0) {
      const parent = (index - 1) >> 1;
      if (!precedes(queue[index], queue[parent])) break;
      swapTasks(queue, index, parent);
      index = parent;
    }
  }

  private pop(): Task | undefined {
    const queue = this.queue;
    const top = queue[0];
    const last = queue.pop();
    if (top === undefined || last === undefined || queue.length === 0) return top;
    queue[0] = last;
    let index = 0;
    for (;;) {
      const left = 2 * index + 1;
      const right = left + 1;
      let smallest = index;
      if (left < queue.length && precedes(queue[left], queue[smallest])) smallest = left;
      if (right < queue.length && precedes(queue[right], queue[smallest])) smallest = right;
      if (smallest === index) return top;
      swapTasks(queue, index, smallest);
      index = smallest;
    }
  }
}

function swapTasks(queue: Task[], a: number, b: number): void {
  const tmp = queue[a];
  queue[a] = queue[b];
  queue[b] = tmp;
}

function markerMap(markers: Record<string, number>): Map<string, number> {
  const map = new Map<string, number>();
  for (const [name, frame] of Object.entries(markers)) {
    if (name === "") throw new Error("timeline: marker names are non-empty strings");
    map.set(name, checkFrames("timeline marker " + JSON.stringify(name), frame));
  }
  return map;
}

function makeBuilder<S extends TimelineShape>(lanes: Map<string, Map<string, Lane>>): TimelineBuilder<S> {
  return {
    track<K extends keyof S & string>(name: K, initial: S[K]): TimelineTrack<S[K]> {
      if (typeof name !== "string" || name === "") {
        throw new Error("timeline: track names are non-empty strings; got " + describe(name));
      }
      if (name === "duration") {
        throw new Error('timeline: "duration" is the timeline\'s own field; name the track something else');
      }
      if (lanes.has(name)) throw new Error("timeline: track " + JSON.stringify(name) + " is declared twice");
      if (typeof initial !== "object" || initial === null) {
        throw new Error(
          "timeline: track " +
            JSON.stringify(name) +
            " takes an object of initial values, such as { x: 0 }; got " +
            describe(initial),
        );
      }
      const values = initial as Record<string, TimelineValue>;
      const props = new Map<string, Lane>();
      for (const [prop, value] of Object.entries(values)) {
        if (prop === "animated") {
          throw new Error("timeline: track " + JSON.stringify(name) + " cannot have a property named animated");
        }
        const label = "timeline: track " + JSON.stringify(name) + " property " + JSON.stringify(prop);
        props.set(prop, { track: name, prop, initial: checkValue(label, value, value), segments: [] });
      }
      if (props.size === 0) throw new Error("timeline: track " + JSON.stringify(name) + " needs at least one property");
      lanes.set(name, props);
      const label = JSON.stringify(name) + ".to()";
      return {
        name,
        to(target: Partial<S[K]>, frames: number, easing: TimelineEase = DEFAULT_EASING): TimelineStep {
          return tween(label, props, target as Partial<Record<string, TimelineValue>>, frames, easing);
        },
      };
    },
  };
}

function tween(
  label: string,
  props: Map<string, Lane>,
  target: Partial<Record<string, TimelineValue>>,
  frames: number,
  easing: TimelineEase,
): TimelineStep {
  const errPrefix = "timeline: " + label;
  const writes: Write[] = [];
  for (const prop in target) {
    if (!Object.prototype.hasOwnProperty.call(target, prop)) continue;
    const value = target[prop];
    if (value === undefined) continue;
    const lane = props.get(prop);
    if (lane === undefined) {
      const names = [...props.keys()].join(", ");
      throw new Error(errPrefix + " has no property " + JSON.stringify(prop) + "; properties: " + names);
    }
    const checked =
      typeof lane.initial === "number" && typeof value === "number" && Number.isFinite(value)
        ? value
        : checkValue(errPrefix + " " + JSON.stringify(prop), lane.initial, value);
    writes.push({ lane, to: checked });
  }
  if (writes.length === 0) throw new Error(errPrefix + " sets no property");
  return new CommandStep({
    kind: "tween",
    writes,
    frames: checkFrames(errPrefix, frames),
    easing: checkEasing(errPrefix, easing),
  });
}

function laneAt(lanes: ReadonlyMap<string, ReadonlyMap<string, Lane>>, track: string, prop: string): Lane {
  const props = lanes.get(track);
  if (props === undefined) {
    const names = [...lanes.keys()].join(", ") || "none";
    throw new Error("timeline: no track named " + JSON.stringify(track) + "; tracks: " + names);
  }
  const lane = props.get(prop);
  if (lane === undefined) {
    const names = [...props.keys()].join(", ");
    throw new Error("timeline: track " + JSON.stringify(track) + " has no property " + JSON.stringify(prop) + "; properties: " + names);
  }
  return lane;
}

function compile<S extends TimelineShape>(
  fn: (t: TimelineBuilder<S>) => TimelineStep<unknown>,
  options: TimelineOptions,
): Compiled {
  if (typeof fn !== "function") {
    throw new Error("timeline: fn must be a generator function, function* (t) { ... }; got " + describe(fn));
  }
  const markers = markerMap(options.markers ?? {});
  const lanes = new Map<string, Map<string, Lane>>();
  const generator: unknown = fn(makeBuilder<S>(lanes));
  if (!isStep(generator)) {
    throw new Error("timeline: fn must be a generator function, function* (t) { ... }; it returned " + describe(generator));
  }
  const root = generator;
  const duration = new Scheduler(markers).run(root[Symbol.iterator]());
  return { duration, lanes };
}

function readAt(compiled: Compiled, track: string, prop: string, frame: number): TimelineValue {
  if (!Number.isFinite(frame)) throw new Error("timeline.at: frame must be a finite number; got " + describe(frame));
  return readLane(laneAt(compiled.lanes, track, prop), frame);
}

type Reader = {
  readonly duration: number;
  readonly tracks: Readonly<Record<string, Readonly<Record<string, TimelineValue>>>>;
  readonly at: (track: string, prop: string, frame: number) => TimelineValue;
};

function animatedValue(timeline: Reader, context: FrameInfo, track: string, prop: string): AnimatedNode {
  const label = "timeline: " + JSON.stringify(track) + ".animated(" + JSON.stringify(prop) + ")";
  const initial = timeline.tracks[track]?.[prop];
  if (initial === undefined) throw new Error(label + " names no such track property");
  if (typeof initial !== "number") {
    throw new Error(label + " needs a number property; read a color with " + track + "." + prop + "() instead");
  }
  if (context.animated === undefined) {
    throw new Error(label + " needs a composition's clock; call it inside a Composition");
  }
  const last = Math.max(1, timeline.duration);
  const inputRange: number[] = [];
  const outputRange: number[] = [];
  for (let frame = 0; frame <= last; frame++) {
    const value = timeline.at(track, prop, frame);
    if (typeof value !== "number") throw new Error(label + " produced a color; this is a bug in timeline.ts");
    inputRange.push(frame);
    outputRange.push(value);
  }
  return context.animated.interpolate({ inputRange, outputRange, extrapolate: "clamp" });
}

export function makeTimeline<S extends TimelineShape = TimelineShape>(
  fn: (t: TimelineBuilder<S>) => TimelineStep<unknown>,
  options: TimelineOptions = {},
): Timeline<S> {
  const compiled = compile(fn, options);
  const tracks = nullRecord<Readonly<Record<string, TimelineValue>>>();
  for (const [track, props] of compiled.lanes) {
    const initials = nullRecord<TimelineValue>();
    for (const [prop, lane] of props) initials[prop] = lane.initial;
    tracks[track] = Object.freeze(initials);
  }
  const timeline = {
    duration: compiled.duration,
    tracks: Object.freeze(tracks),
    at: (track: string, prop: string, frame: number): TimelineValue => readAt(compiled, track, prop, frame),
  };
  return Object.freeze(timeline) as unknown as Timeline<S>;
}

export function useTimeline<S extends TimelineShape = TimelineShape>(
  fn: (t: TimelineBuilder<S>) => TimelineStep<unknown>,
  options: TimelineOptions = {},
): TimelineView<S> {
  const timeline: Reader = makeTimeline<S>(fn, options);
  const context = FrameContext();
  const view = nullRecord<unknown>();
  view.duration = timeline.duration;
  for (const track of Object.keys(timeline.tracks)) {
    const entry = nullRecord<unknown>();
    const nodes = new Map<string, AnimatedNode>();
    for (const prop of Object.keys(timeline.tracks[track])) {
      entry[prop] = () => timeline.at(track, prop, context.frame());
    }
    entry.animated = (prop: string): AnimatedNode => {
      const cached = nodes.get(prop);
      if (cached !== undefined) return cached;
      const node = animatedValue(timeline, context, track, prop);
      nodes.set(prop, node);
      return node;
    };
    view[track] = Object.freeze(entry);
  }
  return Object.freeze(view) as TimelineView<S>;
}

function waitFrames(frames: number): TimelineStep {
  if (frames === 0) return WAIT_ZERO;
  if (frames === 1) return WAIT_ONE;
  return new CommandStep({ kind: "wait", frames });
}

function delayStep(frames: number, step: TimelineStep<unknown>): TimelineStep {
  return defer(function* () {
    yield { kind: "wait", frames };
    if (step instanceof CommandStep) yield step.command;
    else yield* step;
  });
}

function spawnStep(step: TimelineStep<unknown>): TimelineStep<TimelineTask> {
  return defer(function* () {
    return (yield { kind: "spawn", step }) as TimelineTask;
  });
}

function joinStep(task: TimelineTask): TimelineStep {
  return new CommandStep({ kind: "join", task: taskOf("Tl.join", task) });
}

function cancelStep(task: TimelineTask): TimelineStep {
  return new CommandStep({ kind: "cancel", task: taskOf("Tl.cancel", task) });
}

function wait(frames: number): TimelineStep {
  const count = checkFrames("Tl.wait", frames);
  return waitFrames(count);
}

function waitUntil(marker: string): TimelineStep {
  if (typeof marker !== "string" || marker === "") {
    throw new Error("Tl.waitUntil takes a marker name from makeTimeline's markers; got " + describe(marker));
  }
  return new CommandStep({ kind: "until", target: marker });
}

function delay(frames: number, step: TimelineStep<unknown>): TimelineStep {
  const count = checkFrames("Tl.delay", frames);
  return delayStep(count, checkStep("Tl.delay", step));
}

function sequence(steps: TimelineStep<unknown>[], gap = 0): TimelineStep {
  checkSteps("Tl.sequence", steps);
  const spacing = checkFrames("Tl.sequence gap", gap);
  return defer(function* () {
    for (let index = 0; index < steps.length; index++) {
      if (index > 0 && spacing > 0) yield { kind: "wait", frames: spacing };
      const step = steps[index];
      if (step instanceof CommandStep) yield step.command;
      else yield* step;
    }
  });
}

function chain(...steps: TimelineStep<unknown>[]): TimelineStep {
  return sequence(steps, 0);
}

function all(...steps: TimelineStep<unknown>[]): TimelineStep {
  checkSteps("Tl.all", steps);
  return defer(function* () {
    const tasks: TimelineTask[] = [];
    for (const step of steps) tasks.push(yield* spawnStep(step));
    for (const task of tasks) yield* joinStep(task);
  });
}

function any(...steps: TimelineStep<unknown>[]): TimelineStep {
  if (steps.length === 0) throw new Error("Tl.any needs at least one step");
  checkSteps("Tl.any", steps);
  return defer(function* () {
    const tasks: TimelineTask[] = [];
    for (const step of steps) tasks.push(yield* spawnStep(step));
    yield { kind: "race", tasks: tasks.map((task) => taskOf("Tl.any", task)) };
  });
}

function stagger(steps: TimelineStep<unknown>[], step: number): TimelineStep {
  checkSteps("Tl.stagger", steps);
  const spacing = checkFrames("Tl.stagger step", step);
  return all(...steps.map((item, index) => delayStep(index * spacing, item)));
}

function loopZeroError(times: number, frame: number): Error {
  return new Error(
    "timeline: Tl.loop(" +
      times +
      ") runs at frame " +
      frame +
      " without time passing; a loop needs a wait or a tween on each pass",
  );
}

function loop(times: number, body: () => TimelineStep<unknown>): TimelineStep {
  if (!Number.isInteger(times) || times < 0) {
    throw new Error("Tl.loop takes a whole number of passes, 0 or more; got " + describe(times));
  }
  const pass = checkBody("Tl.loop", body);
  return defer(function* () {
    if (times <= MAX_STEPS_PER_FRAME) {
      for (let index = 0; index < times; index++) {
        const step = checkStep("Tl.loop body", pass());
        if (step instanceof CommandStep) yield step.command;
        else yield* step;
      }
      return;
    }
    let zeroStreak = 0;
    for (let index = 0; index < times; index++) {
      const step = checkStep("Tl.loop body", pass());
      const command = step instanceof CommandStep ? step.command : undefined;
      if (command !== undefined && (command.kind === "tween" || command.kind === "wait")) {
        if (command.frames > 0) {
          zeroStreak = 0;
        } else {
          zeroStreak += 1;
          if (zeroStreak >= ZERO_LOOP_LIMIT && times - index > MAX_STEPS_PER_FRAME) {
            throw loopZeroError(times, (yield CLOCK_COMMAND) as number);
          }
        }
        yield command;
        continue;
      }
      const start = (yield CLOCK_COMMAND) as number;
      if (command !== undefined) yield command;
      else yield* step;
      const end = (yield CLOCK_COMMAND) as number;
      zeroStreak = end === start ? zeroStreak + 1 : 0;
      if (zeroStreak >= ZERO_LOOP_LIMIT && times - index > MAX_STEPS_PER_FRAME) {
        throw loopZeroError(times, end);
      }
    }
  });
}

function repeatForever(pass: () => TimelineStep<unknown>): TimelineStep {
  return defer(function* () {
    let start = (yield CLOCK_COMMAND) as number;
    for (;;) {
      const step = checkStep("Tl.loopFor body", pass());
      if (step instanceof CommandStep) {
        const command = step.command;
        if (command.kind === "tween" || command.kind === "wait") {
          if (command.frames === 0) {
            throw new Error("Tl.loopFor: the body takes no time; each pass must wait or tween");
          }
          yield command;
          start += command.frames;
          continue;
        }
        yield command;
      } else {
        yield* step;
      }
      const end = (yield CLOCK_COMMAND) as number;
      if (end === start) throw new Error("Tl.loopFor: the body takes no time; each pass must wait or tween");
      start = end;
    }
  });
}

function loopFor(frames: number, body: () => TimelineStep<unknown>): TimelineStep {
  const span = checkFrames("Tl.loopFor", frames);
  const pass = checkBody("Tl.loopFor", body);
  return defer(function* () {
    const deadline = ((yield CLOCK_COMMAND) as number) + span;
    const driver = taskOf("Tl.loopFor", yield* spawnStep(repeatForever(pass)));
    yield { kind: "until", target: deadline };
    yield { kind: "cancel", task: driver };
  });
}

function every(frames: number, count: number, body: () => TimelineStep<unknown>): TimelineStep {
  const spacing = checkFrames("Tl.every", frames);
  if (!Number.isInteger(count) || count < 1) {
    throw new Error("Tl.every takes a whole number of passes, 1 or more; got " + describe(count));
  }
  const pass = checkBody("Tl.every", body);
  return defer(function* () {
    const tasks: TimelineTask[] = [];
    for (let index = 0; index < count; index++) {
      tasks.push(yield* spawnStep(delayStep(index * spacing, checkStep("Tl.every body", pass()))));
    }
    for (const task of tasks) yield* joinStep(task);
  });
}

function spawn(step: TimelineStep<unknown>): TimelineStep<TimelineTask> {
  return spawnStep(checkStep("Tl.spawn", step));
}

function join(task: TimelineTask): TimelineStep {
  return joinStep(task);
}

function cancel(task: TimelineTask): TimelineStep {
  return cancelStep(task);
}

export const Tl = {
  wait,
  waitUntil,
  delay,
  chain,
  sequence,
  stagger,
  all,
  any,
  loop,
  loopFor,
  every,
  spawn,
  join,
  cancel,
};
