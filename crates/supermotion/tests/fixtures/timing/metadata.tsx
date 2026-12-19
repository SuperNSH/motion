import { mount, View } from "nsh";
import { AbsoluteFill, Composition } from "supermotion";

function Scene(props: { tone: string }) {
  return (
    <AbsoluteFill>
      <View style={{ position: "absolute", left: 0, top: 0, width: "100%", height: "100%", backgroundColor: props.tone }} />
    </AbsoluteFill>
  );
}

mount(() => (
  <Composition
    id="metadata"
    width={320}
    height={180}
    fps={30}
    durationInFrames={10}
    defaultProps={{ src: "tone.wav", tone: "#ff0000" }}
    calculateMetadata={async ({ props, media }) => {
      const info = await media(props.src);
      return {
        durationInFrames: Math.round(info.duration * 30),
        width: 480,
        height: 270,
        props: { tone: "#0000ff" },
      };
    }}
    component={Scene}
  />
));
