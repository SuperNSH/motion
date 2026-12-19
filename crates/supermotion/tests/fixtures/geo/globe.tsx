import { mount } from "nsh";
import { Composition, Globe } from "supermotion";

type Props = { spin: number };

function Scene(props: Props) {
  return <Globe size={400} spin={props.spin} tilt={0} graticule={false} atmosphere={false} highlight={{ NZ: "#ff0000" }} stroke={0} draw={1} />;
}

mount(() => (
  <Composition id="globe" width={500} height={500} fps={30} durationInFrames={60} component={Scene} defaultProps={{ spin: 0 }} />
));
