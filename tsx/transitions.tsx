// Transitions between the items of a series. An item after the first can enter over the one before it:
// the two overlap by the transition's length, and each item's frame counts from its own start.
import { View, type JSX, type ViewStyle } from "nsh";

import { ConfigContext, FrameContext, type FrameInfo, narrowLoop } from "./host";

/** The edge a slide or a wipe comes from: the entering item comes in from it. */
export type TransitionDirection = "left" | "right" | "top" | "bottom";

/**
 * A custom transition: the style of an item at `progress` (0 to 1, after the easing). `entering` is true
 * for the item coming in over the previous one, false for the item leaving.
 */
export type TransitionStyle = (progress: number, entering: boolean) => ViewStyle;

export type Transition = {
  /** `"fade"`, `"slide"`, `"wipe"`, `"zoom"`, or a function that returns the style. */
  type: "fade" | "slide" | "wipe" | "zoom" | TransitionStyle;
  /** Frames the transition takes; the two items overlap by this many. */
  durationInFrames: number;
  /** For `"slide"` and `"wipe"`: the edge the entering item comes from. Default `"left"`. */
  direction?: TransitionDirection;
  /** Maps progress from 0 to 1 onto eased progress. Default: linear. */
  easing?: (progress: number) => number;
};

export type TransitionItem = {
  /** Frames the item plays, counted before its transitions overlap its neighbours. */
  durationInFrames: number;
  /** The item's content. */
  component: () => JSX.Element;
  /** The transition that brings this item in over the previous one. The first item has none. */
  transition?: Transition;
};

/** Where an item sits in its series, and the transitions on either side of it. */
type Placed = {
  start: number;
  length: number;
  enter?: Transition;
  leave?: Transition;
};

const TYPES = ["fade", "slide", "wipe", "zoom"];

/** Places every item, throwing on the first that cannot be laid out. */
function layOut(items: TransitionItem[]): Placed[] {
  const placed: Placed[] = [];
  let cursor = 0;
  items.forEach((item, index) => {
    const length = item.durationInFrames;
    if (!Number.isInteger(length) || length < 1) {
      throw new Error(`transitionSeries: item ${index} needs a positive integer durationInFrames`);
    }
    const enter = item.transition;
    let overlap = 0;
    if (enter) {
      if (index === 0) throw new Error("transitionSeries: the first item has no earlier item to transition from");
      const frames = enter.durationInFrames;
      if (!Number.isInteger(frames) || frames < 1) {
        throw new Error(`transitionSeries: item ${index}'s transition needs a positive integer durationInFrames`);
      }
      if (typeof enter.type !== "function" && !TYPES.includes(enter.type)) {
        throw new Error(`transitionSeries: item ${index}'s transition has the unknown type "${enter.type}"`);
      }
      const previous = items[index - 1].durationInFrames;
      if (frames > previous || frames > length) {
        throw new Error(`transitionSeries: item ${index}'s transition (${frames} frames) is longer than a neighbour`);
      }
      overlap = frames;
    }
    const start = cursor - overlap;
    cursor = start + length;
    placed.push({ start, length, enter });
  });
  placed.forEach((slot, index) => {
    slot.leave = placed[index + 1]?.enter;
    const incoming = slot.enter?.durationInFrames ?? 0;
    const outgoing = slot.leave?.durationInFrames ?? 0;
    if (incoming + outgoing > slot.length) {
      throw new Error(
        `transitionSeries: item ${index}'s two transitions take ${incoming + outgoing} frames of its ${slot.length}`,
      );
    }
  });
  return placed;
}

/** The frames a series takes: its items' durations, less each transition's overlap. */
export function transitionSeriesDuration(items: TransitionItem[]): number {
  const placed = layOut(items);
  if (placed.length === 0) return 0;
  const last = placed[placed.length - 1];
  return last.start + last.length;
}

/**
 * Lays the items out, each over the one before it through its transition, to render where the series goes.
 * A plain function like `series()`: call it inline in the JSX where the series renders.
 */
export function transitionSeries(items: TransitionItem[]): JSX.Element[] {
  const placed = layOut(items);
  return items.map((item, index) => {
    const Item = item.component;
    const slot = placed[index];
    return (
      <Window start={slot.start} length={slot.length} enter={slot.enter} leave={slot.leave}>
        <Item />
      </Window>
    );
  });
}

type WindowProps = Placed & { children?: JSX.Element };

