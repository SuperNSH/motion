import { mount, signal, Text, View } from "nsh";

// The rAF frame-source probe: the display frame at t_k makes
// performance.now() return t_k; rounding it to the fps recovers k.
const frame = signal(0);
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

mount(() => (
  <View style={{ width: 800, height: 100 }}>
    <Text>{`raf=${frame()}`}</Text>
  </View>
));
