import { mount } from "nsh";
import {
  AbsoluteFill,
  Composition,
  GradientText,
  HighlightText,
  OutlineText,
  RollingText,
  TextPath,
  UnderlineText,
} from "supermotion";

function Scene(props: { which: string }) {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000", padding: 24, justifyContent: "center" }}>
      {props.which === "outline" ? <OutlineText fontSize={96} fontWeight={700} color="#ffffff" strokeColor="#f472b6">Outline</OutlineText> : null}
      {props.which === "gradient" ? <GradientText fontSize={96} fontWeight={700} colors={["#f472b6", "#38bdf8"]}>Gradient</GradientText> : null}
      {props.which === "highlight" ? <HighlightText fontSize={80} fontWeight={700} color="#ffffff">Highlight words</HighlightText> : null}
      {props.which === "underline" ? <UnderlineText fontSize={80} fontWeight={700} color="#ffffff">Underline words</UnderlineText> : null}
      {props.which === "rolling" ? <RollingText from="OLD" to="NEW" fontSize={96} fontWeight={700} color="#ffffff" /> : null}
      {props.which === "path" ? (
        <TextPath width={800} height={400} fontSize={56} fontWeight={700} color="#ffffff" points={[[0, 320], [400, 40], [800, 320]]}>
          Curved text
        </TextPath>
      ) : null}
    </AbsoluteFill>
  );
}

mount(() => (
  <Composition
    id="effects"
    width={800}
    height={400}
    fps={30}
    durationInFrames={60}
    component={Scene}
    defaultProps={{ which: "outline" }}
  />
));
