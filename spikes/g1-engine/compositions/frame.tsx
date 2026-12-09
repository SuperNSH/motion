import { mount, signal, Text, View } from "nsh";

// The renderer shows a display frame at every t_k = k/30. The engine's
// manual clock makes performance.now() return t_k, so rounding it to the
// composition's fps recovers the frame index without a host round trip.
const frame = signal(0);
// The first display frame is t = 0: its performance.now() is the origin.
// Rounding the elapsed time to the fps recovers k exactly, whatever time
// the engine took to start (performance.now() starts at VM install).
let base = -1;
function tick() {
  const now = performance.now();
  if (base < 0) {
    base = now;
  }
  frame.set(Math.round(((now - base) / 1000) * 30));
  requestAnimationFrame(tick);
}
requestAnimationFrame(tick);

// NSH compiles components untracked: this read must happen inside a dynamic
// JSX expression (a call), not at the top of a component, to be followed.
function useCurrentFrame(): number {
  return frame();
}

function local(index: number): number {
  return Math.max(0, useCurrentFrame() - index * 2);
}

function Card(props: { index: number }) {
  return (
    <View
      style={{
        width: 320 + (local(props.index) % 60),
        height: 160,
        margin: 10,
        opacity: Math.min(1, local(props.index) / 15),
        backgroundColor: "#065f46",
      }}
    >
      <Text style={{ color: "#ffffff", fontSize: 24 }}>
        {`card ${props.index} frame ${useCurrentFrame()} local ${local(props.index)}`}
      </Text>
      {local(props.index) > 10 && local(props.index) < 25 ? (
        <View style={{ width: 40, height: 24, backgroundColor: "#f59e0b" }}>
          <Text style={{ color: "#000000", fontSize: 14 }}>child</Text>
        </View>
      ) : null}
    </View>
  );
}

mount(() => (
  <View
    style={{
      width: 1920,
      height: 1080,
      flexDirection: "row",
      flexWrap: "wrap",
      alignContent: "flex-start",
      padding: 24,
      backgroundColor: "#0f172a",
    }}
  >
    {Array.from({ length: 20 }, (_, i) => (
      <Card index={i} />
    ))}
  </View>
));