/** Mounts its children while the enclosing frame is in the item's window, styled by its transitions. */
function Window(props: WindowProps) {
  const parent = FrameContext();
  const config = ConfigContext();
  const start = props.start;
  const info: FrameInfo = {
    frame: () => parent.frame() - start,
    start: parent.toAbsolute(start),
    end: Math.min(parent.end, parent.toAbsolute(start + props.length)),
    rate: parent.rate,
    trimBefore: 0,
    toAbsolute: (localFrame: number) => parent.toAbsolute(localFrame + start),
    animated: parent.animated?.sub(start),
    looped: parent.looped,
    loop: narrowLoop(parent.loop, parent.start + start, props.length),
  };
  const shown = () => parent.frame() >= start && parent.toAbsolute(parent.frame()) < info.end;
  return (
    <FrameContext.Provider value={info}>
      <If when={shown()}>
        {() => (
          <View style={outerStyle(props, parent.frame() - start, config.width, config.height)}>
            <View style={innerStyle(props, parent.frame() - start, config.width, config.height)}>{props.children}</View>
          </View>
        )}
      </If>
    </FrameContext.Provider>
  );
}

type Phase = { transition: Transition; progress: number; entering: boolean };

/** The transition an item is in `local` frames into its window, or none once it has settled. */
function phaseAt(placed: Placed, local: number): Phase | undefined {
  const enter = placed.enter;
  if (enter && local < enter.durationInFrames) {
    return { transition: enter, progress: progressOf(enter, local / enter.durationInFrames), entering: true };
  }
  const leave = placed.leave;
  if (leave) {
    const leaveStart = placed.length - leave.durationInFrames;
    if (local >= leaveStart) {
      return { transition: leave, progress: progressOf(leave, (local - leaveStart) / leave.durationInFrames), entering: false };
    }
  }
  return undefined;
}

function progressOf(transition: Transition, linear: number): number {
  const clamped = Math.min(1, Math.max(0, linear));
  return transition.easing ? transition.easing(clamped) : clamped;
}

/** The style of the outer view: the whole frame, moved, faded or scaled by the transition in progress. */
function outerStyle(placed: Placed, local: number, width: number, height: number): ViewStyle {
  const fill: ViewStyle = { position: "absolute", left: 0, top: 0, width, height };
  const phase = phaseAt(placed, local);
  if (!phase) return fill;
  const { transition, progress, entering } = phase;
  if (typeof transition.type === "function") return { ...fill, ...transition.type(progress, entering) };
  const direction = transition.direction ?? "left";
  switch (transition.type) {
    case "fade":
      return { ...fill, opacity: entering ? progress : 1 - progress };
    case "zoom":
      return entering
        ? { ...fill, opacity: progress, transform: `scale(${0.5 + 0.5 * progress})` }
        : { ...fill, opacity: 1 - progress, transform: `scale(${1 + 0.5 * progress})` };
    case "slide": {
      // The entering item covers the distance it has left, the leaving one moves away the way it came.
      const travel = entering ? 1 - progress : progress;
      const side = direction === "left" || direction === "top" ? -1 : 1;
      const offset = (entering ? side : -side) * travel;
      const horizontal = direction === "left" || direction === "right";
      const translate: [number, number] = horizontal ? [offset * width, 0] : [0, offset * height];
      return { ...fill, translate };
    }
    case "wipe":
      return entering ? clipBox(direction, progress, width, height) : fill;
    default:
      return fill;
  }
}

/** The outer view of a wipe: a box that grows from the edge the wipe comes from and clips what it holds. */
function clipBox(direction: TransitionDirection, progress: number, width: number, height: number): ViewStyle {
  if (direction === "left") {
    return { position: "absolute", left: 0, top: 0, width: width * progress, height, overflow: "hidden" };
  }
  if (direction === "right") {
    return { position: "absolute", right: 0, top: 0, width: width * progress, height, overflow: "hidden" };
  }
  if (direction === "top") {
    return { position: "absolute", left: 0, top: 0, width, height: height * progress, overflow: "hidden" };
  }
  return { position: "absolute", left: 0, bottom: 0, width, height: height * progress, overflow: "hidden" };
}

/**
 * The inner view of a wipe is the full frame, pinned to the edge the wipe comes from, so the box shows the
 * frame's own pixels. Every other transition keeps it at the full frame.
 */
function innerStyle(placed: Placed, local: number, width: number, height: number): ViewStyle {
  const phase = phaseAt(placed, local);
  if (phase && phase.entering && phase.transition.type === "wipe") {
    const direction = phase.transition.direction ?? "left";
    if (direction === "right") return { position: "absolute", right: 0, top: 0, width, height };
    if (direction === "bottom") return { position: "absolute", left: 0, bottom: 0, width, height };
  }
  return { position: "absolute", left: 0, top: 0, width, height };
}
