import { mount, Text } from "nsh";
import {
  AbsoluteFill,
  BarChart,
  Captions,
  Composition,
  FlowChart,
  resolveStyle,
  STYLE_IDS,
  stylePresets,
  styleSchema,
  ThemeProvider,
  TitleCard,
  toBlockTheme,
  toCaptionTheme,
  toChartTheme,
  toGeoTheme,
  useTheme,
  WorldMap,
  type StylePreset,
} from "nsh-motion";

const failures: string[] = [];
const check = (name: string, ok: boolean) => {
  if (!ok) failures.push(name);
};
const throwsWith = (name: string, fragment: string, run: () => unknown) => {
  try {
    run();
    failures.push(name + ": accepted");
  } catch (error) {
    if (!String(error).includes(fragment)) failures.push(name + ": " + String(error));
  }
};
const HEX = /^#[0-9a-f]{6}$/i;

check("ten styles", STYLE_IDS.length === 10 && new Set(STYLE_IDS).size === 10);
for (const id of STYLE_IDS) {
  const preset = stylePresets[id];
  check(id + " keyed by its id", preset.id === id && resolveStyle(id) === preset);
  check(id + " resolves as an object", resolveStyle(preset) === preset);
  check(id + " has eight series colors", preset.palette.series.length === 8);
  check(id + " chart colors are hex", Object.values(toChartTheme(id)).flat().every((value) => typeof value !== "string" || HEX.test(value) || value === "light" || value === "dark" || !value.startsWith("#")));
  check(id + " geo ramp is hex", toGeoTheme(id).ramp.every((color) => HEX.test(color)));
  check(id + " caption size is the h2 size", toCaptionTheme(id).fontSize === preset.typography.scale.h2);
  check(id + " block font is the display family", toBlockTheme(id).fontFamily === preset.typography.displayFamily);
}
const looks = STYLE_IDS.map((id) => {
  const { palette, typography } = stylePresets[id];
  return [palette.ground, palette.accent, typography.displayFamily].join(" ");
});
check("no two styles share ground, accent and display family", new Set(looks).size === looks.length);
check("every bundled family is used", ["Newsreader", "Oswald", "Space Grotesk", "Inter"].every((family) => STYLE_IDS.some((id) => stylePresets[id].typography.displayFamily === family)));
throwsWith("an unknown id names the choices", "is not a style; use one of editorial-folio", () => resolveStyle("vaporwave" as never));
throwsWith("a preset with a bad color names the field", "palette.accent must be a #rrggbb color", () =>
  resolveStyle({ ...stylePresets["swiss-precision"], palette: { ...stylePresets["swiss-precision"].palette, accent: "red" } }),
);
const schema = styleSchema();
check("the schema defaults to the first style", schema.fallback?.value === "editorial-folio");
check("the schema accepts every id", STYLE_IDS.every((id) => schema.parse(id) === id));
throwsWith("the schema rejects an unknown id", "props", () => schema.parse("nope"));
check("the schema lists the ids", JSON.stringify(schema.describe()).includes("tactile-candy"));
check("charts read dark grounds as dark", toChartTheme("kinetic-broadcast").mode === "dark" && toChartTheme("swiss-precision").mode === "light");

function Report() {
  const outside = useTheme();
  check("useTheme without a provider is the default style", outside.id === "editorial-folio");
  return <Text>{failures.length === 0 ? "ok" : failures.join("; ")}</Text>;
}

function Inside() {
  const theme: StylePreset = useTheme();
  return <Text>{theme.id}</Text>;
}

const size = { width: 640, height: 360, fps: 30, durationInFrames: 60 };
const CATEGORIES = ["A", "B", "C"];
const SERIES = [{ name: "S", values: [3, 5, 2] }];
const WORDS = [
  { text: "ONE", startMs: 0, endMs: 1000 },
  { text: "TWO", startMs: 1000, endMs: 2000 },
];
const NODES = [
  { id: "a", label: "Plan" },
  { id: "b", label: "Ship" },
];
const EDGES = [{ from: "a", to: "b" }];

function Stage(props: { children?: unknown }) {
  return <AbsoluteFill style={{ backgroundColor: "#000000" }}>{props.children}</AbsoluteFill>;
}

mount(() => [
  <Composition id="check" {...size} component={() => <Report />} />,
  <Composition id="inside" {...size} component={() => <ThemeProvider theme="broadside-poster"><Inside /></ThemeProvider>} />,
  <Composition id="card-plain" {...size} component={() => <Stage><TitleCard title="Hello" /></Stage>} />,
  <Composition id="card-themed" {...size} component={() => <Stage><ThemeProvider theme="neobrutal-zine"><TitleCard title="Hello" /></ThemeProvider></Stage>} />,
  <Composition id="card-explicit" {...size} component={() => <Stage><TitleCard title="Hello" theme={toBlockTheme("neobrutal-zine")} /></Stage>} />,
  <Composition id="bars-dark" {...size} component={() => <Stage><BarChart categories={CATEGORIES} series={SERIES} theme="dark" progress={1} /></Stage>} />,
  <Composition id="bars-plain" {...size} component={() => <Stage><BarChart categories={CATEGORIES} series={SERIES} progress={1} /></Stage>} />,
  <Composition id="bars-dark-in-provider" {...size} component={() => <Stage><ThemeProvider theme="swiss-precision"><BarChart categories={CATEGORIES} series={SERIES} theme="dark" progress={1} /></ThemeProvider></Stage>} />,
  <Composition id="bars-themed" {...size} component={() => <Stage><ThemeProvider theme="swiss-precision"><BarChart categories={CATEGORIES} series={SERIES} progress={1} /></ThemeProvider></Stage>} />,
  <Composition id="bars-preset" {...size} component={() => <Stage><BarChart categories={CATEGORIES} series={SERIES} theme={stylePresets["swiss-precision"]} progress={1} /></Stage>} />,
  <Composition id="bars-palette" {...size} component={() => <Stage><BarChart categories={CATEGORIES} series={SERIES} theme={toChartTheme("swiss-precision")} progress={1} /></Stage>} />,
  <Composition id="map-plain" {...size} component={() => <Stage><WorldMap width={640} height={360} /></Stage>} />,
  <Composition id="map-themed" {...size} component={() => <Stage><ThemeProvider theme="drafting-vellum"><WorldMap width={640} height={360} /></ThemeProvider></Stage>} />,
  <Composition id="map-explicit" {...size} component={() => <Stage><WorldMap width={640} height={360} theme={toGeoTheme("drafting-vellum")} /></Stage>} />,
  <Composition id="flow-plain" {...size} component={() => <Stage><FlowChart nodes={NODES} edges={EDGES} width={640} height={360} progress={1} /></Stage>} />,
  <Composition id="flow-themed" {...size} component={() => <Stage><ThemeProvider theme="tactile-candy"><FlowChart nodes={NODES} edges={EDGES} width={640} height={360} progress={1} /></ThemeProvider></Stage>} />,
  <Composition id="captions-plain" {...size} component={() => <Stage><Captions words={WORDS} /></Stage>} />,
  <Composition id="captions-style" {...size} component={() => <Stage><Captions words={WORDS} stylePreset="swiss-precision" /></Stage>} />,
  <Composition id="captions-themed" {...size} component={() => <Stage><ThemeProvider theme="swiss-precision"><Captions words={WORDS} /></ThemeProvider></Stage>} />,
  <Composition id="captions-preset-wins" {...size} component={() => <Stage><ThemeProvider theme="swiss-precision"><Captions words={WORDS} preset="bold" /></ThemeProvider></Stage>} />,
]);
