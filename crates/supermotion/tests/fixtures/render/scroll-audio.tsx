import { effect, List, type ListRef, mount, View } from "nsh";
import { AbsoluteFill, Audio, Composition, useCurrentFrame } from "supermotion";

// Row 60 mounts its clip only once a scroll at frame 5 brings it into view.
const rows = Array.from({ length: 100 }, (_, index) => index);

function Scene() {
  const frame = useCurrentFrame();
  let list: ListRef | undefined;
  effect(() => {
    if (frame() === 5) list?.scrollToIndex({ index: 60, animated: false });
  });
  return (
    <AbsoluteFill>
      <List
        ref={(node: ListRef) => (list = node)}
        each={rows}
        keyExtractor={(row: number) => String(row)}
        estimatedItemSize={40}
        style={{ width: 100, height: 200 }}
      >
        {(row: () => number) => (
          <View style={{ height: 40, backgroundColor: "#202020" }}>{row() === 60 ? <Audio src="clip.wav" /> : null}</View>
        )}
      </List>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="scroll-audio" width={100} height={200} fps={30} durationInFrames={40} component={Scene} />);
