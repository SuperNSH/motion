import { mount, Text } from "nsh";
import { AbsoluteFill, Composition } from "supermotion";
import {
  clampFrame,
  clampMarks,
  fitStage,
  frameAt,
  playbackFrame,
  playheadLabel,
  playRange,
  timecode,
} from "../../../../tsx/playback.ts";

// The preview's playhead arithmetic, checked on the same engine the renders use.
const failures: string[] = [];
const equal = (name: string, actual: unknown, expected: unknown) => {
  if (JSON.stringify(actual) !== JSON.stringify(expected)) {
    failures.push(`${name}: ${JSON.stringify(actual)} != ${JSON.stringify(expected)}`);
  }
};

equal("frameAt at the start", frameAt(10, 0, 30, 1), 10);
equal("frameAt one second", frameAt(0, 1000, 30, 1), 30);
equal("frameAt floors a partial frame", frameAt(0, 16, 30, 1), 0);
equal("frameAt at double rate", frameAt(0, 1000, 30, 2), 60);
equal("frameAt at quarter rate", frameAt(30, 2000, 30, 0.25), 45);
// A late tick lands on the frame its time reaches: frames are skipped, the clock is not slowed.
equal("frameAt skips late frames", frameAt(0, 150, 30, 1), 4);

const span = { first: 0, last: 9 };
equal("playback inside the range", playbackFrame(0, 100, 30, 1, span, false), { frame: 3, playing: true });
equal("playback stops at the last frame", playbackFrame(0, 1000, 30, 1, span, false), { frame: 9, playing: false });
equal("playback wraps when looping", playbackFrame(0, 1000, 30, 1, span, true), { frame: 0, playing: true });
equal("playback wraps inside an in point", playbackFrame(0, 1100, 30, 1, { first: 5, last: 9 }, true), {
  frame: 8,
  playing: true,
});
equal("playback from the in point", playbackFrame(5, 0, 30, 1, { first: 5, last: 9 }, false), {
  frame: 5,
  playing: true,
});
equal("playback of an empty range stops", playbackFrame(0, 0, 30, 1, { first: 4, last: 3 }, false), {
  frame: 4,
  playing: false,
});

equal("clamp keeps a frame inside", clampFrame(4.4, 10), 4);
equal("clamp rounds to a frame", clampFrame(4.6, 10), 5);
equal("clamp above the end", clampFrame(50, 10), 9);
equal("clamp below zero", clampFrame(-3, 10), 0);
equal("clamp Infinity is the last frame", clampFrame(Infinity, 10), 9);
equal("clamp in an empty composition", clampFrame(5, 0), 0);
equal("clamp NaN is frame 0", clampFrame(NaN, 10), 0);

equal("marks shrink with the composition", clampMarks(8, 9, 5), { inPoint: 4, outPoint: 4 });
equal("marks keep their order", clampMarks(6, 2, 10), { inPoint: 6, outPoint: 6 });
equal("an unset mark stays unset", clampMarks(null, 3, 10), { inPoint: null, outPoint: 3 });

equal("range is the whole composition", playRange(null, null, 10), { first: 0, last: 9 });
equal("range between marks", playRange(2, 6, 10), { first: 2, last: 6 });
equal("range out point past the end", playRange(null, 40, 10), { first: 0, last: 9 });
equal("range is never reversed", playRange(7, 3, 10), { first: 7, last: 7 });

equal("timecode of 73 frames at 30 fps", timecode(73, 30), "00:02.13");
equal("timecode past a minute", timecode(30 * 61 + 5, 30), "01:01.05");
equal("timecode at zero", timecode(0, 30), "00:00.00");
equal("the readout", playheadLabel(73, 30, 150), "00:02.13 | 73 / 150");

equal("fit a wide frame in a wide box", fitStage(1920, 1080, 960, 720), { scale: 0.5, left: 0, top: 90 });
equal("fit a wide frame in a tall box", fitStage(1920, 1080, 480, 1080), { scale: 0.25, left: 0, top: 405 });
equal("fit into an empty box", fitStage(1920, 1080, 0, 720), { scale: 0, left: 0, top: 0 });

function Scene() {
  return (
    <AbsoluteFill>
      <Text>{failures.length === 0 ? "ok" : failures.join("\n")}</Text>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="playback-check" width={320} height={180} fps={30} durationInFrames={2} component={Scene} />);
