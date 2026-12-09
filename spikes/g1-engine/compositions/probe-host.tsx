import { host, mount, signal, Text, View } from "nsh";

// The HostChannel frame source: the renderer sends the index as the host
// event "frame"; host.post("seen") proves the listener ran.
const frame = signal(0);
host.on("frame", (n) => {
  frame.set(Number(n));
  host.post("seen", Number(n));
});

mount(() => (
  <View style={{ width: 800, height: 100 }}>
    <Text>{`host=${frame()}`}</Text>
  </View>
));
