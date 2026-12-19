import { effect, Image, untracked, Video as NshVideo } from "nsh";
import type { VideoRef, ViewStyle } from "nsh";

import { clipWindows, postClip, soundOf, type AudioClip, type ClipWindow, type SoundProps } from "./gain";
import { ConfigContext, DEFAULT_CONFIG, FrameContext, isAudioPass, isLive, postStudio, send, type FrameInfo } from "./host";
import { useKit } from "./kit";

export type MediaInfo = {
  duration: number;
  hasAudio: boolean;
  hasVideo: boolean;
  width: number;
  height: number;
  fps: number | null;
};

export function useMediaInfo(src: string): () => MediaInfo | null {
  if (typeof src !== "string" || src.length === 0) {
    throw new Error(`useMediaInfo: src must be a non-empty string, not ${JSON.stringify(src)}`);
  }
  return useKit<MediaInfo | null>("media-info", { src }, null);
}

export type VideoSource = string | { readonly url: string };

export type VideoProps = Omit<SoundProps, "playbackRate"> & {
  src: VideoSource;
  style?: ViewStyle;
  trimStart?: number;
  trimEnd?: number;
  playbackRate?: number | ((frame: number) => number);
  muted?: boolean;
  loop?: boolean;
  reverse?: boolean;
  freezeAt?: number;
  resizeMode?: "fill" | "contain" | "cover" | "none" | "scale-down";
};

export type AnimatedImageProps = Pick<VideoProps, "src" | "style" | "trimStart" | "trimEnd" | "playbackRate" | "loop" | "reverse" | "freezeAt" | "resizeMode">;

const VIDEO_URL = "asset:/.supermotion-video/";
const HOLD_MICROS = 10;
const REVERSE_INSET_SECONDS = 0.0005;
const TOLERANCE = 1e-9;
const MAX_PASSES = 1000;
const ANIMATED_IMAGE = /\.(gif|webp|apng)$/i;
const REMOTE_SOURCE = /^https?:\/\//i;

function sourceOf(source: VideoSource, component: string): string {
  const url = typeof source === "string" ? source : source.url;
  if (typeof url !== "string" || url.length === 0) {
    throw new Error(`${component}: src must be a file path, an asset URL or an imported asset, not ${JSON.stringify(url)}`);
  }
  return url;
}

