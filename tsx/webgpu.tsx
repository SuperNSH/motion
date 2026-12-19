import { cleanup, host, type JSX, nativeComponent, pixelRatio, signal, split, untracked, View, type ViewProps } from "nsh";
import { GPUAdapter } from "../nsh-webgpu/tsx/api/GPUAdapter";
import { GPUDevice } from "../nsh-webgpu/tsx/api/GPUDevice";
import { type GPUTexture, wrapTexture } from "../nsh-webgpu/tsx/api/GPUTexture";
import { call, WgpuCanvasContext, WgpuOffscreenCanvas } from "../nsh-webgpu/tsx/internal/native";
import { handleOf, INTERNAL } from "../nsh-webgpu/tsx/internal/object";
import type { CanvasRef, NativeCanvas, RNCanvasContext } from "../nsh-webgpu/tsx/types";

import { isAudioPass } from "./host";

export * from "../nsh-webgpu/tsx/index";

export const WEBGPU_DEVICE_EVENT = "supermotion:webgpu-device";
const CANVAS_COMPONENT = "webgpu.canvas";
const RENDER_ATTACHMENT = 0x10;

let answer: (device: number | null) => void = () => {};
const sharedDevice = new Promise<number | null>((resolve) => {
  answer = resolve;
});
host.on(WEBGPU_DEVICE_EVENT, (value: unknown) => answer(typeof value === "number" ? value : null));

const requestDevice = GPUAdapter.prototype.requestDevice;
GPUAdapter.prototype.requestDevice = async function (this: GPUAdapter, descriptor?: GPUDeviceDescriptor) {
  const shared = await sharedDevice;
  if (shared === null) return requestDevice.call(this, descriptor);
  return new GPUDevice(INTERNAL, shared, this.info, descriptor ?? {});
};

Object.defineProperty(navigator.gpu, "getPreferredCanvasFormat", {
  value: (): GPUTextureFormat => "rgba8unorm",
  configurable: true,
});

export interface CanvasProps extends Omit<ViewProps, "ref"> {
  ref?: ((canvas: CanvasRef | null) => void) | { current: CanvasRef | null } | null;
}

interface Configured {
  configuration: GPUCanvasConfiguration;
  current: { id: number; texture: GPUTexture } | null;
}

const CanvasView = nativeComponent<{ contextId: number }, {}>(CANVAS_COMPONENT, { props: ["contextId"] });

class OffscreenCanvasElement {
  constructor(
    public width: number,
    public height: number,
  ) {}

  get clientWidth(): number {
    return this.width;
  }

  get clientHeight(): number {
    return this.height;
  }
}

class OffscreenCanvasContext {
  readonly canvas: OffscreenCanvasElement;
  #configured: Configured | null = null;
  // why: nsh-webgpu frees a texture's native handle when its wrapper is collected, and the render reads it after present.
  #presented: GPUTexture | null = null;

  constructor(
    readonly contextId: number,
    width: number,
    height: number,
  ) {
    this.canvas = new OffscreenCanvasElement(width, height);
  }

  configure(configuration: GPUCanvasConfiguration): undefined {
    call(() =>
      WgpuOffscreenCanvas.configure(
        this.contextId,
        {
          device: handleOf(configuration.device, "GPUDevice"),
          format: configuration.format,
          usage: configuration.usage ?? RENDER_ATTACHMENT,
          viewFormats: Array.from(configuration.viewFormats ?? []),
          alphaMode: configuration.alphaMode ?? "opaque",
        },
        Math.max(1, this.canvas.width),
        Math.max(1, this.canvas.height),
      ),
    );
    this.#configured = { configuration, current: null };
    return undefined;
  }

  unconfigure(): undefined {
    call(() => WgpuOffscreenCanvas.unconfigure(this.contextId));
    this.#configured = null;
    return undefined;
  }

  getConfiguration(): GPUCanvasConfiguration | null {
    return this.#configured?.configuration ?? null;
  }

  getCurrentTexture(): GPUTexture {
    const configured = this.#configured;
    if (!configured) {
      throw new DOMException("getCurrentTexture() called on a canvas context that is not configured", "InvalidStateError");
    }
    const id = call(() => WgpuOffscreenCanvas.currentTexture(this.contextId)) as number;
    if (configured.current?.id === id) return configured.current.texture;
    const { configuration } = configured;
    const [width, height] = (call(() => WgpuOffscreenCanvas.size(this.contextId)) as number[] | null) ?? [1, 1];
    const texture = wrapTexture(configuration.device as never, id, {
      size: [width, height, 1],
      format: configuration.format,
      usage: (configuration.usage ?? RENDER_ATTACHMENT) | GPUTextureUsage.COPY_SRC,
      viewFormats: Array.from(configuration.viewFormats ?? []),
      dimension: "2d",
      mipLevelCount: 1,
      sampleCount: 1,
    });
    configured.current = { id, texture };
    return texture;
  }

  present(): void {
    call(() => WgpuOffscreenCanvas.present(this.contextId));
    this.#presented = this.#configured?.current?.texture ?? null;
    if (this.#configured) this.#configured.current = null;
  }
}

const assign = (ref: CanvasProps["ref"], canvas: CanvasRef | null) => {
  if (typeof ref === "function") ref(canvas);
  else if (ref) ref.current = canvas;
};

export function Canvas(props: CanvasProps): JSX.Element {
  const [own, rest] = split(props, ["ref", "children"]);
  if (isAudioPass()) return <View {...rest}>{own.children}</View>;
  const contextId = call(() => WgpuCanvasContext.allocateContextId()) as number;
  const size = signal({ width: 0, height: 0 });
  let context: OffscreenCanvasContext | null = null;
  let mounted = false;

  const pixels = () => {
    const { width, height } = untracked(size);
    const ratio = pixelRatio();
    return { width: Math.max(1, Math.round(width * ratio)), height: Math.max(1, Math.round(height * ratio)) };
  };

  const canvasRef: CanvasRef = {
    getContextId: () => contextId,
    getNativeSurface: (): NativeCanvas => {
      const { width, height } = pixels();
      return {
        surface: 0n,
        width,
        height,
        clientWidth: width,
        clientHeight: height,
        addEventListener: () => {},
        removeEventListener: () => {},
        dispatchEvent: () => {},
        setPointerCapture: () => {},
        releasePointerCapture: () => {},
      } as NativeCanvas;
    },
    getContext(contextName: "webgpu"): RNCanvasContext | null {
      if (contextName !== "webgpu") throw new Error(`[WebGPU] Unsupported context: ${contextName}`);
      if (!mounted) throw new Error("[WebGPU] Cannot get context before mount");
      const { width, height } = pixels();
      context ??= new OffscreenCanvasContext(contextId, width, height);
      context.canvas.width = width;
      context.canvas.height = height;
      return context as unknown as RNCanvasContext;
    },
  };

  cleanup(() => {
    mounted = false;
    assign(untracked(() => own.ref), null);
    call(() => WgpuOffscreenCanvas.unconfigure(contextId));
  });

  return (
    <View {...rest}>
      <CanvasView
        style={{ flex: 1 }}
        contextId={contextId}
        onLayout={(event: { bounds: { size: { width: number; height: number } } }) => {
          size.set({ width: event.bounds.size.width, height: event.bounds.size.height });
          if (!mounted) {
            mounted = true;
            assign(untracked(() => own.ref), canvasRef);
          }
        }}
      />
    </View>
  );
}
