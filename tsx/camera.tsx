import { context, View, type JSX, type ViewStyle } from "nsh";

import { ConfigContext, FrameContext, type FrameInfo } from "./host";
import { noise } from "./math";

export type CameraState = {
  x: number;
  y: number;
  zoom: number;
  rotation: number;
};

export type CameraValue = number | (() => number);

export type CameraProps = {
  x?: CameraValue;
  y?: CameraValue;
  zoom?: CameraValue;
  rotation?: CameraValue;
  children?: JSX.Element;
};

export type CameraLayerProps = {
  depth?: number;
  children?: JSX.Element;
};

export type CameraKey = {
  frame: number;
  x?: number;
  y?: number;
  zoom?: number;
  rotation?: number;
  easing?: (progress: number) => number;
};

export type ShakeOptions = {
  seed: number;
  amp: number;
  freq: number;
};

export type KenBurnsProps = {
  from?: Partial<CameraState>;
  to?: Partial<CameraState>;
  durationInFrames?: number;
  easing?: (progress: number) => number;
  children?: JSX.Element;
};

export type TrailProps = {
  layers?: number;
  lag?: number;
  children?: () => JSX.Element;
};

export type MotionBlurTrailProps = {
  samples?: number;
  shutterAngle?: number;
  children?: () => JSX.Element;
};

const IDENTITY: CameraState = { x: 0, y: 0, zoom: 1, rotation: 0 };

const CameraContext = context<{ state: () => CameraState }>({ state: () => IDENTITY });

function readChannel(name: string, key: string, value: CameraValue | undefined, fallback: number): number {
  const number = typeof value === "function" ? value() : (value ?? fallback);
  if (!Number.isFinite(number)) throw new Error(`${name}: ${key} must be a finite number, not ${number}`);
  return number;
}

function readZoom(name: string, value: CameraValue | undefined): number {
  const zoom = readChannel(name, "zoom", value, 1);
  if (zoom <= 0) throw new Error(`${name}: zoom must be above 0, not ${zoom}`);
  return zoom;
}

export function Camera(props: CameraProps) {
  const state = (): CameraState => ({
    x: readChannel("Camera", "x", props.x, 0),
    y: readChannel("Camera", "y", props.y, 0),
    zoom: readZoom("Camera", props.zoom),
    rotation: readChannel("Camera", "rotation", props.rotation, 0),
  });
  return <CameraContext.Provider value={{ state }}>{props.children}</CameraContext.Provider>;
}

export function CameraLayer(props: CameraLayerProps) {
  const camera = CameraContext();
  const config = ConfigContext();
  const depth = props.depth ?? 1;
  if (!Number.isFinite(depth) || depth <= 0) {
    throw new Error(`CameraLayer: depth must be a finite number above 0, not ${depth}`);
  }
  return (
    <View style={layerStyle(camera.state(), depth, config.width, config.height)}>{props.children}</View>
  );
}

function layerStyle(state: CameraState, depth: number, width: number, height: number): ViewStyle {
  const offset = `translate(${-width / 2 - state.x / depth}px, ${-height / 2 - state.y / depth}px)`;
  return {
    position: "absolute",
    left: 0,
    top: 0,
    width,
    height,
    transformOrigin: "0px 0px",
    transform: `translate(${width / 2}px, ${height / 2}px) scale(${state.zoom}) rotate(${state.rotation}deg) ${offset}`,
  };
}

export function cameraPath(keys: CameraKey[]): (frame: number) => CameraState {
  if (keys.length === 0) throw new Error("cameraPath: needs at least one key");
  const states: CameraState[] = [];
  keys.forEach((key, index) => {
    if (!Number.isFinite(key.frame)) throw new Error(`cameraPath: key ${index} needs a finite frame, not ${key.frame}`);
    if (index > 0 && !(key.frame > keys[index - 1].frame)) {
      throw new Error(`cameraPath: key ${index} at frame ${key.frame} must come after frame ${keys[index - 1].frame}`);
    }
    const previous = states[index - 1] ?? IDENTITY;
    const next = {
      x: readChannel("cameraPath", "x", key.x, previous.x),
      y: readChannel("cameraPath", "y", key.y, previous.y),
      zoom: readZoom("cameraPath", key.zoom ?? previous.zoom),
      rotation: readChannel("cameraPath", "rotation", key.rotation, previous.rotation),
    };
    states.push(next);
  });
  return (frame: number) => {
    if (!Number.isFinite(frame)) throw new Error(`cameraPath: frame must be a finite number, not ${frame}`);
    if (frame <= keys[0].frame) return { ...states[0] };
    const last = keys.length - 1;
    if (frame >= keys[last].frame) return { ...states[last] };
    let index = 0;
    while (frame >= keys[index + 1].frame) index++;
    const from = states[index];
    const to = states[index + 1];
    const linear = (frame - keys[index].frame) / (keys[index + 1].frame - keys[index].frame);
    const eased = keys[index].easing ? keys[index].easing(linear) : linear;
    return {
      x: from.x + (to.x - from.x) * eased,
      y: from.y + (to.y - from.y) * eased,
      zoom: from.zoom + (to.zoom - from.zoom) * eased,
      rotation: from.rotation + (to.rotation - from.rotation) * eased,
    };
  };
}