function animatedPath(src: string): string {
  return REMOTE_SOURCE.test(src) ? src.replace(/[?#].*$/, "") : src;
}

function escapeSource(src: string): string {
  return encodeURIComponent(src).replace(/~/g, "%7E").replace(/%/g, "~");
}

function sequenceFrames(info: FrameInfo, durationInFrames: number): number {
  const end = durationInFrames > 0 ? Math.min(info.end, durationInFrames) : info.end;
  return Number.isFinite(end) ? Math.max(0, end - info.start) : Infinity;
}

function cumulativeRates(rate: (frame: number) => number, frames: number): (frame: number) => number {
  const table = [0];
  const extend = (frame: number): void => {
    while (table.length <= frame) {
      const index = table.length - 1;
      const value = untracked(() => rate(index));
      if (!Number.isFinite(value) || value <= 0) {
        throw new Error(`<Video>: playbackRate returned ${value} at frame ${index}: it must be a positive number`);
      }
      table.push(table[index] + value);
    }
  };
  extend(frames);
  return (frame) => {
    extend(frame);
    return table[frame];
  };
}

function elapsedSeconds(
  rate: number | ((frame: number) => number),
  frames: number,
  fps: number,
  freezeAt: number | undefined,
): (frame: number) => number {
  const held = (frame: number): number => Math.max(0, freezeAt === undefined ? frame : Math.min(frame, freezeAt));
  if (typeof rate === "number") return (frame) => (held(frame) * rate) / fps;
  const total = cumulativeRates(rate, frames);
  return (frame) => {
    const position = held(frame);
    const whole = Math.floor(position);
    const before = total(whole);
    return (before + (total(whole + 1) - before) * (position - whole)) / fps;
  };
}

function clipSeconds(elapsed: number, start: number, end: number | undefined, loop: boolean, reverse: boolean): number {
  const span = end === undefined ? 0 : end - start;
  const offset = loop && span > 0 ? Math.max(0, elapsed - span * Math.floor(elapsed / span + TOLERANCE)) : elapsed;
  if (reverse && end !== undefined) return Math.max(start, end - offset - REVERSE_INSET_SECONDS);
  return start + offset;
}

function clipMicros(seconds: number, end: number | undefined): number {
  const micros = Math.round(seconds * 1e6);
  return Math.max(0, end === undefined ? micros : Math.min(micros, Math.round(end * 1e6) - HOLD_MICROS));
}

function failRender(message: string): void {
  send("supermotion:cancel-render", { message });
}

function loopedWindows(
  window: ClipWindow,
  durationInFrames: number,
  firstOffset: number,
  span: number,
  rate: number,
  fps: number,
): { window: ClipWindow; trimStart: number; frame: number }[] {
  const bound = Math.min(window.end ?? Infinity, durationInFrames);
  const passes: { window: ClipWindow; trimStart: number; frame: number }[] = [];
  let at = window.start;
  let skipped = firstOffset;
  while (at < bound - TOLERANCE) {
    const length = ((span - skipped) / rate) * fps;
    passes.push({ window: { start: at, end: Math.min(at + length, bound) }, trimStart: skipped, frame: at - window.start });
    if (passes.length > MAX_PASSES) break;
    at += length;
    skipped = 0;
  }
  return passes;
}

export function Video(props: VideoProps) {
  const src = sourceOf(props.src, "<Video>");
  const info = FrameContext();
  const config = ConfigContext();
  const fps = config.fps > 0 ? config.fps : DEFAULT_CONFIG.fps;
  const rate = props.playbackRate ?? 1;
  const trimStart = props.trimStart ?? 0;
  const trimEnd = props.trimEnd;
  const loop = props.loop ?? false;
  const reverse = props.reverse ?? false;
  const freezeAt = props.freezeAt;
  if (typeof rate === "number" && (!Number.isFinite(rate) || rate <= 0)) {
    throw new Error("<Video>: playbackRate must be a positive number");
  }
  if (!Number.isFinite(trimStart) || trimStart < 0) {
    throw new Error("<Video>: trimStart must be a finite number, not below 0");
  }
  if (trimEnd !== undefined && (!Number.isFinite(trimEnd) || trimEnd <= trimStart)) {
    throw new Error("<Video>: trimEnd must be a finite number after trimStart");
  }
  if (freezeAt !== undefined && (!Number.isFinite(freezeAt) || freezeAt < 0)) {
    throw new Error("<Video>: freezeAt must be a finite frame, not below 0");
  }
  const frames = sequenceFrames(info, config.durationInFrames);
  if (typeof rate !== "number" && !(frames >= 1 && Number.isFinite(frames))) {
    throw new Error("<Video>: a playbackRate function needs a sequence with a duration of at least one frame");
  }
  const muted = props.muted ?? false;
  const silent = muted || reverse || freezeAt !== undefined;
  postStudio({
    kind: "video",
    name: src.slice(src.lastIndexOf("/") + 1),
    from: info.start,
    end: Number.isFinite(info.end) ? info.end : null,
    depth: (info.depth ?? 0) + 1,
    sound: !silent,
  });
  if (!silent && typeof rate !== "number") {
    throw new Error("<Video>: a playbackRate function plays no sound: set muted");
  }
  if (!silent && !Number.isFinite(frames) && loop) {
    throw new Error("<Video>: sound with loop needs a sequence with a duration");
  }
  const audioPass = isAudioPass();
  if (audioPass && silent) return null;
  const media = loop || (!audioPass && reverse) ? useMediaInfo(src) : undefined;
  const clipEnd = (): number | undefined => {
    const duration = media?.()?.duration;
    const end = trimEnd ?? duration;
    if (end !== undefined && end <= trimStart) {
      failRender(`<Video>: the clip ends at ${end} s, no later than its trimStart of ${trimStart} s`);
      return undefined;
    }
    if ((loop || reverse) && trimEnd !== undefined && duration !== undefined && trimEnd > duration) {
      failRender(`<Video>: trimEnd ${trimEnd} s is past the end of ${JSON.stringify(src)}, which is ${duration} s long`);
      return undefined;
    }
    return end;
  };
  if (!silent && !isLive() && typeof rate === "number") {
    const sound = soundOf("<Video>", { ...props, playbackRate: rate }, info.rate);
    const shift = (info.trimBefore / fps) * rate;
    const windows = clipWindows("<Video>", info, 0, config.durationInFrames);
    const clip: AudioClip = { src, trimStart: trimStart + shift, trimEnd, sound, loop: false, video: true };
    if (loop) {
      effect(() => {
        const end = clipEnd();
        if (end === undefined) return;
        const span = end - trimStart;
        for (const window of windows) {
          const offset = span > 0 ? shift - span * Math.floor(shift / span + TOLERANCE) : 0;
          const passes = loopedWindows(window, config.durationInFrames, Math.max(0, offset), span, sound.playbackRate, fps);
          if (passes.length > MAX_PASSES) {
            failRender(`<Video loop>: sound needs more than ${MAX_PASSES} passes: set muted`);
            return;
          }
          for (const pass of passes) {
            postClip({ ...clip, trimStart: trimStart + pass.trimStart, trimEnd: end }, pass.window, fps, config.durationInFrames, pass.frame);
          }
        }
      });
    } else {
      for (const window of windows) postClip(clip, window, fps, config.durationInFrames);
    }
  }
  if (audioPass) return null;
  const localFrames = Number.isFinite(frames) ? Math.ceil(info.trimBefore + frames * info.rate) : 0;
  const elapsed = elapsedSeconds(rate, localFrames, fps, freezeAt);
  const seconds = (end: number | undefined): number =>
    clipSeconds(elapsed(info.frame()), trimStart, end, loop, reverse);
  const box = { objectFit: props.resizeMode ?? "contain", width: "100%", height: "100%", ...props.style };
  if (isLive()) {
    let player: VideoRef | undefined;
    effect(() => {
      player?.seek(seconds(clipEnd()));
    });
    return (
      <NshVideo
        src={src}
        ref={(node: VideoRef | null) => {
          player = node ?? undefined;
          node?.seek(seconds(clipEnd()));
        }}
        paused
        muted
        style={box}
      />
    );
  }
  const picture = (): string => {
    const end = clipEnd();
    return `${VIDEO_URL}${clipMicros(seconds(end), end)}/${escapeSource(src)}`;
  };
  return <Image src={picture()} style={box} />;
}

export function AnimatedImage(props: AnimatedImageProps) {
  const src = sourceOf(props.src, "<AnimatedImage>");
  if (!ANIMATED_IMAGE.test(animatedPath(src))) {
    throw new Error(`<AnimatedImage>: src ${JSON.stringify(src)} must be a .gif, .webp or .apng file`);
  }
  return Video({ ...props, muted: true, loop: props.loop ?? true });
}
