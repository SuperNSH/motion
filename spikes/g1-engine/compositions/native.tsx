import { createAnimatedValue, mount, Text, View } from "nsh";

// 20 cards animated only through native Animated values: no JS runs per
// frame, the renderer's Animator computes every value from the clock.
function Card(props: { index: number }) {
  const t = createAnimatedValue(0);
  t.timing(1, { duration: 900, delay: props.index * 15, easing: "linear" });
  const y = t.interpolate({ inputRange: [0, 1], outputRange: [48, 0] });
  const scale = t.interpolate({ inputRange: [0, 1], outputRange: [0.92, 1] });
  return (
    <View
      style={{
        width: 340,
        height: 160,
        margin: 10,
        opacity: t,
        transform: [{ translateY: y }, { scale }],
        backgroundColor: "#1d4ed8",
      }}
    >
      <Text style={{ color: "#ffffff", fontSize: 24 }}>{`card ${props.index}`}</Text>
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
