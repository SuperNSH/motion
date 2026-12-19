import { mount, Text, View } from "nsh";
import {
  CycleDiagram,
  FlowChart,
  Composition,
  Gantt,
  Globe,
  Isometric,
  MapLabel,
  MapPin,
  MapRoute,
  MapZoom,
  MindMap,
  NetworkGraph,
  OrgChart,
  Pyramid,
  Sankey,
  Sequence,
  useCurrentFrame,
  VennDiagram,
  WorldMap,
} from "supermotion";

const INK = "#f4f7fb";
const MUTED = "#8ea3bb";
const SCENE_FRAMES = 75;

function Caption(props: { title: string; detail: string }) {
  return (
    <View style={{ position: "absolute", left: 64, top: 40, width: 1792 }}>
      <Text style={{ color: INK, fontSize: 44 }}>{props.title}</Text>
      <Text style={{ color: MUTED, fontSize: 26 }}>{props.detail}</Text>
    </View>
  );
}

function Stage(props: { title: string; detail: string; children?: unknown }) {
  return (
    <View style={{ position: "absolute", left: 0, top: 0, width: 1920, height: 1080, backgroundColor: "#07111d" }}>
      <Caption title={props.title} detail={props.detail} />
      {props.children as never}
    </View>
  );
}

function Cell(props: { x: number; y: number; title: string; children?: unknown }) {
  return (
    <View style={{ position: "absolute", left: props.x, top: props.y, width: 880, height: 440 }}>
      <Text style={{ color: MUTED, fontSize: 24 }}>{props.title}</Text>
      <View style={{ position: "absolute", left: 0, top: 36, width: 880, height: 404 }}>{props.children as never}</View>
    </View>
  );
}

function WorldScene() {
  const frame = useCurrentFrame();
  return (
    <Stage title="WorldMap, MapRoute, MapPin, MapLabel" detail="Robinson projection with values, a highlight, arc and great-circle routes">
      <View style={{ position: "absolute", left: 80, top: 170, width: 1760, height: 880 }}>
        <WorldMap
          projection="robinson"
          width={1760}
          height={880}
          values={{ US: 4, CA: 2, BR: 3, IN: 5, CN: 6, RU: 3, AU: 2, EG: 1, NG: 4, ID: 3, MX: 2, FR: 3, DE: 3, GB: 2, ZA: 2 }}
          highlight={{ JP: "#f687b3" }}
          draw={() => Math.min(1, frame() / 50)}
          graticule={15}
        >
          <MapRoute from={[-74, 40.7]} to={[-0.12, 51.5]} progress={() => Math.min(1, Math.max(0, (frame() - 10) / 40))} curve="arc" marker="plane" dash />
          <MapRoute from={[139.7, 35.7]} to={[151.2, -33.9]} progress={() => Math.min(1, Math.max(0, (frame() - 25) / 40))} marker="dot" />
          <MapPin at={[-74, 40.7]} label="New York" />
          <MapPin at={[-0.12, 51.5]} label="London" delay={20} />
          <MapPin at={[139.7, 35.7]} label="Tokyo" delay={12} />
          <MapPin at={[151.2, -33.9]} label="Sydney" delay={30} />
          <MapLabel at={[-35, 25]} text="Atlantic" />
          <MapLabel at={[80, -15]} text="Indian Ocean" />
        </WorldMap>
      </View>
    </Stage>
  );
}

function ZoomScene() {
  const frame = useCurrentFrame();
  return (
    <Stage title="MapZoom" detail="A camera that moves to a country code or a bounding box over durationInFrames">
      <View style={{ position: "absolute", left: 80, top: 170, width: 1760, height: 880 }}>
        <MapZoom to="FR" at={10} durationInFrames={50}>
          <WorldMap projection="mercator" width={1760} height={880} highlight={{ FR: "#f6ad55" }} values={{ ES: 1, IT: 2, DE: 3, GB: 4 }}>
            <MapPin at={[2.35, 48.85]} label="Paris" delay={60} />
            <MapLabel at={[12.5, 41.9]} text="Rome" />
            <MapLabel at={[13.4, 52.5]} text="Berlin" />
          </WorldMap>
        </MapZoom>
      </View>
      <View style={{ position: "absolute", left: 1360, top: 880, width: 480 }}>
        <Text style={{ color: MUTED, fontSize: 22 }}>{"Frame " + Math.floor(frame())}</Text>
      </View>
    </Stage>
  );
}

function GlobeScene() {
  const frame = useCurrentFrame();
  return (
    <Stage title="Globe" detail="Orthographic sphere with back-face hiding, an atmosphere and routes on the front">
      <View style={{ position: "absolute", left: 560, top: 180, width: 800, height: 800 }}>
        <Globe size={680} spin={() => frame() * 1.4 - 40} tilt={22} highlight={{ NZ: "#f6ad55", AU: "#f687b3" }}>
          <MapRoute from={[-0.12, 51.5]} to={[-74, 40.7]} curve="arc" marker="dot" progress={() => Math.min(1, frame() / 50)} />
          <MapPin at={[-0.12, 51.5]} label="London" />
          <MapPin at={[-74, 40.7]} label="New York" />
        </Globe>
      </View>
    </Stage>
  );
}

