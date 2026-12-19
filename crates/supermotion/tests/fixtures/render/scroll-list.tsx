import { effect, List, type ListRef, mount, View } from "nsh";
import { AbsoluteFill, Composition, useCurrentFrame } from "supermotion";

// Row i is 40 points tall and its red channel is 2 * i; row 0 sticks to the top and is green.
const rows = Array.from({ length: 100 }, (_, index) => index);
const color = (row: number) => (row === 0 ? "#00ff00" : `rgb(${row * 2}, 0, 255)`);

function Scene() {
  const frame = useCurrentFrame();
  let list: ListRef | undefined;
  effect(() => {
    if (frame() === 5) list?.scrollToIndex({ index: 60, animated: false });
    if (frame() === 15) list?.scrollToIndex({ index: 5, animated: true });
  });
  return (
    <AbsoluteFill>
      <List
        ref={(node: ListRef) => (list = node)}
        each={rows}
        keyExtractor={(row: number) => String(row)}
        estimatedItemSize={40}
        stickyHeaderIndices={[0]}
        style={{ width: 100, height: 200 }}
      >
        {(row: () => number) => <View style={{ height: 40, backgroundColor: color(row()) }} />}
      </List>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="scroll-list" width={100} height={200} fps={30} durationInFrames={40} component={Scene} />);
