import { mount, Text, View } from "nsh";
import { AbsoluteFill, Composition } from "supermotion";
import { attachPlayerController, createPlayer, createPlayerController, Thumbnail } from "../../../../tsx/player.tsx";
import type { CompositionEntry } from "../../../../tsx/host.ts";

const failures: string[] = [];

function expectThrow(name: string, fragment: string, action: () => unknown): void {
  try {
    action();
    failures.push(`${name}: no error`);
  } catch (error) {
    const message = error instanceof Error ? error.message : String(error);
    if (!message.includes(fragment)) failures.push(`${name}: ${message}`);
  }
}

function Clip() {
  return <AbsoluteFill />;
}

const entry: CompositionEntry = {
  id: "clip",
  width: 320,
  height: 180,
  fps: 30,
  durationInFrames: 60,
  component: Clip,
  defaultProps: {},
};

const controller = createPlayerController();
if (controller.isPlaying() || controller.currentFrame() !== 0) failures.push("an unattached controller reads paused at 0");
expectThrow("play before attach", "not attached", () => controller.play());
expectThrow("a NaN seek", "seekTo needs a finite frame, got NaN", () => controller.seekTo(Number.NaN));
expectThrow("an in point below 0", "inFrame must be a finite frame from 0 up, got -5", () =>
  createPlayer({ entries: () => [entry], inFrame: -5 }),
);
expectThrow("an out point before the in point", "inFrame 40 is after outFrame 10", () =>
  createPlayer({ entries: () => [entry], inFrame: 40, outFrame: 10 }),
);

const state = createPlayer({ entries: () => [entry], inFrame: 10, outFrame: 20 });
if (state.inPoint() !== 10 || state.outPoint() !== 20) failures.push("the marks are read from the options");
attachPlayerController(controller, state);
controller.seekTo(15);
if (controller.currentFrame() !== 15) failures.push("seekTo moves the attached playhead");
expectThrow("a zero rate", "playback rate must be a positive finite number, got 0", () => controller.setPlaybackRate(0));
expectThrow("a NaN rate", "playback rate must be a positive finite number, got NaN", () =>
  controller.setPlaybackRate(Number.NaN),
);
controller.setPlaybackRate(2);
if (state.rate() !== 2) failures.push("setPlaybackRate sets the rate");
attachPlayerController(controller, null);
expectThrow("a detached controller", "not attached", () => controller.toggle());

const played: string[] = [];
const watched = createPlayer({ entries: () => [entry], onPlay: () => played.push("play"), onPause: () => played.push("pause") });
const watchedController = createPlayerController();
attachPlayerController(watchedController, watched);
watchedController.play();
watchedController.toggle();
if (played.join(",") !== "play,pause") failures.push(`the player callbacks ran as ${played.join(",")}`);
if (watched.playing()) failures.push("toggle pauses a playing player");

expectThrow("a NaN thumbnail frame", "Thumbnail: frame must be a finite number, got NaN", () =>
  Thumbnail({ component: Clip, frame: Number.NaN, width: 320, height: 180, fps: 30, durationInFrames: 60 }),
);

const Scene = () => (
  <AbsoluteFill>
    <Text style={{ color: "#ffffff", fontSize: 18, left: 8, top: 8 }}>{failures.length === 0 ? "ok" : failures.join("\n")}</Text>
    <View style={{ position: "absolute", left: 8, top: 40, width: 160 }}>
      <Thumbnail component={Clip} frame={30} width={320} height={180} fps={30} durationInFrames={60} />
    </View>
  </AbsoluteFill>
);

mount(() => <Composition id="player-check" width={320} height={180} fps={30} durationInFrames={2} component={Scene} />);
