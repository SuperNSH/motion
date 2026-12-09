import { Image, mount, Text, View } from "nsh";

// One of each kind the spike hashes: a styled view, a text and an image.
mount(() => (
  <View
    style={{
      width: "calc(50% - 10px)",
      height: "25%",
      padding: 12,
      backgroundColor: "#123456",
      opacity: 0.5,
      transform: [{ translateY: 4 }, { scale: 0.9 }],
    }}
  >
    <Text style={{ fontSize: 24, color: "#ffffff" }}>hello</Text>
    <Image
      src="data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+ip1sAAAAASUVORK5CYII="
      style={{ width: 32, height: 32 }}
    />
  </View>
));
