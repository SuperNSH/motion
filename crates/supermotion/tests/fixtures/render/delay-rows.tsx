import { effect, List, type ListRef, mount, signal, View } from "nsh";
import { AbsoluteFill, Composition, continueRender, delayRender, useCurrentFrame } from "supermotion";

// Each row is grey while it holds the frame for 40 ms, then blue. At frame 5 the list jumps to row 60, so the
// rows it shows in that frame are set up by the jump and must be shown whole.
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
        {(row: () => number) => {
          const blue = signal(false);
          const handle = delayRender(`row ${row()}`);
          setTimeout(() => {
            blue.set(true);
            continueRender(handle);
          }, 40);
          return <View style={{ height: 40, backgroundColor: blue() ? "#0000ff" : "#808080" }} />;
        }}
      </List>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="delay-rows" width={100} height={200} fps={30} durationInFrames={8} component={Scene} />);
