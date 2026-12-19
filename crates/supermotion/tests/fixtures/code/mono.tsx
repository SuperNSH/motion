import { mount, Text, View } from "nsh";
import { AbsoluteFill, Code, Composition } from "supermotion";

const LINE = "a->b != c => d";

function Scene(props: { mode?: "code" | "text" }) {
  return (
    <AbsoluteFill>
      {props.mode === "text" ? (
        <View style={{ width: 640, height: 91, backgroundColor: "#111827" }}>
          <Text
            style={{
              position: "absolute",
              left: 26,
              top: 26,
              width: 640,
              height: 39,
              lineHeight: 39,
              fontSize: 26,
              fontFamily: "monospace",
              color: "#e5e7eb",
            }}
          >
            {LINE}
          </Text>
        </View>
      ) : (
        <Code source={LINE} />
      )}
    </AbsoluteFill>
  );
}

mount(() => <Composition id="mono" width={640} height={120} fps={30} durationInFrames={1} component={Scene} />);
