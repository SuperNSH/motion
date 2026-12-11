import { effect, Image, untracked, Video as NshVideo } from "nsh";
import type { VideoRef, ViewStyle } from "nsh";

import { gainOf, type Gain } from "./gain";
import { ConfigContext, DEFAULT_CONFIG, FrameContext, isLive, send, type FrameInfo } from "./host";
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

export type VideoProps = {
  src: VideoSource;
  style?: ViewStyle;
  trimStart?: number;
  trimEnd?: number;
  playbackRate?: number | ((frame: number) => number);
  volume?: number | ((frame: number) => number);
  muted?: boolean;
  loop?: boolean;
  reverse?: boolean;
  freezeAt?: number;
  resizeMode?: "fill" | "contain" | "cover" | "none" | "scale-down";
};

export type AnimatedImageProps = Omit<VideoProps, "muted" | "volume">;

const VIDEO_URL = "asset:/.nsh-motion-video/";
const HOLD_MICROS = 10;
const REVERSE_INSET_SECONDS = 0.0005;
const TOLERANCE = 1e-9;
const MAX_PASSES = 1000;
const ANIMATED_IMAGE = /\.(gif|webp|apng)$/i;
const postedSound = new Set<string>();

function sourceOf(source: VideoSource, component: string): string {
  const url = typeof source === "string" ? source : source.url;
  if (typeof url !== "string" || url.length === 0) {
    throw new Error(`${component}: src must be a file path, an asset URL or an imported asset, not ${JSON.stringify(url)}`);
  }
  return url;
}

function escapeSource(src: string): string {
  return encodeURIComponent(src).replace(/~/g, "%7E").replace(/%/g, "~");
}

function sequenceFrames(info: FrameInfo, durationInFrames: number): number {
  const end = durationInFrames > 0 ? Math.min(info.end, durationInFrames) : info.end;
  return Number.isFinite(end) ? Math.max(0, end - info.start) : Infinity;
}

function cumulativeRates(rate: (frame: number) => number, frames: number): number[] {
  const table = [0];
  for (let frame = 0; frame < frames; frame++) {
    const value = untracked(() => rate(frame));
    if (!Number.isFinite(value) || value <= 0) {
      throw new Error(`<Video>: playbackRate returned ${value} at frame ${frame}: it must be a positive number`);
    }
    table.push(table[frame] + value);
  }
  return table;
}

function elapsedSeconds(
  rate: number | ((frame: number) => number),
  frames: number,
  fps: number,
  freezeAt: number | undefined,
): (frame: number) => number {
  const held = (frame: number): number => Math.max(0, freezeAt === undefined ? frame : Math.min(frame, freezeAt));
  if (typeof rate === "number") return (frame) => (held(frame) * rate) / fps;
  const table = cumulativeRates(rate, frames);
  const last = table.length - 1;
  return (frame) => {
    const position = held(frame);
    const whole = Math.min(Math.floor(position), last);
    const step = whole < last ? table[whole + 1] - table[whole] : table[last] - table[last - 1];
    return (table[whole] + step * (position - whole)) / fps;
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
  send("nsh-motion:cancel-render", { message });
}

function postSound(
  src: string,
  start: number,
  end: number | null,
  trimStart: number,
  trimEnd: number | null,
  gain: Gain,
): void {
  const key = [src, start, end, trimStart, trimEnd, gain.volume, JSON.stringify(gain.envelope)].join("|");
  if (postedSound.has(key)) return;
  postedSound.add(key);
  send("nsh-motion:audio", {
    src,
    start,
    end,
    trimStart,
    trimEnd,
    volume: gain.volume,
    envelope: gain.envelope,
    loop: false,
    video: true,
  });
}

type LoopedSound = {
  src: string;
  volume: number | ((frame: number) => number);
  trimStart: number;
  end: number;
  info: FrameInfo;
  fps: number;
  frames: number;
};

function postPasses(clip: LoopedSound): void {
  const span = clip.end - clip.trimStart;
  const sequenceSeconds = clip.frames / clip.fps;
  const count = Math.ceil(sequenceSeconds / span - TOLERANCE);
  if (count > MAX_PASSES) {
    failRender(`<Video loop>: sound needs ${count} passes, more than ${MAX_PASSES}: set muted`);
    return;
  }
  const first = clip.info.start / clip.fps;
  for (let pass = 0; pass < count; pass++) {
    const passStart = first + pass * span;
    const passEnd = Math.min(passStart + span, first + sequenceSeconds);
    const fromFrame = Math.round(pass * span * clip.fps);
    const toFrame = Math.min(clip.frames, Math.round((pass + 1) * span * clip.fps));
    postSound(
      clip.src,
      passStart,
      passEnd,
      clip.trimStart,
      clip.end,
      gainOf("<Video>", clip.volume, fromFrame, toFrame, clip.fps),
    );
  }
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
  const volume = props.volume ?? 1;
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
  if (!silent && info.looped) {
    throw new Error("<Video> inside <Loop> plays no sound: a looped clip has no single place on the timeline; set muted");
  }
  if (!silent && rate !== 1) {
    throw new Error("<Video> at a playbackRate other than 1 plays no sound: set muted");
  }
  if (!silent && !Number.isFinite(frames) && (loop || typeof volume === "function")) {
    throw new Error("<Video>: sound with loop or a volume function needs a sequence with a duration");
  }
  const media = loop || reverse ? useMediaInfo(src) : undefined;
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
  if (!silent && !isLive()) {
    if (loop) {
      effect(() => {
        const end = clipEnd();
        if (end === undefined) return;
        postPasses({ src, volume, trimStart, end, info, fps, frames });
      });
    } else {
      postSound(
        src,
        info.start / fps,
        Number.isFinite(info.end) ? info.end / fps : null,
        trimStart,
        trimEnd ?? null,
        gainOf("<Video>", volume, 0, frames, fps),
      );
    }
  }
  const elapsed = elapsedSeconds(rate, frames, fps, freezeAt);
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
  if (!ANIMATED_IMAGE.test(src)) {
    throw new Error(`<AnimatedImage>: src ${JSON.stringify(src)} must be a .gif, .webp or .apng file`);
  }
  return Video({ ...props, muted: true, loop: props.loop ?? true });
}
