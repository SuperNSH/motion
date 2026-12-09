import { mount, signal, Text, View } from "nsh";

// Deliberately stateful: n is the number of frames delivered, not a function
// of the index. Interleaving must diverge; replay from frame 0 reproduces it.
const n = signal(0);
function tick() {
  n.set(n() + 1);
  requestAnimationFrame(tick);
}
requestAnimationFrame(tick);

mount(() => (
  <View style={{ width: 800, height: 100 }}>
    <Text>{`n=${n()}`}</Text>
  </View>
));