export function shake(options: ShakeOptions): (frame: number) => { x: number; y: number } {
  const { seed, amp, freq } = options;
  if (!Number.isInteger(seed)) throw new Error(`shake: seed must be an integer, not ${seed}`);
  if (!Number.isFinite(amp) || amp < 0) throw new Error(`shake: amp must be a finite number of 0 or more, not ${amp}`);
  if (!Number.isFinite(freq) || freq <= 0) throw new Error(`shake: freq must be a finite number above 0, not ${freq}`);
  return (frame: number) => {
    const at = frame * freq;
    return { x: amp * noise(at, seed), y: amp * noise(at, seed + 101) };
  };
}

export function KenBurns(props: KenBurnsProps) {
  const parent = FrameContext();
  const config = ConfigContext();
  const available = Number.isFinite(parent.end) ? parent.end : config.durationInFrames;
  const duration = props.durationInFrames ?? available - parent.start;
  if (!Number.isFinite(duration) || duration <= 0) {
    throw new Error(
      `KenBurns: durationInFrames must be above 0, not ${duration}; the enclosing sequence has no length`,
    );
  }
  const from: CameraState = { ...IDENTITY, ...props.from };
  const to: CameraState = { ...IDENTITY, zoom: 1.12, ...props.to };
  const ease = props.easing ?? ((progress: number) => progress);
  const state = (): CameraState => {
    const linear = Math.min(1, Math.max(0, parent.frame() / duration));
    const eased = ease(linear);
    return {
      x: from.x + (to.x - from.x) * eased,
      y: from.y + (to.y - from.y) * eased,
      zoom: from.zoom + (to.zoom - from.zoom) * eased,
      rotation: from.rotation + (to.rotation - from.rotation) * eased,
    };
  };
  return (
    <Camera x={() => state().x} y={() => state().y} zoom={() => state().zoom} rotation={() => state().rotation}>
      <CameraLayer>{props.children}</CameraLayer>
    </Camera>
  );
}

function shiftedFrame(parent: FrameInfo, shift: number): FrameInfo {
  return {
    frame: () => parent.frame() - shift,
    start: parent.start,
    end: parent.end,
    rate: parent.rate,
    trimBefore: parent.trimBefore,
    toAbsolute: (localFrame: number) => parent.toAbsolute(localFrame + shift),
    animated: parent.animated?.sub(shift),
    looped: parent.looped,
  };
}

const FULL: ViewStyle = { position: "absolute", left: 0, top: 0, width: "100%", height: "100%" };

function Layer(props: { render: () => JSX.Element }) {
  return props.render();
}

export function Trail(props: TrailProps) {
  const parent = FrameContext();
  const layers = props.layers ?? 4;
  const lag = props.lag ?? 1;
  if (!Number.isInteger(layers) || layers < 1) {
    throw new Error(`Trail: layers must be a positive integer, not ${layers}`);
  }
  if (!Number.isFinite(lag) || lag < 0) throw new Error(`Trail: lag must be a finite number of 0 or more, not ${lag}`);
  const body = props.children;
  if (body === undefined) throw new Error("Trail: children must be a function that returns the content");
  const copies = Array.from({ length: layers }, (_, index) => {
    const layer = layers - 1 - index;
    const shift = layer * lag;
    return (
      <If when={parent.frame() - shift >= 0}>
        {() => (
          <View style={{ ...FULL, opacity: 1 - layer / layers }}>
            <FrameContext.Provider value={shiftedFrame(parent, shift)}>
              <Layer render={body} />
            </FrameContext.Provider>
          </View>
        )}
      </If>
    );
  });
  return <View style={FULL}>{copies}</View>;
}

export function MotionBlurTrail(props: MotionBlurTrailProps) {
  const parent = FrameContext();
  const samples = props.samples ?? 8;
  const shutterAngle = props.shutterAngle ?? 180;
  if (!Number.isInteger(samples) || samples < 1 || samples > 64) {
    throw new Error(`MotionBlurTrail: samples must be an integer from 1 to 64, not ${samples}`);
  }
  if (!Number.isFinite(shutterAngle) || shutterAngle <= 0 || shutterAngle > 360) {
    throw new Error(`MotionBlurTrail: shutterAngle must be above 0 and at most 360, not ${shutterAngle}`);
  }
  const body = props.children;
  if (body === undefined) throw new Error("MotionBlurTrail: children must be a function that returns the content");
  const offsets = Array.from({ length: samples }, (_, index) => (((index + 0.5) / samples - 0.5) * shutterAngle) / 360);
  const nearest = offsets.map((_, index) => index).sort((a, b) => Math.abs(offsets[a]) - Math.abs(offsets[b]) || a - b);
  const copies = nearest.map((index, rank) => (
    <View style={{ ...FULL, opacity: 1 / (rank + 1) }}>
      <FrameContext.Provider value={shiftedFrame(parent, -offsets[index])}>
        <Layer render={body} />
      </FrameContext.Provider>
    </View>
  ));
  return <View style={FULL}>{copies}</View>;
}
