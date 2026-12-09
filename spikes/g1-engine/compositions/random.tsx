import { mount, Text, View } from "nsh";

// Records Math.random and the wall clock so two engine starts can be
// compared field by field.
const values = Array.from({ length: 8 }, () => Math.random());
const now = Date.now();
const perf = performance.now();

mount(() => (
  <View style={{ width: 1600, height: 200 }}>
    <Text>{`random=${values.map((v) => v.toFixed(17)).join(",")}`}</Text>
    <Text>{`date=${now} perf=${perf}`}</Text>
  </View>
));