function FlowScene() {
  return (
    <Stage title="FlowChart, OrgChart, MindMap, Sankey" detail="Layered flow, tidy tree, radial mind map and a flow of value">
      <Cell x={80} y={170} title="FlowChart, direction LR">
        <FlowChart
          width={880}
          height={404}
          direction="LR"
          nodes={[{ id: "a", label: "Ingest" }, { id: "b", label: "Validate" }, { id: "c", label: "Transform" }, { id: "d", label: "Store" }, { id: "e", label: "Notify" }]}
          edges={[{ from: "a", to: "b" }, { from: "b", to: "c", label: "ok" }, { from: "c", to: "d" }, { from: "b", to: "e" }]}
        />
      </Cell>
      <Cell x={980} y={170} title="OrgChart">
        <OrgChart
          width={880}
          height={404}
          root={{ name: "Ada Lovelace", title: "CEO", children: [{ name: "Grace Hopper", title: "CTO", children: [{ name: "Linus T.", title: "Platform" }, { name: "Margaret H.", title: "Apps" }] }, { name: "Alan Turing", title: "COO" }] }}
        />
      </Cell>
      <Cell x={80} y={630} title="MindMap">
        <MindMap width={880} height={404} root={{ label: "Launch", children: [{ label: "Product", children: [{ label: "Scope" }, { label: "Pricing" }] }, { label: "Marketing", children: [{ label: "Blog" }, { label: "Ads" }] }, { label: "Ops" }] }} />
      </Cell>
      <Cell x={980} y={630} title="Sankey">
        <Sankey
          width={880}
          height={404}
          nodes={[{ id: "s", label: "Solar" }, { id: "w", label: "Wind" }, { id: "g", label: "Gas" }, { id: "e", label: "Grid" }, { id: "h", label: "Homes" }]}
          links={[{ from: "s", to: "e", value: 30 }, { from: "w", to: "e", value: 40 }, { from: "g", to: "e", value: 50 }, { from: "e", to: "h", value: 120 }]}
        />
      </Cell>
    </Stage>
  );
}

function AnalysisScene() {
  return (
    <Stage title="NetworkGraph, Gantt, VennDiagram, Pyramid" detail="Seeded force layout, a timeline with a today marker, set overlaps and a hierarchy">
      <Cell x={80} y={170} title="NetworkGraph">
        <NetworkGraph
          width={880}
          height={404}
          seed={7}
          nodes={[{ id: "a", label: "API", group: 0 }, { id: "b", label: "DB", group: 1 }, { id: "c", label: "Cache", group: 1 }, { id: "d", label: "Web", group: 2 }, { id: "e", label: "Queue", group: 0 }, { id: "f", label: "Worker", group: 2 }]}
          edges={[{ from: "a", to: "b", weight: 2 }, { from: "a", to: "c" }, { from: "d", to: "a" }, { from: "e", to: "f" }, { from: "a", to: "e" }, { from: "f", to: "b" }]}
        />
      </Cell>
      <Cell x={980} y={170} title="Gantt">
        <Gantt width={880} height={404} unit="d" now={12} tasks={[{ label: "Research", start: 0, end: 8, complete: 1 }, { label: "Design", start: 6, end: 16, complete: 0.6 }, { label: "Build", start: 14, end: 34, complete: 0.2 }, { label: "Launch", start: 34, end: 38 }]} />
      </Cell>
      <Cell x={80} y={630} title="VennDiagram">
        <VennDiagram width={880} height={404} sets={[{ label: "Python", items: ["NumPy", "Pandas"] }, { label: "Rust", items: ["Tokio", "Pandas"] }, { label: "Go", items: ["Gin"] }]} />
      </Cell>
      <Cell x={980} y={630} title="Pyramid">
        <Pyramid width={880} height={404} levels={[{ label: "Purpose", description: "Growth" }, { label: "Esteem" }, { label: "Belonging" }, { label: "Safety" }]} />
      </Cell>
    </Stage>
  );
}

function CycleScene() {
  const frame = useCurrentFrame();
  return (
    <Stage title="CycleDiagram, Isometric" detail="A feedback loop with an active step, and bars that rise on an isometric floor">
      <Cell x={80} y={170} title="CycleDiagram">
        <CycleDiagram width={880} height={404} center="Feedback" steps={["Plan", "Build", "Measure", "Learn"]} active={() => Math.floor(frame() / 15) % 4} />
      </Cell>
      <Cell x={980} y={170} title="Isometric">
        <Isometric width={880} height={404} bars={[{ x: 0, y: 0, height: 2, label: "Mon" }, { x: 3, y: 0, height: 5, label: "Tue" }, { x: 6, y: 0, height: 3, label: "Wed" }, { x: 9, y: 0, height: 6, label: "Thu", color: "#f687b3" }]} />
      </Cell>
    </Stage>
  );
}

mount(() => (
  <Composition id="geo" width={1920} height={1080} fps={30} durationInFrames={SCENE_FRAMES * 6} component={() => <Scenes />} />
));

function Scenes() {
  return (
    <View style={{ position: "absolute", left: 0, top: 0, width: 1920, height: 1080, backgroundColor: "#07111d" }}>
      <Sequence from={0} durationInFrames={SCENE_FRAMES}><WorldScene /></Sequence>
      <Sequence from={SCENE_FRAMES} durationInFrames={SCENE_FRAMES}><ZoomScene /></Sequence>
      <Sequence from={SCENE_FRAMES * 2} durationInFrames={SCENE_FRAMES}><GlobeScene /></Sequence>
      <Sequence from={SCENE_FRAMES * 3} durationInFrames={SCENE_FRAMES}><FlowScene /></Sequence>
      <Sequence from={SCENE_FRAMES * 4} durationInFrames={SCENE_FRAMES}><AnalysisScene /></Sequence>
      <Sequence from={SCENE_FRAMES * 5} durationInFrames={SCENE_FRAMES}><CycleScene /></Sequence>
    </View>
  );
}
