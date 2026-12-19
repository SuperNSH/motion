import { mount } from "nsh";
import { Composition, MapRoute, WorldMap } from "supermotion";

type Props = {
  projection: string;
  center: [number, number];
  highlight: Record<string, string>;
  values: Record<string, number>;
  routeProgress: number | null;
};

function Scene(props: Props) {
  return (
    <WorldMap
      draw={1}
      width={960}
      height={540}
      projection={props.projection as "equirectangular"}
      center={props.center}
      highlight={props.highlight}
      values={props.values}
      theme="dark"
    >
      {props.routeProgress === null ? null : (
        <MapRoute from={[0, 0]} to={[60, 0]} progress={props.routeProgress} color="#00ff00" width={6} />
      )}
    </WorldMap>
  );
}

mount(() => (
  <Composition
    id="map"
    width={960}
    height={540}
    fps={30}
    durationInFrames={60}
    component={Scene}
    defaultProps={{ projection: "equirectangular", center: [0, 0], highlight: {}, values: {}, routeProgress: null }}
  />
));
